# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""The AI's own mouse and keyboard, beside the person's.

A click goes straight to the window it is meant for. The person keeps their pointer, their keyboard
and their front window, so both can work at the same time. There are three ways, and what the app
is built with decides, because trying one after another could press a button twice:

- as a message: browsers and everything built on them, Qt, and classic Windows controls
- on the control itself, through UI Automation: the apps of Windows 10 and 11, and WPF
- with the real mouse or keyboard, borrowed for an instant: all others
"""

from __future__ import annotations

import ctypes as C
import contextlib
import math
import re
import threading
import time
from collections.abc import Callable, Iterator
from contextlib import contextmanager, nullcontext
from ctypes import wintypes as W
from typing import Any

from .fast_input import (
    EXTENDED_VKS,
    TAP_S,
    fast_click,
    fast_drag,
    fast_draw,
    fast_hotkey,
    fast_key,
    fast_scroll,
    fast_tap,
    fast_type_text,
    key_codes,
    pointer,
)
from .takeover import HumanWatch
from .uia import NoAnswer, Reader
from .win_control import (
    class_of,
    frame_of,
    front_window,
    in_full_screen,
    is_ours,
    main_window,
    on_screen,
    part_at,
    program_of,
    raise_window,
    root_window,
    stands_alone,
    title_of,
    window_at,
)

PAUSE_S = 0.8  # this long without a click or key, the person is between two things
LATE_S = 0.15  # after a longer wait, what the AI has seen may no longer be there
REST_S = 0.4  # this long without moving, the person's mouse may be borrowed for a drag
BUSY_S = 10.0  # this long after their last click or key, they still work in that window
TYPING_S = 3.0  # this long after a key, nothing may come between the person and what they type in
PATIENCE_S = 20.0  # how long to wait for the person before telling the AI
STUCK_S = 15.0  # how long an app may be too busy to answer, as many are while they start
FORWARD_S = 3.0  # how long a window may take to come forward, as both apps have a part in it
HELD_S, AGAIN_S = 0.5, 0.034  # when a key that stays down begins to repeat, and how often
APART_S = 0.025  # between two presses of one key, or they would look like a single long one
TURNED_S = 0.1  # until an app has surely heard that its window is no longer in front
PICTURE_S = 0.017  # most apps take in one place of the mouse for each picture they draw
LINE_PX, CURVE_PX = 30, 9  # between two places on the way of a drawing

_TAKES_MESSAGES = re.compile(
    r"Chrome_|Mozilla|Qt\d|WindowsForms10\.|RichEdit|RICHEDIT|Scintilla|#32770$"
    r"|(Button|Edit|Static|ListBox|ComboBox|ComboLBox|Sys\w+32|msctls_\w+|ToolbarWindow32)$"
)
_ONE_PIECE = re.compile(r"Chrome_|Mozilla|Qt\d")  # one window for all its controls, keyboard included
_FORGETS_KEYS = re.compile(r"Chrome_")  # as soon as its window is no longer in front
_EDITOR = re.compile(r"^Edit$|RichEdit|Scintilla", re.I)
_IGNORES_MESSAGES = re.compile(r"Tk")  # its controls only borrow the names of the classic ones
_MOUSE = {"left": (0x201, 0x202, 0x203, 1), "right": (0x204, 0x205, 0x206, 2),
          "middle": (0x207, 0x208, 0x209, 0x10)}  # down, up, second down, and what is held  # fmt: skip
_MOVE, _WHEEL, _WHEEL_SIDEWAYS, _KEY_DOWN, _KEY_UP, _CHAR = 0x200, 0x20A, 0x20E, 0x100, 0x101, 0x102
_ACTIVATE = 0x6
_BUTTONS, _SHIFTS = (0x01, 0x02, 0x04, 0x05, 0x06), (0x10, 0x11, 0x12, 0x5B, 0x5C)
_SIDES = {0x10: 0xA0, 0x11: 0xA2}  # shift and ctrl, and their left keys
_MODIFIERS = {0x10, 0x11, 0x12, 0x5B, 0x5C, *range(0xA0, 0xA6)}
_WINDOWS_KEYS = {0x5B, 0x5C}
_NO_KEY = 0xE8  # a number that Windows has given to no key, so it means nothing to any app
_CLASS_STYLE, _DOUBLE_CLICKS = -26, 0x8
_DENIED, _TIMED_OUT = 5, 1460
_BUSY = "The person is typing or holding a mouse button. Try again in a moment."
_MOVING = "A drag needs the real mouse, and the person is moving it."
_CROSSING = "The person is moving their mouse across that place. Try again in a moment."
_CARRIED = (
    "A line of places draws or slides, but here it picked something up to carry it away, so "
    "Lightsuit put it back. Use drag with a target and to for that."
)
_ESCAPE, _BEING_MOVED = 0x1B, 0x2

_user32 = C.WinDLL("user32", use_last_error=True)
for _name, _takes, _gives in (
    ("ChildWindowFromPointEx", [W.HWND, W.POINT, W.UINT], W.HWND),
    ("GetClientRect", [W.HWND, C.POINTER(W.RECT)], W.BOOL),
    ("ScreenToClient", [W.HWND, C.POINTER(W.POINT)], W.BOOL),
    ("WindowFromPoint", [W.POINT], W.HWND),
    ("GetClassLongW", [W.HWND, C.c_int], W.DWORD),
    ("GetWindowThreadProcessId", [W.HWND, C.POINTER(W.DWORD)], W.DWORD),
    ("PostMessageW", [W.HWND, W.UINT, W.WPARAM, W.LPARAM], W.BOOL),
    ("SendMessageTimeoutW",
     [W.HWND, W.UINT, W.WPARAM, W.LPARAM, W.UINT, W.UINT, C.c_void_p], W.LPARAM),
    ("AttachThreadInput", [W.DWORD, W.DWORD, W.BOOL], W.BOOL),
    ("MapVirtualKeyW", [W.UINT, W.UINT], W.UINT),
    ("GetAsyncKeyState", [C.c_int], C.c_short),
    ("GetKeyState", [C.c_int], C.c_short),
    ("IsWindow", [W.HWND], W.BOOL),
):  # fmt: skip
    _call = getattr(_user32, _name)
    _call.argtypes, _call.restype = _takes, _gives


class GuiInfo(C.Structure):
    _fields_ = [
        ("size", W.DWORD), ("flags", W.DWORD), ("active", W.HWND), ("focus", W.HWND),
        ("capture", W.HWND), ("menu", W.HWND), ("move", W.HWND), ("caret", W.HWND),
        ("rect", W.RECT),
    ]  # fmt: skip


class Unreachable(Exception):
    """The window cannot be used right now. The text tells the AI why."""


class Late(Unreachable):
    """The hands had to wait for the person, so make sure of the place and try again."""


# --- what is where ---------------------------------------------------------------------------


def _once(what: Callable, *args: Any, **more: Any) -> Any:
    """Let a control do something. When it may be doing it already, nothing else may do it a second time."""
    try:
        return what(*args, **more)
    except NoAnswer:
        raise Unreachable("That app has not answered yet and may still do it, so look before you repeat that.") from None


def keyboard_of(window: int) -> GuiInfo:
    """Where keys go inside this window's program, also while it is not in front."""
    info = GuiInfo(size=C.sizeof(GuiInfo))
    _user32.GetGUIThreadInfo(_user32.GetWindowThreadProcessId(window, None), C.byref(info))
    return info


def caret_of(window: int) -> tuple[int, int] | None:
    """Where text will go on the screen, for the apps that tell Windows."""
    info = keyboard_of(window)
    if not info.caret:
        return None
    spot = W.POINT(info.rect.left, (info.rect.top + info.rect.bottom) // 2)
    _user32.ClientToScreen(W.HWND(info.caret), C.byref(spot))
    return spot.x, spot.y


def _typing_in(window: int) -> int:
    """The control that has this window's keyboard, or 0 when only the front window has one."""
    focus = keyboard_of(window).focus
    main = main_window(focus)
    # An open menu or list counts as part of the window. Another window of the same program, which
    # may be the one the person types in, stands alone.
    if focus and (main == window or not stands_alone(main)):
        return focus
    if _ONE_PIECE.match(class_of(window)):
        return window
    left, top, right, bottom = frame_of(window)
    middle = _inner(window, (left + right) // 2, (top + bottom) // 2)
    return middle if _EDITOR.search(class_of(middle)) else 0


def takes_messages(window: int) -> bool:
    return bool(_TAKES_MESSAGES.match(class_of(window))) and not _IGNORES_MESSAGES.match(
        class_of(main_window(window))
    )


def _inner(window: int, x: int, y: int) -> int:
    """The control at a place inside a window, even when other windows cover it."""
    unseen_disabled_transparent = 1 | 2 | 4
    while True:
        spot = W.POINT(x, y)
        _user32.ScreenToClient(window, C.byref(spot))
        child = _user32.ChildWindowFromPointEx(window, spot, unseen_disabled_transparent)
        if not child or child == window:
            return window
        window = child


def _inside(window: int, x: int, y: int) -> W.POINT | None:
    """The place in the window's own coordinates, unless it is on its frame."""
    spot, area = W.POINT(x, y), W.RECT()
    _user32.ScreenToClient(window, C.byref(spot))
    _user32.GetClientRect(window, C.byref(area))
    return spot if 0 <= spot.x < area.right and 0 <= spot.y < area.bottom else None


# --- messages --------------------------------------------------------------------------------


def _post(window: int, message: int, what: int, where: int) -> None:
    if not _user32.PostMessageW(window, message, what, C.c_ssize_t(where).value):
        if C.get_last_error() == _DENIED:
            raise Unreachable("That app runs as administrator, and Lightsuit does not.")
        raise Unreachable("That window is gone or does not respond.")


def _pair(low: int, high: int) -> int:
    return (high & 0xFFFF) << 16 | low & 0xFFFF


def _taken(window: int, messages: int = 0) -> None:
    """Wait until the app has worked off what was posted. It answers between two messages."""
    end = time.monotonic() + STUCK_S
    for i in range(messages + 4):
        while not _user32.SendMessageTimeoutW(window, 0, 0, 0, 0, 500, None):
            if C.get_last_error() != _TIMED_OUT:
                raise Unreachable("That window is gone or does not respond.")
            if time.monotonic() > end:
                raise Unreachable("That app does not respond right now.")
        if i >= messages:
            time.sleep(0.004)


def answers(window: int, seconds: float = 0.1) -> bool:
    """Whether an app is ready for more. While it saves or calculates it is not, and draws nothing either."""
    C.set_last_error(0)
    took_it = _user32.SendMessageTimeoutW(window, 0, 0, 0, 0, round(seconds * 1000), None)
    return bool(took_it) or C.get_last_error() != _TIMED_OUT


def _key(window: int, key: int, up: bool = False, again: bool = False) -> None:
    """A key that goes down, stays down, or comes up, as a message."""
    scan = 1 | _user32.MapVirtualKeyW(key, 0) << 16 | (key in EXTENDED_VKS) << 24
    was_down = (up or again) << 30
    _post(window, _KEY_UP if up else _KEY_DOWN, key, scan | was_down | up << 31)


def _tap(window: int, key: int, held: tuple[int, ...] = ()) -> None:
    """One key press as a message."""
    with _as_if_held(window, held):
        _key(window, key)
        if held:
            _taken(window)
        _key(window, key, up=True)
        _taken(window)


def _change(focus: int, key: int, up: bool = False, again: bool = False) -> None:
    """One change of a key: as a message, or on the real keyboard when there is no control for it."""
    if not focus:
        fast_key(key, up)
        return
    with _as_if_held(focus):  # with the person's shift down, a game would hear of a W and not of a w
        _key(focus, key, up, again)


@contextmanager
def _as_if_held(window: int, keys: tuple[int, ...] = (), draws: bool = False) -> Iterator[None]:
    """Let one app believe that of shift, ctrl, alt and the Windows keys only these are down.

    The person may be holding one for another app, to run in a game or for a capital letter.
    Here it would turn a click or a key into a different one. Whoever draws goes on to say when the
    mouse button is down, for the apps that ask Windows about it.
    """
    if not keys and not draws and not _holding(_SHIFTS):
        yield
        return
    ours, theirs = C.windll.kernel32.GetCurrentThreadId(), _thread_of(window)
    if not _user32.AttachThreadInput(ours, theirs, True):
        raise Unreachable("That app does not take keys from Lightsuit.")
    try:
        _believe({*keys, *(_SIDES[key] for key in keys)})
        yield
        _taken(window, 5)
    finally:
        # What is true by now, because the person may have let go meanwhile.
        _believe({key for key in _MODIFIERS if _holding((key,))}, draws and _holding((1,)))
        _user32.AttachThreadInput(ours, theirs, False)


@contextmanager
def _until_read(window: int) -> Iterator[None]:
    """Real keys, and then stay until the app has read them.

    Messages overtake real keys, however late they are sent. So a Tab as a message would arrive
    before the end of what was typed, and the rest would end up in the next field.
    """
    ours, theirs = C.windll.kernel32.GetCurrentThreadId(), _thread_of(window)
    if not _user32.AttachThreadInput(ours, theirs, True):
        yield
        return
    try:
        before = _user32.GetKeyState(_NO_KEY) & 1  # it changes when the app reads that key
        yield
        fast_tap(_NO_KEY)
        end = time.monotonic() + STUCK_S
        while _user32.GetKeyState(_NO_KEY) & 1 == before and _user32.IsWindow(window):
            if time.monotonic() > end:
                raise Unreachable("That app does not respond right now.")
            time.sleep(0.002)
    finally:
        _user32.AttachThreadInput(ours, theirs, False)


def _believe(held: set[int], button: bool = False) -> None:
    """Set the modifiers in the key table that this thread shares with the app it has joined."""
    table = (C.c_ubyte * 256)()
    _user32.GetKeyboardState(table)
    for key in _MODIFIERS:
        table[key] = 0x80 if key in held else 0
    table[0x01] = 0x80 if button else 0
    _user32.SetKeyboardState(table)


def _remind(window: int) -> None:
    """Let a browser go on taking keys when the person has turned to another window.

    Chrome, and all that is built on it, drops every key from then on, without a word. A click in its page ends that,
    and so does being told that it is active. The windows of one browser share the keyboard, so while the person writes
    in another one of them, nothing is said.
    """
    main, front = main_window(window), front_window()
    if main != front and _FORGETS_KEYS.match(class_of(main)) and _thread_of(main) != _thread_of(front):
        _post(main, _ACTIVATE, 1, 0)


def _carries(window: int) -> int:
    """The window that Windows uses while an app lets something be carried or moved by the mouse.

    What is carried would land wherever the person has their pointer.
    """
    info = keyboard_of(window)
    if info.flags & _BEING_MOVED:
        return info.move or window
    return info.capture if info.capture and class_of(info.capture) == "CLIPBRDWNDCLASS" else 0


def _put_back(window: int) -> bool:
    """End that with Escape, before the button comes up. True when there was something to put back."""
    end, carried = time.monotonic() + 1.0, False
    while (carrier := _carries(window)) and time.monotonic() < end:
        carried = True
        _key(carrier, _ESCAPE)
        _key(carrier, _ESCAPE, up=True)
        time.sleep(0.03)
    return carried


def _thread_of(window: int) -> int:
    return _user32.GetWindowThreadProcessId(window, None)


# --- the hands -------------------------------------------------------------------------------


class Hands:
    """Each action says which way it took: "message", "control" or "real".

    "changed" means that a box was ticked without the click its app may be waiting for.
    """

    def __init__(
        self, watch: HumanWatch, controls: Reader, stopped: Callable[[], bool] = lambda: False
    ) -> None:
        self.watch, self.controls, self.stopped = watch, controls, stopped
        self.home: frozenset[int] = frozenset()  # the processes of the app the AI lives in
        self._field: tuple[int, int, int] | None = None  # clicked, and filled without focus
        self._down: dict[int, tuple[int, int, float]] = {}  # what hold() keeps down, and where
        self._up: threading.Timer | None = None  # brings up what tap() has pressed
        self._tapped, self._again = 0, 0.0  # which key that was, and when it may be pressed again
        self._in_front = False  # whether the window with the held keys was, a moment ago
        self._lost: set[int] = set()  # held keys that its app may have forgotten since

    def click(self, window: int, x: int, y: int, button: str = "left", count: int = 1) -> str:
        """Click a place on the screen that belongs to this window, even when it is covered."""
        self._field = None
        self._permit(window)
        window = part_at(window, x, y)
        inner = _inner(window, x, y)
        if takes_messages(inner) and (spot := _inside(inner, x, y)):
            down, up, again, held = _MOUSE[button]
            if not _user32.GetClassLongW(inner, _CLASS_STYLE) & _DOUBLE_CLICKS:
                again = down
            place = _pair(spot.x, spot.y)
            self._own_keys(inner, self._soon)
            with _as_if_held(inner):
                _post(inner, _MOVE, 0, place)
                for i in range(count):
                    _post(inner, again if i % 2 else down, held, place)
                    _post(inner, up, 0, place)
            return "message"
        if button == "left":
            done = _once(self.controls.press, window, x, y, double=count > 1)
            if done == "field":
                self._field = (window, x, y)
            if done:
                return "control"
        try:
            with self._borrow(window, x, y):
                fast_click(x, y, button, count)
        except Unreachable as no:  # most apps notice a box that is ticked without a click, too
            if isinstance(no, Late) or self.stopped() or button != "left" or count > 1:
                raise
            if not _once(self.controls.press, window, x, y, heard=False):
                raise
            return "changed"
        return "real"

    def type(self, window: int, text: str) -> str:
        """Type where the keyboard is inside this window."""
        self._permit(window)
        text = text.replace("\r\n", "\n").replace("\r", "\n")
        field = self._field if self._field and self._field[0] == window else None
        if field and _once(self.controls.write, *field, text):
            return "control"
        focus = 0 if field else _typing_in(window)
        # These two put a character together from two halves, such as an emoji, only while in front.
        halves = class_of(focus).startswith(("Qt", "Mozilla")) and max(text, default="") > "\uffff"
        if focus and takes_messages(focus) and not halves:
            for part in re.split(r"([\n\t])", text):
                self._own_keys(focus, self._wait)
                _remind(focus)
                if part in {"\n", "\t"}:
                    _tap(focus, 0x0D if part == "\n" else 0x09)
                    continue
                units = part.encode("utf-16-le")
                with _as_if_held(focus):
                    for i in range(0, len(units), 2):
                        _post(focus, _CHAR, int.from_bytes(units[i : i + 2], "little"), 1)
                    _taken(focus, len(units) // 2)
            return "message"
        with self._front(window):
            if field:  # the click that did not need to happen until now
                fast_click(*field[1:])
                time.sleep(0.05)
                self._field = None
            fast_type_text(text)
        return "real"

    def press(self, window: int, keys: list[str]) -> str:
        """Press a key, or a shortcut."""
        way = self.tap(window, keys)
        self._until_up()
        return way

    def tap(self, window: int, keys: list[str]) -> str:
        """The same, but go on while a single key is still down. It comes up by itself."""
        self._permit(window)
        *held, key = codes = key_codes(keys)
        self._until_up(key)
        focus = _typing_in(window)
        quiet = key not in _MODIFIERS and all(code in _SIDES for code in held)
        if quiet and focus and takes_messages(focus):
            self._own_keys(focus, self._wait)
            _remind(focus)
            if held:
                _tap(focus, key, tuple(held))
            else:
                self._strike(focus, key)
            return "message"
        if _WINDOWS_KEYS & set(codes):  # these talk to Windows, whichever window is in front
            self._wait(lambda: self._free(window), _BUSY)
            fast_hotkey(keys)
            return "real"
        if quiet and not held and front_window() == window:  # so nothing is to be given back
            self._wait(lambda: self._free(window), _BUSY)
            self._strike(0, key)
            return "real"
        with self._front(window):
            fast_hotkey(keys)
        return "real"

    def _strike(self, focus: int, key: int) -> None:
        """Down now, and up a moment later.

        Many games do not listen for keys. Once for each picture they ask which ones are down, and
        a key that goes down and up between two pictures does not exist for them.
        """
        if key in self._down:
            return
        _change(focus, key)
        self._tapped, self._up = key, threading.Timer(TAP_S, self._lift, (focus, key))
        self._up.daemon = True
        self._up.start()

    def _lift(self, focus: int, key: int) -> None:
        with contextlib.suppress(Unreachable, OSError):  # a window that has gone holds nothing
            _change(focus, key, up=True)
        self._again = time.monotonic() + APART_S

    def _until_up(self, key: int = 0) -> None:
        """Wait until the last key is up, and if this is the same one, a moment longer."""
        if self._up:
            self._up.join()
            self._up = None
        if key and key == self._tapped:
            time.sleep(max(0.0, self._again - time.monotonic()))

    def hold(self, window: int, keys: list[str] | tuple[str, ...] = ()) -> None:
        """Keep exactly these keys down in that window, until the next call. None lets go of all."""
        wanted = key_codes(list(keys)) if keys else []
        for key in [k for k in self._down if k not in wanted]:
            focus, _, _ = self._down.pop(key)
            self._lost.discard(key)
            with contextlib.suppress(Unreachable, OSError):  # a window that has gone holds nothing
                _change(focus, key, up=True)
        new = [k for k in wanted if k not in self._down]
        if not new:
            return
        self._permit(window)
        if self._tapped in new:
            self._until_up(self._tapped)
        focus = _typing_in(window)
        by_message = focus if focus and takes_messages(focus) else 0
        self._in_front = front_window() == window
        if by_message:
            self._own_keys(by_message, self._wait)
            _remind(by_message)
        elif front_window() != window:
            raise Unreachable(
                f"“{title_of(window)}” only takes real keys, so its window has to be in front. "
                "Use focus first."
            )
        for key in new:
            _change(by_message, key)
            self._down[key] = by_message, window, time.monotonic() + HELD_S

    def keep(self) -> None:
        """Repeat what is held down, as a keyboard does. Real keys only while their window is in front."""
        if not self._down:
            return
        now, front, was_in_front = time.monotonic(), front_window(), self._in_front
        self._in_front = any(window == front for _, window, _ in self._down.values())
        turned = was_in_front and not self._in_front
        for key, (focus, window, due) in list(self._down.items()):
            if not focus and front != window:
                self.hold(window)
                raise Unreachable(f"“{title_of(window)}” only takes real keys, and it is no longer in front.")
            if turned and focus:  # many games let go of all keys then, and take no notice of a repeated one
                self._lost.add(key)
                self._down[key] = focus, window, now + TURNED_S
            elif now >= due:
                self._down[key] = focus, window, now + AGAIN_S
                if key in self._lost:
                    self._lost.discard(key)
                    _change(focus, key, up=True)  # or Chrome takes the next one for a repeated one
                    _remind(focus)
                    _change(focus, key)
                else:
                    _change(focus, key, again=True)

    def hold_for(self, window: int, keys: list[str], seconds: float) -> None:
        end = time.monotonic() + seconds
        try:
            self.hold(window, keys)
            while time.monotonic() < end and not self.stopped():
                self.keep()
                time.sleep(0.004)
        finally:
            self.hold(window)

    def hold_button(self, window: int, x: int, y: int, seconds: float) -> str:
        """The left button down at one place for a while: a long press, or a game that waits for it."""
        still = max(2, math.ceil(seconds / 0.03))
        return self.draw(window, [(x, y, 0.0), *[(x, y, seconds / still)] * still])

    def move(self, window: int, x: int, y: int) -> str:
        """The AI's own mouse to a place, without a click. The person's stays where it is."""
        self._permit(window)
        window = part_at(window, x, y)
        inner = _inner(window, x, y)
        if not takes_messages(inner) or not (spot := _inside(inner, x, y)):
            raise Unreachable("That app only follows the real mouse, which stays with the person.")
        _post(inner, _MOVE, 0, _pair(spot.x, spot.y))
        return "message"

    def draw(
        self, window: int, way: list[tuple[int, int, float]], seen: Callable[[int, int], None] = lambda x, y: None
    ) -> str:
        """Along a way of places on the screen with the button down: to draw, to slide, to swipe.

        "crossed" means that the person's mouse came in between, so the line may have a stray part.
        """
        self._permit(window)
        x, y, _ = way[0]
        part = part_at(window, x, y)
        inner = _inner(part, x, y)
        if not (takes_messages(inner) and _inside(inner, x, y)):
            self._need(part, x, y)
            self._soon(self._at_rest(), _MOVING, REST_S)
            with self._borrow(part, x, y):
                whole = fast_draw(way, self.stopped)
            return "real" if whole else "crossed"

        def place(x: int, y: int) -> int:
            spot = W.POINT(x, y)
            _user32.ScreenToClient(inner, C.byref(spot))
            return _pair(spot.x, spot.y)

        def is_there(spot: tuple[int, int]) -> bool:
            """Whether the person's mouse is over this app, which then hears of it, too."""
            return _thread_of(_user32.WindowFromPoint(W.POINT(*spot))) == _thread_of(inner)

        down, up, _, held = _MOUSE["left"]
        resting = self._at_rest()
        self._soon(lambda: not is_there(pointer()) or resting(), _CROSSING, REST_S)
        self._own_keys(inner, self._soon)
        theirs, crossed, carried = pointer(), False, 0
        with _as_if_held(inner, draws=True):
            # Joining an app makes Windows tell it once more where the person's mouse is. That has to
            # be over before the button is down, or the line would begin with a jump to there and back. With
            # one round less, 4 of 600 lines in Chrome and Edge did, although the mouse rested elsewhere.
            for _ in range(3 if is_there(theirs) else 2):
                _post(inner, _MOVE, 0, place(x, y))
                _taken(inner, 5)
            _believe(set(), True)
            _post(inner, down, held, place(x, y))
            try:
                for x, y, pause in way[1:]:
                    time.sleep(pause)
                    if self.stopped() or (carried := _carries(inner)):
                        break
                    _post(inner, _MOVE, held, place(x, y))
                    if (now := pointer()) != theirs:
                        theirs, crossed = now, crossed or is_there(now)
                    seen(x, y)
                time.sleep(PICTURE_S)
            finally:
                # An app may begin to carry only at the last of the places. One that is so busy that it begins
                # after the button is up drops nothing: browsers end it themselves then.
                with contextlib.suppress(Unreachable):  # the button has to come up, whatever happens
                    _taken(inner, len(way))
                carried = _put_back(inner) or carried
                _believe(set())  # first, because some apps look here whether it was the last button
                _post(inner, up, 0, place(x, y))
                _taken(inner)
        if carried:
            raise Unreachable(_CARRIED)
        return "crossed" if crossed else "message"

    def scroll(self, window: int, x: int, y: int, direction: str, amount: int) -> str:
        self._permit(window)
        window = part_at(window, x, y)
        inner = _inner(window, x, y)
        if takes_messages(inner):
            turn = 120 * amount * (1 if direction in {"up", "right"} else -1)
            kind = _WHEEL if direction in {"up", "down"} else _WHEEL_SIDEWAYS
            self._own_keys(inner, self._soon)
            with _as_if_held(inner):  # with ctrl, turning the wheel would zoom
                _post(inner, kind, (turn & 0xFFFF) << 16, _pair(x, y))
            return "message"
        self._need(window, x, y)
        self._wait(lambda: not _holding(), "The person is holding down a mouse button or a key.")
        fast_scroll(x, y, direction, amount)
        return "real"

    def drag(self, window: int, x: int, y: int, onto: int, to_x: int, to_y: int) -> str:
        """Always real: Windows drops things at the real pointer, wherever a message says."""
        self._permit(window, onto)
        resting = self._at_rest()
        self._need(onto, to_x, to_y)
        self._soon(resting, _MOVING, REST_S)
        with self._borrow(window, x, y):
            fast_drag(x, y, to_x, to_y)
        return "real"

    # --- manners ----------------------------------------------------------------------------

    @staticmethod
    def _at_rest() -> Callable[[], bool]:
        """Tells whether the person has left their mouse alone for a moment."""
        seen, since = pointer(), time.monotonic()

        def resting() -> bool:
            nonlocal seen, since
            if (now := pointer()) != seen:
                seen, since = now, time.monotonic()
            return time.monotonic() - since > REST_S

        return resting

    def _permit(self, *windows: int) -> None:
        """An AI must never be able to press Allow, whatever it is made to ask for."""
        if any(map(is_ours, windows)):
            raise Unreachable("Lightsuit's own window is for the person alone.")

    @staticmethod
    def _own_keys(window: int, wait: Callable) -> None:
        """Windows of one app share what is held down, so there the person has to let go first."""
        if _thread_of(front_window()) == _thread_of(window):
            wait(lambda: not _holding(_SHIFTS), "The person is holding down a key.")

    def is_their_turn(self, window: int) -> bool:
        """Whether the person is clicking or typing in this very window, or dragging in it."""
        used, _ = self.watch.last_used()
        return self.watch.since_used(window) < PAUSE_S or (
            used == root_window(window) and _holding(_BUTTONS)
        )

    def must_wait(self) -> bool:
        """Whether the real mouse cannot be borrowed at this moment."""
        return _holding() or self.watch.since_typed() < PAUSE_S

    def wait_turn(self, window: int) -> None:
        """Take turns inside one window. In any other, the person is not in the way."""
        self._wait(
            lambda: not self.is_their_turn(window),
            "The person is using that window right now. Try again in a moment.",
        )

    def busy_elsewhere(self, window: int = 0) -> bool:
        """Whether the person is at work in another window, or watches something full screen.

        Someone who has just asked an AI for something waits in its window, and wants to see it.
        """
        (used, ago), mine = self.watch.last_used(), root_window(window)
        if used not in (0, mine):
            if ago < (TYPING_S if program_of(used) in self.home else BUSY_S):
                return True
        return in_full_screen(self.home | {program_of(mine)})

    def _soon(self, ready: Callable[[], bool], otherwise: str, usual: float = 0.0) -> None:
        """Wait before a click, but not so long that the place could be a different one by then."""
        began = time.monotonic()
        self._wait(ready, otherwise)
        if time.monotonic() - began > usual + LATE_S:
            raise Late("The person was busy for a moment, so look again.")

    def _wait(self, ready: Callable[[], bool], otherwise: str) -> None:
        end = time.monotonic() + PATIENCE_S
        while not ready():
            if self.stopped():
                raise Unreachable("The person stopped this.")
            if time.monotonic() > end:
                raise Unreachable(otherwise)
            time.sleep(0.004)

    def _need(self, window: int, x: int, y: int) -> None:
        """The real mouse can only reach what shows. Lightsuit's bar steps aside by itself."""
        end, raised, place = time.monotonic() + 0.4, 0.0, frame_of(window)
        while main_window(_user32.WindowFromPoint(W.POINT(x, y))) != window or not on_screen(x, y):
            if frame_of(window) != place:
                raise Late("That window has just moved, so look again.")
            now, above = time.monotonic(), window_at(x, y)
            if now > end:
                name = title_of(above)
                raise Unreachable(
                    f"“{title_of(window)}” is behind {f'“{name}”' if name else 'another window'} "
                    "there, and it only takes a real mouse. Ask the person to make room for it."
                )
            if above != window and now - raised > 0.3 and not self.busy_elsewhere(window):
                if not raised:
                    end = now + FORWARD_S
                raise_window(window)  # once more if another one comes forward at the same time
                raised = time.monotonic()
            time.sleep(0.01)

    @contextmanager
    def _borrow(self, window: int, x: int, y: int) -> Iterator[None]:
        """The real mouse for an instant. A click brings its window forward, so undo that."""
        self._need(window, x, y)
        self._soon(lambda: self._free(window), _BUSY)
        theirs = front_window()
        yield
        if theirs != window:
            end = time.monotonic() + 0.08
            while front_window() == theirs and time.monotonic() < end:
                time.sleep(0.002)
            self._give_back(theirs, window)

    @contextmanager
    def _front(self, window: int) -> Iterator[None]:
        """The real keyboard for an instant: it always types into the front window."""
        self._wait(lambda: self._free(window), _BUSY)
        theirs = front_window()
        if theirs != window:
            raise_window(window)
            end = time.monotonic() + 0.3
            while front_window() != window:
                if time.monotonic() > end:
                    raise Unreachable("Windows did not let that window come to the front.")
                time.sleep(0.002)
        focus = _typing_in(window)
        with _until_read(focus) if focus and takes_messages(focus) else nullcontext():
            yield
        if theirs != window:
            self._give_back(theirs, window)

    def _free(self, window: int) -> bool:
        """Whether this is a gap between two things the person does with mouse and keyboard."""
        return not _holding() and (front_window() == window or not self.must_wait())

    def _give_back(self, theirs: int, window: int) -> None:
        if theirs and self.busy_elsewhere(window):
            time.sleep(0.03)  # the app finishes with what it got first
            raise_window(theirs)


def way_along(points: list[tuple[float, float]], curve: bool = False) -> list[tuple[int, int, float]]:
    """A way through all these places, for draw(): straight from one to the next, or in a curve.

    Each place comes with the seconds before it. A corner gets a picture of its own, because an app
    that takes in only the last place for each picture would cut it off.
    """
    way = [(round(points[0][0]), round(points[0][1]), 0.0)]
    closed = len(points) > 2 and math.dist(points[0], points[-1]) < 1.5
    for i in range(len(points) - 1):
        a, b = points[i], points[i + 1]
        before = points[i - 1] if i else points[-2] if closed else a
        after = points[i + 2] if i + 2 < len(points) else points[1] if closed else b
        steps = max(1, math.ceil(math.dist(a, b) / (CURVE_PX if curve else LINE_PX)))
        for n in range(1, steps + 1):
            t = n / steps
            if curve:  # through every point, in the direction of its two neighbours (Catmull-Rom)
                x, y = (
                    0.5 * (2 * q + (r - p) * t + (2 * p - 5 * q + 4 * r - s) * t**2 + (3 * q - p - 3 * r + s) * t**3)
                    for p, q, r, s in zip(before, a, b, after)
                )
            else:
                x, y = (q + (r - q) * t for q, r in zip(a, b))
            pause = PICTURE_S if curve or n in (1, steps) else PICTURE_S / 2
            way.append((round(x), round(y), pause))
    return way


def _holding(keys: tuple[int, ...] = _BUTTONS + _SHIFTS) -> bool:
    """Whether the person holds a mouse button, or a key that would change what a click means."""
    return any(_user32.GetAsyncKeyState(key) < 0 for key in keys)
