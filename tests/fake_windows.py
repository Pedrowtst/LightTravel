# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""A made-up desktop. It answers the Windows functions that win_control calls, so the tests run
through the real window logic, and it draws pictures of the screen and of single windows."""

import itertools
import time
from dataclasses import dataclass, field
from unittest.mock import MagicMock, patch

import numpy as np

from lightsuit import win_control as W
from lightsuit.screen import Shot
from lightsuit.uia import Control
from lightsuit.window_screen import Unseen

WIDTH, HEIGHT = 640, 360
_frames = itertools.count(1)


@dataclass
class Window:
    id: int
    title: str
    area: tuple[int, int, int, int]
    program: int = 1
    owner: int = 0
    look: str = "window"  # or "menu", "own frame", "click-through", "ghost"
    kind: str = "App"
    app: str = "app"
    shade: int = 90
    enabled: bool = True
    minimized: bool = False
    on_top: bool = False  # of all windows that are not
    inside: str = ""  # what the window inside it is called
    notes: dict[str, int] = field(default_factory=dict)  # what Lightsuit has left on it
    controls: dict[str, tuple[int, int]] = field(default_factory=dict)  # by name, inside it

    def holds(self, x, y) -> bool:
        return W.holds(self.area, x, y) and not self.minimized


class Desktop:
    """Windows from front to back."""

    def __init__(self, test, *windows: Window) -> None:
        self.windows, self.front = list(windows), windows[0].id if windows else 0
        self.screens = [((0, 0, WIDTH, HEIGHT), (0, 0, WIDTH, HEIGHT - 20))]  # and the room on it
        self.is_closed_off = False  # an app that runs as administrator is in front
        for name, value in {
            "_user32": self, "_dwmapi": MagicMock(), "_is_cloaked": lambda w: False,
            "_get_process_stem": lambda w: self[w].app,
        }.items():  # fmt: skip
            patcher = patch.object(W, name, value)
            patcher.start()
            test.addCleanup(patcher.stop)
        W._dwmapi.DwmGetWindowAttribute.return_value = 1  # so the plain place counts

    def __getitem__(self, window) -> Window:
        return next((w for w in self.windows if w.id == window), Window(0, "", (0, 0, 0, 0), 0))

    def raise_(self, window) -> None:
        self.windows.sort(key=lambda w: (not w.on_top, w.id != window))
        self.front = window

    def open(self, window: Window) -> None:
        self.windows.insert(0, window)
        self.front = window.id

    def close(self, window) -> None:
        self.windows = [w for w in self.windows if w.id != window]
        self.front = self.windows[0].id if self.windows else 0

    # --- pictures

    def picture(self, *windows: Window, area=(0, 0, WIDTH, HEIGHT)) -> Shot:
        left, top, right, bottom = area
        px = np.full((bottom - top, right - left, 4), 20, np.uint8)
        for w in reversed(windows):
            x, y = w.area[0] - left, w.area[1] - top
            if w.minimized or w.look in {"click-through", "ghost"}:
                continue
            px[max(y, 0) : w.area[3] - top, max(x, 0) : w.area[2] - left] = w.shade
            for n, (cx, cy) in enumerate(w.controls.values()):
                px[y + cy - 6 : y + cy + 6, x + cx - 14 : x + cx + 14] = 150 + 7 * n
        return Shot(px.tobytes(), right - left, bottom - top, left, top, next(_frames), time.monotonic())

    def screen(self) -> Shot:
        return self.picture(*self.windows)

    def controls(self, window) -> list[Control]:
        left, top, _, _ = self[window].area
        return [
            Control("button", name, left + x - 14, top + y - 6, left + x + 14, top + y + 6)
            for name, (x, y) in self[window].controls.items()
        ]

    # --- what win_control asks Windows

    def GetTopWindow(self, _):
        return self.windows[0].id if self.windows else None

    def GetWindow(self, window, which):
        if which == W.GW_OWNER:
            return self[window].owner or None
        ids = [w.id for w in self.windows]
        at = ids.index(window) + (1 if which == W.GW_HWNDNEXT else -1)
        return ids[at] if 0 <= at < len(ids) else None

    def GetAncestor(self, window, which):
        while which == W.GA_ROOTOWNER and self[window].owner:
            window = self[window].owner
        return window

    def WindowFromPoint(self, p):
        solid = (w for w in self.windows if w.look not in {"click-through", "ghost"})
        return next((w.id for w in solid if w.holds(p.x, p.y)), None)

    def GetForegroundWindow(self):
        return self.front

    def SetForegroundWindow(self, window):
        if not self.is_closed_off:
            self.raise_(window)
        return not self.is_closed_off

    def ShowWindow(self, window, how):
        self[window].minimized = how == W.SW_MINIMIZE

    def GetWindowRect(self, window, rect):
        r = rect._obj
        r.left, r.top, r.right, r.bottom = self[window].area

    def IsWindow(self, window):
        return bool(self[window].id)

    IsWindowVisible = IsWindow

    def IsIconic(self, window):
        return self[window].minimized

    def IsZoomed(self, window):
        return False

    def IsWindowEnabled(self, window):
        return self[window].enabled

    def GetWindowLongW(self, window, which):
        look, on_top = self[window].look, W.WS_EX_TOPMOST * self[window].on_top
        if which == W.GWL_STYLE:
            return W.WS_CAPTION if look == "window" else 0
        kinds = {"click-through": W.WS_EX_TRANSPARENT, "menu": W.WS_EX_TOOLWINDOW}
        return kinds.get(look, 0) | on_top

    def SetWindowPos(self, window, behind, x, y, _width, _height, flags):
        w, same_place = self[window], 0x2
        if not flags & same_place:
            w.area = (x, y, x + w.area[2] - w.area[0], y + w.area[3] - w.area[1])
        self.windows.remove(w)
        if behind in (W.ON_TOP, W.NOT_ON_TOP):
            w.on_top = behind == W.ON_TOP
        at = 0 if w.on_top else sum(other.on_top for other in self.windows)
        if behind and behind > 0:
            at = self.windows.index(self[behind]) + 1
            w.on_top &= self[behind].on_top
        self.windows.insert(at, w)

    def SetPropW(self, window, name, note):
        self[window].notes[name] = note

    def GetPropW(self, window, name):
        return self[window].notes.get(name)

    def RemovePropW(self, window, name):
        self[window].notes.pop(name, None)

    def FindWindowW(self, kind, _title):
        return next((w.id for w in self.windows if w.kind == kind), None)

    def GetWindowPlacement(self, window, placement):
        r = placement._obj.normal
        r.left, r.top, r.right, r.bottom = self[window].area

    def SetWindowPlacement(self, window, placement):
        r = placement._obj.normal
        self[window].area = r.left, r.top, r.right, r.bottom

    def EnumChildWindows(self, window, each, _data):
        if self[window.value].inside:
            each(-window.value, 0)

    def EnumDisplayMonitors(self, _context, _clip, each, _data):
        for number in range(1, len(self.screens) + 1):
            each(number, None, None, 0)

    def GetMonitorInfoW(self, monitor, info):
        for r, area in zip((info._obj.all, info._obj.room), self.screens[monitor.value - 1]):
            r.left, r.top, r.right, r.bottom = area

    def GetWindowTextW(self, window, text, _size):
        text.value = self[window].title

    def GetClassNameW(self, window, text, _size):
        inside = window > 1 << 40  # a negative number, the way a handle holds it
        text.value = self[(1 << 64) - window].inside if inside else self[window].kind

    def GetWindowThreadProcessId(self, window, process):
        process._obj.value = self[window].program


class WindowPicture:
    """Stands in for WindowScreen."""

    desktop: Desktop

    def __init__(self, window: int) -> None:
        self.window = window

    def grab(self) -> Shot:
        if why := W.why_unseen(self.window):
            raise Unseen(f"“{self.window}” {why}.")
        w = self.desktop[self.window]
        # Its open menus are in the picture, too.
        menus = [m for m in self.desktop.windows if m.look == "menu" and m.program == w.program]
        return self.desktop.picture(*menus, w, area=w.area)

    def watch(self, area, seen) -> tuple[bytes, float, int] | None:
        left, top, right, bottom = area
        px = self.grab().array()[top:bottom, left:right].tobytes()
        return None if hash(px) == seen else (px, time.perf_counter(), hash(px))

    def wake(self, action) -> bool:
        return action()

    def close(self) -> None: ...
