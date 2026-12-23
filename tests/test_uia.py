# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""What becomes of a press when an app takes its time."""

import threading
import unittest
from unittest.mock import patch

from lightsuit import uia
from lightsuit.uia import NoAnswer, Reader


class SlowAppCase(unittest.TestCase):
    def setUp(self):
        with patch.object(Reader, "_begin"):  # nothing here is asked of Windows
            self.reader = Reader()
        self.pressed, self.go_on = [], threading.Event()
        self.addCleanup(self.reader._pool.shutdown)
        self.addCleanup(self.go_on.set)

    def press(self, errand, act=None) -> str:
        return "button" if errand.do(act or self.pressed.append, None) else ""

    def ask(self, what, *args):
        return self.reader._have_done(what, *args, timeout_s=0.05)

    def through(self) -> list:
        """Everything pressed by the time that the app is awake again and all is worked off."""
        self.go_on.set()
        self.reader._pool.submit(int).result(5)
        return self.pressed

    def test_a_press_goes_through(self):
        self.assertEqual((self.ask(self.press), self.through()), ("button", [None]))

    def test_what_was_given_up_is_never_done_later(self):
        def slow(errand):
            self.go_on.wait(5)  # it still searches for the button
            return self.press(errand)

        self.assertIsNone(self.ask(slow), "so the mouse may do it")
        self.assertEqual(self.through(), [])

    def test_what_was_never_asked_is_not_asked_later(self):
        self.reader._pool.submit(self.go_on.wait, 5)  # an earlier question waits for its answer
        self.assertIsNone(self.ask(self.press), "so the mouse may do it")
        self.assertEqual(self.through(), [])

    def test_what_has_begun_may_be_done_already(self):
        def works_long(able):
            self.pressed.append(able)
            self.go_on.wait(5)

        with self.assertRaises(NoAnswer):
            self.ask(self.press, works_long)
        self.assertEqual(self.through(), [None])

    def test_an_app_that_does_not_answer_windows_may_have_done_it(self):
        def fails(why):
            raise OSError(None, "", None, why)

        with self.assertRaises(NoAnswer):
            self.ask(self.press, lambda _: fails(uia._NO_ANSWER_YET))
        gone = -2147220991  # UIA_E_ELEMENTNOTAVAILABLE
        self.assertIsNone(self.ask(self.press, lambda _: fails(gone)), "it cannot do that, so the mouse may")

    def test_the_first_half_of_a_double_click_is_never_done_again(self):
        def double(errand):
            def goes_away(able):
                raise OSError(None, "", None, -2147220991)

            return self.press(errand) and self.press(errand, goes_away)

        with self.assertRaises(NoAnswer):
            self.ask(double)
        self.assertEqual(self.through(), [None])


if __name__ == "__main__":
    unittest.main()
