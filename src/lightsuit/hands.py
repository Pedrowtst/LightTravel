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
import re
import time
from collections.abc import Callable, Iterator
from contextlib import contextmanager, nullcontext
from ctypes import wintypes as W

from .fast_input import (
    EXTENDED_VKS,
    fast_click,
    fast_drag,
    fast_hotkey,
    fast_scroll,
    fast_tap,
    fast_type_text,
    key_codes,
    pointer,
)
from .takeover import HumanWatch
from .uia import Reader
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

_TAKES_MESSAGES = re.compile(
    r"Chrome_|Mozilla|Qt\d|WindowsForms10\.|RichEdit|RICHEDIT|Scintilla|#32770$"
    r"|(Button|Edit|Static|ListBox|ComboBox|ComboLBox|Sys\w+32|msctls_\w+|ToolbarWindow32)$"
)
_ONE_PIECE = re.compile(r"Chrome_|Mozilla|Qt\d")  # one window for all its controls, keyboard included
_EDITOR = re.compile(r"^Edit$|RichEdit|Scintilla", re.I)
_IGNORES_MESSAGES = re.compile(r"Tk")  # its controls only borrow the names of the classic ones
_MOUSE = {"left": (0x201, 0x202, 0x203, 1), "right": (0x204, 0x205, 0x206, 2),
          "middle": (0x207, 0x208, 0x209, 0x10)}  # down, up, second down, and what is held  # fmt: skip
_MOVE, _WHEEL, _WHEEL_SIDEWAYS, _KEY_DOWN, _KEY_UP, _CHAR = 0x200, 0x20A, 0x20E, 0x100, 0x101, 0x102
_BUTTONS, _SHIFTS = (0x01, 0x02, 0x04, 0x05, 0x06), (0x10, 0x11, 0x12, 0x5B, 0x5C)
_SIDES = {0x10: 0xA0, 0x11: 0xA2}  # shift and ctrl, and their left keys
_MODIFIERS = {0x10, 0x11, 0x12, 0x5B, 0x5C, *range(0xA0, 0xA6)}
_WINDOWS_KEYS = {0x5B, 0x5C}
_NO_KEY = 0xE8  # a number that Windows has given to no key, so it means nothing to any app
_CLASS_STYLE, _DOUBLE_CLICKS = -26, 0x8
_DENIED, _TIMED_OUT = 5, 1460
_BUSY = "The person is typing or holding a mouse button. Try again in a moment."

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


def _tap(window: int, key: int, held: tuple[int, ...] = ()) -> None:
    """One key press as a message."""
    scan = 1 | _user32.MapVirtualKeyW(key, 0) << 16 | (key in EXTENDED_VKS) << 24
    with _as_if_held(window, held):
        _post(window, _KEY_DOWN, key, scan)
        if held:
            _taken(window)
        _post(window, _KEY_UP, key, scan | 3 << 30)
        _taken(window)


@contextmanager
def _as_if_held(window: int, keys: tuple[int, ...] = ()) -> Iterator[None]:
    """Let one app believe that of shift, ctrl, alt and the Windows keys only these are down.

    The person may be holding one for another app, to run in a game or for a capital letter.
    Here it would turn a click or a key into a different one.
    """
    if not keys and not _holding(_SHIFTS):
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
        _believe({key for key in _MODIFIERS if _holding((key,))})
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


def _believe(held: set[int]) -> None:
    """Set the modifiers in the key table that this thread shares with the app it has joined."""
    table = (C.c_ubyte * 256)()
    _user32.GetKeyboardState(table)
    for key in _MODIFIERS:
        table[key] = 0x80 if key in held else 0
    _user32.SetKeyboardState(table)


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
            done = self.controls.press(window, x, y, double=count > 1)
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
            if not self.controls.press(window, x, y, heard=False):
                raise
            return "changed"
        return "real"

    def type(self, window: int, text: str) -> str:
        """Type where the keyboard is inside this window."""
        self._permit(window)
        text = text.replace("\r\n", "\n").replace("\r", "\n")
        field = self._field if self._field and self._field[0] == window else None
        if field and self.controls.write(*field, text):
            return "control"
        focus = 0 if field else _typing_in(window)
        # These two put a character together from two halves, such as an emoji, only while in front.
        halves = class_of(focus).startswith(("Qt", "Mozilla")) and max(text, default="") > "\uffff"
        if focus and takes_messages(focus) and not halves:
            for part in re.split(r"([\n\t])", text):
                self._own_keys(focus, self._wait)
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
        self._permit(window)
        *held, key = codes = key_codes(keys)
        focus = _typing_in(window)
        quiet = key not in _MODIFIERS and all(code in _SIDES for code in held)
        if quiet and focus and takes_messages(focus):
            self._own_keys(focus, self._wait)
            _tap(focus, key, tuple(held))
            return "message"
        if _WINDOWS_KEYS & set(codes):  # these talk to Windows, whichever window is in front
            self._wait(lambda: self._free(window), _BUSY)
            fast_hotkey(keys)
            return "real"
        with self._front(window):
            fast_hotkey(keys)
        return "real"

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
        seen, since = pointer(), time.monotonic()

        def resting() -> bool:
            nonlocal seen, since
            if (now := pointer()) != seen:
                seen, since = now, time.monotonic()
            return time.monotonic() - since > REST_S

        self._need(onto, to_x, to_y)
        self._soon(resting, "A drag needs the real mouse, and the person is moving it.", REST_S)
        with self._borrow(window, x, y):
            fast_drag(x, y, to_x, to_y)
        return "real"

    # --- manners ----------------------------------------------------------------------------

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


def _holding(keys: tuple[int, ...] = _BUTTONS + _SHIFTS) -> bool:
    """Whether the person holds a mouse button, or a key that would change what a click means."""
    return any(_user32.GetAsyncKeyState(key) < 0 for key in keys)
