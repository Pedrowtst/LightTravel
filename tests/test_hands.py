# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""The AI's hands beside the person's: nothing here moves a real mouse or presses a real key."""

import ctypes
import os
import threading
import time
import unittest
from ctypes import wintypes
from unittest.mock import MagicMock, patch

from fake_windows import Desktop, Window

from lightsuit import hands as H
from lightsuit import takeover as T
from lightsuit import win_control as W

BAR = Window(99, "Lightsuit", (200, 0, 440, 60), 9, look="menu", kind="Qt6112QWindowToolSaveBits")
SHIFT, CTRL, LEFT_BUTTON = 0x10, 0x11, 0x01
MOVE, DOWN, UP, AGAIN, CHAR, KEY, KEY_UP, WHEEL = 0x200, 0x201, 0x202, 0x203, 0x102, 0x100, 0x101, 0x20A


class Computer(Desktop):
    """A made-up desktop that also takes messages."""

    def __init__(self, test, *windows) -> None:
        super().__init__(test, *windows)
        self.posted, self.held, self.keyboard = [], set(), {}  # keyboard: focus by program
        self.meant, self.beliefs, self.joined = [], {}, 0  # what an app takes to be held down
        self.unread, self.read, self.overtaken, self.asked = [], [], [], 0  # what was really typed
        patcher = patch.object(H, "_user32", self)
        patcher.start()
        test.addCleanup(patcher.stop)

    def sent(self, *kinds):
        return [(w, m, what) for w, m, what, _ in self.posted if not kinds or m in kinds]

    def ChildWindowFromPointEx(self, window, spot, _flags):
        return window

    def ScreenToClient(self, window, spot):
        left, top, _, _ = self[window].area
        spot._obj.x -= left
        spot._obj.y -= top

    def GetClientRect(self, window, rect):
        left, top, right, bottom = self[window].area
        rect._obj.right, rect._obj.bottom = right - left, bottom - top

    def GetGUIThreadInfo(self, program, info):
        info._obj.focus = self.keyboard.get(program, 0)

    def GetWindowThreadProcessId(self, window, process):
        if process:
            process._obj.value = self[window].program
        return self[window].program

    def GetClassLongW(self, window, _which):
        return H._DOUBLE_CLICKS

    def PostMessageW(self, window, message, what, where):
        self.posted.append((window, message, what, where))
        self.overtaken += self.unread  # messages always come first
        self.meant.append(self.beliefs.get(self[window].program, self.held))
        return True

    def SendMessageTimeoutW(self, *_):
        return 1

    def GetAsyncKeyState(self, key):
        return -1 if key in self.held else 0

    def GetKeyState(self, key):
        """Changes when the app has read that key, for which it takes its time."""
        self.asked += 1
        if self.asked % 4 == 0:
            self.read, self.unread = self.read + self.unread, []
        return self.read.count(key) & 1

    def AttachThreadInput(self, _ours, theirs, join):
        self.joined = theirs if join else 0
        return True

    def GetKeyboardState(self, state): ...
    def SetKeyboardState(self, state):
        self.beliefs[self.joined] = {key for key in range(256) if state[key] & 0x80}

    def MapVirtualKeyW(self, *_):
        return 0


class HandsCase(unittest.TestCase):
    def setUp(self):
        self.mine = Window(1, "Page", (0, 0, 300, 200), 1, kind="Chrome_WidgetWin_1")
        self.theirs = Window(2, "Letter", (0, 0, 640, 360), 2, kind="OpusApp")
        self.plain = Window(3, "Old app", (300, 0, 640, 200), 3, kind="Custom")
        self.computer = Computer(self, self.theirs, self.mine, self.plain)
        self.watch, self.controls = MagicMock(), MagicMock()
        self.watch.last_used.return_value = (2, 0.2)  # they write their letter
        self.watch.since_used.return_value = self.watch.since_typed.return_value = 99.0
        self.controls.press.return_value, self.controls.write.return_value = "", False
        self.stopped = threading.Event()
        self.real = MagicMock()
        for name in "fast_click fast_drag fast_hotkey fast_scroll fast_tap fast_type_text".split():
            self.patch(H, name, getattr(self.real, name))
        for typed in (self.real.fast_hotkey, self.real.fast_tap, self.real.fast_type_text):
            typed.side_effect = lambda what: self.computer.unread.append(what)
        self.patch(H, "raise_window", self.computer.raise_)
        self.patch(H, "pointer", lambda: (5, 5))
        self.patch(H, "PATIENCE_S", 0.3)
        self.notices = 5  # Windows would show them
        self.patch(W, "_notices", lambda: self.notices)
        self.hands = H.Hands(self.watch, self.controls, self.stopped.is_set)

    def patch(self, *what):
        patcher = patch.object(*what)
        patcher.start()
        self.addCleanup(patcher.stop)

    def later(self, seconds, action):
        timer = threading.Timer(seconds, action)
        timer.start()
        self.addCleanup(timer.join)


class Clicks(HandsCase):
    def test_a_covered_page_is_clicked_without_anyone_noticing(self):
        self.assertEqual(self.hands.click(1, 40, 30), "message")
        self.assertEqual(self.computer.sent(), [(1, MOVE, 0), (1, DOWN, 1), (1, UP, 0)])
        self.assertEqual({where for *_, where in self.computer.posted}, {30 << 16 | 40})
        self.assertEqual(self.computer.front, 2, "their window stays in front")
        self.assertEqual(self.real.mock_calls, [], "and their mouse where it is")

    def test_a_double_click(self):
        self.hands.click(1, 40, 30, count=2)
        self.assertEqual([m for _, m, _ in self.computer.sent()], [MOVE, DOWN, UP, AGAIN, UP])

    def test_a_menu_that_is_open_gets_the_click(self):
        self.computer.windows.insert(0, Window(11, "", (20, 20, 120, 90), 1, 1, "menu", "Chrome_WidgetWin_2"))
        self.hands.click(1, 40, 30)
        self.assertEqual({w for w, *_ in self.computer.posted}, {11})

    def test_keys_the_person_holds_for_a_game_change_nothing_here(self):
        self.computer.held, self.computer.keyboard = {SHIFT}, {1: 1}
        self.assertEqual(self.hands.click(1, 40, 30), "message", "at once")
        self.assertEqual(self.computer.meant, [set()] * 3, "and it is a plain click")
        self.assertEqual(self.computer.beliefs, {1: {SHIFT}}, "then the app knows the truth again")
        self.computer.held = {CTRL}
        for action, meant in (
            (lambda: self.hands.scroll(1, 40, 30, "down", 1), set()),  # with ctrl it would zoom
            (lambda: self.hands.type(1, "ab\n"), set()),  # and Qt would drop the letters
            (lambda: self.hands.press(1, ["shift", "tab"]), {SHIFT, 0xA0}),
        ):
            self.computer.meant.clear()
            self.assertEqual(action(), "message")
            self.assertEqual({frozenset(m) for m in self.computer.meant}, {frozenset(meant)})
            self.assertEqual(self.computer.beliefs, {1: {CTRL}})

    def test_windows_of_one_app_share_what_is_held(self):
        """So when the person holds a key in a window of the same app, the click has to wait."""
        self.theirs.program, self.computer.held = 1, {SHIFT}
        self.later(0.2, self.computer.held.clear)
        with self.assertRaises(H.Late):  # after that long, the place may be a different one
            self.hands.click(1, 40, 30)
        self.assertEqual(self.computer.posted, [])
        self.assertEqual(self.hands.click(1, 40, 30), "message")

    def test_windows_own_apps_are_used_through_their_controls(self):
        self.controls.press.return_value = "button"
        self.assertEqual(self.hands.click(3, 400, 50), "control")
        self.assertEqual(self.real.mock_calls, [])

    def test_only_what_is_left_borrows_the_mouse_and_gives_everything_back(self):
        self.computer.raise_(3)
        self.computer.raise_(2)
        self.theirs.area = (0, 200, 640, 360)  # beside it
        self.real.fast_click.side_effect = lambda *_: self.computer.raise_(3)
        self.assertEqual(self.hands.click(3, 400, 50), "real")
        self.real.fast_click.assert_called_once_with(400, 50, "left", 1)
        self.assertEqual(self.computer.front, 2, "the window they write in is in front again")
        self.watch.last_used.return_value = (2, 60.0)  # they have been away for a minute
        self.hands.click(3, 400, 50)
        self.assertEqual(self.computer.front, 3, "nobody misses the other one")

    def test_the_mouse_is_only_borrowed_between_two_keys(self):
        self.theirs.area = (0, 200, 640, 360)
        self.watch.since_typed.return_value = 0.1
        self.later(0.05, lambda: setattr(self.watch.since_typed, "return_value", 2.0))
        self.assertEqual(self.hands.click(3, 400, 50), "real")
        self.computer.held = {LEFT_BUTTON}
        with self.assertRaisesRegex(H.Unreachable, "holding a mouse button"):
            self.hands.click(3, 400, 50)
        self.assertEqual(self.real.fast_click.call_count, 1)

    def test_what_is_covered_stays_covered_while_they_work(self):
        with self.assertRaisesRegex(H.Unreachable, "“Old app” is behind “Letter” there"):
            self.hands.click(3, 400, 50)
        self.assertEqual((self.computer.front, self.real.mock_calls), (2, []))
        self.watch.last_used.return_value = (2, 60.0)
        self.assertEqual(self.hands.click(3, 400, 50), "real")

    def test_a_window_may_take_its_time_to_come_forward(self):
        """Both apps have a part in it, and one of them may be busy or just closing something."""
        self.watch.last_used.return_value = (2, 60.0)
        tries = []

        def slowly(window):
            tries.append(window)
            time.sleep(0.45)
            if len(tries) > 1:  # at first, something else came forward at the same moment
                self.computer.raise_(window)

        self.patch(H, "raise_window", slowly)
        self.assertEqual(self.hands.click(3, 400, 50), "real")
        self.assertEqual(tries, [3, 3])
        self.patch(H, "FORWARD_S", 0.5)
        self.patch(H, "raise_window", tries.append)
        self.computer.raise_(2)
        with self.assertRaisesRegex(H.Unreachable, "is behind “Letter” there"):
            self.hands.click(3, 400, 50)

    def test_a_box_gets_a_real_click_unless_the_mouse_cannot_reach_it(self):
        """Ticked without a click, it changes, but an app that listens for clicks misses it."""
        self.controls.press.side_effect = lambda *_, heard=True, **__: "" if heard else "checkbox"
        self.assertEqual(self.hands.click(3, 400, 50), "changed", "their letter is in front of it")
        self.assertEqual((self.computer.front, self.real.mock_calls), (2, []))
        self.theirs.area = (0, 200, 640, 360)
        self.assertEqual(self.hands.click(3, 400, 50), "real")
        self.controls.press.reset_mock()
        self.watch.since_typed.return_value = 0.1
        self.later(0.2, lambda: setattr(self.watch.since_typed, "return_value", 2.0))
        with self.assertRaises(H.Late):  # look again first, whichever way it goes then
            self.hands.click(3, 400, 50)
        self.assertEqual(self.controls.press.call_count, 1)

    def test_a_stop_never_ticks_a_box(self):
        self.controls.press.side_effect = lambda *_, heard=True, **__: "" if heard else "checkbox"
        self.theirs.area = (0, 200, 640, 360)
        self.watch.since_typed.return_value = 0.1
        self.later(0.05, self.stopped.set)
        with self.assertRaisesRegex(H.Unreachable, "stopped"):
            self.hands.click(3, 400, 50)
        self.assertEqual((self.controls.press.call_count, self.real.mock_calls), (1, []))

    def test_a_stop_ends_the_waiting(self):
        self.theirs.program, self.computer.held = 1, {SHIFT}
        self.later(0.05, self.stopped.set)
        with self.assertRaisesRegex(H.Unreachable, "stopped"):
            self.hands.click(1, 40, 30)
        self.assertEqual(self.computer.posted, [])

    def test_nothing_can_press_allow(self):
        self.computer.windows.insert(0, BAR)
        for action in (
            lambda: self.hands.click(99, 300, 30), lambda: self.hands.type(99, "x"),
            lambda: self.hands.press(99, ["enter"]), lambda: self.hands.scroll(99, 300, 30, "down", 1),
            lambda: self.hands.drag(1, 40, 30, 99, 300, 30),
        ):  # fmt: skip
            with self.assertRaisesRegex(H.Unreachable, "for the person alone"):
                action()
        self.assertEqual((self.computer.posted, self.real.mock_calls), ([], []))

    def test_a_drag_waits_until_the_mouse_rests(self):
        self.theirs.area = (0, 200, 640, 360)
        moving, began = iter(range(10_000)), time.monotonic()
        self.patch(H, "REST_S", 0.05)
        self.patch(H, "PATIENCE_S", 2.0)
        self.patch(H, "pointer", lambda: (next(moving), 0) if time.monotonic() - began < 0.25 else (1, 1))
        with self.assertRaises(H.Late):
            self.hands.drag(3, 400, 50, 3, 500, 50)
        self.real.fast_drag.assert_not_called()
        self.assertEqual(self.hands.drag(3, 400, 50, 3, 500, 50), "real")


class Keys(HandsCase):
    def test_text_goes_to_the_page_and_not_to_the_letter(self):
        self.computer.keyboard = {1: 1, 2: 2}
        self.assertEqual(self.hands.type(1, "a\tb\r\n"), "message")
        self.assertEqual(
            self.computer.sent(CHAR, KEY),
            [(1, CHAR, ord("a")), (1, KEY, 0x09), (1, CHAR, ord("b")), (1, KEY, 0x0D)],
        )
        self.assertEqual((self.computer.front, self.real.mock_calls), (2, []))

    def test_two_windows_of_one_program_share_a_keyboard(self):
        other = Window(4, "Another page", (0, 0, 300, 200), 1, kind="Chrome_WidgetWin_1")
        self.computer.windows.insert(0, other)
        self.computer.keyboard = {1: 4}  # the person types in that one
        self.hands.type(1, "a")
        self.assertEqual(self.computer.sent(CHAR), [(1, CHAR, ord("a"))])

    def test_shortcuts(self):
        self.computer.keyboard = {1: 1}
        self.assertEqual(self.hands.press(1, ["ctrl", "s"]), "message")
        self.assertEqual(self.computer.sent(KEY, KEY_UP), [(1, KEY, ord("S")), (1, KEY_UP, ord("S"))])
        self.assertEqual(self.hands.press(1, ["alt", "f"]), "real")
        self.real.fast_hotkey.assert_called_once_with(["alt", "f"])
        self.assertEqual(self.computer.front, 2, "their window is in front again")
        with self.assertRaisesRegex(ValueError, "no key called"):
            self.hands.press(1, ["ctrl", "nonsense"])

    def test_the_real_keyboard_is_only_borrowed_between_two_keys(self):
        self.computer.keyboard, self.watch.since_typed.return_value = {3: 3}, 0.1
        with self.assertRaisesRegex(H.Unreachable, "typing"):
            self.hands.type(3, "a")
        self.assertEqual((self.computer.front, self.real.mock_calls), (2, []))
        self.watch.since_typed.return_value = 2.0
        self.real.fast_type_text.side_effect = lambda _: self.assertEqual(self.computer.front, 3)
        self.assertEqual(self.hands.type(3, "a"), "real")
        self.assertEqual(self.computer.front, 2)

    def test_a_field_can_be_filled_without_a_keyboard(self):
        self.controls.press.return_value, self.controls.write.return_value = "field", True
        self.hands.click(3, 400, 50)
        self.assertEqual(self.hands.type(3, "hello"), "control")
        self.controls.write.assert_called_once_with(3, 400, 50, "hello")
        self.assertEqual(self.real.mock_calls, [])

    def test_an_emoji_in_a_qt_app_needs_the_real_keyboard(self):
        self.computer.windows.append(Window(5, "Notes", (0, 200, 300, 360), 5, kind="Qt6112QWindowIcon"))
        self.computer.keyboard = {5: 5}
        self.assertEqual(self.hands.type(5, "ok"), "message")
        self.assertEqual(self.hands.type(5, "ok 🙂"), "real")

    def test_no_message_overtakes_what_was_typed(self):
        for number, kind in ((5, "MozillaWindowClass"), (6, "Chrome_WidgetWin_1")):
            self.computer.windows.append(Window(number, "Form", (0, 200, 300, 360), number, kind=kind))
        self.computer.keyboard = {5: 5, 6: 6}
        self.assertEqual(self.hands.type(5, "Peter 🙂"), "real")
        self.assertEqual(self.hands.press(5, ["tab"]), "message")
        self.assertEqual(self.computer.read, ["Peter 🙂", H._NO_KEY])
        self.assertEqual(self.hands.press(6, ["alt", "d"]), "real")
        self.assertEqual(self.hands.type(6, "a web address"), "message")
        self.assertEqual(self.computer.overtaken, [])

    def test_a_window_that_closes_is_not_waited_for(self):
        self.computer.keyboard = {1: 1}
        self.real.fast_tap.side_effect = None  # it went to whatever is in front now
        self.real.fast_hotkey.side_effect = lambda _: self.computer.windows.remove(self.mine)
        began = time.monotonic()
        self.assertEqual(self.hands.press(1, ["alt", "f4"]), "real")
        self.assertLess(time.monotonic() - began, 2)

    def test_the_wheel(self):
        self.hands.scroll(1, 40, 30, "down", 3)
        self.assertEqual(self.computer.sent(), [(1, WHEEL, (-360 & 0xFFFF) << 16)])


class Manners(HandsCase):
    def test_turns_are_only_taken_inside_one_window(self):
        self.assertFalse(self.hands.is_their_turn(1))
        self.watch.since_used.return_value = 0.3
        self.assertTrue(self.hands.is_their_turn(1))
        self.watch.since_used.return_value = 5.0
        self.computer.held = {LEFT_BUTTON}
        self.assertFalse(self.hands.is_their_turn(1), "they drag something in their own window")
        self.assertTrue(self.hands.is_their_turn(2))

    def test_who_waits_for_the_ai_is_not_busy(self):
        self.watch.last_used.return_value = (2, 5.0)
        self.assertTrue(self.hands.busy_elsewhere(1))
        self.assertFalse(self.hands.busy_elsewhere(2), "that is where they are")
        self.hands.home = frozenset({2})  # the app in which they asked the AI for something
        self.assertFalse(self.hands.busy_elsewhere(1))
        self.watch.last_used.return_value = (2, 1.0)
        self.assertTrue(self.hands.busy_elsewhere(1), "they still type there")

    def test_a_film_is_not_interrupted(self):
        self.watch.last_used.return_value = (2, 900.0)
        film = Window(6, "Film", (0, 0, 640, 360), 6)
        self.computer.open(film)
        self.assertFalse(self.hands.busy_elsewhere(1))
        self.notices = 3
        self.assertTrue(self.hands.busy_elsewhere(1))
        self.hands.home = frozenset({6})  # it is the AI's own app that fills the screen
        self.assertFalse(self.hands.busy_elsewhere(1))


class Watch(unittest.TestCase):
    """What counts as the person using a window."""

    def setUp(self):
        self.page = Window(1, "Page", (0, 100, 300, 300))
        self.ask = Window(5, "Sure?", (50, 150, 200, 250), owner=1)
        self.other = Window(2, "Letter", (300, 100, 640, 300), 2)
        self.desktop = Desktop(self, BAR, self.ask, self.page, self.other)
        self.desktop.GetCursorPos = self._where
        self.escapes, self.spot = [], (400, 200)
        self.watch = T.HumanWatch(lambda: self.escapes.append(1))
        self.watch._user32 = self.desktop

    def _where(self, spot):
        spot._obj.x, spot._obj.y = self.spot

    def mouse(self, buttons=1, mark=0, at=(400, 200)):
        event, self.spot = T._RawInput(), at
        event.data.mouse.buttons, event.data.mouse.extra = buttons, mark
        self.watch._see(event)

    def key(self, code=0x41, mark=0, up=False):
        event = T._RawInput()
        event.header.type = 1
        k = event.data.keyboard
        k.key, k.flags, k.extra = code, up, mark
        self.watch._see(event)

    def test_moving_the_mouse_means_nothing(self):
        self.mouse(buttons=0)
        self.assertEqual(self.watch.last_used()[0], 0)

    def test_what_lightsuit_does_itself_is_not_the_person(self):
        by_windows = 0x4141534D  # as it was seen when Lightsuit had Windows open a menu
        for mark in (T.MARKER, by_windows):
            self.mouse(mark=mark)
            self.key(mark=mark)
            self.assertEqual(self.watch.last_used()[0], 0)
            self.assertGreater(self.watch.since_typed(), 60)

    def test_clicks_count_where_they_land_and_keys_in_the_front_window(self):
        self.desktop.front = 1
        self.mouse()
        self.assertEqual(self.watch.last_used()[0], 2)
        self.assertGreater(self.watch.since_used(1), 60)
        self.key()
        self.assertEqual(self.watch.last_used()[0], 1)
        self.assertLess(self.watch.since_typed(), 1)

    def test_a_dialog_belongs_to_its_window(self):
        self.mouse(at=(100, 200))
        self.assertEqual(self.watch.last_used()[0], 1)
        self.assertLess(self.watch.since_used(5), 1)

    def test_an_answer_on_the_bar_is_not_work_somewhere_else(self):
        self.mouse(at=(300, 30))
        self.assertEqual(self.watch.last_used()[0], 0)

    def test_escape_has_to_be_held(self):
        with patch.object(T, "HOLD_S", 0.08):
            for _ in range(3):  # they leave a mode in their editor, and once more to be sure
                self.key(T._ESCAPE)
                self.key(T._ESCAPE, up=True)
            time.sleep(0.12)
            self.assertEqual(self.escapes, [], "short presses are for the person's own app")
            self.watch._presses.clear()
            for _ in range(8):
                self.key(T._ESCAPE)  # Windows repeats it as long as it is down
                time.sleep(0.02)
            self.assertEqual(self.escapes, [1])
            self.key(T._ESCAPE, up=True)
            self.key(T._ESCAPE)
            time.sleep(0.12)
            self.assertEqual(self.escapes, [1, 1], "it can be held again")

    def test_a_release_that_never_came_does_not_disable_escape(self):
        self.key(T._ESCAPE)
        self.watch._escaped -= 5  # a password window of Windows was open in between
        with patch.object(T, "HOLD_S", 0.05):
            self.key(T._ESCAPE)
            time.sleep(0.09)
        self.assertEqual(self.escapes, [1])

    def test_hammering_escape_means_it_too(self):
        for _ in range(T.HURRY):
            self.key(T._ESCAPE)
            self.key(T._ESCAPE, up=True)
        self.assertEqual(self.escapes, [1])

    def test_the_escape_of_the_ai_is_not_the_person(self):
        with patch.object(T, "HOLD_S", 0.02):
            self.key(T._ESCAPE, mark=T.MARKER)
            time.sleep(0.05)
        self.assertEqual(self.escapes, [])


class Windows(unittest.TestCase):
    """Which window is which."""

    def desk(self, *windows):
        return Desktop(self, *windows)

    def test_what_a_picture_of_the_screen_shows(self):
        veil = Window(7, "Screen recorder", (0, 0, 640, 360), 7, look="ghost")
        glass = Window(8, "Lightsuit glass", (0, 0, 640, 360), 9, look="click-through")
        hidden = Window(6, "Hidden", (320, 20, 400, 100), 6)
        front, back = Window(1, "Front", (300, 0, 640, 200)), Window(2, "Back", (0, 0, 640, 360), 2)
        self.desk(BAR, glass, veil, front, hidden, back)
        self.assertEqual(W.showing(), [(1, front.area), (2, back.area)])
        self.assertEqual([W.window_at(x, 30) for x in (250, 320, 600)], [2, 1, 1], "also under the bar")

    def test_lightsuits_bar_is_never_a_window_to_work_in(self):
        self.desk(BAR, Window(1, "lightsuit - Visual Studio Code", (0, 0, 640, 360), look="own frame"))
        self.assertEqual(W.window_at(300, 30), 1, "seen past the bar")
        self.assertEqual(W.front_app(), 1)
        self.assertEqual([w["hwnd"] for w in W.list_top_windows()], [1], "a project of that name is fine")

    def test_menus_belong_to_a_window_and_dialogs_are_their_own(self):
        self.desk(
            Window(4, "", (20, 20, 90, 90), owner=1, look="menu"),
            Window(3, "Save as", (50, 50, 300, 200), owner=1),
            Window(2, "Chat", (0, 0, 640, 360), 2, look="own frame"),
            Window(1, "Page", (0, 0, 640, 360)),
        )
        self.assertEqual([W.own_window(w) for w in (4, 3, 2, 1, 0)], [1, 3, 2, 1, 0])
        self.assertEqual(W.open_windows(), [3, 2, 1])
        self.assertEqual([w["hwnd"] for w in W.list_top_windows()], [2, 1])

    def test_the_part_that_is_open_at_a_place(self):
        self.desk(
            Window(5, "", (20, 20, 90, 90), kind="tooltips_class32", look="menu"),
            Window(4, "", (20, 20, 90, 90), look="menu"),
            Window(3, "Another page", (0, 0, 640, 360)),
            Window(1, "Page", (0, 0, 640, 360)),
        )
        self.assertEqual(W.part_at(1, 40, 40), 4)
        self.assertEqual(W.part_at(1, 200, 200), 1, "not the same app's other window")
        self.assertFalse(W.is_visible_at(1, 200, 200))
        self.assertTrue(W.is_visible_at(3, 200, 200))

    def test_the_menus_a_window_has_open(self):
        self.desk(
            Window(9, "", (0, 0, 60, 60), owner=3, look="menu"),
            Window(8, "", (0, 0, 60, 60), look="menu", kind="tooltips_class32"),
            Window(7, "", (0, 0, 60, 60), program=2, look="menu", kind="#32768"),
            Window(6, "", (0, 0, 60, 60), look="menu", kind="#32768"),
            Window(5, "", (0, 0, 60, 60), look="menu", kind="Unknown"),
            Window(4, "", (0, 0, 60, 60), owner=1, look="menu"),
            Window(3, "Another page", (0, 0, 640, 360)),
            Window(2, "Sure?", (0, 0, 90, 90), owner=1),
            Window(1, "Page", (0, 0, 640, 360)),
        )
        self.assertEqual(W.menus_of(1), [4, 6], "back to front, and nothing of other windows")

    def test_the_dialog_a_window_waits_for(self):
        page = Window(1, "Page", (0, 0, 640, 360))
        old, new = Window(2, "Tools", (0, 0, 90, 90), owner=1), Window(3, "Sure?", (0, 0, 90, 90), owner=1)
        self.desk(new, old, page)
        self.assertEqual(W.dialog_of(1, [3, 2, 1], [3]), 3)
        self.assertEqual(W.dialog_of(1, [3, 2, 1], []), 0, "tools that were open before stay beside it")
        page.enabled = old.enabled = False
        self.assertEqual(W.dialog_of(1, [3, 2, 1], []), 3, "the page takes nothing until that is answered")

    def test_the_app_an_ai_lives_in(self):
        family = W.family_of(os.getpid())
        self.assertLessEqual({os.getpid(), os.getppid()}, family)
        kernel32, name = ctypes.windll.kernel32, ctypes.create_unicode_buffer(300)
        for process in family:
            if handle := kernel32.OpenProcess(0x1000, False, process):
                size = wintypes.DWORD(300)
                kernel32.QueryFullProcessImageNameW(handle, 0, name, ctypes.byref(size))
                kernel32.CloseHandle(handle)
                self.assertNotIn("explorer.exe", name.value.lower())


if __name__ == "__main__":
    unittest.main()
