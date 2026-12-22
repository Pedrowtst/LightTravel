# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""A page goes on while the person's windows cover it, and nothing of theirs is touched."""

import time
import unittest
from unittest.mock import patch

from fake_windows import HEIGHT, WIDTH, Desktop, Window

from lightsuit import awake as A
from lightsuit import win_control as W

HOME = (100, 60, 400, 260)
WIDE = (0, 0, WIDTH, HEIGHT)
CORNER = (A.DOT - 300, HEIGHT - 20 - A.DOT)  # its upper left one, while a dot of it shows


class Covered(unittest.TestCase):
    def setUp(self):
        self.page = Window(1, "Page", HOME, kind="Chrome_WidgetWin_1")
        self.letter = Window(2, "Letter", WIDE, 2)
        bar = (0, HEIGHT - 20, WIDTH, HEIGHT)
        self.taskbar = Window(8, "", bar, 8, look="menu", kind="Shell_TrayWnd", on_top=True)
        self.desktop = Desktop(self, self.taskbar, self.letter, self.page)
        self.desktop.front, self.full = 2, False
        patcher = patch.object(A, "in_full_screen", lambda but: self.full)
        patcher.start()
        self.addCleanup(patcher.stop)
        self.news = []
        self.awake = A.Awake(lambda: self.news.append(self.page.area))
        self.addCleanup(self.awake.back)

    def until(self, ready):
        end = time.monotonic() + 3
        while not ready() and time.monotonic() < end:
            time.sleep(0.01)
        self.assertTrue(ready())

    def order(self):
        return [w.id for w in self.desktop.windows]

    def test_a_dot_of_it_stays_in_sight(self):
        self.assertTrue(self.awake.keep(1))
        self.assertEqual(self.page.area[:2], CORNER)
        self.assertEqual(self.order(), [8, 1, 2], "in front of all but the taskbar")
        self.assertEqual(W.visible_share(1), A.DOT**2 / (300 * 200))
        self.assertEqual((self.desktop.front, self.letter.area), (2, WIDE), "theirs is as it was")
        self.assertFalse(self.awake.keep(1), "it is awake now")
        self.awake.back()
        self.assertEqual((self.page.area, self.order()), (HOME, [8, 2, 1]))
        self.assertEqual((self.page.on_top, self.page.notes), (False, {}))

    def test_a_window_in_sight_stays_where_it_is(self):
        self.letter.area = (0, 0, 398, HEIGHT)  # the page reaches two pixels further
        self.assertFalse(self.awake.keep(1))
        self.assertEqual(self.page.area, HOME)

    def test_other_apps_go_on_anyway(self):
        self.page.kind = "Notepad"
        self.assertFalse(self.awake.keep(1))
        self.page.program = 7  # another app, with a browser inside
        self.page.inside = "Chrome_WidgetWin_0"
        self.assertTrue(self.awake.keep(1))

    def test_it_comes_back_when_the_person_wants_it(self):
        self.awake.keep(1)
        self.desktop.raise_(1)  # from the taskbar
        self.until(lambda: self.page.area == HOME)
        self.assertEqual((self.desktop.front, self.order()), (1, [8, 1, 2]))
        self.assertFalse(self.page.on_top)

    def test_it_comes_back_when_its_place_can_be_seen(self):
        self.awake.keep(1)
        self.letter.area = (0, 0, 300, HEIGHT)
        self.until(lambda: self.page.area == HOME)
        self.assertEqual((self.desktop.front, self.order()), (2, [8, 2, 1]))
        self.assertEqual(len(self.news), 2, "the bar heard about both")

    def test_it_comes_back_for_a_game(self):
        self.awake.keep(1)
        self.full = True
        self.until(lambda: self.page.area == HOME)
        with self.assertRaisesRegex(A.Asleep, "“Page” sleeps while"):
            self.awake.keep(1)
        self.assertEqual(self.page.area, HOME)

    def test_it_comes_back_when_the_ai_goes_elsewhere(self):
        self.awake.keep(1)
        self.assertFalse(self.awake.keep(2))
        self.assertEqual(self.page.area, HOME)

    def test_another_window_can_come_over_the_dot(self):
        self.awake.keep(1)
        self.desktop.windows.insert(0, Window(6, "Film", (0, 200, 200, HEIGHT), 6, on_top=True))
        self.assertTrue(self.awake.keep(1))
        self.assertEqual(self.page.area[0], WIDTH - A.DOT, "so it takes the next free corner")
        self.awake.back()
        self.assertEqual(self.page.area, HOME)

    def test_what_happened_to_it_meanwhile_counts(self):
        self.awake.keep(1)
        self.page.area = (10, 10, 310, 210)  # the person dragged it out
        self.awake.back()
        self.assertEqual(self.page.area, (10, 10, 310, 210))
        self.awake.keep(1)
        self.page.minimized = True
        self.until(lambda: self.page.area == (10, 10, 310, 210))  # there it is when it opens again
        self.assertFalse(self.page.on_top)
        self.page.minimized = False
        self.awake.keep(1)
        self.desktop.close(1)
        self.awake.back()

    def test_a_window_that_only_something_on_top_covers_goes_back_to_the_front(self):
        self.letter.on_top = True
        self.desktop.open(Window(3, "Notes", (0, 0, 90, 50), 3))
        self.desktop.windows.sort(key=lambda w: (not w.on_top, w.id != 1))
        self.assertTrue(self.awake.keep(1))
        self.awake.back()
        self.assertEqual((self.order()[-2:], self.page.area), ([1, 3], HOME))

    def test_it_never_lands_on_another_screen(self):
        on_the_left = (-WIDTH, 0, 0, HEIGHT)
        self.desktop.screens.append((on_the_left, on_the_left))
        self.awake.keep(1)
        self.assertEqual(self.page.area[0], WIDTH - A.DOT, "the right corner is free")

    def test_a_menu_in_front_hides_nothing(self):
        self.letter.area = (0, 0, 399, HEIGHT)
        self.desktop.open(Window(5, "", (50, 50, 420, 280), 2, look="menu"))
        self.assertFalse(self.awake.keep(1))

    def test_it_finds_back_after_a_crash(self):
        for minimized in (False, True):
            self.awake.keep(1)
            self.awake._moved.clear()  # Lightsuit is gone
            self.page.minimized = minimized
            A.rescue()
            self.assertEqual((self.page.area, self.page.on_top), (HOME, False))
            self.assertEqual(self.page.notes, {})
            self.page.minimized = False
        A.rescue()
        self.assertEqual(self.page.area, HOME, "and only once")


class FullScreen(unittest.TestCase):
    def setUp(self):
        self.game = Window(4, "Game", WIDE, 4)
        self.desktop = Desktop(self, self.game, Window(1, "Page", HOME))
        self.state = 2
        patcher = patch.object(W, "_notices", lambda: self.state)
        patcher.start()
        self.addCleanup(patcher.stop)

    def test_a_game_counts_and_a_large_window_does_not(self):
        self.assertTrue(W.in_full_screen())
        self.assertFalse(W.in_full_screen({4}), "the app the AI lives in")
        self.state = 5  # Windows would show notices, so it is only a large window
        self.assertFalse(W.in_full_screen())
        self.state, self.desktop.front = 2, 1  # they went to another window
        self.assertFalse(W.in_full_screen())

    def test_a_locked_computer(self):
        self.assertFalse(W.is_locked())
        self.state = 1
        self.assertTrue(W.is_locked())


class ToTheFront(unittest.TestCase):
    def setUp(self):
        self.console = Window(4, "Console", WIDE, 4, kind="ConsoleWindowClass")
        self.clock = Window(5, "Clock", (0, 0, 80, 40), 5, on_top=True)
        self.page = Window(1, "Page", HOME)
        self.desktop = Desktop(self, self.clock, self.console, self.page)
        self.desktop.front, self.sent = 4, []
        patcher = patch.object(W, "fast_nothing", lambda: self.sent.append(self.desktop.front))
        patcher.start()
        self.addCleanup(patcher.stop)

    def order(self):
        return [w.id for w in self.desktop.windows]

    def test_windows_wants_an_input_from_lightsuit_first(self):
        self.page.minimized = True
        W.raise_window(1)
        self.assertEqual((self.desktop.front, self.order(), self.page.minimized), (1, [5, 1, 4], False))
        self.assertEqual(self.sent, [4], "before that, and once")
        W.raise_window(1)
        self.assertEqual(self.sent, [4], "it is in front already")

    def test_over_an_app_of_the_administrator_it_can_at_least_be_clicked(self):
        self.desktop.is_closed_off = True
        W.raise_window(1)
        self.assertEqual((self.desktop.front, self.order()), (4, [5, 1, 4]))
        self.assertFalse(self.page.on_top, "it does not stay above everything")
        W.raise_window(5)
        self.assertTrue(self.clock.on_top, "and what the person wants on top stays there")


class Geometry(unittest.TestCase):
    def test_what_is_left_of_an_area(self):
        area, screen = (10, 10, 30, 30), (0, 0, 100, 100)
        for solid, left in (
            ([], 400),
            ([(0, 0, 20, 100)], 200),
            ([(15, 15, 25, 25)], 300),
            ([(0, 0, 20, 100), (20, 0, 100, 100)], 0),
            ([(0, 0, 20, 100), (15, 5, 40, 28)], 20),
        ):
            self.assertEqual(W.uncovered(area, screen, solid), left)
        self.assertEqual(W.uncovered(area, (0, 0, 12, 100), []), 40, "only what is on the screen")
        self.assertEqual(W.uncovered(area, (50, 0, 100, 100), []), 0)


if __name__ == "__main__":
    unittest.main()
