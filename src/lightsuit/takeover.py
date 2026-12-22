# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Notices where the person clicks and types, so an AI can work beside them, and notices Escape.

Lightsuit marks the input it sends, so everything unmarked is the person. Which keys they press
is never looked at, apart from Escape, and nothing is stored but the time and the window. Moving
the mouse means nothing here: it is theirs, and the AI does not use it.

Holding Escape stops the AI. A short press never does, because those belong to the person's own
apps: they close a menu or leave a mode with it, often twice in a row.
"""

from __future__ import annotations

import ctypes as C
import threading
import time
from collections import deque
from collections.abc import Callable
from ctypes import wintypes as W

from .com import PTR, U32
from .fast_input import MARKER
from .win_control import is_ours, root_window

_WM_INPUT, _WM_QUIT, _RID_INPUT, _INPUT_SINK = 0x00FF, 0x0012, 0x10000003, 0x100
# Keys and clicks with these marks are not the person's. The second mark says "MSAA": to open a menu
# for Lightsuit, the part of Windows that helps people who cannot see presses the menu's keys itself.
_NOT_THEIRS = MARKER, 0x4141534D
_ESCAPE = 0x1B
HOLD_S = 0.6  # held this long, Escape means the AI
HURRY, HURRY_S = 4, 1.5  # and so do this many presses in this time: somebody wants it to stop now


class _Header(C.Structure):
    _fields_ = [("type", U32), ("size", U32), ("device", PTR), ("wparam", PTR)]


class _Mouse(C.Structure):
    _fields_ = [
        ("flags", C.c_ushort), ("_", C.c_ushort), ("buttons", U32), ("raw", U32),
        ("dx", C.c_long), ("dy", C.c_long), ("extra", U32),
    ]  # fmt: skip


class _Keyboard(C.Structure):
    _fields_ = [
        ("scan", C.c_ushort), ("flags", C.c_ushort), ("_", C.c_ushort),
        ("key", C.c_ushort), ("message", U32), ("extra", U32),
    ]  # fmt: skip


class _Data(C.Union):
    _fields_ = [("mouse", _Mouse), ("keyboard", _Keyboard)]


class _RawInput(C.Structure):
    _fields_ = [("header", _Header), ("data", _Data)]


class _Device(C.Structure):
    _fields_ = [("page", C.c_ushort), ("usage", C.c_ushort), ("flags", U32), ("hwnd", PTR)]


class HumanWatch(threading.Thread):
    """Calls on_escape() when Escape is held, and knows which window was used when."""

    def __init__(self, on_escape: Callable[[], None]) -> None:
        super().__init__(name="lightsuit-takeover", daemon=True)
        self.on_escape = on_escape
        self.ready = threading.Event()
        self._used: dict[int, float] = {}  # by window: the last click, wheel turn or key there
        self._typed = self._escaped = 0.0  # the last key, and the last time Escape went down
        self._holding: threading.Timer | None = None
        self._presses: deque[float] = deque(maxlen=HURRY)
        self._user32 = user32 = C.WinDLL("user32", use_last_error=True)
        user32.WindowFromPoint.argtypes = [W.POINT]
        user32.WindowFromPoint.restype = user32.GetForegroundWindow.restype = PTR

    def last_used(self) -> tuple[int, float]:
        """The window the person used last, and how many seconds ago that was."""
        used = list(self._used.items())
        window, when = max(used, key=lambda u: u[1], default=(0, 0.0))
        return window, time.monotonic() - when

    def since_used(self, window: int) -> float:
        """Seconds since the person last clicked or typed in this window or its dialogs."""
        return time.monotonic() - self._used.get(root_window(window), 0.0)

    def since_typed(self) -> float:
        return time.monotonic() - self._typed

    def stop(self) -> None:
        if self.is_alive():
            C.windll.user32.PostThreadMessageW(self.native_id, _WM_QUIT, 0, 0)

    def run(self) -> None:
        user32 = self._user32
        user32.CreateWindowExW.restype = PTR
        user32.CreateWindowExW.argtypes = [
            W.DWORD, W.LPCWSTR, W.LPCWSTR, W.DWORD, *[C.c_int] * 4, PTR, PTR, PTR, PTR,
        ]  # fmt: skip
        user32.GetRawInputData.argtypes = [PTR, U32, PTR, C.POINTER(U32), U32]
        messages_only = PTR(-3)
        hwnd = user32.CreateWindowExW(
            0, "STATIC", None, 0, 0, 0, 0, 0, messages_only, None, None, None
        )
        devices = (_Device * 2)(
            _Device(1, 2, _INPUT_SINK, hwnd), _Device(1, 6, _INPUT_SINK, hwnd)
        )
        if not user32.RegisterRawInputDevices(devices, 2, C.sizeof(_Device)):
            raise C.WinError(C.get_last_error())
        self.ready.set()
        message, event = W.MSG(), _RawInput()
        while user32.GetMessageW(C.byref(message), None, 0, 0) > 0:
            if message.message == _WM_INPUT:
                size = U32(C.sizeof(event))
                read = user32.GetRawInputData(
                    message.lParam, _RID_INPUT, C.byref(event), C.byref(size),
                    C.sizeof(_Header),
                )  # fmt: skip
                if 0 < read <= C.sizeof(event):
                    self._see(event)
            user32.DispatchMessageW(C.byref(message))

    def _see(self, event: _RawInput) -> None:
        if event.header.type == 0:
            mouse = event.data.mouse
            if not mouse.buttons or mouse.extra in _NOT_THEIRS:
                return
            spot = W.POINT()
            self._user32.GetCursorPos(C.byref(spot))
            self._use(self._user32.WindowFromPoint(spot))
        elif event.header.type == 1:
            key = event.data.keyboard
            released = key.flags & 1
            if key.extra in _NOT_THEIRS:
                return
            if key.key == _ESCAPE:
                self._escape(not released)
            if not released:
                self._typed = time.monotonic()
                self._use(self._user32.GetForegroundWindow())

    def _escape(self, down: bool) -> None:
        now, before = time.monotonic(), self._escaped
        if down:
            self._escaped = now
            if self._holding and now - before < 1:  # Windows repeats a key while it is held
                return
        if self._holding:
            self._holding.cancel()
            self._holding = None
        if down:
            self._holding = threading.Timer(HOLD_S, self.on_escape)
            self._holding.daemon = True
            self._holding.start()
            self._presses.append(now)
            if len(self._presses) == HURRY and now - self._presses[0] < HURRY_S:
                self.on_escape()

    def _use(self, window: int | None) -> None:
        window = root_window(window)
        if is_ours(window):  # an answer on Lightsuit's bar is not work in another app
            return
        self._used.pop(window, None)
        self._used[window] = time.monotonic()
        if len(self._used) > 40:
            self._used.pop(next(iter(self._used)))
