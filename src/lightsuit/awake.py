# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Keeps the window an AI works in awake while the person's own windows cover it.

A browser puts a page to sleep once nobody can see any of it: it stops drawing, and clicks can get
lost. So do the many apps that are built like one. Such a window steps aside to a corner of the
screen, where a dot of it still shows, and goes back to its place as soon as it can. The person's
own windows are never touched.
"""

from __future__ import annotations

import re
import threading
import time
from collections.abc import Callable
from dataclasses import dataclass

from .win_control import (
    NOT_ON_TOP,
    ON_TOP,
    Area,
    class_of,
    covers,
    frame_of,
    front_window,
    in_full_screen,
    is_open,
    move_minimized,
    nearest_cover,
    note_on,
    outline_of,
    parts_of,
    place_window,
    program_of,
    screens,
    spot_of,
    taskbar,
    title_of,
    top_windows,
    uncovered,
    visible_share,
    why_unseen,
    write_note,
)
from .window_screen import Unseen

DOT = 2  # pixels of the window that stay on the screen, across and down
_BROWSER = re.compile(r"Chrome_|Mozilla")  # what the windows of browsers and their kin are called
_NOTE = "Lightsuit place"  # kept on the window itself, for when Lightsuit ends without a goodbye
_HALF = 1 << 20  # places left of the main screen or above it are negative


class Asleep(Unseen):
    """The page sleeps, and this is no moment to wake it."""

    hint = ""


@dataclass(slots=True)
class _Moved:
    place: tuple[int, int]  # where its outline was
    area: Area  # what could be seen of it there
    behind: int  # the ordinary window that was right in front of it, if any
    there: tuple[int, int] = (0, 0)  # where it is now


class Awake:
    """Works from any thread. changed() is called after a window has moved."""

    def __init__(self, changed: Callable[[], None] = lambda: None) -> None:
        self.changed = changed
        self.home: frozenset[int] = frozenset()  # the AI's own app may fill the screen
        self._moved: dict[int, _Moved] = {}
        self._kinds: dict[tuple[int, int], bool] = {}
        self._lock = threading.RLock()
        self._keeper: threading.Thread | None = None

    def keep(self, window: int) -> bool:
        """Call this before looking at a window or clicking in it. True when it just woke up."""
        with self._lock:
            for other in self._moved.keys() - {window}:
                self.back(other)
            if not self._sleeps(window) or visible_share(window):
                return False
            if in_full_screen(self.home):
                raise Asleep(
                    f"“{title_of(window)}” sleeps while the person uses something in full "
                    "screen, such as a game or a film. Wait until they are done, or ask them."
                )
            self._step_aside(window)
        self.changed()
        return True

    def back(self, window: int = 0, front: bool = False) -> None:
        """Put one window back in its place, or all of them. With front, the person wants it."""
        with self._lock:
            for one in [window] if window else list(self._moved):
                if was := self._moved.pop(one, None):
                    _put_back(one, was.place, was.there, was.behind, front)

    def _sleeps(self, window: int) -> bool:
        key = window, program_of(window)
        if key not in self._kinds:
            names = map(class_of, (window, *parts_of(window)))
            self._kinds[key] = any(map(_BROWSER.match, names))
        return self._kinds[key]

    def _step_aside(self, window: int) -> None:
        was = self._moved.get(window)
        if was is None:
            x, y = outline_of(window)[:2]
            write_note(window, _NOTE, (x + _HALF) << 24 | (y + _HALF))
            was = self._moved[window] = _Moved((x, y), frame_of(window), nearest_cover(window))
        was.there, behind = _corner(window)
        place_window(window, was.there, ON_TOP)
        if behind != ON_TOP:
            place_window(window, None, behind)  # it stays in front of all ordinary windows
        if self._keeper is None:
            self._keeper = threading.Thread(target=self._watch, name="lightsuit-awake", daemon=True)
            self._keeper.start()

    def _watch(self) -> None:
        """Bring windows back as soon as the person wants them, or could see them in their place."""
        beat = 0
        while True:
            time.sleep(0.03)
            beat += 1
            with self._lock:
                before = len(self._moved)
                for window, was in list(self._moved.items()):
                    if front_window() == window or not is_open(window):
                        self.back(window, front=True)
                    elif beat % 8 == 0:
                        if in_full_screen(self.home) or self._would_show(window, was):
                            self.back(window)
                changed, over = len(self._moved) != before, not self._moved
                if over:
                    self._keeper = None
            if changed:
                self.changed()
            if over:
                return

    @staticmethod
    def _would_show(window: int, was: _Moved) -> bool:
        behind = _still_open(was.behind)
        solid = [a for w, a in covers(behind or window) if w != window]
        if behind:
            solid.append(frame_of(behind))
        return any(uncovered(was.area, screen, solid) for screen, _ in screens())


def rescue() -> None:
    """Put back what a Lightsuit that ended without a goodbye has left in a corner."""
    for window in top_windows():
        if note := note_on(window, _NOTE):
            place = (note >> 24) - _HALF, (note & 0xFFFFFF) - _HALF
            _put_back(window, place, spot_of(window), front_window())


def _still_open(behind: int) -> int:
    """The window that was right in front of ours, or the front one when that is gone."""
    return front_window() if behind and not is_open(behind) else behind


def _put_back(
    window: int, place: tuple[int, int], there: tuple[int, int], behind: int, front: bool = False
) -> None:
    why, now = why_unseen(window), spot_of(window)
    if why == "was closed":
        return
    place_window(window, None, NOT_ON_TOP)  # an ordinary window again, still in the corner
    if why == "is minimized":
        move_minimized(window, place[0] - there[0], place[1] - there[1])
    else:
        behind = 0 if front else _still_open(behind)
        # Somebody may have moved it in the meantime. Then it stays where they want it.
        place_window(window, place if now == there else None, 0 if behind == window else behind)
    write_note(window, _NOTE, 0)


def _corner(window: int) -> tuple[tuple[int, int], int]:
    """Where as little of a window as possible shows, but not nothing, and what to put it behind.

    The lower corners come first, because people throw their mouse into the upper ones, and the
    left one before the right one, because of the scroll bars there.
    """
    (x, y, *_), area = outline_of(window), frame_of(window)
    width, height = area[2] - area[0], area[3] - area[1]
    everywhere = sorted(screens(), key=lambda s: -uncovered(area, s[0], []))  # its own first
    for behind in filter(None, (taskbar(), ON_TOP)):
        solid, best = [], (0, 0, 0)
        if behind != ON_TOP:
            above = [a for w, a in covers(behind) if w != window]
            solid = [frame_of(behind), *above]
        for _, (left, top, right, bottom) in everywhere:
            for to_y in (bottom - DOT, top + DOT - height):
                for to_x in (left + DOT - width, right - DOT):
                    there = to_x, to_y, to_x + width, to_y + height
                    shows = sum(uncovered(there, screen, solid) for screen, _ in everywhere)
                    if shows and (not best[0] or shows < best[0]):
                        best = shows, to_x, to_y
        if best[0]:
            return (x + best[1] - area[0], y + best[2] - area[1]), behind
    return (x, y), ON_TOP  # no screen at all
