# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""The part of speed.rs that measures the hands in Python, in the windows that speed.rs has opened."""

import itertools
import json
import sys
import time
from pathlib import Path
from types import SimpleNamespace

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "src"))

from lightsuit.fast_input import ensure_dpi_aware  # noqa: E402

ensure_dpi_aware()

from lightsuit import win_control as W  # noqa: E402
from lightsuit.hands import Hands  # noqa: E402
from lightsuit.takeover import HumanWatch  # noqa: E402

page, old = map(int, sys.argv[1:])
watch = HumanWatch(lambda: None)
watch.start()
watch.ready.wait()
hands = Hands(watch, SimpleNamespace(press=lambda *_, **__: "", write=lambda *_: False))
keys, text = itertools.cycle((["left"], ["right"])), "Lisbon " * 143


def middle(times: int, does) -> float:
    """The middle one of so many times, in milliseconds."""
    all_ = []
    for _ in range(times):
        began = time.perf_counter()
        does()
        all_.append((time.perf_counter() - began) * 1e3)
    return sorted(all_)[times // 2]


print(json.dumps([
    middle(200, lambda: hands.click(page, 320, 230)),
    middle(20, lambda: hands.press(page, next(keys))),
    middle(20, lambda: hands.type(page, text)),
    middle(20, lambda: hands.click(old, 820, 230)),
    middle(200, lambda: W.window_at(820, 230)),
    middle(100, W.list_top_windows),
    middle(100, W.showing),
    middle(200, lambda: W.visible_share(page)),
]))  # fmt: skip
watch.stop()
