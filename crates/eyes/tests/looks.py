# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""How long the Python version takes to look at a window of another program. src/tests.rs starts this and does the same in
Rust, with the same window.

    python crates/eyes/tests/looks.py WINDOW MESSAGE        with "src" on PYTHONPATH

WINDOW gets another colour whenever it gets that message. The times are in milliseconds, with the same names as there.
"""

import asyncio
import base64
import ctypes
import io
import json
import sys
import time

from lightsuit.fast_input import ensure_dpi_aware
from lightsuit.uia import Reader
from lightsuit.vision import phrases, read_labels
from lightsuit.window_screen import WindowScreen, prepare


def picture(shot) -> str:
    out = io.BytesIO()
    shot.image(1280).save(out, format="JPEG", quality=74)
    return base64.b64encode(out.getvalue()).decode()


async def first(window: int, reader: Reader) -> WindowScreen:
    eye = WindowScreen(window)
    shot = eye.grab()
    await asyncio.gather(asyncio.to_thread(reader.controls, window), rows := asyncio.ensure_future(read_labels(shot)))
    phrases(rows.result(), shot)
    picture(shot)
    return eye


def change(eye: WindowScreen, window: int, message: int, shade: int) -> float:
    """Lets the window change its colour and waits for the picture. Says how many milliseconds ago that was drawn."""
    part, seen = (400, 300, 420, 320), 0
    before = eye.watch(part, seen)
    ctypes.windll.user32.PostMessageW(ctypes.c_void_p(window), message, shade, 0)
    while (news := eye.watch(part, seen)) is None or news[0] == before[0]:
        seen = news[2] if news else seen
        time.sleep(0.0004)
    return (time.perf_counter() - news[1]) * 1000


def main() -> None:
    window, message = map(int, sys.argv[1:])
    ensure_dpi_aware()
    prepare()
    reader, times = Reader(), {"first": [], "next": [], "file": [], "change": [], "arrival": []}
    reader.controls(window)

    def timed(name: str, work):
        began = time.perf_counter()
        done = work()
        times[name].append((time.perf_counter() - began) * 1000)
        return done

    for turn in range(7):
        if turn == 1:
            for some in times.values():
                some.clear()  # the first one only warms up
        eye = timed("first", lambda: asyncio.run(first(window, reader)))
        for _ in range(5):
            timed("next", lambda: picture(eye.grab()))
            shot = eye.grab()
            timed("file", lambda: picture(shot))
        for n in range(20):
            times["arrival"].append(timed("change", lambda: change(eye, window, message, 60 + 7 * n)))
        eye.close()
    print(json.dumps(times))


if __name__ == "__main__":
    main()
