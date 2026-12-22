# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Check screen capture on the real display and time it. Nothing is saved or sent.

Run: .venv\\Scripts\\python.exe tests\\bench_screen.py
"""

import asyncio
import statistics
import time

import numpy as np

from lightsuit.media import AdaptiveScreenStreamer
from lightsuit.screen import Screen
from lightsuit.vision import read_labels


def report(name, action, runs=25):
    action()
    times = []
    for _ in range(runs):
        started = time.perf_counter()
        action()
        times.append((time.perf_counter() - started) * 1000)
    print(f"{name:32s} median {statistics.median(times):6.1f} ms   worst {max(times):6.1f} ms")


def main():
    screen = Screen()
    shot = screen.grab()
    print(f"Capture method: {screen.backend}, {shot.width}x{shot.height}")
    if screen.backend != "dxgi":
        print("Fast capture is unavailable here, so Lightsuit is using the slower fallback.")

    gdi = Screen()._grab_gdi()
    same = (shot.array()[..., :3] == gdi.array()[..., :3]).all(axis=2)
    print(f"Pixels identical to the fallback: {100 * np.mean(same):.1f}%\n")

    streamer = AdaptiveScreenStreamer(max_width=1280, jpeg_quality=76)
    report("Capture, screen unchanged", screen.grab)
    report("Capture, fallback", Screen()._grab_gdi)
    report("Frame for the model", lambda: streamer.capture_if_needed(screen, True))
    words = sum(map(len, asyncio.run(read_labels(shot))))
    report(f"Read text ({words} words)", lambda: asyncio.run(read_labels(shot)), 8)
    screen.close()


if __name__ == "__main__":
    main()
