# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""What the model can ask the tools for, right and wrong, and what they answer. Nothing of it reaches a real desktop."""

import asyncio
import contextlib
import json
import tempfile
import threading
import time
from dataclasses import replace
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import MagicMock, patch

import numpy as np
from google.genai import _api_client, live
from play import Bar
from websockets.asyncio.server import serve

from lightsuit import config, live_agent, media, tools, vision
from lightsuit.audit import AuditLog
from lightsuit.config import Settings
from lightsuit.grounder import VisualGrounder
from lightsuit.hands import Unreachable
from lightsuit.media import ScreenFrame
from lightsuit.screen import Shot
from lightsuit.vision import Label

SAVE, SEND = [["Save", 80, 50, 40, 20]], [["Send", 500, 500, 60, 20]]
HOUSE = [dict(x=100, y=900), dict(x=100, y=500), dict(x=300, y=200)]
CIRCLE = {"shape": "circle", "x": 0, "y": 0}
NO_WAY = "It is behind another window."


def case(tool: str, args: dict | None = None, **more) -> dict:
    """rows: the words on the screen. front: the window in front, each time somebody asks. shots: how wide the window in
    each new picture is. answer: what the person says to a question."""
    return {"tool": tool, "args": args or {}} | more


CASES = [
    case("open_app", {"target": " Paint "}), case("open_app", {"target": "missing"}), case("open_app", {"target": "blocked"}),
    case("open_app"), case("open_app", {"target": "PowerShell"}), case("open_app", {"target": "Paint"}, paused=True),
    case("clear_screen", paused=True), case("dance", {"x": 1}),
    case("clear_screen", mode="all"), case("open_app", {"target": "Paint"}, mode="all", answer=True),
    case("open_app", {"target": "Paint"}, mode="all", answer=False),
    # Drawings.
    case("draw_on_screen"), case("draw_on_screen", {"items": []}), case("draw_on_screen", {"items": [CIRCLE] * 12}),
    case("draw_on_screen", {"items": [CIRCLE] * 13}), case("draw_on_screen", {"items": [CIRCLE | {"y": 1001}]}),
    case("draw_on_screen", {"items": [{"shape": "line", "points": []}]}),
    case("draw_on_screen", {"items": [{"shape": "arrow", "points": [{"x": -1, "y": 2}] * 2}]}),
    case("draw_on_screen", {"items": [{"shape": "arrow", "points": [{"x": 1, "y": 2.5}, {"x": 9, "y": 2}], "color": "#ff0000"}]}),
    case("draw_on_screen", {"items": [CIRCLE | {"w": 0}]}), case("draw_on_screen", {"items": [CIRCLE | {"w": 60, "h": 1000}]}),
    case("draw_on_screen", {"items": [CIRCLE | {"points": [{"x": 1, "y": 1}]}]}), case("draw_on_screen", {"items": [CIRCLE | {"color": 7}]}),
    case("draw_on_screen", {"items": [CIRCLE | {"shape": "text"}]}), case("draw_on_screen", {"items": [CIRCLE | {"shape": "point", "text": " "}]}),
    case("draw_on_screen", {"items": [CIRCLE | {"shape": "text", "text": "a" * 240}]}),
    case("draw_on_screen", {"items": [CIRCLE | {"shape": "text", "text": "a" * 241}]}),
    case("draw_on_screen", {"items": [CIRCLE | {"shape": "text", "text": "Olá"}], "duration_seconds": 5, "replace": False}),
    case("draw_on_screen", {"items": [{"shape": "circle", "target": "save", "x": 250, "y": 500}]}, rows=[SAVE]),
    case("draw_on_screen", {"items": [{"shape": "underline", "target": "Save", "w": 1}, CIRCLE]}, rows=[SAVE]),
    case("draw_on_screen", {"items": [{"shape": "circle", "target": "Save", "x": 250, "y": 500}]}, rows=[SAVE, SAVE]),
    case("draw_on_screen", {"items": [{"shape": "circle", "target": "Open", "x": 250, "y": 500}]}, rows=[SAVE]),
    case("draw_on_screen", {"items": [{"shape": "circle", "target": "Open"}]}, rows=[SAVE]),
    case("draw_on_screen", {"items": [{"shape": "circle", "target": "opcoes avancadas"}]}, rows=[[["Opções", 80, 32, 40, 10], ["avançadas", 140, 32, 50, 10]]]),
    case("set_caption_style", {"bg_color": " #16A34A "}), case("set_caption_style"),
    # Clicks.
    case("click_coordinates", {"x_norm": 500, "y_norm": 500, "label": "Next"}),
    case("click_coordinates", {"x_norm": 500, "y_norm": 500, "label": "Next", "button": "RIGHT", "double_click": True}),
    case("click_coordinates", {"x_norm": 1, "y_norm": 2, "label": "Save"}, rows=[SAVE]),
    case("click_coordinates", {"x_norm": 1, "y_norm": 2, "label": "Save"}, rows=[SAVE, SAVE]),
    case("click_coordinates", {"x_norm": 1001, "y_norm": 2, "label": "Next"}), case("click_coordinates", {"y_norm": 2, "label": "Next"}),
    case("click_coordinates", {"x_norm": "12", "y_norm": 2, "label": "Next"}), case("click_coordinates", {"x_norm": "far", "y_norm": 2, "label": "Next"}),
    case("click_coordinates", {"x_norm": None, "y_norm": 2, "label": "Next"}),
    case("click_coordinates", {"x_norm": 720, "y_norm": 500, "label": "Next"}, shots=[100, 160]),
    case("click_coordinates", {"x_norm": 300, "y_norm": 500, "label": "Next"}, shots=[100, 160]),
    case("click_coordinates", {"x_norm": 500, "y_norm": 500, "label": "Next"}, refuses=NO_WAY),
    case("click_coordinates", {"x_norm": 500, "y_norm": 500, "label": "Send"}, answer=True),
    case("click_coordinates", {"x_norm": 500, "y_norm": 500, "label": "Send"}, answer=False),
    case("click_coordinates", {"x_norm": 500, "y_norm": 500, "label": "Send", "review": "Send it to Marina?"}, answer=True, front=[1, 2]),
    case("click_visual_target", {"target_description": "Save"}, rows=[SAVE]), case("click_visual_target", {"target_description": "Save"}, rows=[SAVE, SAVE]),
    case("click_visual_target"), case("click_visual_target", {"target_description": "Send", "review": "Send it?"}, rows=[SEND], answer=True),
    case("drag_along", {"points": HOUSE}, frame=[0, 0, 150, 108]), case("drag_along", {"points": [*HOUSE, dict(x=900, y=200)]}, frame=[0, 0, 150, 108]),
    case("drag_along", {"points": HOUSE[:1]}), case("drag_along", {"points": [dict(x=1, y=1001), dict(x=1, y=1)]}), case("drag_along"),
    case("drag_along", {"points": [dict(x=1)] * 2}), case("drag_along", {"points": HOUSE}, refuses=NO_WAY),
    # Keys.
    case("type_text", {"text": "hi"}), case("type_text", {"text": "hi", "press_enter": True}, answer=True), case("type_text"),
    case("type_text", {"text": "hi", "press_enter": True}, answer=False), case("type_text", {"text": "hello"}, terminals=[1]),
    case("type_text", {"text": "hi", "press_enter": True}, answer=True, front=[1, 1, 1, 3]), case("type_text", {"text": "hi"}, refuses=NO_WAY),
    case("press_hotkey", {"keys": ["Ctrl", " s "]}), case("press_hotkey", {"keys": []}), case("press_hotkey"), case("press_hotkey", {"keys": ["", " "]}),
    case("press_hotkey", {"keys": ["ctrl", "s"]}, terminals=[1]),
    case("scroll_screen", {"direction": "down", "amount": 3}), case("scroll_screen", {"direction": "LEFT", "x_norm": 0, "y_norm": 1000}), case("scroll_screen"),
    case("scroll_screen", {"direction": "up", "x_norm": -1}), case("scroll_screen", {"direction": "up", "amount": "many"}),
    # Windows.
    case("window_control", {"action": "maximize"}), case("window_control"), case("window_control", {"action": "close", "window_title": "Notes"}, answer=True),
    case("window_control", {"action": "close", "window_title": "Notes"}, answer=False),
    case("window_control", {"action": "close", "window_title": "Notes"}, answer=True, front=[1, 2]), case("window_control", {"action": "close"}, mode="auto"),
]  # fmt: skip


def window(width: int, number: int) -> Shot:
    """A dark 192x108 desktop with a bright window this many pixels wide."""
    pixels = np.zeros((108, 192, 4), np.uint8)
    pixels[20:90, 10 : 10 + width] = 255
    return Shot(pixels.tobytes(), 192, 108, frame_id=number)


def grabs(shots: list):
    """Each picture has just been taken."""
    next_ = in_turn(shots)
    return lambda: replace(next_(), at=time.monotonic())


def in_turn(all_: list):
    """The next one each time, and in the end always the last one."""
    left = list(all_)
    return lambda *_, **__: left.pop(0) if len(left) > 1 else left[0]


async def ask(asked: dict, folder: str) -> dict:
    bar, done, rows = Bar(), [], [[Label(*label) for label in row] for row in asked.get("rows", [])]
    glide = bar.act
    bar.act = lambda *args, **how: glide(*args, **how) * 0
    audit = AuditLog(Path(folder) / f"{time.monotonic_ns()}.db")

    def does(name: str):
        def action(window, *what):
            if "refuses" in asked:
                raise Unreachable(asked["refuses"])
            if name == "draw":
                what = [", ".join(f"({x}, {y})" for x, y, _ in what[0]).join("[]")]
            elif name == "press":
                what = ["+".join(what[0])]
            elif name == "write":
                what = [json.dumps(what[0], ensure_ascii=False)]
            if name:
                done.append(" ".join(map(str, [name, window, *what])))

        return action

    async def answer(*_) -> bool:
        return asked["answer"]

    async def words(_):
        return rows

    hands = SimpleNamespace(click=does("click"), type=does("write"), press=does("press"), draw=does("draw"), scroll=does("scroll"), wait_turn=does(""))
    dispatcher = tools.ToolDispatcher(None, None, bar, audit, audit.start_session("", ""), asked.get("mode", "smart"), answer, None, hands)
    dispatcher.paused = asked.get("paused", False)
    dispatcher.labels.update(ScreenFrame(b"", 1280, 720, 0, time.monotonic()))
    shots = [window(wide, i) for i, wide in enumerate(asked.get("shots", [100]))]

    def open_app(target: str) -> dict:
        if target in ("", "blocked", "missing"):
            return {"ok": False, "denied": True} if target == "blocked" else {"ok": False, "error": "There is no such app."}
        return {"ok": True, "opened": target.lower(), "method": "exe"}

    with patch.multiple(
        tools, front_app=in_turn(asked.get("front", [1])), window_at=lambda *_: 1, frame_of=lambda _: asked.get("frame", [0, 0, 192, 108]),
        is_terminal=lambda window, _: window in asked.get("terminals", []), grab_screen=grabs(shots), open_app_or_url=open_app,
        win32_window_control=lambda action, _: {"ok": True, "action": action}, get_primary_screen_bounds=lambda: (0, 0, 192, 108),
        way_along=lambda points, _: [(round(x), round(y), 0.0) for x, y in points],
    ), patch.object(vision, "read_labels", words):  # fmt: skip
        result = await dispatcher.execute(asked["tool"], asked["args"])
    kept = audit._conn.execute("select service, tool_name, arguments_json, status, approved, error from actions").fetchall()
    audit.close()
    noted = [[row[0], row[1], json.loads(row[2])["fields"], row[3], bool(row[4]), row[5]] for row in kept]
    return asked | {"result": result, "done": done, "seen": [command | {"glide": 0} if "glide" in command else command for command in bar.seen.all], "noted": noted}


async def all_cases() -> list:
    with tempfile.TemporaryDirectory() as folder:
        return [await ask(asked, folder) for asked in CASES]


# --- who Lightsuit says it is -------------------------------------------------------------------

SETUPS = [
    {}, {"thinking_level": "low", "voice_name": "Puck", "media_resolution": "HIGH"}, {"thinking_level": "none", "media_resolution": "low", "voice_name": ""},
    {"live_model": "models/other", "proactive_video": True, "media_resolution": "ULTRA", "handle": "h1"},
]  # fmt: skip
OTHER_WORDS = {
    " using NVIDIA NOCA's Windows UI Automation controller.": ".",
    " via NOCA.": ".",
    " The browser tools operate in a separate browser.": "",
}


async def setups() -> list:
    """The first message for each of these settings. The tools of NVIDIA's controllers are in it under words of our own."""
    done, whole = [], live.ws_connect

    async def on_line(ws) -> None:
        text = await ws.recv()
        for theirs, ours in OTHER_WORDS.items():
            text = text.replace(theirs, ours)
        message = json.loads(text)
        ((offered,),) = [[tool["functionDeclarations"] for tool in message["setup"]["tools"]]]
        offered[:] = [tool for tool in offered if not tool["name"].startswith("browser_")]
        done.append(message)
        await ws.send(b'{"setupComplete": {}}')

    async with serve(on_line, "127.0.0.1", 0) as server:
        port = server.sockets[0].getsockname()[1]
        with (
            tempfile.TemporaryDirectory() as folder,
            patch.object(_api_client.BaseApiClient, "_websocket_base_url", lambda *_: f"ws://127.0.0.1:{port}"),
            patch.object(live, "ws_connect", lambda uri, additional_headers, **_: whole(uri, additional_headers=additional_headers)),
            patch.object(config.Settings, "has_controllers", True),
        ):
            for given in SETUPS:
                handle, given = given.get("handle"), {k: v for k, v in given.items() if k != "handle"}
                settings = Settings(gemini_api_key="a-key", audit_db_path=Path(folder) / "audit.db", **given)
                agent = live_agent.LiveAgent(settings, None, MagicMock(), MagicMock())
                agent._resumption_handle = handle
                client = live_agent.genai.Client(api_key="a-key", http_options={"api_version": "v1beta"})
                async with client.aio.live.connect(model=settings.live_model, config=agent._build_live_config()):
                    pass
                agent.audit.close()
    return [{"settings": given, "message": message} for given, message in zip(SETUPS, done, strict=True)]


# --- what has no words --------------------------------------------------------------------------


def model_says(*texts: str) -> dict:
    return {"status": "completed", "steps": [{"type": "thought"}, {"type": "model_output", "content": [{"type": "text", "text": t} for t in texts]}]}


GEAR = '{"found": true, "x_norm": 500, "y_norm": 250, "confidence": 0.9, "label": "Settings"}'
ANSWERS = [
    [200, model_says(GEAR)], [200, model_says('{"found": true, ', '"x_norm": 7, "y_norm": 2, "confidence": 0.75}')], [200, model_says('{"found": false, "reason": "It is covered."}')],
    [200, model_says('{"found": true, "x_norm": 1200}')], [200, model_says("It is on the left.")], [200, model_says("")], [200, model_says('{"x_norm": 5}')], [200, {}],
    [400, {"error": {"code": 400}}], [401, {}], [403, {}], [404, {}],
]  # fmt: skip
HANGS_UP = [0, {}]  # after it has read the question
ONE_AFTER_THE_OTHER = [[HANGS_UP, ANSWERS[0]], [[503, {}], [429, {}], ANSWERS[0]]]


async def grounded() -> dict:
    asked, answers = [], []

    class Google(BaseHTTPRequestHandler):
        def do_POST(self) -> None:
            body = json.loads(self.rfile.read(int(self.headers["content-length"])))
            body["input"][0]["content"][0]["data"] = ""
            asked.append({"path": self.path, "key": self.headers["x-goog-api-key"], "body": body})
            status, reply = answers.pop(0)
            if [status, reply] == HANGS_UP:
                return
            text = json.dumps(reply).encode()
            self.send_response(status)
            self.send_header("content-type", "application/json")
            self.send_header("content-length", str(len(text)))
            self.end_headers()
            self.wfile.write(text)

        def log_message(self, *_) -> None: ...

    server = ThreadingHTTPServer(("127.0.0.1", 0), Google)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    said = []
    with patch.dict("os.environ", {"GOOGLE_GEMINI_BASE_URL": f"http://127.0.0.1:{server.server_port}"}):
        for model, wanted in (("gemini-3.5-flash-lite", "the 'gear' icon"), ("gemini-4-hydrogen", 'a "x"\n\\')):
            grounder = VisualGrounder("a-key", model)
            for given in [[a] for a in ANSWERS] + ONE_AFTER_THE_OTHER if not said else [ANSWERS[:1]]:
                answers[:] = given
                try:
                    found = (await grounder.locate(window(100, 1), wanted)).model_dump()
                except Exception as no:
                    found = type(no).__name__
                said.append({"model": model, "wanted": wanted, "answers": given, "found": found, "left": len(answers)})
            await grounder.close()
    server.shutdown()
    return {"asked": [asked[0], asked[-1]], "said": said}


# --- sound --------------------------------------------------------------------------------------

# Each at its time: what the microphone hears, as loud as this, or that something is said, spoken by the speaker, or stopped.
SOUNDS = [
    (0.00, "hear", 3000), (0.04, "say", 6000), (0.05, "speak", 0), (0.06, "hear", 3000), (0.09, "speak", 0), (0.10, "hear", 20000), (0.14, "hear", 20000),
    (0.18, "hear", 20000), (0.22, "hear", 9000), (0.26, "hear", 2000), (0.30, "hear", 20000), (0.36, "hear", 5000), (0.40, "hear", 5000), (0.45, "hear", 5000),
    (0.50, "say", 30000), (0.52, "speak", 0), (0.54, "hear", 25000), (0.58, "hear", 32000), (0.62, "clear", 0), (0.63, "hear", 1000), (0.70, "say", 100),
    (0.71, "speak", 0), (0.72, "hear", 1000), (0.80, "say", 8000), (0.81, "mute", 1), (0.82, "hear", 9000), (0.83, "speak", 0), (0.84, "mute", 0), (0.85, "hear", 9000),
    (1.20, "hear", 12000), (1.30, "speak", 0),
]  # fmt: skip


async def heard() -> list:
    """What goes on of it, and how loud it is shown to be."""
    done = []
    for keeps_echo_out in (True, False):
        with patch.object(media, "sd") as sd, patch.object(media.time, "monotonic") as clock:
            clock.return_value = 0.0
            audio = media.BidirectionalAudioIO(asyncio.get_running_loop(), keeps_echo_out)
            audio._last_speaker_active_at = -9.0  # on a clock that begins at nothing, it would have just spoken
            audio.start()
            ears, mouth = (stream.call_args.kwargs["callback"] for stream in (sd.RawInputStream, sd.RawOutputStream))
            for at, what, number in SOUNDS:
                clock.return_value = at
                came = None
                if what == "hear":
                    audio.latest_level = None
                    ears(np.full(640, number, np.int16).tobytes(), 640, None, None)
                    await asyncio.sleep(0)
                    sent = audio.mic_queue.get_nowait() if not audio.mic_queue.empty() else None
                    came = [None if sent is None else int(np.frombuffer(sent, np.int16)[0]), round(audio.latest_level, 4)]
                elif what == "say":
                    audio.enqueue_audio(np.full(1500, number, np.int16).tobytes())
                elif what == "speak":
                    room = bytearray(960 * 2)
                    mouth(room, 960, None, None)
                    numbers = np.frombuffer(room, np.int16)
                    came = [int(numbers[0]), int(np.count_nonzero(numbers))]
                elif what == "clear":
                    audio.clear_playback()
                    audio._last_speaker_active_at = -9.0
                else:
                    audio.muted = bool(number)
                done.append([keeps_echo_out, at, what, number, came, audio.playback_active])
            with contextlib.suppress(asyncio.QueueEmpty):
                audio.stop()
    return done
