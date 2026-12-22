# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Spring motion for the glass. Springs keep their speed when a goal changes mid-way."""

from __future__ import annotations

import math

from .glass import Shape

AT_REST = 0.15  # close and slow enough to stop drawing


class Spring:
    __slots__ = ("x", "v", "goal", "response", "damping")

    def __init__(self, x: float, response: float = 0.34, damping: float = 0.86):
        self.x = self.goal = float(x)
        self.v = 0.0
        self.response, self.damping = response, damping

    def step(self, dt: float, rest: float) -> bool:
        """Advance exactly, whatever the frame rate. True while it is still moving."""
        d = self.x - self.goal
        if abs(d) < rest and abs(self.v) < rest * 12:
            self.x, self.v = self.goal, 0.0
            return False
        w, z = 2 * math.pi / self.response, min(self.damping, 0.999)
        wd = w * math.sqrt(1 - z * z)
        fade, c, s = math.exp(-z * w * dt), math.cos(wd * dt), math.sin(wd * dt)
        self.x = self.goal + fade * (d * c + (self.v + z * w * d) / wd * s)
        self.v = fade * (self.v * c - (w * w * d + z * w * self.v) / wd * s)
        return True


class Body:
    """One piece of glass whose place, size and material all move on springs."""

    PIXELS = ("x", "y", "w", "h", "radius", "depth", "frost")
    UNITS = ("opacity", "bright", "tint")

    def __init__(self, response: float = 0.34, damping: float = 0.86, **values):
        self.light = True  # whether its text should be dark
        base = dict(
            x=0, y=0, w=0, h=0, radius=400, depth=18, frost=6, opacity=0, bright=1, tint=1
        )  # fmt: skip
        self.springs = {
            k: Spring(v, response, damping) for k, v in (base | values).items()
        }

    def __getitem__(self, name: str) -> float:
        return self.springs[name].x

    def to(
        self, response: float | None = None, damping: float | None = None, **goals
    ) -> Body:
        for name, goal in goals.items():
            spring = self.springs[name]
            spring.goal = float(goal)
            spring.response = response or spring.response
            spring.damping = damping or spring.damping
        return self

    def jump(self, **values) -> Body:
        for name, value in values.items():
            spring = self.springs[name]
            spring.x = spring.goal = float(value)
            spring.v = 0.0
        return self

    def step(self, dt: float) -> bool:
        moving = False
        for name, spring in self.springs.items():
            moving |= spring.step(dt, AT_REST if name in self.PIXELS else 0.004)
        return moving

    @property
    def arrived(self) -> float:
        """How much of the place it is going to is covered already, 0 to 1."""
        covered = 1.0
        for middle, size in (("x", "w"), ("y", "h")):
            a, b, goal, side = self[middle], self[size], self.springs[middle].goal, self.springs[size].goal
            both = min(a + b / 2, goal + side / 2) - max(a - b / 2, goal - side / 2)
            covered *= max(0.0, min(1.0, both / max(side, 1.0)))
        return covered

    def shape(self, grow: float = 1.0, stretch: float = 0.0, angle: float = 0.0):
        """x and y are the centre."""
        w = max(self["w"], 1) * grow * (1 + stretch)
        h = max(self["h"], 1) * grow * (1 - 0.35 * stretch)
        return Shape(
            self["x"] - w / 2, self["y"] - h / 2, w, h, max(self["radius"], 0),
            min(max(self["opacity"], 0), 1), min(max(self["bright"], 0), 1),
            max(self["depth"], 1), min(max(self["tint"], 0), 1.5), max(self["frost"], 0),
            angle,
        )  # fmt: skip


class Callout:
    """A note beside the thing it is about, all of it made of the same light and glass.

    A spark leaves the helmet, opens into a ring of light around the thing, and a glass card
    condenses beside it. A thread of light keeps the two together.
    """

    SPARK = 11.0

    def __init__(self, scale: float) -> None:
        self.scale = k = scale
        self.ring = Body(0.30, 0.82, tint=0, frost=0, depth=10 * k)
        self.card = Body(0.36, 0.82, tint=1.35, frost=11, depth=16 * k, radius=20 * k)
        self._open: dict[str, float] | None = None  # where the card will be
        self._far = 1.0

    @property
    def gone(self) -> bool:
        return not self._open and all(
            b["opacity"] <= 0.01 and not b.springs["opacity"].goal for b in (self.ring, self.card)
        )

    def tone(self, light: bool) -> None:
        """Start light or dark, like the rest of the glass on this desktop."""
        for body in (self.ring, self.card):
            body.light = light
            body.jump(bright=light)

    def show(self, start, ring: dict | None, card: dict | None) -> None:
        """start: where the spark comes from. ring and card: their goals, in pixels."""
        k, r = self.scale, self.ring
        self._open = card
        if ring:
            if r["opacity"] < 0.05:
                side = self.SPARK * k
                r.jump(x=start[0], y=start[1], w=side, h=side, radius=side / 2, tint=1)
            self._far = max(math.hypot(ring["x"] - r["x"], ring["y"] - r["y"]), 1.0)
            r.to(0.30, 0.90, x=ring["x"], y=ring["y"]).to(0.1, 0.95, opacity=1)
            self._goal = ring
        elif card and self.card["opacity"] < 0.05:
            self.card.jump(x=card["x"], y=card["y"], w=26 * k, h=26 * k)

    def leave(self) -> None:
        self._open = None
        for body in (self.ring, self.card):
            body.to(0.2, 0.95, opacity=0)

    def step(self, dt: float) -> bool:
        r, c = self.ring, self.card
        near = True
        if r.springs["opacity"].goal:
            left = math.hypot(r.springs["x"].goal - r["x"], r.springs["y"].goal - r["y"])
            near = left < max(0.18 * self._far, 12 * self.scale)
            if near:
                size = {n: self._goal[n] for n in ("w", "h", "radius", "tint")}
                r.to(0.30, 0.76, **size)
        if self._open and near:
            if c["opacity"] < 0.05 and r.springs["opacity"].goal:
                side = 26 * self.scale
                c.jump(x=r["x"], y=r["y"], w=side, h=side)
            c.to(0.16, 0.95, opacity=1).to(0.36, 0.82, **self._open)
            self._open = None
        return r.step(dt) | c.step(dt) or bool(self._open)

    def shapes(self) -> list[Shape]:
        r, c, shapes = self.ring, self.card, []
        if r["opacity"] > 0.01:
            ring = r.shape()
            ring.glow = 1.0
            shapes.append(ring)
            if c["opacity"] > 0.01 and (thread := self._thread(ring, c.shape())):
                shapes.append(thread)
        if c["opacity"] > 0.01:
            shapes.append(c.shape())
        return shapes

    def _thread(self, ring: Shape, card: Shape) -> Shape | None:
        """The shortest calm line between them, from side to side and never from a corner."""
        k = self.scale

        def between(value, low, high):
            return max(low, min(high, value)) if low < high else (low + high) / 2

        beside = max(card.x - ring.x - ring.w, ring.x - card.x - card.w)
        under = max(card.y - ring.y - ring.h, ring.y - card.y - card.h)
        if max(beside, under) < 3 * k:
            return None
        round_ = min(ring.radius, ring.w / 2, ring.h / 2)
        if under >= 0.6 * beside:
            x = between(card.x + card.w / 2, ring.x + round_, ring.x + ring.w - round_)
            to = between(x, card.x + 24 * k, card.x + card.w - 24 * k)
            down = card.y > ring.y
            a = (x, ring.y + ring.h if down else ring.y)
            b = (to, card.y if down else card.y + card.h)
        else:
            y = between(card.y + card.h / 2, ring.y + round_, ring.y + ring.h - round_)
            to = between(y, card.y + 20 * k, card.y + card.h - 20 * k)
            right = card.x > ring.x
            a = (ring.x + ring.w if right else ring.x, y)
            b = (card.x if right else card.x + card.w, to)
        dx, dy = b[0] - a[0], b[1] - a[1]
        length, thick = math.hypot(dx, dy), 2.6 * k
        return Shape(
            (a[0] + b[0] - length) / 2, (a[1] + b[1] - thick) / 2, length, thick,
            opacity=min(ring.opacity, card.opacity), bright=ring.bright, depth=thick,
            frost=0, angle=math.atan2(dy, dx), glow=1.0,
        )  # fmt: skip


class Cursor:
    """The AI's pointer: the light from the helmet, which melts into what the moment needs.

    To click, a ring of glass grows from its tip and wraps the control. To type, it melts
    into a caret. To scroll, it becomes a bead that rolls with the page.
    """

    SIZE = 34.0
    SMALL = 13.0  # its size in the visor
    STREAK = 0.020, 420.0  # how long the eye keeps it, in seconds, and the most pixels of it
    TIP = 0.42 + 0.06  # from the middle of the arrow to its tip, as a share of its size

    def __init__(self, scale: float) -> None:
        self.scale = k = scale
        self.body = Body(0.17, 0.92, depth=9 * k, tint=0.9, frost=1.5, bright=0)
        self.form = Spring(1, 0.22, 0.9)  # 1 arrow, 0 the plain shape
        self.size = Spring(0, 0.22, 0.75)
        self.lean = Spring(0, 0.26, 0.55)
        self.dip = Spring(0, 0.17, 0.5)
        self.ring = Body(0.24, 0.78, tint=0, frost=0, depth=11 * k, bright=0.5)
        self.home = (0.0, 0.0)
        self.out = False
        self._wrap: tuple[float, ...] | None = None
        self._reach = 1.0
        self._press_in = 0.0

    @property
    def away(self) -> bool:
        """True while the light is out on the screen, so the visor has to be dark."""
        return self.out or self.body.springs["opacity"].goal > 0

    def _leave_home(self) -> None:
        if not self.out:
            self.out = True
            self.body.jump(x=self.home[0], y=self.home[1], opacity=1)
            self.size.x, self.size.goal = self.SMALL * self.scale, self.SIZE * self.scale

    def _go(self, x: float, y: float, glide: float = 0.12) -> None:
        self._leave_home()
        b = self.body
        self._reach = max(math.hypot(x - b["x"], y - b["y"]), 1.0)
        b.to(glide * 0.85, 0.95, x=x, y=y).to(0.1, 0.95, opacity=1)

    def aim(self, x: float, y: float, w: float = 0, h: float = 0, glide=0.12) -> None:
        """Glide to a control. With its size, glass wraps it on arrival."""
        self.unwrap()
        k = self.scale
        known = w > 2 and h > 2
        # Rest beside the middle of the control, so its label stays readable.
        aside = (min(w * 0.30, 30 * k), min(h * 0.22, 10 * k)) if known else (0, 0)
        self._go(x + aside[0], y + aside[1], glide)
        self.form.goal = 1.0
        pad = 7 * k
        self._wrap = (x, y, max(w + 2 * pad, 34 * k), max(h + 2 * pad, 30 * k)) if known else None

    def press(self) -> None:
        self.dip.v = 15.0

    def press_after(self, seconds: float) -> None:
        self._press_in = seconds

    def type_here(self, x: float | None = None, y: float | None = None) -> None:
        """Melt into a caret, where the text goes when that is known."""
        k = self.scale
        self.unwrap()
        self._go(self.body.springs["x"].goal if x is None else x,
                 self.body.springs["y"].goal if y is None else y)  # fmt: skip
        self.body.to(0.2, 0.9, w=6 * k, h=28 * k, radius=3 * k)
        self.form.goal = 0.0

    def roll(self, x: float, y: float, down: bool) -> None:
        """Become a bead that moves the way the page is pushed."""
        k = self.scale
        self.unwrap()
        self._go(x, y)
        self.body.to(0.2, 0.9, w=20 * k, h=30 * k, radius=10 * k)
        self.body.springs["y"].v += (900 if down else -900) * k
        self.form.goal = 0.0

    def unwrap(self) -> None:
        """The ring flows back into the arrow's tip."""
        self._wrap = None
        if self.ring.springs["opacity"].goal:
            b, k = self.body, self.scale
            self.ring.to(0.16, 0.95, x=b["x"], y=b["y"], w=12 * k, h=12 * k, opacity=0)

    def go_home(self) -> None:
        if self.out:
            self.out = False
            self.unwrap()
            self.form.goal = 1.0
            self.size.goal = self.SMALL * self.scale
            self.body.to(0.30, 0.9, x=self.home[0], y=self.home[1])

    def step(self, dt: float) -> bool:
        b, k = self.body, self.scale
        if self._press_in > 0:
            self._press_in -= dt
            if self._press_in <= 0:
                self.press()
        sx, sy = b.springs["x"], b.springs["y"]
        left = math.hypot(sx.goal - sx.x, sy.goal - sy.x)
        if self._wrap and left < max(0.22 * self._reach, 26 * k):
            x, y, w, h = self._wrap
            if self.ring["opacity"] < 0.05:
                self.ring.jump(x=b["x"], y=b["y"], w=14 * k, h=14 * k, radius=7 * k)
            self.ring.to(0.26, 0.76, x=x, y=y, w=w, h=h, radius=min(13 * k, h / 2))
            self.ring.to(depth=min(11 * k, h * 0.2))  # flat where the label is
            self.ring.to(0.1, 0.95, opacity=1)
            self._wrap = None
        if not self.out and left < 8 * k and b.springs["opacity"].goal:
            b.to(0.16, 0.95, opacity=0)
        self.lean.goal = max(-0.42, min(0.42, sx.v / (5200 * k)))
        moving = b.step(dt) | self.ring.step(dt) | self.form.step(dt, 0.004)
        moving |= self.size.step(dt, AT_REST) | self.lean.step(dt, 0.004)
        return moving | self.dip.step(dt, 0.004) or self._press_in > 0

    def shapes(self) -> list[Shape]:
        shapes, dip = [], max(min(self.dip.x, 1), -1)
        if self.ring["opacity"] > 0.01:
            shapes.append(self.ring.shape(1 - 0.05 * dip))
        b = self.body
        if b["opacity"] > 0.01:
            size = self.size.x * (1 - 0.16 * dip)
            form = max(0.0, min(1.0, self.form.x))
            s = b.shape()
            # The tip stays on the spot, whatever the size and the lean.
            c, n = math.cos(self.lean.x), math.sin(self.lean.x)
            away = self.TIP * size * form
            dx, dy = away * (c - n), away * (c + n)
            s.x, s.y = b["x"] + dx - s.w / 2, b["y"] + dy - s.h / 2
            s.angle, s.arrow, s.arrow_size = self.lean.x * form, form, max(size, 1)
            s.pointer = 1.0
            vx, vy = b.springs["x"].v, b.springs["y"].v
            seconds, most = self.STREAK
            keep = min(seconds, most * self.scale / max(math.hypot(vx, vy), 1))
            s.trail = -vx * keep, -vy * keep
            shapes.append(s)
        return shapes
