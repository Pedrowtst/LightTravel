# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""The picture of one window, taken from a tiny one of its own that is off the screen."""

import subprocess
import sys
import textwrap
import unittest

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
    user32.SendMessageW(window, close, 0, 0)
    try:
        W.WindowScreen(window)
    except W.Unseen as why:
        print(why)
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
        self.assertIn("stopped looking at “A test window”", said[-2])
        self.assertIn("was closed", said[-1])


if __name__ == "__main__":
    unittest.main()
