# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Optional Free Tier check. Only fixed synthetic input, no native actions or desktop capture."""

import asyncio
import io
import sys
import tempfile
import time
from pathlib import Path
from unittest.mock import AsyncMock, MagicMock

from google import genai
from live_probe import scene
from rich.console import Console

from lightsuit.config import Settings
from lightsuit.live_agent import LiveAgent
from lightsuit.media import ScreenFrame
from lightsuit.tools import ToolDispatcher


def speech(text):
    """Synthesize into a memory-only PCM stream. No microphone, disk or speaker."""
    from win32com.client import Dispatch

    voice = Dispatch("SAPI.SpVoice")
    memory = Dispatch("SAPI.SpMemoryStream")
    fmt = Dispatch("SAPI.SpAudioFormat")
    fmt.Type = 18
    memory.Format = fmt
    voice.AudioOutputStream = memory
    if voice.AudioOutputStream.Format.Type != 18:
        raise RuntimeError("PCM format unavailable")
    voice.Speak(text, 0)
    return bytes(memory.GetData())


async def main():
    spoken = "--speech" in sys.argv
    jpeg = scene()
    frame_queue = asyncio.Queue()
    texts = asyncio.Queue()
    done = asyncio.Event()

    def frame():
        frame_queue.put_nowait(ScreenFrame(jpeg, 1280, 720, 1, time.monotonic()))

    with tempfile.TemporaryDirectory() as temp:
        s = Settings(
            gemini_api_key=Settings.load().gemini_api_key,
            audit_db_path=Path(temp) / "probe.db",
        )
        hud = MagicMock(enabled=True)
        hud.finish_assistant_message.side_effect = done.set
        agent = LiveAgent(s, None, Console(file=io.StringIO()), hud)
        agent.screen = MagicMock(standby=False, request_immediate_frame=frame)
        if spoken:
            agent._voice_active = True
            agent._audio = MagicMock(
                mic_queue=asyncio.Queue(), latest_level=0.2, playback_active=False
            )
        session_id = agent.audit.start_session(s.live_model, s.grounding_model)
        dispatcher = ToolDispatcher(None, None, hud, agent.audit, session_id, hands=MagicMock())
        draw_only = dispatcher._dispatch

        async def virtual_dispatch(name, args):
            print(" tool", name, round(time.monotonic() - started, 3), flush=True)
            if name == "draw_on_screen":
                return await draw_only(name, args)
            return {"ok": True}

        dispatcher._dispatch = AsyncMock(side_effect=virtual_dispatch)
        client = genai.Client(
            api_key=s.gemini_api_key, http_options={"api_version": "v1beta"}
        )
        session = asyncio.create_task(
            agent._run_single_connection(client, dispatcher, frame_queue, texts)
        )
        try:
            prompts = (
                (
                    "Open the calculator.",
                    "Circle both Save and Export in red.",
                    "What is eight times seven?",
                )
                if spoken
                else (
                    "Open Counter-Strike 2.",
                    "Circle both Save and Export in red.",
                    "Quanto é oito vezes sete?",
                )
            )
            for text in prompts:
                hud.reset_mock()
                dispatcher._dispatch.reset_mock()
                done.clear()
                agent.screen.standby = False
                print(text, flush=True)
                started = time.monotonic()
                if spoken:
                    agent._audio.reset_mock()
                    data = bytes(3200) + speech(text) + bytes(38400)
                    for i in range(0, len(data), 1280):
                        agent._audio.mic_queue.put_nowait(data[i : i + 1280])
                        await asyncio.sleep(0.04)
                else:
                    texts.put_nowait(text)
                response = asyncio.create_task(done.wait())
                finished, _ = await asyncio.wait(
                    [session, response], timeout=12, return_when=asyncio.FIRST_COMPLETED
                )
                if session in finished:
                    await session
                    raise RuntimeError("connection ended early")
                if not response.done():
                    response.cancel()
                    print("no turn completion", flush=True)
                    break
                reply = "".join(
                    k.args[0] for k in hud.append_assistant_chunk.call_args_list
                )
                print(
                    " complete",
                    round(time.monotonic() - started, 3),
                    "visible",
                    repr(reply[:110]),
                    "capture stopped",
                    agent.screen.standby,
                    flush=True,
                )
                if spoken:
                    print(
                        " playback chunks",
                        agent._audio.enqueue_audio.call_count,
                        flush=True,
                    )
                if hud.draw.called:
                    print(
                        " marks",
                        [
                            (m.get("target"), m.get("x"), m.get("y"))
                            for m in hud.draw.call_args.args[0]
                        ],
                        flush=True,
                    )
                await asyncio.sleep(0.15)
        finally:
            agent._stop_event.set()
            await asyncio.gather(session, return_exceptions=True)
            agent.audit.close()
            await agent.grounder.close()
            await client.aio.aclose()
            client.close()


if __name__ == "__main__":
    try:
        asyncio.run(main())
    except Exception as exc:
        print(
            type(exc).__name__,
            str(exc).replace(Settings.load().gemini_api_key, "***")[:220],
        )
        raise SystemExit(1) from None
