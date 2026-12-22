# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Prints a window into memory, for what Windows does not record.

Many versions of Windows record only windows that have a button in the taskbar. A dialog such as
"Save as" has none, and older versions also leave out the menus and lists that a window has open.
Any window can be asked to print itself, though. That takes some milliseconds instead of none. It
also works while other windows cover it, and nothing but this window can get into the picture.
"""

from __future__ import annotations

import ctypes as C
from ctypes import wintypes

import numpy as np
from PIL import Image

from .win_control import Area, frame_of, menus_of, outline_of

_WITH_GPU_CONTENT = 2  # otherwise the picture of a browser stays empty

_user32, _gdi32 = C.WinDLL("user32"), C.WinDLL("gdi32")
_shcore = C.WinDLL("shcore")


class _Header(C.Structure):
    _fields_ = [
        ("size", wintypes.DWORD), ("width", wintypes.LONG), ("height", wintypes.LONG),
        ("planes", wintypes.WORD), ("bits", wintypes.WORD), ("compression", wintypes.DWORD),
        ("bytes", wintypes.DWORD), ("x_density", wintypes.LONG), ("y_density", wintypes.LONG),
        ("colors", wintypes.DWORD), ("important", wintypes.DWORD),
    ]  # fmt: skip


for _call, _takes, _gives in (
    (_user32.PrintWindow, [wintypes.HWND, wintypes.HDC, wintypes.UINT], wintypes.BOOL),
    (_user32.IsHungAppWindow, [wintypes.HWND], wintypes.BOOL),
    (_user32.GetDpiForWindow, [wintypes.HWND], wintypes.UINT),
    (_user32.MonitorFromWindow, [wintypes.HWND, wintypes.DWORD], wintypes.HMONITOR),
    (_shcore.GetDpiForMonitor, [wintypes.HMONITOR, C.c_int, *[C.POINTER(wintypes.UINT)] * 2], C.c_long),
    (_gdi32.CreateCompatibleDC, [wintypes.HDC], wintypes.HDC),
    (_gdi32.CreateDIBSection, [wintypes.HDC, C.c_void_p, wintypes.UINT, C.c_void_p, wintypes.HANDLE,
     wintypes.DWORD], wintypes.HBITMAP),
    (_gdi32.SelectObject, [wintypes.HDC, wintypes.HGDIOBJ], wintypes.HGDIOBJ),
    (_gdi32.DeleteObject, [wintypes.HGDIOBJ], wintypes.BOOL),
    (_gdi32.DeleteDC, [wintypes.HDC], wintypes.BOOL),
):  # fmt: skip
    _call.argtypes, _call.restype = _takes, _gives


def _enlarged(window: int) -> float:
    """How much Windows enlarges it. A program that knows nothing of scaling prints itself small."""
    nearest, effective, across, down = 2, 0, wintypes.UINT(), wintypes.UINT()
    monitor = _user32.MonitorFromWindow(window, nearest)
    _shcore.GetDpiForMonitor(monitor, effective, C.byref(across), C.byref(down))
    return (across.value or 96) / (_user32.GetDpiForWindow(window) or 96)


def _printed(window: int) -> tuple[np.ndarray, Area] | None:
    """What can be seen of a window, as blue, green, red and a spare byte, and where that is."""
    left, top, right, bottom = outline_of(window)
    width, height = right - left, bottom - top
    if min(width, height) <= 0 or _user32.IsHungAppWindow(window):
        return None
    page, points = _gdi32.CreateCompatibleDC(None), C.c_void_p()
    header = _Header(C.sizeof(_Header), width, -height, 1, 32)
    paper = _gdi32.CreateDIBSection(page, C.byref(header), 0, C.byref(points), None, 0)
    try:
        if not paper:
            return None
        before = _gdi32.SelectObject(page, paper)
        done = _user32.PrintWindow(window, page, _WITH_GPU_CONTENT)
        _gdi32.GdiFlush()
        pixels = np.frombuffer(C.string_at(points, width * height * 4), np.uint8)
        _gdi32.SelectObject(page, before)
    finally:
        _gdi32.DeleteObject(paper)
        _gdi32.DeleteDC(page)
    pixels = pixels.reshape(height, width, 4)
    if not done or not pixels[..., :3].any():
        return None  # it has not drawn anything yet, or does not want to be seen
    if (scale := _enlarged(window)) != 1:
        small = pixels[: round(height / scale), : round(width / scale)]
        image = Image.frombytes("RGBA", small.shape[1::-1], small.tobytes())
        pixels = np.asarray(image.resize((width, height), Image.Resampling.BILINEAR))
    x0, y0, x1, y1 = seen = frame_of(window)  # without the invisible border around it
    return pixels[y0 - top : y1 - top, x0 - left : x1 - left].copy(), seen


def print_parts(window: int, picture: np.ndarray, where: Area) -> int:
    """Lay the menus and lists that a window has open over its picture. Says how many."""
    count = 0
    for part in menus_of(window):
        if not (printed := _printed(part)):
            continue
        pixels, (left, top, right, bottom) = printed
        x0, y0 = max(left, where[0]), max(top, where[1])
        x1, y1 = min(right, where[2]), min(bottom, where[3])
        if x0 < x1 and y0 < y1:
            place = np.s_[y0 - where[1] : y1 - where[1], x0 - where[0] : x1 - where[0]]
            picture[place] = pixels[y0 - top : y1 - top, x0 - left : x1 - left]
            count += 1
    return count


def print_window(window: int) -> np.ndarray | None:
    """A window with its open menus and lists, or nothing when there is nothing to see."""
    if not (printed := _printed(window)):
        return None
    pixels, where = printed
    print_parts(window, pixels, where)
    pixels[..., 3] = 255
    return pixels
