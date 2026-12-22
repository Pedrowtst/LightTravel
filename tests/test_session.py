# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Exercise the production session loops with scripted provider events and a fake desktop."""

import asyncio
import io
import tempfile
import unittest
from contextlib import asynccontextmanager
from pathlib import Path
from unittest.mock import AsyncMock, MagicMock

from google.genai import types
from live_probe import scene
from rich.console import Console

from lightsuit.config import Settings
from lightsuit.live_agent import LiveAgent
from lightsuit.objects import locate_objects, object_request
from lightsuit.vision import FrameLabels, named_marks


def calls(*names):
    return types.LiveServerMessage(
        tool_call=types.LiveServerToolCall(
            function_calls=[
                types.FunctionCall(id=str(i), name=name, args={"target": "Calculator"})
                for i, name in enumerate(names)
            ]
        )
    )


def content(**kwargs):
    return types.LiveServerMessage(server_content=types.LiveServerContent(**kwargs))


class Script:
    def __init__(self):
        self.results = []
        self.input = asyncio.Queue()
        self.submitted = asyncio.Event()

    @asynccontextmanager
    async def connect(self, **kwargs):
        yield self

    async def send_realtime_input(self, **kwargs):
        if "text" in kwargs:
            self.submitted.set()

    async def send_tool_response(self, function_responses):
        self.results.extend(function_responses)

    async def receive(self):
        while True:
            yield await self.input.get()


class Sessions(unittest.IsolatedAsyncioTestCase):
    async def asyncSetUp(self):
        asyncio.get_running_loop().slow_callback_duration = 1.0
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        settings = Settings(
            gemini_api_key="mock", audit_db_path=Path(folder.name) / "audit.db"
        )
        self.hud = MagicMock(enabled=True)
        self.agent = LiveAgent(
            settings, None, Console(file=io.StringIO()), self.hud
        )
        self.addCleanup(self.agent.audit.close)
        self.addAsyncCleanup(self.agent.grounder.close)
        self.agent.screen = MagicMock(standby=False)
        self.agent._text_queue = asyncio.Queue()
        self.dispatcher = MagicMock(
            paused=False, has_active_tools=False, labels=FrameLabels()
        )
        self.dispatcher.execute = AsyncMock(return_value={"ok": True})
        self.done = asyncio.Event()
        self.hud.finish_assistant_message.side_effect = self.done.set
        self.script = Script()
        client = MagicMock()
        client.aio.live = self.script
        self.agent._connection = asyncio.create_task(
            self.agent._run_single_connection(
                client, self.dispatcher, asyncio.Queue(), self.agent._text_queue
            )
        )

    async def asyncTearDown(self):
        self.agent._stop_event.set()
        await asyncio.gather(self.agent._connection, return_exceptions=True)

    async def submit(self):
        await self.agent._text_queue.put("Open the calculator now.")
        await asyncio.wait_for(self.script.submitted.wait(), 1)

    async def complete(self):
        await self.script.input.put(
            content(
                output_transcription=types.Transcription(text="All done!"),
                turn_complete=True,
            )
        )
        await asyncio.wait_for(self.done.wait(), 1)

    async def test_duplicate_same_packet(self):
        await self.submit()
        await self.script.input.put(calls("open_app", "open_app"))
        await self.complete()
        self.dispatcher.execute.assert_awaited_once()
        self.assertEqual(len(self.script.results), 2)
        self.hud.append_assistant_chunk.assert_not_called()
        self.assertTrue(self.agent.screen.standby)

    async def test_denial_stops_follow_up(self):
        await self.submit()
        self.dispatcher.execute.return_value = {"ok": False, "denied": True}
        await self.script.input.put(calls("open_app", "window_control"))
        await self.complete()
        self.dispatcher.execute.assert_awaited_once()
        self.hud.append_assistant_chunk.assert_not_called()

    async def test_screen_cannot_request_actions(self):
        self.agent._voice_active = True
        await self.script.input.put(calls("open_app"))
        await self.complete()
        self.dispatcher.execute.assert_not_called()
        self.hud.append_assistant_chunk.assert_not_called()

    async def test_stop_during_work(self):
        await self.submit()
        entered = asyncio.Event()

        async def pending(*args):
            entered.set()
            await asyncio.Event().wait()

        self.dispatcher.execute.side_effect = pending
        await self.script.input.put(calls("open_app", "window_control"))
        await asyncio.wait_for(entered.wait(), 1)
        self.agent._stop_work()
        await asyncio.gather(self.agent._connection, return_exceptions=True)
        self.assertFalse(self.agent._inflight_tools)
        self.assertTrue(self.agent.screen.standby)
        self.dispatcher.execute.assert_awaited_once()
        self.assertEqual(self.script.results, [])

    async def test_color_and_explicit_text(self):
        jpeg = scene()
        for text in ("circle all the blue buttons", "circule todos os botões azuis"):
            marks = locate_objects(jpeg, object_request(text))
            self.assertEqual(len(marks), 2)
            self.assertAlmostEqual(marks[0]["x"], 156, delta=3)
            self.assertAlmostEqual(marks[1]["x"], 844, delta=3)
        self.assertFalse(locate_objects(jpeg, object_request("circle all red squares")))
        self.assertIsNone(object_request("click a blue button"))
        result = await FrameLabels().snap(
            named_marks('Write "Try this" on screen'), require_all=True
        )
        self.assertEqual(result[0]["text"], "Try this")
