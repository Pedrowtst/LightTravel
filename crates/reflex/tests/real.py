# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Lets the Python version run a program beside a window, as real.rs does in Rust, which starts this.

    python crates/reflex/tests/real.py WINDOW SECONDS PROGRAM        with "src" on PYTHONPATH
"""

import sys
import threading

from lightsuit.fast_input import ensure_dpi_aware
from lightsuit.hands import Hands
from lightsuit.program import World
from lightsuit.reflex import Eye
from lightsuit.script import Script
from lightsuit.takeover import HumanWatch
from lightsuit.uia import Reader
from lightsuit.window_screen import WindowScreen, prepare

window, seconds, program = int(sys.argv[1]), float(sys.argv[2]), sys.argv[3]
ensure_dpi_aware()
prepare()
stop, watch = threading.Event(), HumanWatch(lambda: None)
watch.start()
screen = WindowScreen(window)
shot = screen.grab()
world = World(
    Eye(screen, (0, 0, shot.width, shot.height)), Hands(watch, Reader(), stop.is_set), window, shot.array(), 1.0, (0, 0),
    {"a"}, seconds, stop,
)  # fmt: skip
run = world.play(Script(program), {})
watch.stop()
if run.trouble:
    sys.exit(run.trouble)
delays = sorted(run.delays)
print(f"{world.looks / run.seconds:.0f} looks a second at {shot.width} x {shot.height},"
      f" {delays[len(delays) // 2]:.1f} ms from the picture to the key")  # fmt: skip
