# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Exercise the actual child process and IPC on Qt's virtual display only."""

import os
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from unittest.mock import patch

from PIL import Image

from lightsuit import overlay as O
from lightsuit.overlay import ScreenOverlay

HERE = "print('{\"event\": \"ready\"}', flush=True); import sys; sys.stdin.read()"


class Worker(unittest.TestCase):
    def test_child_canvas(self):
        with (
            tempfile.TemporaryDirectory() as folder,
            patch.dict(os.environ, QT_QPA_PLATFORM="offscreen"),
        ):
            root = Path(folder)
            with patch("lightsuit.overlay.LOGS_DIR", root):
                overlay = ScreenOverlay(enabled=True)
                try:
                    start = time.perf_counter()
                    overlay.start()
                    print(
                        "Virtual Qt control ready in",
                        round((time.perf_counter() - start) * 1000),
                        "ms",
                    )
                    overlay.set_status("ACTING")
                    overlay.draw(
                        [
                            {"shape": "circle", "x": 300, "y": 500, "text": "Save"},
                            {
                                "shape": "arrow",
                                "points": [{"x": 600, "y": 500}, {"x": 730, "y": 300}],
                            },
                        ]
                    )
                    overlay.append_assistant_chunk("One ")
                    overlay.append_assistant_chunk("answer")
                    overlay.finish_assistant_message()
                    overlay.set_caption_style(bg_color="#224488")
                    overlay.act(330, 240, (80, 30), press=True)
                    overlay.drive("Claude", "working", ["Click Save"], 0)
                    time.sleep(0.35)
                    path = root / "canvas.png"
                    overlay._send(
                        {"cmd": "snapshot", "target": "canvas", "path": str(path)}
                    )
                    for _ in range(50):
                        if path.is_file():
                            break
                        time.sleep(0.05)
                    time.sleep(0.08)
                    self.assertTrue(path.is_file())
                    with Image.open(path) as img:
                        self.assertGreater(
                            img.convert("RGBA").getchannel("A").getbbox()[2],
                            img.width * 0.6,
                        )
                    overlay.clear()
                finally:
                    overlay.stop()
                    logs = (root / "overlay.stderr.log").read_text(encoding="utf-8")
                    self.assertNotIn("Traceback", logs, logs[-650:])


class Start(unittest.TestCase):
    """A slow computer is no fault. Only a bar that ends or hangs is one."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.log = Path(folder.name) / "overlay.stderr.log"
        self.events, self.started = [], []
        self.bar = ScreenOverlay(on_event=self.events.append)
        self.addCleanup(self.bar.stop)
        patcher = patch.object(O, "LOGS_DIR", self.log.parent)
        patcher.start()
        self.addCleanup(patcher.stop)

    def bars(self, *codes: str):
        """In place of the real bar: small programs, one for each time it is started."""
        real = subprocess.Popen

        def launch(_, **how):
            self.started.append(real([sys.executable, "-c", codes[len(self.started)]], **how))
            return self.started[-1]

        return patch.object(O.subprocess, "Popen", launch)

    def test_a_slow_start_is_waited_for(self):
        with self.bars("import time; time.sleep(5.5); " + HERE):
            self.bar.start()
        self.assertIsNone(self.started[0].poll())

    def test_a_bar_that_ends_is_started_once_more(self):
        with self.bars("raise SystemExit(3)", HERE):
            self.bar.start()
        self.assertIn("The bar ended with 3", self.log.read_text(encoding="utf-8"))
        self.assertIsNone(self.started[1].poll())
        self.assertEqual(self.events, [], "or Lightsuit would close again at once")

    def test_after_the_second_time_it_says_why(self):
        began = time.monotonic()
        with self.bars(*["raise ValueError('no screen')"] * 2), self.assertRaisesRegex(RuntimeError, "ended with 1"):
            self.bar.start()
        self.assertLess(time.monotonic() - began, 5, "nobody waits for a bar that has ended")
        self.assertIn("ValueError: no screen", self.log.read_text(encoding="utf-8"))

    def test_a_bar_that_hangs_is_given_up(self):
        hangs = "import sys; sys.stdin.read()"
        with self.bars(hangs), patch.object(O, "HANGS_S", 0.4), self.assertRaisesRegex(RuntimeError, "not there after"):
            self.bar.start()
        self.assertIsNotNone(self.started[0].poll())
