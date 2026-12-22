# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""The real mouse and keyboard, through SendInput, for the apps that accept nothing else.

One call to SendInput is never mixed with the person's own input. So the pointer goes there,
clicks and is back in one piece, and the hand on the mouse notices nothing.
"""

from __future__ import annotations

import ctypes
import os
import time
from ctypes import wintypes
from collections.abc import Callable
from typing import Any

INPUT_MOUSE = 0
INPUT_KEYBOARD = 1

MOUSEEVENTF_MOVE = 0x0001
MOUSEEVENTF_LEFTDOWN = 0x0002
MOUSEEVENTF_LEFTUP = 0x0004
MOUSEEVENTF_RIGHTDOWN = 0x0008
MOUSEEVENTF_RIGHTUP = 0x0010
MOUSEEVENTF_MIDDLEDOWN = 0x0020
MOUSEEVENTF_MIDDLEUP = 0x0040
MOUSEEVENTF_WHEEL = 0x0800
MOUSEEVENTF_HWHEEL = 0x01000
MOUSEEVENTF_ABSOLUTE = 0x8000
MOUSEEVENTF_VIRTUALDESK = 0x4000

KEYEVENTF_EXTENDEDKEY = 0x0001
KEYEVENTF_KEYUP = 0x0002
KEYEVENTF_UNICODE = 0x0004
TAP_S = 0.04  # how long a key stays down: two pictures at least, as some apps ask once for each

SM_CXSCREEN = 0
SM_CYSCREEN = 1
SM_XVIRTUALSCREEN = 76
SM_YVIRTUALSCREEN = 77
SM_CXVIRTUALSCREEN = 78
SM_CYVIRTUALSCREEN = 79

MARKER = 0x4C535554  # "LSUT": tells Lightsuit's own input apart from the person's

ULONG_PTR = ctypes.c_uint64 if ctypes.sizeof(ctypes.c_void_p) == 8 else ctypes.c_uint32
_DPI_INITIALIZED = False


class _MOUSEINPUT(ctypes.Structure):
    _fields_ = [
        ("dx", wintypes.LONG),
        ("dy", wintypes.LONG),
        ("mouseData", wintypes.DWORD),
        ("dwFlags", wintypes.DWORD),
        ("time", wintypes.DWORD),
        ("dwExtraInfo", ULONG_PTR),
    ]


class _KEYBDINPUT(ctypes.Structure):
    _fields_ = [
        ("wVk", wintypes.WORD),
        ("wScan", wintypes.WORD),
        ("dwFlags", wintypes.DWORD),
        ("time", wintypes.DWORD),
        ("dwExtraInfo", ULONG_PTR),
    ]


class _HARDWAREINPUT(ctypes.Structure):
    _fields_ = [
        ("uMsg", wintypes.DWORD),
        ("wParamL", wintypes.WORD),
        ("wParamH", wintypes.WORD),
    ]


class _INPUT_UNION(ctypes.Union):
    _fields_ = [("mi", _MOUSEINPUT), ("ki", _KEYBDINPUT), ("hi", _HARDWAREINPUT)]


class _INPUT(ctypes.Structure):
    _fields_ = [("type", wintypes.DWORD), ("union", _INPUT_UNION)]


VK_MAP: dict[str, int] = {
    "backspace": 0x08,
    "bs": 0x08,
    "back": 0x08,
    "tab": 0x09,
    "enter": 0x0D,
    "return": 0x0D,
    "shift": 0x10,
    "lshift": 0xA0,
    "rshift": 0xA1,
    "ctrl": 0x11,
    "control": 0x11,
    "lctrl": 0xA2,
    "rctrl": 0xA3,
    "alt": 0x12,
    "menu": 0x12,
    "lalt": 0xA4,
    "ralt": 0xA5,
    "pause": 0x13,
    "capslock": 0x14,
    "esc": 0x1B,
    "escape": 0x1B,
    "space": 0x20,
    "spacebar": 0x20,
    "pageup": 0x21,
    "pgup": 0x21,
    "pagedown": 0x22,
    "pgdn": 0x22,
    "end": 0x23,
    "home": 0x24,
    "left": 0x25,
    "up": 0x26,
    "right": 0x27,
    "down": 0x28,
    "arrowleft": 0x25,
    "arrowup": 0x26,
    "arrowright": 0x27,
    "arrowdown": 0x28,
    "printscreen": 0x2C,
    "prtsc": 0x2C,
    "insert": 0x2D,
    "ins": 0x2D,
    "delete": 0x2E,
    "del": 0x2E,
    "win": 0x5B,
    "lwin": 0x5B,
    "super": 0x5B,
    "meta": 0x5B,
    "cmd": 0x5B,
    "windows": 0x5B,
    "rwin": 0x5C,
    "apps": 0x5D,
    "f1": 0x70,
    "f2": 0x71,
    "f3": 0x72,
    "f4": 0x73,
    "f5": 0x74,
    "f6": 0x75,
    "f7": 0x76,
    "f8": 0x77,
    "f9": 0x78,
    "f10": 0x79,
    "f11": 0x7A,
    "f12": 0x7B,
    "volumeup": 0xAF,
    "volumedown": 0xAE,
    "volumemute": 0xAD,
    "mediaplaypause": 0xB3,
    "medianext": 0xB0,
    "mediaprev": 0xB1,
    "+": 0xBB,
    "=": 0xBB,
    "plus": 0xBB,
    "-": 0xBD,
    "minus": 0xBD,
    ",": 0xBC,
    ".": 0xBE,
    "/": 0xBF,
    ";": 0xBA,
    "[": 0xDB,
    "]": 0xDD,
    "\\": 0xDC,
    "'": 0xDE,
    "`": 0xC0,
}

EXTENDED_VKS = {
    0x21,
    0x22,
    0x23,
    0x24,
    0x25,
    0x26,
    0x27,
    0x28,
    0x2D,
    0x2E,
    0x5B,
    0x5C,
    0x5D,
}


def ensure_dpi_aware() -> None:
    """Enable Per-Monitor V2 DPI awareness so GetSystemMetrics returns physical screen pixels."""
    global _DPI_INITIALIZED
    if _DPI_INITIALIZED or os.name != "nt":
        return
    _DPI_INITIALIZED = True
    try:
        # DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 = (DPI_AWARENESS_CONTEXT)-4
        ctypes.windll.user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
        return
    except Exception:
        pass
    try:
        ctypes.windll.user32.SetProcessDPIAware()
    except Exception:
        pass


def _send_inputs(inputs: list[_INPUT]) -> int:
    if os.name != "nt" or not inputs:
        return 0
    for item in inputs:
        event = item.union.mi if item.type == INPUT_MOUSE else item.union.ki
        event.dwExtraInfo = MARKER
    arr = (_INPUT * len(inputs))(*inputs)
    count = int(ctypes.windll.user32.SendInput(len(inputs), arr, ctypes.sizeof(_INPUT)))
    if count != len(inputs):
        raise OSError("Windows did not accept all input events.")
    return count


def _mouse(flags: int, x: int | None = None, y: int = 0, data: int = 0) -> _INPUT:
    """One mouse event. With x and y, it happens at exactly that pixel."""
    nx = ny = 0
    if x is not None:
        user32 = ctypes.windll.user32
        left, top, width, height = (
            user32.GetSystemMetrics(m)
            for m in (SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN)
        )
        # Windows rounds down when it turns these back into pixels, so they round up here.
        nx = -(-(x - left) * 65536 // max(1, width))
        ny = -(-(y - top) * 65536 // max(1, height))
        flags |= MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK
    event = _MOUSEINPUT(dx=nx, dy=ny, mouseData=data & 0xFFFFFFFF, dwFlags=flags)
    return _INPUT(type=INPUT_MOUSE, union=_INPUT_UNION(mi=event))


def pointer() -> tuple[int, int]:
    """Where the person has their mouse pointer."""
    spot = wintypes.POINT()
    ctypes.windll.user32.GetCursorPos(ctypes.byref(spot))
    return spot.x, spot.y


def get_primary_screen_bounds() -> tuple[int, int, int, int]:
    """Return physical pixel (0, 0, width, height) of the primary monitor."""
    if os.name != "nt":
        return (0, 0, 1920, 1080)
    ensure_dpi_aware()
    try:
        user32 = ctypes.windll.user32
        w = int(user32.GetSystemMetrics(SM_CXSCREEN))
        h = int(user32.GetSystemMetrics(SM_CYSCREEN))
        if w > 0 and h > 0:
            return (0, 0, w, h)
    except Exception:
        pass
    return (0, 0, 1920, 1080)


_BUTTONS = {
    "left": (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
    "right": (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
    "middle": (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
}


def fast_nothing() -> None:
    """A mouse event in which nothing moves and nothing is pressed."""
    _send_inputs([_mouse(0)])


def fast_click(x_px: int, y_px: int, button: str = "left", count: int = 1) -> dict[str, Any]:
    """A real click, with the pointer back in its place before anyone can see it leave."""
    down, up = _BUTTONS[button]
    ensure_dpi_aware()
    here = pointer()
    clicks = [_mouse(down, x_px, y_px), _mouse(up, x_px, y_px)] * max(1, min(3, count))
    _send_inputs([_mouse(0, x_px, y_px), *clicks, _mouse(0, *here)])
    return {"ok": True, "x_px": x_px, "y_px": y_px, "button": button, "count": count}


def fast_drag(
    start_x: int, start_y: int, end_x: int, end_y: int, steps: int = 16, duration_s: float = 0.18
) -> dict[str, Any]:  # fmt: skip
    """A real drag. It needs the pointer for its whole way, then gives it back."""
    way = [
        (round(start_x + (end_x - start_x) * i / steps), round(start_y + (end_y - start_y) * i / steps), duration_s / steps)
        for i in range(steps + 1)
    ]
    fast_draw(way, polite=False)
    return {"ok": True, "start": [start_x, start_y], "end": [end_x, end_y]}


def _is_at(x: int, y: int) -> bool:
    """Whether the pointer is still where it was put. Windows rounds, and stops at an edge."""
    now = pointer()
    return abs(now[0] - x) + abs(now[1] - y) < 12


def fast_draw(
    way: list[tuple[int, int, float]], stopped: Callable[[], bool] = lambda: False, polite: bool = True
) -> bool:
    """The real mouse along a way of places with its left button down, each after so many seconds.

    False when the person has moved it meanwhile. It is theirs, so a polite way ends there. One
    that carries something does not, because that would fall down in between.
    """
    ensure_dpi_aware()
    here = pointer()
    down, up = _BUTTONS["left"]
    x, y, _ = way[0]
    _send_inputs([_mouse(0, x, y), _mouse(down, x, y)])
    try:
        for *there, pause in way[1:]:
            time.sleep(pause)
            if stopped():
                break
            if polite and not _is_at(x, y):
                return False
            x, y = there
            _send_inputs([_mouse(0, x, y)])
        time.sleep(0.03)  # apps look where the pointer rests before they accept a drop
        return True
    finally:
        _send_inputs([_mouse(up, x, y), _mouse(0, *here)])


def fast_scroll(x_px: int, y_px: int, direction: str = "down", amount: int = 4) -> dict[str, Any]:
    """Real wheel clicks at a place, with the pointer back in its own place."""
    turn = {"down": (MOUSEEVENTF_WHEEL, -1), "up": (MOUSEEVENTF_WHEEL, 1),
            "right": (MOUSEEVENTF_HWHEEL, 1), "left": (MOUSEEVENTF_HWHEEL, -1)}  # fmt: skip
    if direction not in turn:
        return {"ok": False, "error": f"Unknown scroll direction: {direction}"}
    flag, sign = turn[direction]
    ticks = max(1, min(30, int(amount)))
    ensure_dpi_aware()
    here = pointer()
    wheel = _mouse(flag, data=sign * 120 * ticks)
    _send_inputs([_mouse(0, x_px, y_px), wheel, _mouse(0, *here)])
    return {"ok": True, "direction": direction, "amount": ticks}


def _resolve_vk(key: str) -> int | None:
    k = key.strip().lower()
    if k in VK_MAP:
        return VK_MAP[k]
    if len(k) == 1:
        if "a" <= k <= "z":
            return ord(k.upper())
        if "0" <= k <= "9":
            return ord(k)
        vk = ctypes.windll.user32.VkKeyScanW(ord(k))
        if vk != -1:
            return vk & 0xFF
    return None


def _key(vk: int, up: bool = False) -> _INPUT:
    flags = (KEYEVENTF_EXTENDEDKEY if vk in EXTENDED_VKS else 0) | (KEYEVENTF_KEYUP if up else 0)
    place = ctypes.windll.user32.MapVirtualKeyW(vk, 0)  # on the keyboard: many games read only that
    return _INPUT(type=INPUT_KEYBOARD, union=_INPUT_UNION(ki=_KEYBDINPUT(wVk=vk, wScan=place, dwFlags=flags)))


def key_codes(keys: list[str]) -> list[int]:
    """Windows key codes for names such as ctrl, enter or s."""
    codes = [_resolve_vk(k) for k in keys]
    if not codes or None in codes:
        unknown = keys[codes.index(None)] if codes else ""
        raise ValueError(f"There is no key called {unknown!r}.")
    return codes


def fast_hotkey(keys: list[str]) -> dict[str, Any]:
    """Real key presses, all released again."""
    try:
        codes = key_codes(keys)
    except ValueError as exc:
        return {"ok": False, "error": str(exc)}
    try:
        _send_inputs([_key(vk) for vk in codes])
        time.sleep(TAP_S)
    finally:
        _send_inputs([_key(vk, up=True) for vk in reversed(codes)])
    return {"ok": True, "keys": keys}


def fast_tap(vk: int) -> None:
    """One real key by its number, down and up."""
    _send_inputs([_key(vk), _key(vk, up=True)])


def fast_key(vk: int, up: bool = False) -> None:
    """One real key by its number, only down or only up."""
    _send_inputs([_key(vk, up)])


def fast_type_text(text: str, press_enter: bool = False) -> dict[str, Any]:
    """Real typing of any character, in one piece, so the person's own letters stay out of it."""
    events: list[_INPUT] = []
    for ch in text.replace("\r\n", "\n").replace("\r", "\n") + "\n" * press_enter:
        if ch in "\n\t":
            vk = 0x0D if ch == "\n" else 0x09
            events += [_key(vk), _key(vk, up=True)]
            continue
        units = ch.encode("utf-16-le")
        for i in range(0, len(units), 2):
            code = int.from_bytes(units[i : i + 2], "little")
            for flags in (KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP):
                stroke = _KEYBDINPUT(wScan=code, dwFlags=flags)
                events.append(_INPUT(type=INPUT_KEYBOARD, union=_INPUT_UNION(ki=stroke)))
    for i in range(0, len(events), 4000):  # Windows refuses endless lists
        _send_inputs(events[i : i + 4000])
    return {"ok": True, "chars": len(text), "press_enter": press_enter}
