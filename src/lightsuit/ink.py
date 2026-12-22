# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Click-through screen writing, positioned against a local edge-density map."""

from __future__ import annotations

import base64
import math
import time
from dataclasses import dataclass
from typing import Any

from PySide6.QtCore import QPointF, QRectF, Qt
from PySide6.QtGui import QColor, QFont, QPainterPath, QPen, QTextLayout, QTextOption

LIGHT = "#00BFF3"  # the light, a little deeper than on glass so that it shows on white
AROUND = {"point", "circle", "box", "underline"}  # marks that belong to a thing on the screen


def lay_out(text: str, font: QFont, limit: float, even: bool = True):
    """The words in lines, their width and their height.

    Words stay whole, and the lines of a finished note come out about equally long.
    """
    layout = QTextLayout(text.replace("\n", "\u2028"), font)
    option = QTextOption()
    option.setWrapMode(QTextOption.WrapAtWordBoundaryOrAnywhere)
    layout.setTextOption(option)

    def fill(width: float) -> tuple[int, float, float]:
        lines, widest, y = 0, 0.0, 0.0
        layout.beginLayout()
        while (line := layout.createLine()).isValid():
            line.setLineWidth(width)
            line.setPosition(QPointF(0, y))
            lines, widest, y = lines + 1, max(widest, line.naturalTextWidth()), y + line.height()
        layout.endLayout()
        return lines, widest, y

    lines, widest, height = fill(limit)
    if even and 1 < lines < 6:
        low, high = widest / 2, widest
        while high - low > 2:
            middle = (low + high) / 2
            low, high = (middle, high) if fill(middle)[0] > lines else (low, middle)
        _, widest, height = fill(math.ceil(high))
    return layout, math.ceil(widest), math.ceil(height)


class SpaceMap:
    """Summed area table. A rectangle costs four lookups, regardless of its size."""

    def __init__(self, width: int, height: int):
        self.width, self.height = width, height
        self.area = None

    def resize(self, width: int, height: int) -> None:
        self.width, self.height = width, height

    def load(self, encoded):
        data = base64.b64decode(encoded)
        if len(data) != 96 * 54:
            return
        table = [[0] * 97]
        for y in range(54):
            row = [0]
            total = 0
            for x, v in enumerate(data[y * 96 : (y + 1) * 96]):
                total += v
                row.append(table[-1][x + 1] + total)
            table.append(row)
        self.area = table

    def cost(self, x, y, w, h):
        if not self.area:
            return 0
        x1, x2 = (
            max(0, int(x * 96 / self.width)),
            min(96, math.ceil((x + w) * 96 / self.width)),
        )
        y1, y2 = (
            max(0, int(y * 54 / self.height)),
            min(54, math.ceil((y + h) * 54 / self.height)),
        )
        a = self.area
        return (a[y2][x2] - a[y1][x2] - a[y2][x1] + a[y1][x1]) / max(
            1, (x2 - x1) * (y2 - y1)
        )

    def _way(self, thing, x, y, w, h):
        """How much text the thread between a thing and its note would run across."""
        if x > thing.right() or x + w < thing.left():
            left, right = sorted((max(x, thing.left()), min(x + w, thing.right())))
            middle = min(max(y + h / 2, thing.top()), thing.bottom())
            return self.cost(left, middle - 8, right - left, 16)
        top, bottom = sorted((max(y, thing.top()), min(y + h, thing.bottom())))
        middle = min(max(x + w / 2, thing.left()), thing.right())
        return self.cost(middle - 8, top, 16, bottom - top)

    def place(self, w, h, avoid, thing=None):
        """Search nearby whitespace first, never overlapping a target if space exists."""
        bounds = self.width, self.height
        target = thing.center() if thing else QPointF(bounds[0] * 0.61, bounds[1] * 0.64)
        obstacles = [
            (r.left() - 12, r.top() - 12, r.right() + 12, r.bottom() + 12)
            for r in avoid
        ]
        xmax = max(12, int(self.width - w - 12))
        ymax = max(12, int(self.height - h - 40))
        step = max(18, int(self.width / 58))
        best, result = float("inf"), None
        for y in [*range(12, ymax, step), ymax]:
            for x in [*range(12, xmax, step), xmax]:
                overlap = 0
                for left, top, right, bottom in obstacles:
                    if x + w > left and x < right and y + h > top and y < bottom:
                        overlap += 1000 + (min(x + w, right) - max(x, left)) * (
                            min(y + h, bottom) - max(y, top)
                        )
                if overlap > best:
                    continue
                distance = math.hypot(x + w / 2 - target.x(), y + h / 2 - target.y())
                score = (
                    overlap
                    + distance * (0.11 if thing else 0.035)
                    + self.cost(x, y, w, h)
                    + (0.4 * self._way(thing, x, y, w, h) if thing else 0)
                )
                if score < best:
                    best, result = score, QRectF(x, y, w, h)
        return result


@dataclass
class Mark:
    shape: str
    rect: QRectF
    text: str
    color: str
    points: list[QPointF]
    started: float
    until: float
    note: QRectF | None = None
    words: QTextLayout | None = None
    body: Any = None  # its glass card, when there is one
    seen: float = 0.0  # how far its words have appeared

    @property
    def plain(self) -> bool:
        """Drawn in Lightsuit's own light, not in a colour someone asked for."""
        return not QColor.isValidColorName(self.color)


class ScreenInk:
    """A scene is one batch of up to twelve targets in normalized screen units."""

    def __init__(self, w, h):
        self.space = SpaceMap(w, h)
        self.marks: list[Mark] = []
        self.hud = QRectF(w / 2 - 180, 0, 360, 100)
        self.font = QFont("Segoe UI Variable Text")
        self.font.setPixelSize(17)
        self.on_glass = False  # the card behind a note is real glass, drawn elsewhere
        self.bg, self.fg = "", ""

    def _point(self, x, y):
        return QPointF(self.space.width * x / 1000, self.space.height * y / 1000)

    def draw(self, items, seconds=14, replace=True):
        now = time.monotonic()
        new = []
        for item in items[:12]:
            shape = item.get("shape", "text")
            anchor = self._point(item.get("x", 500), item.get("y", 500))
            size = self._point(item.get("w", 65), item.get("h", 50))
            rect = QRectF(0, 0, size.x(), size.y())
            rect.moveCenter(anchor)
            line = [self._point(pt["x"], pt["y"]) for pt in item.get("points", [])[:80]]
            if line:
                rect = QRectF(
                    min(p.x() for p in line),
                    min(p.y() for p in line),
                    max(p.x() for p in line) - min(p.x() for p in line),
                    max(p.y() for p in line) - min(p.y() for p in line),
                )
            new.append(
                Mark(
                    shape,
                    rect,
                    item.get("text", "").strip(),
                    item.get("color", ""),
                    line,
                    now,
                    now + max(2, min(seconds, 90)),
                )
            )
        if replace:
            self.marks.clear()
        self.marks = (self.marks + new)[-12:]
        self._layout()

    def _layout(self):
        avoid = [self.hud]
        for m in self.marks:
            if m.shape not in {"text", "answer"}:
                gap = 20 if m.text else 0
                avoid.append(m.rect.adjusted(-gap, -gap, gap, gap))
        for mark in self.marks:
            if not mark.text:
                continue
            answer = mark.shape == "answer"
            limit = min(self.space.width - 74, 440 if answer else 300)
            # A growing answer keeps its lines, so that they do not jump about while it is written.
            mark.words, width, height = lay_out(mark.text, self.font, limit, even=not answer)
            width, height = max(width, 40), min(self.space.height - 80, height + 4)
            thing = None if answer else mark.rect
            mark.note = self.space.place(width + 32, height + 16, avoid, thing)
            avoid.append(mark.note)

    def restyle(self, bg, fg):
        if bg:
            self.bg = bg
            self.fg = fg
        elif fg:
            self.fg = fg
        for m in self.marks:
            m.until = time.monotonic() + 16
            if QColor.isValidColorName(bg):
                m.color = bg

    @staticmethod
    def _stroke(p, path, color, progress, arrow=False):
        """A line of light: a soft glow, a bright edge, and the colour inside."""
        if path.isEmpty():
            return
        if progress < 1:
            path = path.trimmed(0, progress)
        tip, before = path.pointAtPercent(1), path.pointAtPercent(0.965)
        if arrow and progress > 0.8:
            angle = math.atan2(tip.y() - before.y(), tip.x() - before.x())
            for offset in (-0.50, 0.50):
                path.moveTo(tip)
                path.lineTo(
                    tip
                    - QPointF(
                        math.cos(angle + offset) * 14, math.sin(angle + offset) * 14
                    )
                )
        for shade, alpha, width in (
            (color, 30, 12), (color, 60, 7.5), (QColor("#FFFFFF"), 225, 4.6), (color, 255, 2.7)
        ):  # fmt: skip
            shade = QColor(shade)
            shade.setAlpha(alpha)
            p.setPen(QPen(shade, width, Qt.SolidLine, Qt.RoundCap, Qt.RoundJoin))
            p.setBrush(Qt.NoBrush)
            p.drawPath(path)

    def paint(self, p, now):
        p.setFont(self.font)
        for m in self.marks:
            age = max(0, now - m.started)
            progress = 1 - (1 - min(1, age / 0.19)) ** 3
            p.save()
            fade = max(0, min(1, age / 0.08, (m.until - now) / 0.28))
            p.setOpacity(fade)
            color = QColor(LIGHT if m.plain else m.color)
            if not (self.on_glass and m.plain and m.shape in AROUND):
                self._outline(p, m, color, progress)
            if m.note:
                self._words(p, m, fade, age)
            p.restore()

    def _outline(self, p, m, color, progress) -> None:
        path = QPainterPath()
        if m.shape == "circle":
            path.addEllipse(m.rect)
        elif m.shape == "box":
            path.addRoundedRect(m.rect, 8, 8)
        elif m.shape == "underline":
            path.moveTo(m.rect.bottomLeft())
            path.lineTo(m.rect.bottomRight())
        elif m.points:
            path.moveTo(m.points[0])
            for i, pt in enumerate(m.points[1:-1], 1):
                path.quadTo(pt, (pt + m.points[i + 1]) / 2)
            path.lineTo(m.points[-1])
        self._stroke(p, path, color, progress, m.shape == "arrow")
        if m.note and m.shape in AROUND:
            end = self.edge(m)
            start = QPointF(
                min(m.note.right() - 12, max(m.note.left() + 12, end.x())),
                min(m.note.bottom() - 12, max(m.note.top() + 12, end.y())),
            )
            line = QPainterPath(start)
            line.lineTo(end)
            self._stroke(p, line, color, progress)

    @staticmethod
    def edge(m) -> QPointF:
        """The point on the thing's edge that is nearest to its note."""
        r, c = m.rect, m.note.center()
        return QPointF(
            min(r.right(), max(r.left(), c.x())), min(r.bottom(), max(r.top(), c.y()))
        )

    def _words(self, p, m, fade, age) -> None:
        r, bg, fg = m.note, QColor(self.bg), QColor(self.fg)
        glass = self.on_glass and not bg.isValid()
        if not bg.isValid():
            bg = QColor(249, 251, 254, 241)
        if not fg.isValid():
            light = m.body.light if glass and m.body else bg.lightness() > 140
            fg = QColor("#0E141B" if light else "#FFFFFF")
        if glass:  # the card opens first, then the words are there
            if m.body:
                m.seen = max(m.seen, min(1.0, m.body["opacity"] * (m.body.arrived - 0.80) / 0.16))
            p.setOpacity(fade * m.seen)
        else:
            p.setPen(Qt.NoPen)
            for i in range(5, 0, -1):
                p.setBrush(QColor(0, 0, 0, 10))
                p.drawRoundedRect(r.adjusted(-i, 0, i, i + 2), 18 + i, 18 + i)
            p.setBrush(bg)
            p.drawRoundedRect(r, 18, 18)
        p.setPen(fg)
        p.setClipRect(r)
        m.words.draw(p, QPointF(r.x() + 16, r.y() + 10))
