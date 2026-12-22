# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Finds a colour or a small picture in a window, many times a second.

A finder gets the newest picture and the things that were clicked before. It says what to click
next, and what of the old is still there. So everything gets one click, even when it moves, when
several things are in sight, when the next one appears before the last one has gone, and when a
program draws one thing in two halves.
"""

from __future__ import annotations

import math
import time
from collections.abc import Callable
from dataclasses import dataclass

import numpy as np

LEAST = 6  # cells of a colour that make a thing. Fewer are the edge of something else
DRAWN_S = 0.15  # how long a thing may take until all of it is there
MANY = 60  # patches to look at in one picture, so that a page full of specks stays quick
GAP, GAP_IN_WORDS = 10, 32  # pixels between two parts of one thing: a pause sign, or a line of text


@dataclass(slots=True, eq=False)
class Thing:
    left: int
    top: int
    width: int
    height: int
    spot: tuple[int, int] = (0, 0)  # where to click it
    clicked: float = 0.0  # when, in seconds of time.perf_counter()
    belongs_to: Thing | None = None  # what this turned out to be the rest of
    cells: np.ndarray | None = None  # where it had its colour in the last picture
    whole: bool = True  # False from the moment when most of it has gone

    def move(self, to: Thing) -> None:
        self.left, self.top, self.width, self.height = to.left, to.top, to.width, to.height
        self.cells, self.whole = None, True

    def replaced_by(self, there: np.ndarray) -> bool:
        """Whether what shows in its place now is something else, or this has jumped.

        What only covers it or undraws it adds no colour, and a button that turns into an outline
        or into plain words is not solid any more.
        """
        last, self.cells = self.cells, there.copy()
        if last is None or last.shape != there.shape:
            return False
        kept = np.count_nonzero(there & last)
        if kept > 0.6 * np.count_nonzero(last):
            return False
        self.whole = False
        rows, columns = np.flatnonzero(there.any(axis=1)), np.flatnonzero(there.any(axis=0))
        box = there[rows[0] : rows[-1] + 1, columns[0] : columns[-1] + 1]
        return bool(np.count_nonzero(there) - kept >= LEAST and box.mean() > 0.5)


Finder = Callable[[np.ndarray, list[Thing]], tuple[Thing | None, list[Thing]]]
Cells = tuple[int, int, int, int]  # the first row and the one after the last, the same for columns


def color_finder(rgb: tuple[int, int, int], tolerance: int = 26) -> Finder:
    """The first patch of a colour that has not been clicked yet."""
    want = np.array((*rgb[::-1], 0), np.int16)
    room = np.array((tolerance - 1,) * 3 + (255,), np.int16)
    least, most = np.clip(want - room, 0, 255), np.clip(want + room, 0, 255)
    limits: dict[tuple[int, ...], tuple[np.ndarray, np.ndarray]] = {}

    def where(px: np.ndarray, step: int) -> np.ndarray:
        """True for each pixel that is near enough. Whole bytes at once, so it is quick."""
        part = px.view(np.uint32)[::step, ::step, 0].copy().view(np.uint8)
        if part.shape not in limits:
            limits[part.shape] = tuple(
                np.tile(limit.astype(np.uint8), (part.shape[0], part.shape[1] // 4)) for limit in (least, most)
            )
        low, high = limits[part.shape]
        return ((part >= low) & (part <= high)).view(np.uint32) == 0x01010101

    def find(px: np.ndarray, done: list[Thing]) -> tuple[Thing | None, list[Thing]]:
        step = 2 if px.shape[0] * px.shape[1] < 1_000_000 else 3
        near, still, rests, now = where(px, step), [], [], time.perf_counter()
        gone: list[Thing] = []  # or perhaps only further on
        found = None
        for thing in done:
            if thing.belongs_to and thing.belongs_to not in still:
                continue  # that has gone, and this has not, so it is a thing of its own
            top, left = thing.top // step, thing.left // step
            ends = top + math.ceil(thing.height / step), left + math.ceil(thing.width / step)
            part = near[top : ends[0], left : ends[1]]
            if not part.any():
                continue
            if thing.replaced_by(part):
                gone.append(thing)
            else:
                rows, columns = np.flatnonzero(part.any(axis=1)), np.flatnonzero(part.any(axis=0))
                rests.append((top + rows[0], top + rows[-1] + 1, left + columns[0], left + columns[-1] + 1))
                still.append(thing)
                part[:] = False
        for _ in range(MANY):
            if (patch := _patch(near, step)) is None:
                break
            top, bottom, left, right = patch
            cells = near[top:bottom, left:right].copy()
            ys, xs = np.nonzero(cells)
            near[top:bottom, left:right] = False
            if len(ys) < LEAST:
                continue
            new = _thing(patch, step)
            new.cells = cells
            if old := next((thing for thing in gone if _moved(thing, new)), None):
                old.move(new)
                gone.remove(old)
                still.append(old)
                rests.append(patch)
                continue
            for n, (old, rest) in enumerate(zip(still, rests)):
                whole = min(top, rest[0]), max(bottom, rest[1]), min(left, rest[2]), max(right, rest[3])
                if _moved(old, moved := _thing(whole, step)):
                    old.move(moved)
                    rests[n] = whole
                    break
                beside = top <= rest[1] and bottom >= rest[0] and left <= rest[3] and right >= rest[2]
                if beside and old.whole and now - old.clicked < DRAWN_S:
                    new.belongs_to, new.clicked = old.belongs_to or old, old.clicked
                    still.append(new)
                    rests.append(patch)
                    break
            else:
                if not found:
                    # On the thing itself, even when it is a ring or has words in its middle.
                    n = int(((ys - (bottom - top - 1) / 2) ** 2 + (xs - (right - left - 1) / 2) ** 2).argmin())
                    new.spot = int(left + xs[n]) * step, int(top + ys[n]) * step
                    found = new
                if not gone:
                    break
        return found, still

    return find


def _thing(cells: Cells, step: int) -> Thing:
    top, bottom, left, right = (int(n) * step for n in cells)
    return Thing(left, top, right - left, bottom - top)


def _patch(cells: np.ndarray, step: int) -> Cells | None:
    """The first patch in a picture of true and false.

    Small gaps belong to it. They can be wider when the patch is mostly empty, as words are, so a
    link stays one thing while two balloons next to each other are two.
    """
    first = int(cells.argmax())
    top, left = divmod(first, cells.shape[1])
    if not cells[top, left]:
        return None
    bottom, right = top + 1, left + 1
    while True:
        solid = cells[top:bottom, left:right].mean() > 0.5
        most = (GAP if solid else GAP_IN_WORDS) // step
        sides = _reach(cells[top:bottom].any(axis=0), left, min(3 * (bottom - top) // 2, most))
        across = cells[:, sides[0] : sides[1]].any(axis=1)
        ends = _reach(across, top, min(3 * (sides[1] - sides[0]) // 2, GAP // step))
        larger = min(top, ends[0]), max(bottom, ends[1]), min(left, sides[0]), max(right, sides[1])
        if larger == (top, bottom, left, right):
            return larger
        top, bottom, left, right = larger  # it only grows, so this comes to an end


def _reach(line: np.ndarray, start: int, gap: int) -> tuple[int, int]:
    """How far a row of true and false goes on around a true place, across small gaps."""
    there = np.flatnonzero(line)
    cuts, at = np.flatnonzero(np.diff(there) > gap + 1), int(np.searchsorted(there, start))
    first, last = cuts[cuts < at], cuts[cuts >= at]
    return (
        int(there[first[-1] + 1 if len(first) else 0]),
        int(there[last[0] if len(last) else -1]) + 1,
    )


def _moved(old: Thing, new: Thing) -> bool:
    """Whether this is the old thing, a little further on."""
    if not (0.6 < new.width / old.width < 1.5 and 0.6 < new.height / old.height < 1.5):
        return False
    across = min(old.left + old.width, new.left + new.width) - max(old.left, new.left)
    down = min(old.top + old.height, new.top + new.height) - max(old.top, new.top)
    return min(across, down) > 0 and across * down > 0.4 * new.width * new.height


def image_finder(sample: np.ndarray, threshold: float = 0.90) -> Finder:
    """The best match for a small picture that has not been clicked yet, by normalized correlation."""
    gray = lambda px: px[..., :3].astype(np.float32) @ (0.114, 0.587, 0.299)  # noqa: E731
    want = gray(sample)
    want = want - want.mean()
    power, (h, w) = float((want**2).sum()), want.shape
    if power < 10 * h * w:
        raise ValueError("That area is one flat colour. React to the colour instead.")
    kernel: dict[tuple[int, int], np.ndarray] = {}

    def best(score: np.ndarray, left: int = 0, top: int = 0) -> Thing | None:
        y, x = np.unravel_index(int(score.argmax()), score.shape)
        if score[y, x] < threshold:
            return None
        x, y = left + int(x), top + int(y)
        return Thing(x, y, w, h, (x + w // 2, y + h // 2))

    def find(px: np.ndarray, done: list[Thing]) -> tuple[Thing | None, list[Thing]]:
        image = gray(px)
        if image.shape[0] < h or image.shape[1] < w:
            return None, []
        shape = image.shape
        if shape not in kernel:
            kernel[shape] = np.conj(np.fft.rfft2(want, shape))
        score = np.fft.irfft2(np.fft.rfft2(image) * kernel[shape], shape)
        sums = np.pad(image, ((1, 0), (1, 0))).cumsum(0).cumsum(1)
        squares = np.pad(image**2, ((1, 0), (1, 0))).astype(np.float64).cumsum(0).cumsum(1)

        def box(table):
            return table[h:, w:] - table[:-h, w:] - table[h:, :-w] + table[:-h, :-w]

        spread = np.maximum(box(squares) - box(sums) ** 2 / (h * w), 1.0)
        score = score[: spread.shape[0], : spread.shape[1]] / np.sqrt(spread * power)
        still = []
        for thing in done:  # it may have moved by up to half its size
            top, left = max(thing.top - h // 2, 0), max(thing.left - w // 2, 0)
            around = score[top : thing.top + h // 2 + 1, left : thing.left + w // 2 + 1]
            if around.size and (there := best(around, left, top)):
                still.append(there)
                around[:] = -1
        return best(score), still

    return find
