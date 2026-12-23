# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Plays a story of stories.py with the Python version, over a real web socket on this computer."""

import asyncio
import base64
import contextlib
import io
import json
import tempfile
import time
from http import HTTPStatus
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import MagicMock, patch

from google.genai import _api_client, live
from rich.console import Console
from websockets.asyncio.server import serve
from websockets.exceptions import ConnectionClosed

from lightsuit import live_agent, tools, vision
from lightsuit.config import Settings
from lightsuit.media import ScreenFrame
from lightsuit.overlay import ScreenOverlay

PATIENCE_S = 20


class Record:
    """What has happened so far. Whoever waits for something goes on after the last thing they have waited for."""

    def __init__(self) -> None:
        self.all, self.at, self.news = [], 0, asyncio.Condition()

    def add(self, what) -> None:
        self.all.append(what)
        asyncio.get_running_loop().create_task(self._ring())

    async def _ring(self) -> None:
        async with self.news:
            self.news.notify_all()

    async def until(self, fits, name: str) -> dict:
        def found() -> bool:
            return any(map(fits, self.all[self.at :]))

        async with self.news:
            try:
                await asyncio.wait_for(self.news.wait_for(found), PATIENCE_S)
            except TimeoutError:
                raise RuntimeError(f"never came: {name}. There was {self.all}") from None
        self.at += next(i for i, what in enumerate(self.all[self.at :]) if fits(what)) + 1
        return self.all[self.at - 1]


class Bar(ScreenOverlay):
    def __init__(self) -> None:
        super().__init__(enabled=False)
        self.enabled, self.seen, self.shares = True, Record(), []

    def start(self) -> None: ...
    def stop(self) -> None: ...

    def _send(self, payload: dict) -> None:
        match payload["cmd"]:
            case "sharing":
                if self.shares[-1:] != [payload["active"]]:
                    self.shares.append(payload["active"])
            case "density" | "audio_level":
                pass
            case _:
                self.seen.add({k: v for k, v in payload.items() if k != "tool"})


class Screen:
    """Has a new picture whenever somebody asks for one, or never."""

    frames_sent = frames_skipped = 0
    standby, queue = False, None

    def __init__(self, blind: bool) -> None:
        self.blind = blind

    def request_immediate_frame(self) -> None:
        if self.queue and not self.standby and not self.blind and not self.queue.full():
            self.queue.put_nowait(self.single_frame())

    def single_frame(self) -> ScreenFrame:
        return ScreenFrame(b"picture", 1280, 720, 1, time.monotonic())

    async def stream_frames(self, queue, stop) -> None:
        self.queue = queue
        self.request_immediate_frame()
        await stop.wait()


class Desk:
    hands, on_escape = MagicMock(), None

    @contextlib.asynccontextmanager
    async def turn(self, _):
        yield


async def open_app(target: str, begun: asyncio.Event) -> dict:
    match target.lower():
        case "slow" | "documents":
            begun.set()
            await asyncio.sleep(60)
        case "short":
            begun.set()
            await asyncio.sleep(0.5)
        case "blocked":
            return {"ok": False, "denied": True}
        case "missing" | "settings":
            return {"ok": False, "error": "There is no such app."}
    return {"ok": True, "opened": target.lower(), "method": "exe"}


def normal(message: dict, pictures: list) -> dict | None:
    """What counts of a message. How many pictures there are depends on how fast the computer is."""
    if "setup" in message:
        return {"setup": message["setup"]["sessionResumption"].get("handle")}
    if "tool_response" in message:
        return {"result": message["tool_response"]["functionResponses"]}
    ((kind, what),) = message["realtime_input"].items()
    if kind == "video":
        pictures.append(what["mime_type"])
        return None
    if kind == "audio":
        return {"sound": base64.urlsafe_b64decode(what["data"])[0], "size": len(base64.urlsafe_b64decode(what["data"])), "kind": what["mime_type"]}
    if kind == "text":
        before, pictures[:] = bool(pictures), []
        return {"text": what, "picture": before}
    return {"end": message}


async def play(steps: list, settings: dict) -> dict:
    heard, bar, lines, sounds = Record(), Bar(), asyncio.Queue(), []
    refusals = [step[1] if step[0] == "refuse" else None for step in steps if step[0] in ("connect", "knock", "refuse")]
    refused, begun = asyncio.Queue(), asyncio.Event()

    def on_request(connection, _):
        status = refusals.pop(0) if refusals else None
        if status:
            refused.put_nowait(status)
            return connection.respond(HTTPStatus(status), "no")

    async def on_line(ws) -> None:
        pictures, over = [], asyncio.Event()

        async def listen() -> None:
            with contextlib.suppress(ConnectionClosed):
                async for message in ws:
                    if what := normal(json.loads(message), pictures):
                        heard.add(what)
            over.set()

        lines.put_nowait((ws, over))
        await listen()

    class Audio:
        latest_level, muted, playback_active = 0.2, False, False

        def __init__(self, *_, **__) -> None:
            self.mic_queue = asyncio.Queue(64)
            sounds.append(self)

        def start(self) -> None:
            if settings.get("deaf"):
                raise OSError("There is no microphone.")

        def stop(self) -> None: ...
        def clear_playback(self) -> None: ...

        def drain_mic(self) -> None:
            while not self.mic_queue.empty():
                self.mic_queue.get_nowait()

        def enqueue_audio(self, data: bytes) -> None:
            bar.seen.add({"cmd": "plays", "sound": data[0], "size": len(data)})

    ordinary = tools.ToolDispatcher._dispatch

    async def dispatch(self, name, args):
        if name == "open_app":
            return await open_app(args["target"], begun)
        if name == "window_control":
            return {"ok": True, "action": args["action"]}
        return await ordinary(self, name, args)

    async def no_words(_):
        return []

    whole = live.ws_connect
    async with serve(on_line, "127.0.0.1", 0, process_request=on_request) as server:
        port = server.sockets[0].getsockname()[1]
        with (
            tempfile.TemporaryDirectory() as folder,
            patch.object(_api_client.BaseApiClient, "_websocket_base_url", lambda *_: f"ws://127.0.0.1:{port}"),
            patch.object(live, "ws_connect", lambda uri, additional_headers, **_: whole(uri, additional_headers=additional_headers)),
            patch.object(tools.ToolDispatcher, "_dispatch", dispatch),
            patch.multiple(tools, front_app=lambda: 1, is_terminal=lambda *_: False),
            patch.object(vision, "read_labels", no_words),
            patch.object(live_agent, "BidirectionalAudioIO", Audio),
            patch.dict("sys.modules", {"lightsuit.desk": SimpleNamespace(Halt=type("Halt", (Exception,), {}))}),
        ):
            known = Settings(
                gemini_api_key="a-key", audit_db_path=Path(folder) / "audit.db", text_only=settings.get("text_only", False),
                standby_idle_seconds=settings.get("standby", 30), thinking_level=settings.get("thinking", "minimal"),
                voice_start_active=settings.get("voice", False), approval_mode=settings.get("approval", "smart"),
            )  # fmt: skip
            agent = live_agent.LiveAgent(known, None, Console(file=io.StringIO()), bar)
            agent.screen, agent.desk = Screen(settings.get("blind", False)), Desk()
            agent.screen.standby = agent._in_standby
            running = asyncio.create_task(agent.run())
            await bar.seen.until(lambda what: what["cmd"] == "mic_state", "the start")
            line = over = None
            for kind, *what in [*steps, ["person", {"event": "close"}]]:
                match kind:
                    case "person":
                        event = dict(what[0])
                        if event["event"] == "approval_response":
                            event["id"] = next(w["id"] for w in reversed(bar.seen.all) if w["cmd"] == "approval_request")
                        bar._dispatch_event(event)
                    case "mic":
                        for number in what[0]:
                            sounds[-1].mic_queue.put_nowait(bytes([number]) * 1280)
                    case "connect" | "knock":
                        line, over = await asyncio.wait_for(lines.get(), PATIENCE_S)
                        await heard.until(lambda w: "setup" in w, "setup")
                        if kind == "connect":
                            await line.send(b'{"setupComplete": {}}')
                    case "answer":
                        await line.send(b'{"setupComplete": {}}')
                    case "refuse":
                        await asyncio.wait_for(refused.get(), PATIENCE_S)
                    case "say":
                        await line.send(json.dumps(what[0]).encode())
                    case "raw":
                        await line.send(what[0].encode())
                    case "hear":
                        await heard.until(lambda w: what[0] in w, what[0])
                    case "see":
                        await bar.seen.until(lambda w: w["cmd"] == what[0] and what[1] in (None, w.get("state")), str(what))
                    case "still":
                        await asyncio.sleep(0.3)
                        now = [w["state"] for w in bar.seen.all if w["cmd"] == "status"][-1]
                        if now != what[0]:
                            raise RuntimeError(f"the bar says {now} and not {what[0]}: {bar.seen.all}")
                        bar.seen.at = len(bar.seen.all)
                    case "close":
                        await line.close(*what)
                    case "drop":
                        line.transport.abort()
                    case "closed":
                        await asyncio.wait_for(over.wait(), PATIENCE_S)
                    case "busy":
                        await asyncio.wait_for(begun.wait(), PATIENCE_S)
                    case "look":
                        while bar.shares[-1:] != [True]:
                            await asyncio.sleep(0.01)
                    case "wait":
                        await asyncio.sleep(what[0])
            await asyncio.wait_for(running, PATIENCE_S)
    for what in bar.seen.all:
        what.pop("id", None)
    return {"heard": heard.all, "seen": bar.seen.all, "shares": bar.shares}
