# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""One bar and one owner of the desktop: the small host makes room for the app."""

import asyncio
import json
import os
import subprocess
import sys
import tempfile
import threading
import unittest
from contextlib import asynccontextmanager
from pathlib import Path
from unittest.mock import AsyncMock, MagicMock, patch
from urllib.parse import parse_qs, urlsplit

from lightsuit import about, gui_launcher, host, link
from lightsuit.config import Settings
from lightsuit.desk import Desk
from lightsuit.mcp_server import Server

HERE = Path(__file__).resolve().parent


class FakeDesk:
    turn = Desk.turn

    def __init__(self, name: str) -> None:
        self.name, self._turn, self._holder = name, asyncio.Lock(), ""

    async def call(self, session, tool, args) -> list[dict]:
        async with self.turn(session.who):
            await asyncio.sleep(args.get("seconds", 0))
            return [{"type": "text", "text": self.name}]

    def leave(self, session) -> None: ...
    def cancel(self, session) -> None: ...


async def small_host() -> None:
    """What runs in the other process of this test."""
    small = host.Host(FakeDesk("small"), asyncio.get_running_loop())
    small.open()
    print("open", flush=True)
    await small.done.wait()


class Connector:
    """An AI app's connector, without the app."""

    def __init__(self) -> None:
        self.replies: dict[int, str] = {}
        self.came = threading.Condition()
        self.server = Server(None, self)
        self.keys = 0

    def write(self, data: bytes) -> None:
        reply = json.loads(data)
        with self.came:
            self.replies[reply["id"]] = reply["result"]["content"][0]["text"]
            self.came.notify_all()

    def flush(self) -> None: ...

    def send(self, **args) -> int:
        self.keys += 1
        self.server._handle(
            {"id": self.keys, "method": "tools/call", "params": {"name": "look", "arguments": args}}
        )
        return self.keys

    def answer(self, key: int) -> str:
        with self.came:
            self.came.wait_for(lambda: key in self.replies, 15)
            return self.replies.get(key, "nothing")


class Handover(unittest.IsolatedAsyncioTestCase):
    async def test_the_small_host_finishes_and_the_app_takes_over(self):
        pipe = rf"\\.\pipe\lightsuit-test-{os.getpid()}"
        code = "import asyncio, test_host; asyncio.run(test_host.small_host())"
        small = subprocess.Popen(
            [sys.executable, "-c", code], cwd=HERE, stdout=subprocess.PIPE,
            env=os.environ | {"LIGHTSUIT_PIPE": pipe},
        )  # fmt: skip
        self.addCleanup(small.stdout.close)
        self.addCleanup(small.kill)
        self.assertEqual((await asyncio.to_thread(small.stdout.readline)).strip(), b"open")
        with patch.object(link, "PIPE", pipe), patch.object(host, "PIPE", pipe):
            app = Connector()
            self.assertEqual(await asyncio.to_thread(app.answer, app.send()), "small")
            working = app.send(seconds=1.2)
            await asyncio.sleep(0.2)
            big = host.Host(FakeDesk("app"), asyncio.get_running_loop(), stay=True)
            await asyncio.wait_for(big.take_over(), 15)
            self.assertEqual(await asyncio.to_thread(app.answer, working), "small", "work in progress is finished")
            self.assertEqual(await asyncio.to_thread(small.wait, 10), 0)
            self.assertEqual(await asyncio.to_thread(app.answer, app.send()), "app")
            await asyncio.to_thread(host._ask_to_leave)
            await asyncio.sleep(0.2)
            self.assertFalse(big.done.is_set(), "the app itself stays")

    async def test_another_copy_of_lightsuit_is_named_as_such(self):
        pipe = rf"\\.\pipe\lightsuit-copy-{os.getpid()}"
        with patch.object(link, "PIPE", pipe), patch.object(host, "PIPE", pipe):
            with patch.object(host, "host_key", return_value=b"theirs"):
                theirs = host.Host(FakeDesk("theirs"), asyncio.get_running_loop(), stay=True)
                theirs.open()
            with patch.object(link, "host_key", return_value=b"ours"):
                app = Connector()
                said = await asyncio.to_thread(app.answer, app.send())
            self.assertIn("another copy of it is open", said)
            with patch.object(host, "host_key", return_value=b"ours"):
                await asyncio.to_thread(host._ask_to_leave)  # without an error
            self.assertFalse(theirs.done.is_set())


class SlowComputer(unittest.TestCase):
    """The connector starts the host, and gives it as long as the AI app gives the connector."""

    def connect(self, there_after: float, ends: dict[float, int]):
        clock, self.launched = [0.0], []

        def client(*_, **__):
            if clock[0] < there_after:
                raise FileNotFoundError
            return MagicMock()

        def launch():
            began = clock[0]
            self.launched.append(began)
            return MagicMock(poll=lambda: next((c for s, c in ends.items() if clock[0] - began >= s), None))

        self.clock = clock
        slow = MagicMock(monotonic=lambda: clock[0], sleep=lambda s: clock.__setitem__(0, clock[0] + s))
        with patch.multiple(link, Client=client, _launch=launch, time=slow, host_key=lambda: b"ours"):
            return link.connect("Claude")

    def test_a_slow_start_is_waited_for(self):
        self.assertTrue(self.connect(there_after=40, ends={}))
        self.assertEqual(self.launched, [0.0])

    def test_a_host_that_fails_is_not_waited_for(self):
        with self.assertRaisesRegex(RuntimeError, "did not start"):
            self.connect(there_after=99, ends={3: 1})
        self.assertLess(self.clock[0], 4)

    def test_it_gives_up_before_the_ai_app_does(self):
        with self.assertRaisesRegex(RuntimeError, "did not start"):
            self.connect(there_after=99, ends={})
        self.assertLess(self.clock[0], 60)

    def test_a_host_that_met_another_one_is_started_again_when_that_has_left(self):
        self.assertTrue(self.connect(there_after=5, ends={3: 0}))
        self.assertEqual(len(self.launched), 2)


class BlackWindows(unittest.TestCase):
    """Windows opens one for every program that is made for a console."""

    def test_nothing_that_people_or_ai_apps_start_opens_one(self):
        for name in ("pythonw.exe", "lightsuit-gui.exe", "lightsuit-mcp.exe"):
            data = Path(sys.executable).with_name(name).read_bytes()
            made_for = data[int.from_bytes(data[0x3C:0x40], "little") + 92]
            self.assertEqual(made_for, 2, f"{name} is made for a console. In .python-version, name the exact version.")


class WhenItStops(unittest.TestCase):
    def test_the_log_says_why_and_never_holds_the_key(self):
        with tempfile.TemporaryDirectory() as folder:
            settings = Settings(gemini_api_key="made-up-for-this-test", logs_dir=Path(folder))
            fails = AsyncMock(side_effect=RuntimeError("no screen, and made-up-for-this-test"))
            with (
                patch.multiple(gui_launcher, _hold_door=MagicMock(), _run_gui_session=fails, _show_notice_gui=MagicMock()),
                patch.object(Settings, "load", return_value=settings), patch.object(gui_launcher.os, "chdir"),
                self.assertRaises(SystemExit) as end,
            ):  # fmt: skip
                gui_launcher.main()
            log = (Path(folder) / "lightsuit-gui.log").read_text(encoding="utf-8")
        self.assertEqual(end.exception.code, 1)
        self.assertIn("RuntimeError: no screen", log)
        self.assertIn("in main", log)
        self.assertNotIn("made-up-for-this-test", log)


class BehindTheBar(unittest.IsolatedAsyncioTestCase):
    """What the bar and the tray offer works in the app and in the small host alike."""

    async def test_updates_and_pages(self):
        overlay, updates, opened = MagicMock(), MagicMock(busy=True), []
        quiet = MagicMock(accept=threading.Event().wait)  # no app ever connects
        with (
            patch.multiple(
                host, AuditLog=MagicMock(), Desk=MagicMock(), shared_screen=MagicMock(),
                make_judge=MagicMock(), Listener=MagicMock(return_value=quiet), rescue=MagicMock(),
                Updates=MagicMock(return_value=updates), IDLE_EXIT_S=0.05,
            ),
            patch.object(host.webbrowser, "open", opened.append),
        ):  # fmt: skip
            async with host.desktop(overlay) as (small, _):
                (press,) = overlay.listen.call_args.args
                for kind in ("key_page", "update_page", "feedback_page"):
                    press({"event": kind})
                press({"event": "update_look"})
                updates.on_event.assert_called_once_with({"event": "update_look"})
                await asyncio.sleep(0.15)
                self.assertFalse(small.done.is_set(), "nobody is left alone with half an update")
                updates.busy = False
                await asyncio.wait_for(small.done.wait(), 1)
        updates.close.assert_called_once()
        self.assertEqual([page.split("/")[2] for page in opened], ["aistudio.google.com", "github.com", "github.com"])

    def test_a_report_says_nothing_about_the_person(self):
        settings = Settings(gemini_api_key="made-up-for-this-test", quick_url="http://my-computer/v1")
        page = about.feedback_page(settings)
        said = about.setup(settings)
        self.assertIn(f"Lightsuit {gui_launcher.__version__}", said)
        self.assertRegex(said, r"Screens: \d+ x \d+ at \d+ %")
        for secret in (os.environ["USERNAME"], os.environ["COMPUTERNAME"], "made-up", "my-computer", "\\"):
            self.assertNotIn(secret.lower(), said.lower())
        self.assertEqual(parse_qs(urlsplit(page).query), {"template": ["tried-it.yml"], "setup": [said]})


class WithoutAKey(unittest.IsolatedAsyncioTestCase):
    """Lightsuit is useful before anyone gives it a key."""

    async def asyncSetUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.overlay, self.links = MagicMock(assistant=False), MagicMock()
        self.listeners = []
        self.overlay.listen.side_effect = self.listeners.append
        self.talk = AsyncMock()

        @asynccontextmanager
        async def desktop(overlay, stay, has_voice):
            self.assertTrue(stay)
            yield MagicMock(), self.links

        for target, name, value in (
            (gui_launcher, "ScreenOverlay", MagicMock(return_value=self.overlay)),
            (gui_launcher, "_mind_door", MagicMock()),
            (gui_launcher, "_talk", self.talk),
            (host, "desktop", desktop),
        ):
            patcher = patch.object(target, name, value)
            patcher.start()
            self.addCleanup(patcher.stop)
        patcher = patch.dict(os.environ)
        patcher.start()
        self.addCleanup(patcher.stop)

    async def start(self):
        settings = Settings(gemini_api_key="", data_dir=self.root)
        run = asyncio.create_task(gui_launcher._run_gui_session(settings, MagicMock(), None))
        await asyncio.sleep(0.05)
        self.links.open.assert_called_once()
        self.assertFalse(run.done())
        return run

    def press(self, **event):
        for listener in list(self.listeners):
            listener(event)

    async def test_it_waits_and_quits_when_asked(self):
        run = await self.start()
        self.press(event="close")
        self.assertEqual(await asyncio.wait_for(run, 1), 0)
        self.talk.assert_not_called()
        self.overlay.stop.assert_called_once()

    async def test_a_key_turns_it_into_someone_to_talk_to(self):
        run = await self.start()
        self.press(event="key", value="made-up-for-this-test")
        self.assertEqual(await asyncio.wait_for(run, 1), 0)
        self.overlay.become_assistant.assert_called_once()
        self.talk.assert_awaited_once()
        self.assertIn("made-up-for-this-test", (self.root / ".env").read_text(encoding="utf-8"))


    async def test_after_an_update_it_comes_back_without_getting_in_the_way(self):
        settings = Settings(gemini_api_key="", data_dir=self.root)
        run = asyncio.create_task(gui_launcher._run_gui_session(settings, MagicMock(), None, updated=True))
        await asyncio.sleep(0.05)
        self.assertTrue(gui_launcher.ScreenOverlay.call_args.kwargs["calm"])  # the keyboard stays theirs
        self.overlay.show_update.assert_called_once_with("done", gui_launcher.__version__)
        self.links.open.assert_not_called()
        self.press(event="close")
        self.assertEqual(await asyncio.wait_for(run, 1), 0)


if __name__ == "__main__":
    unittest.main()
