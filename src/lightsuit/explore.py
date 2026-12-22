# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""What moves when: how to get to know something that nobody has explained.

Whoever sees a game for the first time presses each key once and watches what happens. An AI that
sees a picture now and then cannot do that well. So this compares pictures for it. What counts is
what a thing does otherwise than just before the key, because much of a game moves by itself.

The pictures that are compared for this have every second pixel only.
"""

from __future__ import annotations

import time
from collections import Counter
from collections.abc import Callable, Iterable, Sequence
from dataclasses import dataclass, field
from typing import Any

import numpy as np

from .finders import Patch, made_of, patches
from .vision import Item

SHADE = 14  # colours that are closer than this have the same name
STILL = 2  # pixels of the half-size picture that a thing may seem to move while it stands
LEAST, THING = 60, 500  # of the AI's pixels. What is smaller than a thing can move, but it can also be a letter
MANY = 60  # things of one colour
THIN = 5  # what is not as wide and high as this is an edge or a frame
SHORT = 12  # what moves less than this may only have made room for a longer number
JUMP = 3  # times as far as the others: then one of them has gone and another one has come
STEPS, ROOM = 40, 200_000_000  # actions, and bytes for their pictures, up to which each one is told
TOGETHER = 3  # different actions without a rest in between
AROUND = 20, 240  # pixels above and beside what has changed, so that a number is read with its name
READ_S = 1.5  # for all that has been written meanwhile


@dataclass(slots=True, frozen=True)
class Moved:
    color: str
    size: tuple[int, int]
    by: tuple[int, int]
    was: Patch
    now: Patch

    @property
    def far(self) -> int:
        return max(map(abs, self.by))


class Watcher:
    """Tells pictures of one window apart by the things in them, not by their pixels."""

    def __init__(self, scale: float) -> None:
        """scale: how many pixels of the window are one in the AI's picture."""
        self._size = 2 / scale
        self._names: list[tuple[int, ...]] = []
        self._restless: set[str] = set()  # colours of what comes, goes or moves by itself

    def rest(self, before: np.ndarray, after: np.ndarray) -> list[Moved]:
        """What moves although nobody does anything."""
        moved, gone, new = self._between(before, after)
        self._restless |= {thing.color for thing in moved} | {color for color, _ in (*gone, *new)}
        slowest = {color: min(t.far for t in moved if t.color == color) for color in {t.color for t in moved}}
        return [t for t in moved if t.far <= JUMP * slowest[t.color] + 6]

    def effect(
        self, pictures: Sequence[np.ndarray], quiet: float, during: float
    ) -> tuple[list[Moved], list[tuple[str, Patch]], list[tuple[str, Patch]]]:
        """What moves otherwise than just before, what is gone, and what is new.

        The pictures are from before a quiet moment, from its end, and from the end of the action.
        """
        usual: dict[str, list[tuple[float, float]]] = {}
        for t in self.rest(*pictures[:2]):
            usual.setdefault(t.color, []).append((t.by[0] * during / quiet, t.by[1] * during / quiet))
        moved, gone, new = self._between(*pictures[1:])

        def goes_on(t: Moved) -> bool:
            """As fast and in the same direction as before. Or so far that it must be another one."""
            ways = usual.get(t.color, [])
            if ways and t.far > JUMP * max(abs(side) for way in ways for side in way) + 6:
                return True
            return any(max(abs(t.by[0] - x), abs(t.by[1] - y)) <= 4 + 0.35 * max(abs(x), abs(y)) for x, y in ways)

        calm = [[(c, p) for c, p in there if c not in self._restless] for there in (gone, new)]
        return self._large([t for t in moved if not goes_on(t)], *calm)

    def apart(
        self, before: np.ndarray, after: np.ndarray
    ) -> tuple[list[Moved], list[tuple[str, Patch]], list[tuple[str, Patch]]]:
        """What has moved, what is gone, and what is new."""
        return self._large(*self._between(before, after))

    def _large(self, moved: list[Moved], *others: list[tuple[str, Patch]]) -> tuple:
        """Without letters, and without the eyes of a figure, which go where it goes."""
        large = [t for t in moved if t.size[0] * t.size[1] >= THING]
        return large or moved, *(
            [
                (color, p) for color, p in there
                if p.size * self._size**2 >= THING
                and 4 * p.size > (p.right - p.left) * (p.bottom - p.top)  # and no frame around something
            ]
            for there in others
        )  # fmt: skip

    def doubtful(self, moved: Iterable[Moved]) -> bool:
        """What moves by itself, too, or only a little, may have done this by chance."""
        return any(thing.color in self._restless or thing.far < SHORT for thing in moved)

    def _between(self, before: np.ndarray, after: np.ndarray) -> tuple[list[Moved], list, list]:
        was, now = self._things(before), self._things(after)
        moved, gone, new = [], [], []
        for name in dict.fromkeys((*was, *now)):
            old, there = was.get(name, []), now.get(name, [])
            for near in (0, STILL):
                old, there = _without(old, there, near), _without(there, old, near)
            pairs = sorted(
                ((abs(p.left - q.left) + abs(p.top - q.top), i, j)
                 for i, p in enumerate(old) for j, q in enumerate(there) if _same_size(p, q)),
            )  # fmt: skip
            taken: tuple[set[int], set[int]] = set(), set()
            for _, i, j in pairs:
                if i in taken[0] or j in taken[1]:
                    continue
                taken[0].add(i)
                taken[1].add(j)
                p, q = old[i], there[j]
                by = round((q.left - p.left) * self._size), round((q.top - p.top) * self._size)
                moved.append(Moved(name, self.size(p), by, p, q))
            gone += [(name, p) for i, p in enumerate(old) if i not in taken[0]]
            new += [(name, q) for j, q in enumerate(there) if j not in taken[1]]
        return moved, gone, new

    def size(self, p: Patch) -> tuple[int, int]:
        """Of a thing, in the AI's pixels."""
        return round((p.right - p.left) * self._size), round((p.bottom - p.top) * self._size)

    def _things(self, px: np.ndarray) -> dict[str, list[Patch]]:
        """By colour, without what is a letter, and without what the things stand on."""
        px, found = np.ascontiguousarray(px), {}
        for rgb, there in made_of(px, least=max(round(LEAST / self._size**2), 1)):
            name = next((n for n in self._names if max(abs(a - b) for a, b in zip(n, rgb)) < SHADE), None)
            if name is None:
                self._names.append(name := rgb)
            there = [
                p for p in there
                if p.right - p.left < px.shape[1] / 2 and 8 * p.size < px.shape[0] * px.shape[1]
                and min(p.right - p.left, p.bottom - p.top) * self._size >= THIN
            ]  # fmt: skip
            found.setdefault("#%02x%02x%02x" % tuple(name), []).extend(there[:MANY])
        return found


def _without(some: list[Patch], others: list[Patch], near: int) -> list[Patch]:
    """Those that have no other one in the same place."""
    if not near:  # most things on a screen stand still, and there can be many
        there = {(q.left, q.top, q.right, q.bottom) for q in others}
        return [p for p in some if (p.left, p.top, p.right, p.bottom) not in there]
    return [
        p for p in some
        if not any(
            max(abs(p.left - q.left), abs(p.top - q.top), abs(p.right - q.right), abs(p.bottom - q.bottom)) <= near
            for q in others
        )
    ]  # fmt: skip


def _same_size(p: Patch, q: Patch) -> bool:
    return all(
        abs(a - b) <= 1 + 0.06 * max(a, b)
        for a, b in ((p.right - p.left, q.right - q.left), (p.bottom - p.top, q.bottom - q.top))
    )


def in_both(once: Iterable[Moved], again: Iterable[Moved]) -> list[Moved]:
    """What has moved the same way two times."""
    def alike(a: Moved, b: Moved) -> bool:
        return a.color == b.color and all(abs(p - q) <= 6 + 0.35 * a.far for p, q in zip(a.by, b.by))

    again = list(again)
    return [thing for thing in once if any(alike(thing, other) for other in again)]


def what_moved(
    moved: Iterable[Moved], seconds: float = 0.0, place: Callable[[float, float], tuple[float, float]] | None = None,
    most: int = 3,
) -> str:  # fmt: skip
    """Such as "#16202e 118x23 went left by 96 to 302,842". With seconds, how far it goes in one second.

    place turns a place in the picture into one that the AI knows.
    """
    groups: list[list[Moved]] = []
    for thing in moved:
        for group in groups:
            if max(abs(a - b) for a, b in zip(thing.by, group[0].by)) <= 4:
                group.append(thing)
                break
        else:
            groups.append([thing])
    texts = []
    for group in sorted(groups, key=lambda g: -len(g))[:most]:
        names = list(dict.fromkeys(f"{t.color} {t.size[0]}x{t.size[1]}" for t in group))[:3]
        more = f" and {len(group) - len(names)} more" if len(group) > len(names) else ""
        x, y = (side / (seconds or 1) for side in group[0].by)
        ways = [
            f"{way} {'' if seconds else 'by '}{abs(side):.0f}"
            for side, way in ((x, "right" if x > 0 else "left"), (y, "down" if y > 0 else "up"))
            if side and abs(side) >= max(abs(x), abs(y)) / 8
        ]
        verb = "went" if not seconds else "goes" if len(group) == 1 else "go"
        where = " to {:.0f},{:.0f}".format(*place(group[0].now.x, group[0].now.y)) if place and len(group) == 1 else ""
        texts.append(f"{', '.join(names)}{more} {verb} {' and '.join(ways)}{' a second' if seconds else where}")
    return "; ".join(texts)


def what_changed(
    watch: Watcher, moved: list[Moved], gone: list[tuple[str, Patch]], new: list[tuple[str, Patch]],
    place: Callable[[float, float], tuple[float, float]],
) -> str:  # fmt: skip
    """All of it in one line. place turns a place in the half-size picture into one that the AI knows."""
    told = [what_moved(moved, place=place)] if moved else []
    told += ["{} {}x{} is gone".format(color, *watch.size(p)) for color, p in gone[:2]]
    told += ["{} {}x{} is new at {:.0f},{:.0f}".format(color, *watch.size(p), *place(p.x, p.y)) for color, p in new[:2]]
    return "; ".join(told)


@dataclass(slots=True)
class _Step:
    before: np.ndarray
    image: np.ndarray | None  # the same with all pixels, until it is known what has changed
    after: np.ndarray | None = None
    names: list[list] = field(default_factory=list)  # each with how often it was done in a row
    changed: tuple[np.ndarray, np.ndarray] | None = None  # that part, before and after, with all pixels
    corner: tuple[int, int] = (0, 0)  # where it begins in the area


class Steps:
    """What each of a few actions did.

    An AI that sends a row of keys sees only how it ends, and believes that all the others did
    what it had in mind. So this compares how it looked before each of them, and how it looked when
    all had come to rest again.
    """

    def __init__(self, area: tuple[int, int, int, int] = (0, 0, 1 << 15, 1 << 15)) -> None:
        """area: the part of the pictures that counts, or all of them."""
        self._area, self._all = area, []
        self._count = self._bytes = 0
        self._last: tuple[Any, Any] = None, None  # a picture, and what is kept of it

    def __bool__(self) -> bool:
        return bool(self._all)

    @property
    def waiting(self) -> bool:
        """Whether nobody has seen yet what the last one did."""
        return bool(self._all) and self._all[-1].after is None

    def add(self, name: str, before: np.ndarray) -> None:
        self._count += 1
        if self._count > STEPS or self._bytes > ROOM:  # that is a reflex, and nobody wants to read all of it
            self._give_up()
            return
        if not self.waiting:
            self._all.append(_Step(self._keep(before), before))
        names = self._all[-1].names
        if names and names[-1][0] == name:
            names[-1][1] += 1
        else:
            names.append([name, 1])

    def rest(self, after: np.ndarray) -> None:
        if not self.waiting:
            return
        step = self._all[-1]
        if step.image.shape != after.shape:  # another window, or one that has another size now
            self._give_up()
            return
        image, step.image, step.after = step.image, None, self._keep(after)
        left, top, right, bottom = self._area
        old, new = (np.ascontiguousarray(i[top:bottom, left:right]) for i in (image, after))
        differs = (old.view(np.uint32) != new.view(np.uint32))[..., 0]
        rows, columns = (np.flatnonzero(differs.any(axis)) for axis in (1, 0))
        if len(rows):
            where = tuple(np.s_[max(s[0] - near, 0) : s[-1] + near] for s, near in zip((rows, columns), AROUND))
            step.changed, step.corner = (old[where].copy(), new[where].copy()), (where[1].start, where[0].start)
            self._bytes += 2 * step.changed[0].nbytes

    def _give_up(self) -> None:
        self._all, self._count, self._last = [], STEPS, (None, None)

    def _keep(self, image: np.ndarray) -> np.ndarray:
        if image is not self._last[0]:
            left, top, right, bottom = self._area
            self._last = image, image[top:bottom:2, left:right:2].copy()
            self._bytes += self._last[1].nbytes
        return self._last[1]

    def tell(
        self, watch: Watcher, words: Callable[..., str], read: Callable[[np.ndarray], list[Item]]
    ) -> list[str]:
        """A line for each of them. words says what has moved, what is gone, and what is new."""
        if any(len(step.names) > TOGETHER for step in self._all):
            return []
        done, says, start = [], [], time.perf_counter()
        for step in self._all:
            if step.after is not None:
                names = ", ".join(name if n == 1 else f"{name} {n} times" for name, n in step.names)
                moved, gone, new = watch.apart(step.before, step.after) if step.changed else ([], [], [])
                done.append((names, moved, gone, new))
                late = time.perf_counter() - start > READ_S
                things = [*(t.was for t in moved), *(t.now for t in moved), *(p for _, p in (*gone, *new))]
                says.append("" if late or not step.changed else _news(step, things, read))

        def way(t: Moved) -> tuple:
            return t.color, *(int(side > 2) - int(side < -2) for side in t.by)

        often, by = Counter(), {}
        for names, moved, gone, new in done:
            for what in {way(t) for t in moved} | {("gone", c) for c, _ in gone} | {("new", c) for c, _ in new}:
                often[what] += 1
                by.setdefault(what, set()).add(names)
        usual = {what for what, n in often.items() if len(by[what]) > 1 and 4 * n >= 3 * len(done)}
        lines: list[list] = []
        for step, news, (names, moved, gone, new) in zip(self._all, says, done):
            text = words(
                watch, [t for t in moved if way(t) not in usual],
                [g for g in gone if ("gone", g[0]) not in usual], [n for n in new if ("new", n[0]) not in usual],
            )  # fmt: skip
            text = (text or ("nothing moved" if step.changed else "no change")) + news
            if lines and lines[-1][:2] == [names, text]:
                lines[-1][2] += 1
            else:
                lines.append([names, text, 1])
        return [f"{names}: {text}{f', {n} times' if n > 1 else ''}." for names, text, n in lines]


def _news(step: _Step, things: Iterable[Patch], read: Callable[[np.ndarray], list[Item]]) -> str:
    """What is written there that was not there before, such as a new number of points.

    What the things did that have moved is known already, so it does not count here.
    """
    before, after = step.changed
    differs = (before != after).any(-1)
    x, y = step.corner
    for p in things:  # one that lies above or left of this part is nowhere in it
        rows = slice(max(2 * p.top - y - 3, 0), max(2 * p.bottom - y + 3, 0))
        differs[rows, max(2 * p.left - x - 3, 0) : max(2 * p.right - x + 3, 0)] = False
    if not differs.any():
        return ""
    known, items = {i.text for i in read(before)}, read(after)
    new: dict[str, None] = {}
    same: dict[str, None] = {}
    for p in patches(differs, 4)[:MANY]:
        beside = [  # a name stands before what it names, so it can be twice as far away as one behind it
            (max(2 * (i.left - p.right), p.left - i.left - i.width, 0), n) for n, i in enumerate(items)
            if p.top < i.top + i.height and p.bottom > i.top
        ]  # fmt: skip
        gap, n = min(beside, default=(0, None))
        if n is not None and gap <= 6 * items[n].height:
            text = items[n].text
            (same if text in known else new)[f"“{text[:60]}”"] = None
    more = f" and {len(new) - 3} more" if len(new) > 3 else ""
    told = f"; it now says {', '.join([*new][:3])}{more}" if new else ""
    if same and not more:  # such as three hearts beside it, which no reader knows, and one of them is empty now
        told += f"; {', '.join([*same][:3])} look{'s' * (len(same) == 1)} different"
    return told
