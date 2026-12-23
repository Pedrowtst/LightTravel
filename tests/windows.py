# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""What the trials in real programs ask Windows: which windows are there, what can be pressed in them, and how a bar is
spoken to.

Nothing here comes from Lightsuit. Whoever looks from the outside whether something works cannot ask that very thing.
"""

import contextlib
import ctypes as C
import json
import queue
import subprocess
import threading
import time
import uuid
from collections.abc import Callable
from ctypes import wintypes as W
from typing import Any, NamedTuple

_user32, _dwmapi = C.WinDLL("user32"), C.WinDLL("dwmapi")
for _name, _takes in {
    "GetForegroundWindow": [], "GetTopWindow": [W.HWND], "GetWindow": [W.HWND, W.UINT], "GetAncestor": [W.HWND, W.UINT],
}.items():  # fmt: skip
    getattr(_user32, _name).argtypes, getattr(_user32, _name).restype = _takes, W.HWND


def wait_until(there: Callable, seconds: float = 20) -> Any:
    end = time.monotonic() + seconds
    while not (found := there()):
        if time.monotonic() > end:
            raise TimeoutError
        time.sleep(0.1)
    return found


# --- windows -------------------------------------------------------------------------------------


def top_windows() -> list[int]:
    """Every window that is not inside another one, front to back, hidden ones too."""
    found, window, behind_it = [], _user32.GetTopWindow(None), 2
    while window:
        found.append(window)
        window = _user32.GetWindow(window, behind_it)
    return found


def open_windows() -> list[int]:
    """Those that somebody can see or turn to, front to back. Lightsuit's own are not for an AI."""

    def is_open(window: int) -> bool:
        away, cloaked = W.DWORD(), 14  # on another desktop, or an app that Windows has put to sleep
        _dwmapi.DwmGetWindowAttribute(W.HWND(window), cloaked, C.byref(away), 4)
        return bool(_user32.IsWindowVisible(W.HWND(window)) and title_of(window) and not away and not is_ours(window))

    return [window for window in top_windows() if is_open(window)]


def title_of(window: int) -> str:
    text = C.create_unicode_buffer(300)
    _user32.GetWindowTextW(W.HWND(window), text, 300)
    return text.value.strip()


def class_of(window: int) -> str:
    text = C.create_unicode_buffer(100)
    _user32.GetClassNameW(W.HWND(window), text, 100)
    return text.value


def is_ours(window: int) -> bool:
    """Lightsuit's own bar and drawings. What makes them its own has the same name in both versions."""
    return title_of(window) in {"Lightsuit", "Lightsuit Canvas"} and class_of(window).startswith("Qt")


def program_of(window: int) -> int:
    program = W.DWORD()
    _user32.GetWindowThreadProcessId(W.HWND(window), C.byref(program))
    return program.value


def frame_of(window: int) -> tuple[int, int, int, int]:
    """Left, top, right and bottom of what can be seen of it, without the invisible border."""
    r, seen = W.RECT(), 9
    if _dwmapi.DwmGetWindowAttribute(W.HWND(window), seen, C.byref(r), C.sizeof(r)):
        _user32.GetWindowRect(W.HWND(window), C.byref(r))
    return r.left, r.top, r.right, r.bottom


def front_window() -> int:
    front, whole = _user32.GetForegroundWindow(), 2
    return (front and _user32.GetAncestor(front, whole)) or 0


def raise_window(window: int) -> None:
    """Windows lets only that program do it that the last input came from, so one goes first that does nothing."""
    if _user32.IsIconic(W.HWND(window)):
        _user32.ShowWindow(W.HWND(window), 9)
    if front_window() != window:
        _user32.mouse_event(0, 0, 0, 0, 0)
        _user32.SetForegroundWindow(W.HWND(window))


# --- the pointer, and the person who has it ------------------------------------------------------


def count_in_pixels() -> None:
    """Or Windows tells a program about places as if every screen had the same size of letters."""
    _user32.SetProcessDpiAwarenessContext(C.c_void_p(-4))


def pointer() -> tuple[int, int]:
    spot = W.POINT()
    _user32.GetCursorPos(C.byref(spot))
    return spot.x, spot.y


def last_input() -> int:
    """When somebody has used the mouse or the keyboard last, on a clock of Windows."""
    when = (W.UINT * 2)(8)
    _user32.GetLastInputInfo(when)
    return when[1]


# --- what can be pressed in a window -------------------------------------------------------------

_PTR, _OUT = C.c_void_p, C.POINTER(C.c_void_p)
_KINDS = {50000: "button", 50031: "button", 50004: "field"}
_NAME, _KIND, _PLACE, _WORKS, _HIDDEN = 30005, 30003, 30001, 30010, 30022
_here = threading.local()


class Control(NamedTuple):
    kind: str
    name: str
    left: int
    top: int
    right: int
    bottom: int


class _Variant(C.Structure):
    _fields_ = [("type", C.c_ushort), ("_", C.c_ushort * 3), ("value", C.c_int64 * 2)]


def _guid(text: str) -> C.Array:
    return (C.c_ubyte * 16)(*uuid.UUID(text).bytes_le)


def _method(slot: int, *takes) -> Callable:
    """A method by its place in UIAutomationClient.h. When it fails, that is an OSError."""
    return C.WINFUNCTYPE(C.HRESULT, *takes)(slot, f"method {slot}")


_ask_for, _release = _method(0, _PTR, _OUT), C.WINFUNCTYPE(C.c_ulong)(2, "release")
_from_handle, _new_list, _where = _method(6, _PTR, _OUT), _method(20, _OUT), _method(23, C.c_int, _Variant, _OUT)
_wait_to_connect, _wait_for_answer = _method(61, C.c_uint), _method(63, C.c_uint)
_also, _with_control = _method(3, C.c_int), _method(11, C.c_int)
_find_all, _count, _at = _method(8, C.c_int, _PTR, _PTR, _OUT), _method(3, C.POINTER(C.c_int)), _method(4, C.c_int, _OUT)
_kind_of, _name_of, _works = _method(53, C.POINTER(C.c_int)), _method(55, _OUT), _method(60, C.POINTER(C.c_int))
_place_of = _method(75, C.POINTER(W.RECT))
_free = C.WinDLL("oleaut32").SysFreeString
_free.argtypes = [_PTR]


def _reader() -> tuple:
    """The part of Windows that tells screen readers what is in a window. Each thread has its own."""
    if not hasattr(_here, "reader"):
        ole, uia, second, wanted, shown = C.OleDLL("ole32"), _PTR(), _PTR(), _PTR(), _PTR()
        ole.CoInitializeEx(None, 0)
        kind, use = _guid("e22ad333-b25f-460c-83d0-0581107395c9"), _guid("30cbe57d-d9d0-452a-ab13-7ac5ac4825ee")
        ole.CoCreateInstance(kind, None, 1, use, C.byref(uia))
        _ask_for(uia, _guid("34723aff-0c9d-49d0-9896-7ab52df8cd8a"), C.byref(second))
        for wait in (_wait_to_connect, _wait_for_answer):
            wait(second, 600)  # milliseconds, so that a window that hangs holds nobody up
        _new_list(uia, C.byref(wanted))
        for what in (_NAME, _KIND, _PLACE, _WORKS):
            _also(wanted, what)
        _with_control(wanted, 0)  # only what it says about itself is much faster
        _where(uia, _HIDDEN, _Variant(11), C.byref(shown))
        _here.reader = uia, wanted, shown
    return _here.reader


def controls_of(window: int) -> list[Control]:
    """The buttons and fields that show in a window and can be used. None of them when it does not answer."""
    uia, wanted, shown = _reader()
    root, all_, count, everything_in_it = _PTR(), _PTR(), C.c_int(), 4
    try:
        _from_handle(uia, window, C.byref(root))
        _find_all(root, everything_in_it, shown, wanted, C.byref(all_))
        _count(all_, C.byref(count))
        return [control for i in range(count.value) if (control := _control(all_, i))]
    except OSError:
        return []
    finally:
        for one in filter(None, (root, all_)):
            _release(one)


def _control(all_: C.c_void_p, number: int) -> Control | None:
    one, name, kind, works, r = _PTR(), _PTR(), C.c_int(), C.c_int(), W.RECT()
    _at(all_, number, C.byref(one))
    try:
        _kind_of(one, C.byref(kind))
        _works(one, C.byref(works))
        _place_of(one, C.byref(r))
        _name_of(one, C.byref(name))
        words = " ".join(C.wstring_at(name).split()) if name else ""
        _free(name)
    finally:
        _release(one)
    if works and kind.value in _KINDS and r.right - r.left > 3 and r.bottom - r.top > 3:
        return Control(_KINDS[kind.value], words, r.left, r.top, r.right, r.bottom)
    return None


# --- a bar without the rest of Lightsuit ---------------------------------------------------------


class Bar:
    """Both sides say what they have to say in lines of JSON. crates/bar/src/talk.rs has all of them."""

    def __init__(self, *program: str) -> None:
        self.process = subprocess.Popen(
            [*program, "--calm"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, encoding="utf-8",
            creationflags=subprocess.CREATE_NO_WINDOW,
        )  # fmt: skip
        self.said: queue.Queue[dict] = queue.Queue()
        threading.Thread(target=self._listen, name="what the bar says", daemon=True).start()
        self.says("ready", 60)

    def _listen(self) -> None:
        for line in self.process.stdout:
            with contextlib.suppress(ValueError):
                self.said.put(json.loads(line))

    def tell(self, command: str, **more) -> None:
        self.process.stdin.write(json.dumps({"cmd": command} | more) + "\n")
        self.process.stdin.flush()

    def says(self, event: str, seconds: float = 20) -> dict:
        """The next thing that it says about this. queue.Empty when nothing comes."""
        while (said := self.said.get(timeout=seconds))["event"] != event:
            pass
        return said

    def close(self) -> None:
        self.tell("quit")
        self.process.wait(20)
