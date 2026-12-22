# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Installing and updating, with small releases of our own from a server on this computer."""

import hashlib
import io
import json
import os
import subprocess
import sys
import tempfile
import threading
import time
import unittest
import warnings
import zipfile
from contextlib import redirect_stdout
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from unittest.mock import MagicMock, patch

from lightsuit import connect, gui_launcher, link, place
from lightsuit import update as U

SOURCE = Path(U.__file__).read_text(encoding="utf-8")
LOADS = "from . import __version__, gui_launcher, host, hud, live_agent, mcp_server, overlay"
# In place of uv: an empty environment that finds the new version, without its big libraries. As uv does, it
# makes a pythonw.exe that opens a black window, unless it is told the exact version of Python.
UV = """@"{python}" -m venv --without-pip "%~3\\.venv" || exit /b 1
@echo %~3\\src> "%~3\\.venv\\Lib\\site-packages\\lightsuit.pth"
@if not "%~4 %~5"=="--python 3.14.5" copy /y "%~3\\.venv\\Scripts\\python.exe" "%~3\\.venv\\Scripts\\pythonw.exe" >nul
"""


def package(version: str, starts: bool = True) -> bytes:
    assert LOADS in SOURCE
    code = SOURCE.replace(LOADS, "from . import __version__" + ("" if starts else ", nowhere"))
    files = {
        "pyproject.toml": "[project]\nname = 'lightsuit'\n", "assets/helmet.png": "", ".python-version": "3.14.5\n",
        "src/lightsuit/__init__.py": f'__version__ = "{version}"\n', "src/lightsuit/update.py": code,
    }  # fmt: skip
    for module in (link, place):
        files[f"src/lightsuit/{Path(module.__file__).name}"] = Path(module.__file__).read_text(encoding="utf-8")
    packed = io.BytesIO()
    with zipfile.ZipFile(packed, "w") as z:
        for name, text in files.items():
            z.writestr(f"Lightsuit/{name}", text)
    return packed.getvalue()


class Quiet(SimpleHTTPRequestHandler):
    def log_message(self, *_):
        pass


class Installed(unittest.TestCase):
    def setUp(self):
        place_ = tempfile.TemporaryDirectory(prefix="lightsuit test ", ignore_cleanup_errors=True)
        self.addCleanup(place_.cleanup)
        self.root = Path(place_.name).resolve()
        self.home, self.site = self.root / "Lightsuit", self.root / "site"
        self.site.mkdir()
        server = ThreadingHTTPServer(("127.0.0.1", 0), partial(Quiet, directory=self.site))
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        self.address = f"http://127.0.0.1:{server.server_port}"
        uv = self.root / "uv.cmd"
        uv.write_text(UV.format(python=sys.executable), encoding="mbcs")
        env = {"LIGHTSUIT_UV": str(uv), "LIGHTSUIT_PORTABLE": "1", "LIGHTSUIT_NEWEST": f"{self.address}/latest.json"}
        for change in (patch.dict(os.environ, env), patch.object(U, "NEWEST", env["LIGHTSUIT_NEWEST"])):
            change.start()
            self.addCleanup(change.stop)
        self.said: list[str] = []

    def publish(self, version: str, damaged: bool = False, **more) -> None:
        data = package(version, **more)
        (self.site / "lightsuit.zip").write_bytes(data[:-9] if damaged else data)
        told = {"version": version, "url": f"{self.address}/lightsuit.zip", "sha256": hashlib.sha256(data).hexdigest()}
        (self.site / "latest.json").write_text(json.dumps(told), encoding="utf-8")

    def install(self, version: str) -> None:
        self.publish(version)
        with tempfile.TemporaryDirectory(dir=self.root) as folder:
            U.put(U.fetch(U.newest(), Path(folder), self.said.append), self.home, self.said.append)

    def python(self) -> Path:
        return self.home / "current" / ".venv" / "Scripts" / "python.exe"

    def versions(self) -> set[str]:
        return {f.name for f in (self.home / "versions").iterdir()}

    def test_an_update_leaves_the_running_version_alone(self):
        self.install("1.0")
        self.assertEqual((U.in_use(self.home), self.versions()), ("1.0", {"1.0"}))
        (self.home / "data" / ".env").write_text("KEY=mine", encoding="utf-8")
        shared = (self.home / "data" / ".noca-creds" / "host-key").read_bytes()
        running = subprocess.Popen([str(self.python()), "-c", "input()"], stdin=subprocess.PIPE)
        try:
            self.publish("1.1")
            self.assertEqual(U.update(self.home, self.said.append), "1.1")
            self.assertEqual((U.in_use(self.home), self.versions()), ("1.1", {"1.0", "1.1"}))
            self.assertEqual(U.update(self.home, self.said.append), "")  # nothing newer
            self.publish("1.10")
            self.assertEqual(U.update(self.home, self.said.append), "1.10")
            self.assertIsNone(running.poll())
            self.assertIn("1.0", self.versions())  # cannot go yet, a program in it still runs
        finally:
            running.communicate(b"\n", timeout=20)
        U.tidy(self.home)
        self.assertEqual(self.versions(), {"1.1", "1.10"})
        self.assertEqual((self.home / "data" / ".env").read_text(encoding="utf-8"), "KEY=mine")
        self.assertEqual((self.home / "data" / ".noca-creds" / "host-key").read_bytes(), shared)
        self.assertEqual(U.back(self.home), "1.1")
        self.assertEqual(U.in_use(self.home), "1.1")

    def test_a_bad_version_changes_nothing(self):
        self.install("1.0")
        for wrong, words in (({"damaged": True}, "damaged"), ({"starts": False}, "does not start")):
            self.publish("1.1", **wrong)
            with self.assertRaisesRegex(U.Trouble, words):
                U.update(self.home, self.said.append)
            self.assertEqual(U.in_use(self.home), "1.0")
        self.assertIn("nowhere", (self.home / "data" / "logs" / "update.log").read_text(encoding="utf-8"))
        self.publish("1.1")  # and once it is right, it works
        self.assertEqual(U.update(self.home, self.said.append), "1.1")

    def test_installing_the_same_version_again_repairs_it(self):
        self.install("1.0")
        file = self.home / "current" / "src" / "lightsuit" / "update.py"
        file.write_text("broken", encoding="utf-8")
        self.install("1.0")
        self.assertIn("def try_out", file.read_text(encoding="utf-8"))
        self.assertEqual(U.in_use(self.home), "1.0")

    def test_it_knows_where_everything_is(self):
        self.install("1.0")
        code = "from lightsuit import place as p; print(p.INSTALLED, p.HOME, p.DATA, p.program('x.exe'), sep='|')"
        out = subprocess.run([str(self.python()), "-c", code], capture_output=True, text=True, timeout=30).stdout
        home = self.home
        self.assertEqual(out.strip().split("|"), ["True", str(home), str(home / "data"),
                                                  str(home / "current" / ".venv" / "Scripts" / "x.exe")])  # fmt: skip

    def test_it_opens_no_black_window(self):
        self.install("1.0")
        data = self.python().with_name("pythonw.exe").read_bytes()
        self.assertEqual(data[int.from_bytes(data[0x3C:0x40], "little") + 92], 2, "it is made for a console")

    def test_only_one_update_at_a_time(self):
        with U._alone(self.home):
            with self.assertRaisesRegex(U.Trouble, "already running"):
                with U._alone(self.home):
                    pass
        with U._alone(self.home):
            pass

    def test_removing_deletes_only_its_own_things(self):
        self.install("1.0")
        (self.home / "holiday.jpg").write_text("not ours", encoding="utf-8")
        app = MagicMock(connected=True)
        warnings.simplefilter("ignore", ResourceWarning)  # the one that cleans up outlives us
        with (
            patch.object(connect, "apps", return_value=[app]), patch.object(U, "_shortcuts", return_value=[]),
            patch.object(U, "make_room"), patch.object(U.winreg, "DeleteKey"), patch.object(U.os, "getpid", return_value=0),
        ):  # fmt: skip
            U.remove(self.home, self.said.append)
        app.disconnect.assert_called_once()
        end = time.monotonic() + 30
        while len(list(self.home.iterdir())) > 1 and time.monotonic() < end:
            time.sleep(0.2)
        self.assertEqual([f.name for f in self.home.iterdir()], ["holiday.jpg"])


class News(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.overlay = MagicMock()
        self.make = partial(U.Updates, self.overlay, Path("home"), Path(folder.name), "1.0", look=False)

    def shown(self):
        calls, self.overlay.show_update.call_args_list = self.overlay.show_update.call_args_list, []
        return [c.args[0] for c in calls]

    def test_it_speaks_up_once_for_each_version(self):
        updates = self.make()
        with patch.object(U, "newest", return_value=U.Release("1.1", "", "")):
            updates.look(asked=False)
            updates.look(asked=False)
            self.assertEqual(self.shown(), ["new"])
            updates.look(asked=True)
            self.assertEqual(self.shown(), ["new"])
        with patch.object(U, "newest", return_value=U.Release("1.0", "", "")):
            updates.look(asked=False)
            self.assertEqual(self.shown(), [])
            updates.look(asked=True)
            self.assertEqual(self.shown(), ["same"])
        with patch.object(U, "newest", side_effect=U.Trouble("No internet.")):
            updates.look(asked=False)
            self.assertEqual(self.shown(), [])
            updates.look(asked=True)
            self.assertEqual(self.shown(), ["trouble"])

    def test_it_looks_once_a_day_however_often_it_starts(self):
        waits = []

        def wait(seconds: float) -> bool:
            waits.append(round(seconds))
            return seconds > 100

        for looks in (1, 0):
            updates = self.make()
            updates._over = MagicMock(wait=wait)
            with patch.object(updates, "look") as look:
                updates._watch()
            self.assertEqual(look.call_count, looks)
        self.assertEqual(waits, [25, 86400, 86400])

    def test_a_copy_of_the_source_is_only_told(self):
        with patch.object(U, "newest", return_value=U.Release("1.1", "", "")):
            self.make(installed=False).look(asked=True)
        self.assertEqual(self.shown(), ["source"])
        out = io.StringIO()
        with redirect_stdout(out), patch.object(place, "INSTALLED", False):
            self.assertEqual(U.main([]), 1)
        self.assertIn("git pull", out.getvalue())

    def test_the_new_version_waits_until_the_ai_is_done(self):
        busy = [True, True, False]
        updates = self.make(idle=lambda: not busy.pop(0) if busy else True)
        with patch.object(U, "update", return_value="1.1"), patch.object(U, "start") as start:
            updates.install()
        self.assertEqual(self.shown(), ["wait"])
        start.assert_called_once()
        with patch.object(U, "update", side_effect=U.Trouble("No space.")), patch.object(U, "start") as start:
            updates.install()
        self.assertEqual(self.shown(), ["trouble"])
        start.assert_not_called()

    def test_what_it_downloads_from(self):
        with self.assertRaises(U.Trouble):
            U._get("http://example.com/latest.json", 1)
        self.assertLess(U.order("1.9.2"), U.order("1.10"))


class Door(unittest.TestCase):
    """Only one Lightsuit is open, and it is the newest one that was started."""

    def test_an_older_one_makes_room_and_a_newer_one_stays(self):
        with ThreadingHTTPServer(("127.0.0.1", 0), Quiet) as free:
            door = free.server_address
        woken, asked = [], []
        with patch.object(gui_launcher, "DOOR", door), patch.object(U, "DOOR", door):
            with patch.object(gui_launcher, "__version__", "1.0"):
                first = gui_launcher._hold_door()

                def leave():
                    asked.append(1)
                    threading.Timer(0.5, first.close).start()

                gui_launcher._mind_door(first, lambda: woken.append(1), leave)
                self.assertIsNone(gui_launcher._hold_door())  # the same version again only wakes it
                self.assertFalse(U.make_room("0.9"))
                time.sleep(0.2)
                self.assertEqual((woken, asked), ([1, 1], []))
                self.assertTrue(U.make_room("1.1"))
                self.assertEqual(asked, [1])
            time.sleep(0.8)
            with patch.object(gui_launcher, "__version__", "1.1"):
                second = gui_launcher._hold_door()
            self.assertIsNotNone(second)
            second.close()


if __name__ == "__main__":
    unittest.main()
