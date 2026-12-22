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
from collections.abc import Callable, Sequence
from dataclasses import dataclass

import numpy as np

LEAST = 6  # cells of a colour that make a thing. Fewer are the edge of something else
DRAWN_S = 0.15  # how long a thing may take until all of it is there
MANY = 60  # patches to look at in one picture, so that a page full of specks stays quick
OTHER_COLOR = 45  # of 255, on average, is no longer a trick of the light
FAR = 90  # of 255, and a colour is not one that an AI has only guessed a little wrong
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


def color_mask(rgb: tuple[int, int, int], tolerance: int = 26) -> Callable[[np.ndarray, int], np.ndarray]:
    """True for each pixel that is near enough. It looks at whole bytes at once, so it is quick."""
    want = np.array((*rgb[::-1], 0), np.int16)
    room = np.array((tolerance - 1,) * 3 + (255,), np.int16)
    least, most = np.clip(want - room, 0, 255), np.clip(want + room, 0, 255)
    limits: dict[tuple[int, ...], tuple[np.ndarray, np.ndarray]] = {}

    def where(px: np.ndarray, step: int) -> np.ndarray:
        part = px.view(np.uint32)[::step, ::step, 0].copy().view(np.uint8)
        if part.shape not in limits:
            limits[part.shape] = tuple(
                np.tile(limit.astype(np.uint8), (part.shape[0], part.shape[1] // 4)) for limit in (least, most)
            )
        low, high = limits[part.shape]
        return ((part >= low) & (part <= high)).view(np.uint32) == 0x01010101

    return where


def color_finder(rgb: tuple[int, int, int], tolerance: int = 26) -> Finder:
    """The first patch of a colour that has not been clicked yet."""
    where = color_mask(rgb, tolerance)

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


def likeness(sample: np.ndarray) -> Callable[[np.ndarray], np.ndarray | None]:
    """How much every place in a picture looks like a small one, from -1 to 1, by normalized correlation."""
    gray = lambda px: px[..., :3].astype(np.float32) @ (0.114, 0.587, 0.299)  # noqa: E731
    want = gray(sample)
    want = want - want.mean()
    power, (h, w) = float((want**2).sum()), want.shape
    if power < 10 * h * w:
        raise ValueError("That area is one flat colour. React to the colour instead.")
    kernel: dict[tuple[int, int], np.ndarray] = {}

    def score(px: np.ndarray) -> np.ndarray | None:
        image = gray(px)
        shape = image.shape
        if shape[0] < h or shape[1] < w:
            return None
        if shape not in kernel:
            kernel[shape] = np.conj(np.fft.rfft2(want, shape))
        match = np.fft.irfft2(np.fft.rfft2(image) * kernel[shape], shape)
        sums = np.pad(image, ((1, 0), (1, 0))).cumsum(0).cumsum(1)
        squares = np.pad(image**2, ((1, 0), (1, 0))).astype(np.float64).cumsum(0).cumsum(1)

        def box(table: np.ndarray) -> np.ndarray:
            return table[h:, w:] - table[:-h, w:] - table[h:, :-w] + table[:-h, :-w]

        spread = np.maximum(box(squares) - box(sums) ** 2 / (h * w), 1.0)
        return match[: spread.shape[0], : spread.shape[1]] / np.sqrt(spread * power)

    return score


def same_colors(sample: np.ndarray) -> Callable[[np.ndarray, int, int], bool]:
    """Whether a place in a picture has the colours of a small one, too. likeness() only knows light and dark.

    What stands out in it and what is behind that are compared apart, so that a small red dot does
    not pass for a blue one, nor a green button with a white sign for a red one.
    """
    want = sample[..., :3].astype(np.int16)
    figure = (np.abs(want - np.median(want, axis=(0, 1))) > 30).any(axis=2)
    parts, (h, w) = [m for m in (figure, ~figure) if m.sum() > 8], want.shape[:2]

    def same(px: np.ndarray, x: int, y: int) -> bool:
        change = np.abs(px[y : y + h, x : x + w, :3] - want)
        return all(change[part].mean(axis=0).max() < OTHER_COLOR for part in parts)

    return same


def image_finder(sample: np.ndarray, threshold: float = 0.90) -> Finder:
    """The best match for a small picture that has not been clicked yet."""
    look, same, (h, w) = likeness(sample), same_colors(sample), sample.shape[:2]

    def best(px: np.ndarray, score: np.ndarray, left: int = 0, top: int = 0) -> Thing | None:
        for _ in range(100):  # more than one has the right shape and the wrong colour
            y, x = map(int, np.unravel_index(int(score.argmax()), score.shape))
            if score[y, x] < threshold:
                break
            if same(px, left + x, top + y):
                x, y = left + x, top + y
                return Thing(x, y, w, h, (x + w // 2, y + h // 2))
            score[max(y - h // 2, 0) : y + h // 2 + 1, max(x - w // 2, 0) : x + w // 2 + 1] = -1
        return None

    def find(px: np.ndarray, done: list[Thing]) -> tuple[Thing | None, list[Thing]]:
        if (score := look(px)) is None:
            return None, []
        still = []
        for thing in done:  # it may have moved by up to half its size
            top, left = max(thing.top - h // 2, 0), max(thing.left - w // 2, 0)
            around = score[top : thing.top + h // 2 + 1, left : thing.left + w // 2 + 1]
            if around.size and (there := best(px, around, left, top)):
                still.append(there)
                around[:] = -1
        return best(px, score), still

    return find


# --- everything at once ----------------------------------------------------------------------


@dataclass(slots=True)
class Patch:
    """A connected part of a picture that has one colour. All in pixels."""

    left: int
    top: int
    right: int
    bottom: int
    size: int  # how many pixels have the colour
    x: float  # its middle, by weight
    y: float


def patches(mask: np.ndarray, least: int = 1) -> list[Patch]:
    """The connected parts of a picture of true and false, the largest first.

    Each row is a few runs of true pixels. Runs that touch in the next row belong together, also
    across a corner. That is far less to go through than all pixels.
    """
    height, width = mask.shape
    line = width + 1  # all rows one after another, with something false between them
    flat = np.zeros(height * line + 1, bool)
    flat[1:].reshape(height, line)[:, :width] = mask
    changes = np.flatnonzero(flat[1:] != flat[:-1])
    if not len(changes):
        return []
    begin, end = changes[::2], changes[1::2]
    rows = begin // line
    starts, ends = begin - rows * line, end - rows * line
    first = np.searchsorted(end, begin + line, "left")
    count = np.maximum(np.searchsorted(begin, end + line, "right") - first, 0)
    above = np.repeat(np.arange(len(rows)), count)
    below = np.arange(len(above)) - np.repeat(np.cumsum(count) - count, count) + np.repeat(first, count)

    group = np.arange(len(rows))
    while len(above) and (group[above] != group[below]).any():
        a, b = group[above], group[below]
        low = np.minimum(a, b)
        np.minimum.at(group, a, low)
        np.minimum.at(group, b, low)
        while (group != (higher := group[group])).any():
            group = higher

    _, which = np.unique(group, return_inverse=True)
    many, long = int(which.max()) + 1, ends - starts
    size = np.bincount(which, long)
    x = np.bincount(which, long * (starts + ends - 1) / 2) / size
    y = np.bincount(which, long * rows) / size
    box = np.full((4, many), mask.size)  # the smallest of each, so right and bottom count backwards
    for side, values in enumerate((starts, rows, -ends, -rows - 1)):
        np.minimum.at(box[side], which, values)
    left, top, right, bottom = box[0], box[1], -box[2], -box[3]
    order = [i for i in np.argsort(-size, kind="stable") if size[i] >= least]
    return [
        Patch(int(left[i]), int(top[i]), int(right[i]), int(bottom[i]), int(size[i]), float(x[i]), float(y[i]))
        for i in order
    ]


def nearest_color(px: np.ndarray, rgb: tuple[int, int, int], least: int = 12) -> tuple[int, int, int] | None:
    """The exact colour in a picture that comes closest to this one, unless it is far from it.

    A colour that only a few pixels have is an edge between two others, and does not count.
    """
    packed = px[::2, ::2].copy().view(np.uint32)[..., 0] & 0xFFFFFF
    values, counts = np.unique(packed, return_counts=True)
    values = values[counts >= least]
    if not values.size:
        return None
    there = np.stack([values >> 16, values >> 8 & 255, values & 255], axis=1).astype(np.int32)
    away = np.abs(there - np.array(rgb, np.int32)).max(axis=1)
    best = int(away.argmin())
    return tuple(there[best].tolist()) if away[best] < FAR else None


def changed(pictures: Sequence[np.ndarray], more: int = 24) -> np.ndarray:
    """Where one picture was not like the next, at half their size."""
    small = [p[::2, ::2, :3].astype(np.int16) for p in pictures if p.shape == pictures[-1].shape]
    there = np.zeros(small[-1].shape[:2], bool)
    for before, after in zip(small, small[1:]):
        there |= np.abs(after - before).max(axis=2) > more
    return there


def made_of(px: np.ndarray, near: int = 16, least: int = 20) -> list[tuple[tuple[int, int, int], list[Patch]]]:
    """The main colours of a picture and the patches that have them. Each pixel counts for one of them only."""
    colors = [rgb for rgb, _ in main_colors(px)]
    if not colors:
        return []
    packed = px.view(np.uint32)[..., 0] & 0xFFFFFF
    values, which = np.unique(packed, return_inverse=True)
    there = np.stack([values >> 16, values >> 8 & 255, values & 255], axis=1).astype(np.int32)
    away = np.stack([np.abs(there - np.array(rgb, np.int32)).max(axis=1) for rgb in colors], axis=1)
    label = np.where(away.min(axis=1) <= near, away.argmin(axis=1), -1)[which].reshape(packed.shape)
    return [(rgb, patches(label == i, least)) for i, rgb in enumerate(colors)]


def main_colors(px: np.ndarray, most: int = 12) -> list[tuple[tuple[int, int, int], float]]:
    """The colours that fill the most of a picture, exactly, each with its share."""
    packed = px.view(np.uint32)[..., 0] & 0xFFFFFF
    values, counts = np.unique(packed, return_counts=True)
    order = np.argsort(-counts)[:400]
    found: list[list] = []
    for value, count in zip(values[order].tolist(), counts[order].tolist()):
        rgb = value >> 16, value >> 8 & 255, value & 255
        for known in found:  # the edge of something, or a shade that nobody would tell apart
            if max(abs(a - b) for a, b in zip(rgb, known[0])) < 14:
                known[1] += count
                break
        else:
            if len(found) < 3 * most:
                found.append([rgb, count])
    shares = [(rgb, count / packed.size) for rgb, count in found if count >= max(24, packed.size // 5000)]
    return sorted(shares, key=lambda c: -c[1])[:most]
