# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Exercise the actual child process and IPC on Qt's virtual display only."""

import os
import tempfile
import time
import unittest
from pathlib import Path
from unittest.mock import patch

from PIL import Image

from lightsuit.overlay import ScreenOverlay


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
