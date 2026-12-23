# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""The picture of one window, taken from a tiny one of its own that is off the screen."""

import ctypes
import gc
import os
import subprocess
import sys
import textwrap
import unittest
from unittest.mock import patch

import numpy as np

from lightsuit import printer
from lightsuit import window_screen as W

CODE = """
    import ctypes, queue, sys, threading, time
    from ctypes import wintypes
    from lightsuit import window_screen as W
    from lightsuit.fast_input import ensure_dpi_aware

    ensure_dpi_aware()
    user32, (popup, visible) = ctypes.windll.user32, (0x80000000, 0x10000000)
    no_activation, no_taskbar_button, close = 0x08000000, 0x80, 0x10
    opened = queue.Queue()

    def live():
        opened.put(user32.CreateWindowExW(
            no_activation | no_taskbar_button, "STATIC", "A test window", popup | visible,
            9000, 100, 200, 120, None, None, None, None,
        ))
        message = wintypes.MSG()
        while user32.GetMessageW(ctypes.byref(message), None, 0, 0) > 0:
            user32.DispatchMessageW(ctypes.byref(message))


    def in_a_thread(work):
        done = []
        thread = threading.Thread(target=lambda: done.append(work()))
        thread.start()
        thread.join()
        return done[0] if done else None

    try:
        in_a_thread(W.prepare)
    except OSError as no:
        sys.exit(f"no graphics here: {no}")
    time.sleep(0.2)
    kind, detail = ctypes.c_int(), ctypes.c_int()
    ask = lambda: ctypes.windll.ole32.CoGetApartmentType(ctypes.byref(kind), ctypes.byref(detail))
    print("COM is", "gone" if in_a_thread(ask) else "alive", flush=True)
    threading.Thread(target=live, daemon=True).start()
    window = opened.get()
    eye = in_a_thread(lambda: W.WindowScreen(window))
    shot = in_a_thread(eye.grab)
    print(shot.width, shot.height, shot.left, shot.top)
    user32.SetWindowPos(window, None, 9100, 150, 0, 0, 0x1 | 0x4 | 0x10)
    shot = in_a_thread(eye.grab)
    print(shot.left, shot.top)
    eye.close()
    for action in (eye.grab, lambda: eye._pixels((0, 0, 9, 9))):
        try:
            action()
        except W.Unseen as why:
            print(why)
    print("nobody listens any more", not W._told)
    user32.SendMessageW(window, close, 0, 0)
    try:
        W.WindowScreen(window)
    except W.Unseen as why:
        print(why)
"""


# Settings and others live in a frame of Windows, and move in when it is already on the screen.
MOVES_IN = """
    import ctypes, queue, threading, time
    from ctypes import wintypes
    from lightsuit import window_screen as W
    from lightsuit.fast_input import ensure_dpi_aware

    ensure_dpi_aware()
    user32, opened, wanted = ctypes.windll.user32, queue.Queue(), []
    popup, visible, inside = 0x80000000, 0x10000000, 0x40000000
    no_activation, no_taskbar_button = 0x08000000, 0x80
    app = "Windows.UI.Core.CoreWindow"

    @ctypes.WINFUNCTYPE(ctypes.c_ssize_t, wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM)
    def answer(window, message, w, l):
        return user32.DefWindowProcW(window, message, w, l)

    class Kind(ctypes.Structure):
        _fields_ = [("style", wintypes.UINT), ("answer", type(answer)), ("a", ctypes.c_int), ("b", ctypes.c_int)]
        _fields_ += [(name, ctypes.c_void_p) for name in ("program", "icon", "cursor", "paint")]
        _fields_ += [("menu", wintypes.LPCWSTR), ("name", wintypes.LPCWSTR)]

    user32.DefWindowProcW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
    user32.DefWindowProcW.restype = ctypes.c_ssize_t
    ctypes.windll.gdi32.GetStockObject.restype = ctypes.c_void_p

    def live():
        make, white = user32.CreateWindowExW, ctypes.windll.gdi32.GetStockObject(0)
        kind = Kind(answer=answer, paint=white, name=app)
        user32.RegisterClassW(ctypes.byref(kind))
        frame = make(no_activation | no_taskbar_button, "STATIC", "A frame", popup | visible, 9000, 100, 200, 120, *[None] * 4)
        opened.put(frame)
        message = wintypes.MSG()
        while True:
            while user32.PeekMessageW(ctypes.byref(message), None, 0, 0, 1):
                user32.DispatchMessageW(ctypes.byref(message))
            if wanted:
                wanted.clear()
                opened.put(make(0, app, "The app", inside | visible, 0, 0, 200, 120, frame, *[None] * 3))
            time.sleep(0.002)

    recordings, begin = [], W.WindowScreen._open
    W.WindowScreen._open = lambda eye: recordings.append(begin(eye))
    threading.Thread(target=live, daemon=True).start()
    try:
        eye = W.WindowScreen(opened.get())
    except OSError as no:
        raise SystemExit(f"no graphics here: {no}")
    before, seen = eye.grab(), eye._frames
    wanted.append(1)
    print("moved in", bool(opened.get()))
    while eye.watch((0, 0, 9, 9), eye._frames):
        pass
    after = eye.grab()
    print("seen", (after.width, after.height), after.frame_id != before.frame_id, eye._frames > seen)
    eye.grab()
    print("recordings", len(recordings))
    eye.close()
"""


# Many versions of Windows do not record dialogs. Here none does, so that this runs on all of them.
DIALOG = """
    import ctypes, queue, threading, time
    from ctypes import wintypes
    import numpy as np
    from lightsuit import window_screen as W
    from lightsuit.fast_input import ensure_dpi_aware

    ensure_dpi_aware()
    user32, opened = ctypes.windll.user32, queue.Queue()
    popup, visible, caption, inside = 0x80000000, 0x10000000, 0xC00000, 0x40000000
    no_activation, no_taskbar_button, close = 0x08000000, 0x80, 0x10

    def live():
        make = user32.CreateWindowExW
        quiet = no_activation | no_taskbar_button
        page = make(quiet, "STATIC", "A page", popup | visible, 9000, 100, 80, 40, *[None] * 4)
        ask = make(quiet, "#32770", "Save as", popup | visible | caption, 9000, 200, 420, 260, page, *[None] * 3)
        opened.put(ask)
        opened.put(make(0, "STATIC", "shopping list", inside | visible, 20, 30, 200, 40, ask, *[None] * 3))
        message = wintypes.MSG()
        while user32.GetMessageW(ctypes.byref(message), None, 0, 0) > 0:
            user32.DispatchMessageW(ctypes.byref(message))

    def refuse(*_):
        raise OSError("The parameter is incorrect")

    W._create_for_window = refuse
    threading.Thread(target=live, daemon=True).start()
    dialog, label = opened.get(), opened.get()
    time.sleep(0.5)  # Windows gives its frame the last colours a moment later
    try:
        eye = W.WindowScreen(dialog)
    except OSError as no:
        raise SystemExit(f"no graphics here: {no}")
    shot, frame = eye.grab(), W.frame_of(dialog)
    print("fits", (shot.width, shot.height) == (frame[2] - frame[0], frame[3] - frame[1]))
    dark = shot.array()[..., :3].max(axis=2) < 90
    print("words", bool(dark[40:120, 12:230].any()), "opaque", bool((shot.array()[..., 3] == 255).all()))
    print("same", eye.grab().frame_id == shot.frame_id, eye.watch((0, 0, 9, 9), 1))
    user32.SendMessageW(label, 0xC, 0, ctypes.c_wchar_p("something else"))  # its text
    user32.InvalidateRect(label, None, True)
    news = eye.watch((12, 40, 230, 120), 1)
    print("news", news is not None and len(news[0]) == 218 * 80 * 4, eye.grab().frame_id != shot.frame_id)
    print("awake", eye.wake(lambda: True), eye.wake(lambda: False))
    try:
        eye.watch((0, 0, 9000, 9), 0)
    except W.Unseen as why:
        print(why)
    user32.SendMessageW(dialog, close, 0, 0)
    user32.ShowWindow(dialog, 0)
    try:
        eye.grab()
    except W.Unseen as why:
        print(why)
    eye.close()
    print("closed", eye._printed)
"""


# Other windows of the same program open above the one that is recorded, again and again. They are white, and it is grey.
ABOVE = """
    import ctypes, sys, threading, time
    from ctypes import wintypes
    from lightsuit import window_screen as W
    from lightsuit.fast_input import ensure_dpi_aware

    ensure_dpi_aware()
    user32, (popup, visible, black, white) = ctypes.windll.user32, (0x80000000, 0x10000000, 0x4, 0x6)
    no_activation, taskbar_button = 0x08000000, 0x40000
    message = wintypes.MSG()
    warm = threading.Thread(target=W.prepare)
    warm.start()
    warm.join()

    def open_one(title, kind, *place):
        return user32.CreateWindowExW(
            no_activation | taskbar_button, "STATIC", title, popup | visible | kind, *place, None, None, None, None
        )

    def live(seconds):
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            while user32.PeekMessageW(ctypes.byref(message), None, 0, 0, 1):
                user32.DispatchMessageW(ctypes.byref(message))
            time.sleep(0.002)

    window = open_one("The one it works in", black, 100, 100, 320, 220)
    user32.SetWindowPos(window, None, 0, 0, 0, 0, 0x1 | 0x2 | 0x10)
    live(0.5)
    recordings, foreign, printed, over = 0, 0, 0, threading.Event()

    def look():
        global recordings, foreign, printed
        while not over.is_set():
            eye = W.WindowScreen(window)
            try:
                pictures = [eye.grab().array()[..., :3].max() for _ in range(8) if not time.sleep(0.004)]
            finally:
                eye.close()
            recordings, foreign, printed = recordings + 1, foreign + (max(pictures) > 180), printed + eye._prints

    looks = threading.Thread(target=look)
    looks.start()
    for _ in range(40):
        other = open_one("Another one", white, 140, 140, 200, 120)
        live(0.06)
        user32.DestroyWindow(other)
        live(0.03)
    over.set()
    while looks.is_alive():
        live(0.02)
    print(f"{recordings} recordings, {printed} of them printed, {foreign} with something else in them")
"""


class OneWindow(unittest.TestCase):
    def test_it_outlives_the_thread_that_warmed_it_up(self):
        """Windows takes its capture objects away with the last thread that uses COM."""
        done = subprocess.run(
            [sys.executable, "-X", "utf8", "-c", textwrap.dedent(CODE)],
            capture_output=True, encoding="utf-8", timeout=60,
        )  # fmt: skip
        if "no graphics here" in done.stderr:
            self.skipTest(done.stderr.strip())
        self.assertIn("COM is alive", done.stdout, "with it, everything prepared would be gone")
        self.assertEqual(done.returncode, 0, done.stderr[-1500:])
        _, size, moved, *said = done.stdout.splitlines()
        self.assertEqual(size, "200 120 9000 100")
        self.assertEqual(moved, "9100 150", "the same picture, but it knows where the window is now")
        self.assertIn("stopped looking at “A test window”", said[-3])
        self.assertEqual(said[-2], "nobody listens any more True")
        self.assertIn("was closed", said[-1])

    def test_what_windows_may_still_call_is_never_taken_back(self):
        """It lets go of the listener on a thread of its own, after the recording has ended."""
        heard = []
        listener = W._listener(lambda: heard.append(1)).value
        methods = ctypes.cast(W.PTR.from_address(listener).value, ctypes.POINTER(W.PTR))
        new_picture, let_go = W._INVOKE(methods[3]), W._COUNT(methods[2])
        self.assertEqual(new_picture(listener, None, None), 0)
        W._told.pop(listener)
        gc.collect()
        self.assertEqual((new_picture(listener, None, None), let_go(listener)), (0, 1))
        self.assertEqual(heard, [1], "nobody listens after the end")

    @unittest.skipUnless(os.environ.get("CI"), "it opens windows in the middle of the screen")
    def test_another_window_above_it_never_gets_into_its_picture(self):
        done = subprocess.run([sys.executable, "-c", textwrap.dedent(ABOVE)], capture_output=True, text=True, timeout=120)
        self.assertEqual(done.returncode, 0, done.stderr)
        many, printed, foreign = (int(part) for part in done.stdout.split() if part.isdigit())
        self.assertGreater(many - printed, 5, done.stdout)
        self.assertEqual(foreign, 0, done.stdout)

    def test_a_dialog_is_printed_where_windows_does_not_record_it(self):
        done = subprocess.run(
            [sys.executable, "-X", "utf8", "-c", textwrap.dedent(DIALOG)],
            capture_output=True, encoding="utf-8", timeout=60,
        )  # fmt: skip
        if "no graphics here" in done.stderr:
            self.skipTest(done.stderr.strip())
        self.assertEqual(done.returncode, 0, done.stderr[-1500:])
        self.assertEqual(done.stdout.splitlines(), [
            "fits True", "words True opaque True", "same True None", "news True True",
            "awake True False", "“Save as” has become smaller.", "“Save as” was closed.",
            "closed None",
        ])  # fmt: skip

    def test_an_app_that_moves_into_its_frame_later_is_seen(self):
        done = subprocess.run(
            [sys.executable, "-X", "utf8", "-c", textwrap.dedent(MOVES_IN)],
            capture_output=True, encoding="utf-8", timeout=60,
        )  # fmt: skip
        if "no graphics here" in done.stderr:
            self.skipTest(done.stderr.strip())
        self.assertEqual(done.returncode, 0, done.stderr[-1500:])
        self.assertEqual(done.stdout.splitlines(), [
            "moved in True", "seen (200, 120) True True", "recordings 2",
        ])  # fmt: skip

    def test_an_open_menu_lies_over_the_picture(self):
        picture = np.zeros((80, 100, 4), np.uint8)
        menu, tip = np.full((50, 60, 4), 200, np.uint8), np.full((10, 10, 4), 90, np.uint8)
        printed = {7: (menu, (90, 70, 150, 120)), 8: (tip, (500, 500, 510, 510)), 9: None}
        with patch.object(printer, "menus_of", lambda _: [7, 8, 9]), patch.object(
            printer, "_printed", printed.get
        ):
            count = printer.print_parts(1, picture, (10, 10, 110, 90))
        self.assertEqual(count, 1, "the others are outside, or cannot be printed")
        self.assertTrue((picture[60:, 80:] == 200).all(), "and it ends where the window ends")
        self.assertEqual(int((picture == 200).sum()), 20 * 20 * 4)


if __name__ == "__main__":
    unittest.main()
