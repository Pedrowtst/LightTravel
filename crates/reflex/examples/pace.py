# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""The same as pace.rs beside it, with the Python version: how long a look takes, and from a new picture to the key.

    python crates/reflex/examples/pace.py        with "src" on PYTHONPATH
"""

import importlib.util
import threading
import time
from pathlib import Path

import numpy as np

HERE = Path(__file__).parent
spec = importlib.util.spec_from_file_location("make", HERE.parent / "src" / "tests" / "expected" / "make.py")
make = importlib.util.module_from_spec(spec)
spec.loader.exec_module(make)  # which lets the modules be imported on any computer
P, R = make.P, make.R

WIDTH, HEIGHT, SECONDS = 1280, 800, 4.0


def picture(n: int) -> np.ndarray:
    px = np.full((HEIGHT, WIDTH, 4), (250, 245, 240, 255), np.uint8)
    for drop in range(12):
        y = (n * 8 + 130 * drop) % 760
        px[y : y + 40, 60 + 95 * drop : 100 + 95 * drop, :3] = (0xE0, 0x7A, 0x1F) if drop % 3 == 0 else (0x1F, 0xA1, 0xE0)
    px[750:772, 200 + n * 9 % 700 : 318 + n * 9 % 700, :3] = (0x2E, 0x20, 0x16)
    return px


class Game:
    window, count, appeared, delays = 1, 0, 0.0, []

    def __init__(self) -> None:
        self.pictures = [picture(n).tobytes() for n in range(60)]

    def grab(self):
        return make.Shot(self.pictures[0], WIDTH, HEIGHT)

    def watch(self, _area, _seen):
        self.count += 1
        self.appeared = time.perf_counter()
        return bytes(bytearray(self.pictures[self.count % 60])), self.appeared, self.count

    def hold(self, _window, keys=()) -> None:
        self.delays.append((time.perf_counter() - self.appeared) * 1000)

    def keep(self) -> None: ...


game, script = Game(), make.Script((HERE / "pace.txt").read_text(encoding="utf-8"))
P.memory_used, P.Alarm = lambda: 0, make.contextlib.nullcontext
R.Words.__enter__, R.Words.__exit__ = lambda self: self, lambda *_: None
world = P.World(
    R.Eye(game, (0, 0, WIDTH, HEIGHT)), game, 1, picture(0), 1.0, (0, 0), {"left", "right"}, SECONDS, threading.Event(),
)  # fmt: skip
run = world.play(script, {})
delays = sorted(game.delays)
print(f"{world.looks / run.seconds:.0f} looks a second, {delays[len(delays) // 2]:.2f} ms from a picture to the key {run.trouble}")
