# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Fast, quiet native Windows window management (skips Lightsuit HUD & cloaked UWP shells)."""

from __future__ import annotations

import ctypes
import os
import re
import time
from collections.abc import Container
from ctypes import wintypes
from pathlib import Path
from typing import Any

from .app_launcher import TERMINAL

SW_SHOWMAXIMIZED = 3
SW_SHOWNOACTIVATE = 4
SW_MINIMIZE = 6
SW_RESTORE = 9
WM_CLOSE = 0x0010

GW_HWNDNEXT, GW_HWNDPREV, GW_OWNER = 2, 3, 4
GA_ROOT, GA_ROOTOWNER = 2, 3
GWL_STYLE, GWL_EXSTYLE = -16, -20
WS_CAPTION = 0x00C00000
WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_EX_TOOLWINDOW, WS_EX_LAYERED = 0x8, 0x20, 0x80, 0x80000
ON_TOP, NOT_ON_TOP = -1, -2  # in place of a window to go behind: always in front, or not
DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_CLOAKED = 9, 14
PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
ASFW_ANY = 0xFFFFFFFF

Area = tuple[int, int, int, int]  # left, top, right, bottom

_NOBODY_THERE, _FULL_SCREEN = 1, {2, 3, 4}  # the latter: an app, a game, a presentation
_CONSOLES = {"ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS", "VirtualConsoleClass"}
_SHELL = {  # the desktop, the taskbar and the Start menu: places to click, not windows to work in
    "Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "NotifyIconOverflowWindow",
    "TopLevelWindowForOverflowXamlIsland", "XamlExplorerHostIslandWindow",
    "Windows.UI.Core.CoreWindow",
}  # fmt: skip
_STARTERS = {"explorer.exe", "svchost.exe", "services.exe", "winlogon.exe", "sihost.exe"}
_OURS = {"Lightsuit", "Lightsuit Canvas"}
_NOTHING_TO_CLICK = re.compile(r"tooltip|shadow", re.I)
_WITHOUT_OWNER = {"#32768", "ComboLBox"}  # menus and lists that may not say whose they are

_user32 = ctypes.WinDLL("user32", use_last_error=True)  # its own copy, for these types
_dwmapi = ctypes.WinDLL("dwmapi")
for _name, _takes, _gives in (
    ("WindowFromPoint", [wintypes.POINT], wintypes.HWND),
    ("GetAncestor", [wintypes.HWND, wintypes.UINT], wintypes.HWND),
    ("GetWindow", [wintypes.HWND, wintypes.UINT], wintypes.HWND),
    ("GetTopWindow", [wintypes.HWND], wintypes.HWND),
    ("FindWindowExW", [wintypes.HWND, wintypes.HWND, wintypes.LPCWSTR, wintypes.LPCWSTR], wintypes.HWND),
    ("GetForegroundWindow", [], wintypes.HWND),
    ("GetWindowRect", [wintypes.HWND, ctypes.POINTER(wintypes.RECT)], wintypes.BOOL),
    ("IsWindow", [wintypes.HWND], wintypes.BOOL),
    ("IsIconic", [wintypes.HWND], wintypes.BOOL),
    ("IsZoomed", [wintypes.HWND], wintypes.BOOL),
    ("IsWindowVisible", [wintypes.HWND], wintypes.BOOL),
    ("IsWindowEnabled", [wintypes.HWND], wintypes.BOOL),
    ("ShowWindow", [wintypes.HWND, ctypes.c_int], wintypes.BOOL),
    ("SetWindowPos", [wintypes.HWND, wintypes.HWND, *[ctypes.c_int] * 4, wintypes.UINT],
     wintypes.BOOL),
    ("GetWindowPlacement", [wintypes.HWND, ctypes.c_void_p], wintypes.BOOL),
    ("SetWindowPlacement", [wintypes.HWND, ctypes.c_void_p], wintypes.BOOL),
    ("FindWindowW", [wintypes.LPCWSTR, wintypes.LPCWSTR], wintypes.HWND),
    ("SetPropW", [wintypes.HWND, wintypes.LPCWSTR, ctypes.c_void_p], wintypes.BOOL),
    ("GetPropW", [wintypes.HWND, wintypes.LPCWSTR], ctypes.c_void_p),
    ("RemovePropW", [wintypes.HWND, wintypes.LPCWSTR], ctypes.c_void_p),
    ("GetWindowLongW", [wintypes.HWND, ctypes.c_int], wintypes.LONG),
    ("GetWindowTextW", [wintypes.HWND, wintypes.LPWSTR, ctypes.c_int], ctypes.c_int),
    ("GetClassNameW", [wintypes.HWND, wintypes.LPWSTR, ctypes.c_int], ctypes.c_int),
    ("GetLayeredWindowAttributes",
     [wintypes.HWND, ctypes.c_void_p, ctypes.POINTER(wintypes.BYTE), ctypes.POINTER(wintypes.DWORD)],
     wintypes.BOOL),
    ("GetWindowThreadProcessId",
     [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)], wintypes.DWORD),
):  # fmt: skip
    _call = getattr(_user32, _name)
    _call.argtypes, _call.restype = _takes, _gives
_dwmapi.DwmGetWindowAttribute.argtypes = [
    wintypes.HWND, wintypes.DWORD, ctypes.c_void_p, wintypes.DWORD
]  # fmt: skip


def _skip_title(title: str) -> bool:
    low = title.strip().lower()
    if not low:
        return True
    if low in {
        "program manager",
        "windows input experience",
        "default ime",
        "msctfime ui",
        "windows shell experience host",
        "search",
        "start",
    }:
        return True
    return False


def _is_cloaked(hwnd: int) -> bool:
    try:
        cloaked = wintypes.DWORD(0)
        hr = ctypes.windll.dwmapi.DwmGetWindowAttribute(
            wintypes.HWND(hwnd),
            wintypes.DWORD(DWMWA_CLOAKED),
            ctypes.byref(cloaked),
            ctypes.sizeof(cloaked),
        )
        return hr == 0 and cloaked.value != 0
    except Exception:
        return False


def _get_process_stem(hwnd: int) -> str:
    try:
        user32 = ctypes.windll.user32
        kernel32 = ctypes.windll.kernel32
        pid = wintypes.DWORD(0)
        user32.GetWindowThreadProcessId(wintypes.HWND(hwnd), ctypes.byref(pid))
        if not pid.value:
            return ""
        handle = kernel32.OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION, False, pid.value
        )
        if not handle:
            return ""
        try:
            buf_len = wintypes.DWORD(512)
            buf = ctypes.create_unicode_buffer(buf_len.value)
            if kernel32.QueryFullProcessImageNameW(
                handle, 0, buf, ctypes.byref(buf_len)
            ):
                return Path(buf.value).stem.lower()
        finally:
            kernel32.CloseHandle(handle)
    except Exception:
        pass
    return ""


def raise_window(hwnd: int) -> None:
    """Reliably raise a window to foreground even when called from a background helper process."""
    user32 = ctypes.windll.user32
    kernel32 = ctypes.windll.kernel32
    target_h = wintypes.HWND(hwnd)
    if user32.IsIconic(target_h):
        user32.ShowWindow(target_h, SW_RESTORE)
    fg = user32.GetForegroundWindow()
    if fg == hwnd:
        return

    try:
        user32.AllowSetForegroundWindow(ASFW_ANY)
    except Exception:
        pass

    cur_tid = kernel32.GetCurrentThreadId()
    fg_tid = user32.GetWindowThreadProcessId(wintypes.HWND(fg), None) if fg else 0
    tgt_tid = user32.GetWindowThreadProcessId(target_h, None)

    attached_fg = False
    attached_tgt = False
    try:
        if fg_tid and fg_tid != cur_tid:
            attached_fg = bool(user32.AttachThreadInput(cur_tid, fg_tid, True))
        if tgt_tid and tgt_tid != cur_tid and tgt_tid != fg_tid:
            attached_tgt = bool(user32.AttachThreadInput(cur_tid, tgt_tid, True))
        user32.BringWindowToTop(target_h)
        user32.SetForegroundWindow(target_h)
    except Exception:
        pass
    finally:
        if attached_tgt:
            user32.AttachThreadInput(cur_tid, tgt_tid, False)
        if attached_fg:
            user32.AttachThreadInput(cur_tid, fg_tid, False)


def show_window(window: int, behind: int = 0) -> None:
    """Bring a minimized window back. With behind, it stays behind that one and out of the way."""
    _user32.ShowWindow(window, SW_SHOWNOACTIVATE if behind else SW_RESTORE)
    if behind:
        same_place_same_size_not_active = 0x1 | 0x2 | 0x10
        _user32.SetWindowPos(window, behind, 0, 0, 0, 0, same_place_same_size_not_active)


def list_top_windows() -> list[dict[str, Any]]:
    """The open windows of all apps, front to back, without their dialogs."""
    front, found = front_window(), []
    for window in open_windows():
        minimized = bool(_user32.IsIconic(window))
        left, top, right, bottom = outline_of(window)
        tiny = not minimized and (right - left < 60 or bottom - top < 40)
        tool = _user32.GetWindowLongW(window, GWL_EXSTYLE) & WS_EX_TOOLWINDOW
        if tiny or tool or _user32.GetWindow(window, GW_OWNER):
            continue
        found.append(
            {
                "hwnd": window,
                "title": title_of(window),
                "app": _get_process_stem(window),
                "focused": window == front,
                "minimized": minimized,
                "maximized": bool(_user32.IsZoomed(window)),
                "rect": {"x": left, "y": top, "w": right - left, "h": bottom - top},
            }
        )
    return found


def title_of(window: int) -> str:
    text = ctypes.create_unicode_buffer(300)
    _user32.GetWindowTextW(window, text, 300)
    return text.value.strip()


def class_of(window: int) -> str:
    text = ctypes.create_unicode_buffer(100)
    _user32.GetClassNameW(window, text, 100)
    return text.value


def is_ours(window: int) -> bool:
    """Lightsuit's own bar and drawings. An AI must never be able to press Allow."""
    return title_of(window) in _OURS and class_of(window).startswith("Qt")


def program_of(window: int) -> int:
    pid = wintypes.DWORD(0)
    _user32.GetWindowThreadProcessId(window, ctypes.byref(pid))
    return pid.value


class _Process(ctypes.Structure):
    _fields_ = [
        ("size", wintypes.DWORD), ("_1", wintypes.DWORD), ("id", wintypes.DWORD),
        ("_2", ctypes.c_size_t), ("_3", wintypes.DWORD * 2), ("parent", wintypes.DWORD),
        ("_4", wintypes.LONG), ("_5", wintypes.DWORD), ("name", wintypes.WCHAR * 260),
    ]  # fmt: skip


def family_of(process: int) -> frozenset[int]:
    """A process, the one that started it, and so on up to the app that the person sees."""
    kernel32, all_processes = ctypes.WinDLL("kernel32"), 2
    kernel32.CreateToolhelp32Snapshot.restype = wintypes.HANDLE
    snapshot = wintypes.HANDLE(kernel32.CreateToolhelp32Snapshot(all_processes, 0))
    one, parents = _Process(size=ctypes.sizeof(_Process)), {}
    more = kernel32.Process32FirstW(snapshot, ctypes.byref(one))
    while more:
        parents[one.id] = one.parent, one.name.lower()
        more = kernel32.Process32NextW(snapshot, ctypes.byref(one))
    kernel32.CloseHandle(snapshot)
    family: set[int] = set()
    while process in parents and process not in family and parents[process][1] not in _STARTERS:
        family.add(process)
        process = parents[process][0]
    return frozenset(family)


def main_window(window: int | None) -> int:
    """The window that holds a control."""
    return (window and _user32.GetAncestor(window, GA_ROOT)) or window or 0


def root_window(window: int | None) -> int:
    """The window that a dialog or a menu was opened from, however many are in between."""
    return (window and _user32.GetAncestor(window, GA_ROOTOWNER)) or window or 0


def front_window() -> int:
    return main_window(_user32.GetForegroundWindow())


def front_app() -> int:
    """The window in front, seen past Lightsuit's own bar."""
    front = own_window(front_window())
    return front if front and not is_ours(front) else next(iter(open_windows()), 0)


def dialog_of(window: int, now: list[int], new: list[int]) -> int:
    """The dialog that a window has just opened, or the one it is waiting for."""
    root, waits = root_window(window), not _user32.IsWindowEnabled(window)
    mine = [w for w in (now if waits else new) if w != window and root_window(w) == root]
    return next((w for w in mine if _user32.IsWindowEnabled(w)), 0)


def outline_of(window: int) -> Area:
    """The whole window, with the invisible border where it can be made larger."""
    r = wintypes.RECT()
    _user32.GetWindowRect(window, ctypes.byref(r))
    return r.left, r.top, r.right, r.bottom


def frame_of(window: int) -> Area:
    """Left, top, right and bottom of what can be seen of it, without its invisible border."""
    r = wintypes.RECT()
    if _dwmapi.DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS, ctypes.byref(r), 16):
        return outline_of(window)
    return r.left, r.top, r.right, r.bottom


def app_inside(window: int) -> int:
    """The app in a window that Windows itself frames, such as Settings. It moves in late."""
    return _user32.FindWindowExW(window, None, "Windows.UI.Core.CoreWindow", None) or 0


def why_unseen(window: int) -> str:
    """Why there is no picture of a window right now, or nothing."""
    if not _user32.IsWindow(window) or not (
        _user32.IsWindowVisible(window) or _user32.IsIconic(window)
    ):
        return "was closed"
    if _user32.IsIconic(window):
        return "is minimized"
    return "is on another desktop" if _is_cloaked(window) else ""


def stands_alone(window: int) -> bool:
    """Whether it is a window or a dialog of its own, and not a menu, a list or a tip."""
    if _user32.GetWindowLongW(window, GWL_STYLE) & WS_CAPTION == WS_CAPTION:
        return True
    # Some apps draw their title bar themselves. Those are in the taskbar all the same.
    in_taskbar = not _user32.GetWindowLongW(window, GWL_EXSTYLE) & WS_EX_TOOLWINDOW
    return in_taskbar and not _user32.GetWindow(window, GW_OWNER) and bool(title_of(window))


def own_window(window: int) -> int:
    """The window that a menu or a list belongs to. Any other window is its own."""
    return window if not window or stands_alone(window) else root_window(window)


def is_shell(window: int) -> bool:
    """The desktop, the taskbar or the Start menu."""
    return class_of(window) in _SHELL


def is_terminal(window: int, by_title: bool = False) -> bool:
    """Whether what is typed there can run as a command. A title only hints at it."""
    if not window or class_of(window) in _CONSOLES:
        return True
    title = title_of(window)
    return bool(
        title in {"Run", "Executar"}
        or TERMINAL.search(_get_process_stem(window))
        or (by_title and TERMINAL.search(title))
    )


def _takes_clicks(window: int) -> bool:
    return (
        bool(_user32.IsWindowVisible(window))
        and not _user32.IsIconic(window)
        and not _user32.GetWindowLongW(window, GWL_EXSTYLE) & WS_EX_TRANSPARENT
        and not _is_cloaked(window)
        and not is_ours(window)
    )


def _shows(window: int, x: float, y: float) -> bool:
    """Whether a click at this place could be meant for this window. Others may cover it."""
    return holds(outline_of(window), x, y) and _takes_clicks(window)


def _hit(x: float, y: float) -> int:
    """The window that a click at this place on the screen lands in."""
    return main_window(_user32.WindowFromPoint(wintypes.POINT(int(x), int(y))))


def window_at(x: float, y: float) -> int:
    """The window that shows at a place on the screen, seen past Lightsuit's own bar."""
    window = _hit(x, y)
    if window and _takes_clicks(window):
        return window
    return next((window for window, area in showing() if holds(area, x, y)), 0)


def part_at(window: int, x: float, y: float) -> int:
    """The window itself, or the menu, list or dialog it has open at that place."""
    program, part, above = program_of(window), window, window
    while above := _user32.GetWindow(above, GW_HWNDPREV):
        if program_of(above) != program or not _shows(above, x, y):
            continue
        if stands_alone(above) and root_window(above) != root_window(window):
            continue  # the same app, but a window the person may be working in
        if not _NOTHING_TO_CLICK.search(class_of(above)):
            part = above
    return part


def menus_of(window: int) -> list[int]:
    """The menus and lists that a window has open, back to front."""
    program, root, found, above = program_of(window), root_window(window), [], window
    while above := _user32.GetWindow(above, GW_HWNDPREV):
        if (
            program_of(above) == program and _takes_clicks(above) and not stands_alone(above)
            and (root_window(above) == root or class_of(above) in _WITHOUT_OWNER)
            and not _NOTHING_TO_CLICK.search(class_of(above))
        ):  # fmt: skip
            found.append(above)
    return found


def is_visible_at(window: int, x: float, y: float) -> bool:
    """Whether the person can see that place of the window."""
    return on_screen(x, y) and window_at(x, y) in (window, part_at(window, x, y))


def holds(area: Area, x: float, y: float) -> bool:
    return area[0] <= x < area[2] and area[1] <= y < area[3]


def showing() -> list[tuple[int, Area]]:
    """The windows that a picture of the screen shows, front to back, and where each one is."""
    found, window = [], _user32.GetTopWindow(None)
    while window:
        if _takes_clicks(window):
            left, top, right, bottom = area = frame_of(window)
            spots = [
                (x, y)
                for x in (left + 3, (left + right) // 2, right - 4)
                for y in (top + 3, (top + bottom) // 2, bottom - 4)
                if not any(holds(other, x, y) for _, other in found)
            ]
            # Some programs lay an invisible window over everything. Clicks fall through it.
            if any(_hit(*spot) == window for spot in spots):
                found.append((window, area))
        window = _user32.GetWindow(window, GW_HWNDNEXT)
    return found


def is_open(window: int) -> bool:
    """Whether it is there and not minimized."""
    return bool(window) and not why_unseen(window)


def parts_of(window: int) -> list[int]:
    """The windows inside a window, such as the browser that some apps have in them."""
    found: list[int] = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def each(part, _):
        found.append(part)
        return True

    _user32.EnumChildWindows(wintypes.HWND(window), each, 0)
    return found


class _Monitor(ctypes.Structure):
    _fields_ = [
        ("size", wintypes.DWORD), ("all", wintypes.RECT), ("room", wintypes.RECT),
        ("flags", wintypes.DWORD),
    ]  # fmt: skip


def screens() -> list[tuple[Area, Area]]:
    """Each screen, and the room that the taskbar leaves on it."""
    found: list[tuple[Area, Area]] = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p, wintypes.LPARAM)
    def each(monitor, *_):
        m = _Monitor(size=ctypes.sizeof(_Monitor))
        _user32.GetMonitorInfoW(ctypes.c_void_p(monitor), ctypes.byref(m))
        a, b = m.all, m.room
        found.append(((a.left, a.top, a.right, a.bottom), (b.left, b.top, b.right, b.bottom)))
        return True

    _user32.EnumDisplayMonitors(None, None, each, 0)
    return found


def on_screen(x: float, y: float) -> bool:
    """Whether a place is on any screen at all. Windows can reach beyond their edges."""
    return any(holds(screen, x, y) for screen, _ in screens())


def _notices() -> int:
    """What Windows itself asks before it shows a notice to the person."""
    state = ctypes.c_int()
    ctypes.windll.shell32.SHQueryUserNotificationState(ctypes.byref(state))
    return state.value


def is_locked() -> bool:
    """Whether the computer is locked or shows its screen saver."""
    return _notices() == _NOBODY_THERE


def in_full_screen(but: Container[int] = ()) -> bool:
    """Whether the person plays, watches or presents something. "but" are programs to leave out."""
    front = root_window(front_window())
    if not front or program_of(front) in but or is_ours(front):
        return False
    left, top, right, bottom = frame_of(front)
    fills = any(
        left <= s[0] and top <= s[1] and right >= s[2] and bottom >= s[3] for s, _ in screens()
    )
    return fills and _notices() in _FULL_SCREEN


def _is_solid(window: int) -> bool:
    """Whether a window hides what is behind it, the way a browser judges that."""
    if not _user32.IsWindowVisible(window) or _user32.IsIconic(window) or _is_cloaked(window):
        return False
    style = _user32.GetWindowLongW(window, GWL_EXSTYLE)
    if style & WS_EX_TRANSPARENT or (style & WS_EX_TOOLWINDOW and not is_shell(window)):
        return False
    if style & WS_EX_LAYERED:
        alpha, flags, by_alpha, by_color = wintypes.BYTE(), wintypes.DWORD(), 2, 1
        known = _user32.GetLayeredWindowAttributes(
            window, None, ctypes.byref(alpha), ctypes.byref(flags)
        )
        if not known or flags.value & by_color:
            return False
        return not flags.value & by_alpha or alpha.value & 0xFF == 0xFF
    return True


def covers(window: int) -> list[tuple[int, Area]]:
    """The solid windows in front of a window, nearest first, and where they are."""
    found, above = [], window
    while above := _user32.GetWindow(above, GW_HWNDPREV):
        if _is_solid(above):
            found.append((above, frame_of(above)))
    return found


def nearest_cover(window: int) -> int:
    """The ordinary window right in front of this one, or 0."""
    on_top = lambda w: _user32.GetWindowLongW(w, GWL_EXSTYLE) & WS_EX_TOPMOST  # noqa: E731
    return next((w for w, _ in covers(window) if not on_top(w)), 0)


def uncovered(area: Area, screen: Area, solid: list[Area]) -> int:
    """How many pixels of an area show on a screen, with these solid areas in front of it."""
    left, top = max(area[0], screen[0]), max(area[1], screen[1])
    right, bottom = min(area[2], screen[2]), min(area[3], screen[3])
    parts = [(left, top, right, bottom)] if left < right and top < bottom else []
    for left, top, right, bottom in solid:
        rest = []
        for l, t, r, b in parts:  # noqa: E741
            x1, y1, x2, y2 = max(l, left), max(t, top), min(r, right), min(b, bottom)
            if x1 >= x2 or y1 >= y2:
                rest.append((l, t, r, b))
                continue
            around = (l, t, r, y1), (l, y2, r, b), (l, y1, x1, y2), (x2, y1, r, y2)
            rest += [a for a in around if a[0] < a[2] and a[1] < a[3]]
        parts = rest
    return sum((r - l) * (b - t) for l, t, r, b in parts)


def visible_share(window: int) -> float:
    """How much of a window the person can see, from 0 to 1."""
    area, solid = frame_of(window), [a for _, a in covers(window)]
    size = (area[2] - area[0]) * (area[3] - area[1])
    return sum(uncovered(area, screen, solid) for screen, _ in screens()) / max(size, 1)


def place_window(window: int, spot: tuple[int, int] | None, behind: int = 0) -> None:
    """Move a window and put it behind another one. It never becomes the active one by that."""
    same_size_not_active_not_waiting, same_place = 0x1 | 0x10 | 0x4000, 0x2
    flags = same_size_not_active_not_waiting | (0 if spot else same_place)
    _user32.SetWindowPos(window, behind or None, *(spot or (0, 0)), 0, 0, flags)
    end = time.monotonic() + 0.2  # an app that hangs must not hold up the rest
    while spot and outline_of(window)[:2] != spot and time.monotonic() < end:
        time.sleep(0.002)


class _Placement(ctypes.Structure):
    _fields_ = [
        ("size", wintypes.UINT), ("flags", wintypes.UINT), ("show", wintypes.UINT),
        ("small", wintypes.POINT), ("large", wintypes.POINT), ("normal", wintypes.RECT),
    ]  # fmt: skip


def _placement_of(window: int) -> _Placement:
    found = _Placement(size=ctypes.sizeof(_Placement))
    _user32.GetWindowPlacement(window, ctypes.byref(found))
    return found


def spot_of(window: int) -> tuple[int, int]:
    """The place of its upper left corner, also while it is minimized."""
    if not _user32.IsIconic(window):
        return outline_of(window)[:2]
    normal = _placement_of(window).normal
    return normal.left, normal.top


def move_minimized(window: int, dx: int, dy: int) -> None:
    """Change where a minimized window will be when it comes back."""
    found, will_fill_the_screen, still_minimized = _placement_of(window), 0x2, 7
    if found.flags & will_fill_the_screen:
        return
    r, found.show = found.normal, still_minimized
    r.left, r.top, r.right, r.bottom = r.left + dx, r.top + dy, r.right + dx, r.bottom + dy
    _user32.SetWindowPlacement(window, ctypes.byref(found))


def write_note(window: int, name: str, note: int) -> None:
    """Leave a number on a window. It stays there until the window closes. 0 takes it away."""
    if note:
        _user32.SetPropW(window, name, note)
    else:
        _user32.RemovePropW(window, name)


def note_on(window: int, name: str) -> int:
    return _user32.GetPropW(window, name) or 0


def taskbar() -> int:
    """The taskbar, as long as it stays in front of other windows."""
    bar = _user32.FindWindowW("Shell_TrayWnd", None) or 0
    return bar if bar and _user32.GetWindowLongW(bar, GWL_EXSTYLE) & WS_EX_TOPMOST else 0


def top_windows() -> list[int]:
    """Every window that is not inside another one, front to back, hidden ones too."""
    found, window = [], _user32.GetTopWindow(None)
    while window:
        found.append(window)
        window = _user32.GetWindow(window, GW_HWNDNEXT)
    return found


def open_windows() -> list[int]:
    """Every window that is open, dialogs included, front to back."""
    return [
        window for window in top_windows()
        if _user32.IsWindowVisible(window) and stands_alone(window) and not _is_cloaked(window)
        and not _skip_title(title_of(window)) and not is_ours(window)
    ]  # fmt: skip


def window_control(action: str, window_title: str | None = None) -> dict[str, Any]:
    """Perform an instant, quiet window action on the active non-Lightsuit app or a titled/process-matched window."""
    if os.name != "nt":
        return {"ok": False, "error": "Windows-only"}
    user32 = ctypes.windll.user32
    act = action.strip().lower()
    windows = list_top_windows()

    if act == "minimize_all":
        count = 0
        for w in windows:
            if not w["minimized"]:
                user32.ShowWindow(wintypes.HWND(w["hwnd"]), SW_MINIMIZE)
                count += 1
        return {"ok": True, "action": "minimize_all", "minimized_count": count}

    target = None
    if window_title:
        needle = window_title.strip().lower()
        matches = [
            w
            for w in windows
            if needle in w["title"].lower() or (w["app"] and needle in w["app"])
        ]
        if matches:
            if act in {"focus", "restore", "maximize"}:
                target = matches[0]
            else:
                target = next((w for w in matches if not w["minimized"]), matches[0])
    else:
        target = next((w for w in windows if w["focused"] and not w["minimized"]), None)
        if target is None:
            target = next((w for w in windows if not w["minimized"]), None)

    if target is None:
        return {
            "ok": False,
            "error": f"No matching window found (title={window_title!r}).",
        }

    if act != "minimize" and TERMINAL.search(target["app"] + " " + target["title"]):
        return {"ok": False, "denied": True}
    hwnd = int(target["hwnd"])
    hwnd_c = wintypes.HWND(hwnd)
    if act == "minimize":
        user32.ShowWindow(hwnd_c, SW_MINIMIZE)
    elif act == "maximize":
        user32.ShowWindow(hwnd_c, SW_SHOWMAXIMIZED)
        raise_window(hwnd)
    elif act == "restore":
        user32.ShowWindow(hwnd_c, SW_RESTORE)
        raise_window(hwnd)
    elif act == "focus":
        if target["minimized"]:
            user32.ShowWindow(hwnd_c, SW_RESTORE)
        raise_window(hwnd)
    elif act == "close":
        user32.PostMessageW(hwnd_c, WM_CLOSE, 0, 0)
    else:
        return {"ok": False, "error": f"Unknown window action: {action}"}

    return {
        "ok": True,
        "action": act,
        "window": target["title"],
        "app": target["app"],
        "rect": target["rect"],
    }
