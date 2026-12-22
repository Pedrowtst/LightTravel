# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""The film of Lightsuit at work, about seventeen seconds long.

    python tests/film.py film.mp4                 needs ffmpeg, and also writes a smaller film.webp
    python tests/film.py --still 7.9 still.png    one moment of it

The glass, the light and the bar are Lightsuit's own code (see studio.py), and so are the words
in them. The two apps and the letters in them are drawn here and made up. The AI is slowed down,
or nobody could follow it.
"""

import argparse
import subprocess
from dataclasses import dataclass
from pathlib import Path

from night import paint
from PySide6.QtCore import QPointF, QRectF, QSizeF, Qt
from PySide6.QtGui import (
    QColor,
    QFont,
    QFontMetricsF,
    QImage,
    QPainter,
    QPainterPath,
    QPen,
    QTextLayout,
    QTextOption,
)
from studio import Studio

from lightsuit.hud import ASSETS, Drive

W, H, K, FPS = 1920, 1080, 1.25, 60  # Everything below is in units of 1/K pixels.
INK, SOFT, HAIR = QColor("#1d1f25"), QColor("#6d727d"), QColor("#e6e8ec")
ACCENT = QColor("#3a4fd0")
CREDIT = "Lightsuit", "Developed by Pedro"
MARINA = "Hi Marina, here is the report for the third quarter. Page 4 has the numbers you asked for."
LETTER = (
    "Dear Ana,\n"
    "Thank you for the evening on the terrace. The lemon tree you gave me now stands at the south "
    "window, and this morning it opened its first flower.\n"
    "The old ferry sails again from the first of March. Come along, and bring the big thermos. "
    "I will bring the map, and this time I will not hold it upside down."
)
PLAN = [
    "Click “New mail”", "Type “Marina Alves”", "Click “Subject”", "Type “Quarterly report”",
    "Press Tab", "Type “Hi Marina, here is the report f…”", "Click “Attach”", "Click “report.pdf”",
    "Click “Send”",
]  # fmt: skip


def font(size: float, weight=QFont.Weight.Normal, family="Segoe UI Variable Text") -> QFont:
    f = QFont(family)
    f.setPixelSize(round(size))
    f.setWeight(weight)
    f.setHintingPreference(QFont.PreferNoHinting)
    return f


BOLD, STRONG = QFont.Weight.Bold, QFont.Weight.DemiBold
ICONS = "Segoe Fluent Icons"


def ease(share: float) -> float:
    """The way a hand moves: soft at both ends."""
    s = min(max(share, 0.0), 1.0)
    return s * s * s * (s * (6 * s - 15) + 10)


def write(p: QPainter, x: float, y: float, words: str, f: QFont, color: QColor, room=0.0) -> float:
    """One line with its baseline at y. Returns where it ends."""
    p.setFont(f)
    p.setPen(color)
    m = QFontMetricsF(f)
    if room:
        words = m.elidedText(words, Qt.ElideRight, room)
    p.drawText(QPointF(x, y), words)
    return x + m.horizontalAdvance(words)


def fill(p: QPainter, box: QRectF, r: float, color: QColor, edge: QColor | None = None) -> None:
    p.setPen(QPen(edge, 1) if edge else Qt.NoPen)
    p.setBrush(color)
    p.drawRoundedRect(box, r, r)


def sign(wall: QImage, x: float, y: float, size: float = 1.0, right: bool = False) -> None:
    """The credit, painted into the sky as painters do it. Everything else lies over it."""
    p = QPainter(wall)
    p.setRenderHints(QPainter.Antialiasing | QPainter.TextAntialiasing)
    p.scale(K, K)
    for words, down, height, weight, strength in (
        (CREDIT[0], 0.0, 16.5, STRONG, 205), (CREDIT[1], 17.5, 12.5, QFont.Weight.Medium, 175),
    ):  # fmt: skip
        f = font(height * size, weight, "Segoe UI Variable Display")
        left = x - QFontMetricsF(f).horizontalAdvance(words) if right else x
        write(p, left, y + (down + 1.2) * size, words, f, QColor(2, 8, 26, 120))
        write(p, left, y + down * size, words, f, QColor(255, 255, 255, strength))
    p.end()


@dataclass
class Fluid:
    """A number that takes its time."""

    now: float
    first: float = 0.0
    last: float = 0.0
    at: float = 1.0
    length: float = 0.0

    def to(self, value: float, seconds: float) -> None:
        self.first, self.last, self.at, self.length = self.now, value, 0.0, seconds

    def step(self, dt: float) -> None:
        if self.length:
            self.at += dt / self.length
            self.now = self.first + (self.last - self.first) * ease(self.at)
            if self.at >= 1:
                self.length = 0.0


class Window:
    def __init__(self, title: str, x: float, y: float, w: float, h: float) -> None:
        self.title, self.x, self.y, self.w, self.h = title, x, y, w, h
        self._shadow: QImage | None = None

    def shadow(self) -> QImage:
        if self._shadow is None:
            edge = 46
            size = round((self.w + 2 * edge) * K), round((self.h + 2 * edge) * K)
            image = QImage(*size, QImage.Format_ARGB32_Premultiplied)
            image.fill(0)
            p = QPainter(image)
            p.setRenderHint(QPainter.Antialiasing)
            p.scale(K, K)
            for i in range(edge, 0, -1):
                box = QRectF(edge - i, edge - i + 12, self.w + 2 * i, self.h + 2 * i - 8)
                fill(p, box, 10 + i, QColor(4, 10, 26, round(0.6 + 5.6 * (1 - i / edge) ** 2)))
            p.end()
            self._shadow = image
        return self._shadow

    def draw(self, p: QPainter, t: float) -> None:
        p.save()
        p.translate(self.x, self.y)
        p.save()
        p.scale(1 / K, 1 / K)
        p.drawImage(QPointF(-46 * K, -46 * K), self.shadow())
        p.restore()
        shape = QPainterPath()
        shape.addRoundedRect(QRectF(0, 0, self.w, self.h), 10, 10)
        p.setClipPath(shape)
        self.inside(p, t)
        write(p, 18, 25, self.title, font(13), SOFT)
        for i, sign in enumerate("\ue921\ue922\ue8bb"):
            write(p, self.w - 122 + 42 * i, 25, sign, font(10, family=ICONS), SOFT)
        p.restore()

    def inside(self, p: QPainter, t: float) -> None:
        raise NotImplementedError


def caret(p: QPainter, x: float, y: float, h: float, t: float, busy: bool) -> None:
    if busy or t % 1.06 < 0.56:
        p.fillRect(QRectF(x + 1, y, 1.4, h), INK)


class Letter(Window):
    """Where the person writes."""

    typed = LETTER.index(" The lemon") + 1
    typing = False

    def __init__(self, *box: float) -> None:
        super().__init__("Letter to Ana", *box)
        self.lines, y = [], 104.0
        start, body = 0, font(19, family="Georgia")
        for part in LETTER.split("\n"):
            layout = QTextLayout(part, body)
            layout.setTextOption(QTextOption(Qt.AlignLeft))
            layout.beginLayout()
            while (line := layout.createLine()).isValid():
                line.setLineWidth(self.w - 116)
                self.lines.append((start + line.textStart(), line.textLength(), y))
                y += 33
            layout.endLayout()
            y += 17
            start += len(part) + 1
        self.body = body

    def inside(self, p: QPainter, t: float) -> None:
        p.fillRect(QRectF(0, 0, self.w, self.h), QColor("#fbfaf6"))
        end = (58.0, 104.0)
        for start, length, y in self.lines:
            if self.typed < start:
                break
            words = LETTER[start : min(start + length, self.typed)]
            end = write(p, 58, y, words, self.body, INK), y
        caret(p, end[0], end[1] - 18, 23, t, self.typing)


class Mail(Window):
    """Where the AI works."""

    NEW = QRectF(16, 52, 136, 38)
    TO, SUBJECT = 82.0, 126.0  # where these lines stand
    BODY = 188.0
    MAILS = [
        ("Harbour Library", "Your three books are due on Friday", "09:12"),
        ("Tomás Vidal", "Photos from Sunday", "08:47"),
        ("Green Market", "What is in this week's box", "08:05"),
        ("Nadia Rahman", "Re: A room for the workshop", "Mon"),
        ("Night Train Office", "Your seats are confirmed", "Mon"),
    ]

    def __init__(self, *box: float) -> None:
        super().__init__("Mail", *box)
        self.sheet, self.files, self.sent = Fluid(0), Fluid(0), Fluid(0)
        self.to = self.subject = self.body = ""
        self.at = ""  # the field with the caret
        self.typing = self.attached = False
        self.pressed: dict[str, float] = {}
        left, foot = 190.0, self.h - 58
        self.ATTACH = QRectF(left + 14, foot, 104, 38)
        self.SEND = QRectF(self.w - 116, foot, 96, 38)
        self.FILE = QRectF(left + 20, foot - 128, 210, 38)

    def _button(self, p, name: str, box: QRectF, words: str, color: QColor, ink: QColor, edge=None, sign=""):
        push = max(0.0, self.pressed.get(name, 0.0))
        p.save()
        p.translate(box.center())
        p.scale(1 - 0.05 * push, 1 - 0.05 * push)
        p.translate(-box.center())
        fill(p, box, 9, color.darker(100 + round(16 * push)), edge)
        f = font(14, STRONG)
        wide = QFontMetricsF(f).horizontalAdvance(words) + (24 if sign else 0)
        x = box.center().x() - wide / 2
        if sign:
            write(p, x, box.center().y() + 7, sign, font(15, family=ICONS), ink)
            x += 24
        write(p, x, box.center().y() + 5, words, f, ink)
        p.restore()

    def inside(self, p: QPainter, t: float) -> None:
        left = 168.0
        p.fillRect(QRectF(0, 0, self.w, self.h), QColor("#ffffff"))
        p.fillRect(QRectF(0, 0, left, self.h), QColor("#f3f4f8"))
        self._button(p, "new", self.NEW, "New mail", ACCENT, QColor("white"), sign="\ue70f")
        folders = [("Inbox", "3"), ("Sent", ""), ("Drafts", ""), ("Archive", "")]
        for i, (name, count) in enumerate(folders):
            y = 112 + 36 * i
            if not i:
                fill(p, QRectF(10, y, left - 20, 32), 7, QColor("#e3e6f3"))
            write(p, 24, y + 21, name, font(14, STRONG if not i else QFont.Weight.Normal), INK)
            write(p, left - 32, y + 21, count, font(13), SOFT)
        for i, (who, what, when) in enumerate(self.MAILS):
            y = 52 + 74 * i
            write(p, left + 26, y + 28, who, font(15, STRONG if i < 3 else QFont.Weight.Normal), INK)
            write(p, left + 26, y + 50, what, font(14), SOFT)
            write(p, self.w - 62, y + 28, when, font(13), SOFT)
            p.fillRect(QRectF(left + 26, y + 73, self.w - left - 46, 1), HAIR)
        if self.sent.now > 0.01:
            p.save()
            p.setOpacity(self.sent.now)
            box = QRectF(left + 26, self.h - 62 + 10 * (1 - self.sent.now), 236, 42)
            fill(p, box, 11, QColor("#1f2430"))
            write(p, box.x() + 16, box.y() + 28, "\ue73e", font(14, family=ICONS), QColor("#7fe6c0"))
            write(p, box.x() + 42, box.y() + 27, "Sent to Marina Alves", font(14, STRONG), QColor("white"))
            p.restore()
        if self.sheet.now > 0.01:
            self._compose(p, t, left)

    def _lines(self) -> list[tuple[str, float]]:
        """The letter's text, broken where it reaches the edge."""
        lines, rest, y, wide = [], self.body, self.BODY, QFontMetricsF(font(15)).horizontalAdvance
        while True:
            line = rest
            while wide(line) > self.w - 168 - 48:
                line = line[: line.rstrip().rindex(" ") + 1]
            lines.append((line, y))
            rest, y = rest[len(line) :], y + 25
            if not rest:
                return lines

    def caret(self) -> QPointF:
        """Where the next letter appears."""
        words, y, size = {
            "To": (self.to, self.TO, STRONG), "Subject": (self.subject, self.SUBJECT, STRONG),
        }.get(self.at) or (*self._lines()[-1], QFont.Weight.Normal)  # fmt: skip
        left = 168 + 24 + (0 if self.at == "Body" else 66)
        return QPointF(left + QFontMetricsF(font(15, size)).horizontalAdvance(words), y - 5)

    def _compose(self, p: QPainter, t: float, left: float) -> None:
        p.save()
        p.setOpacity(min(1.0, self.sheet.now * 1.4))
        p.translate(0, 26 * (1 - self.sheet.now))
        p.fillRect(QRectF(left, 40, self.w - left, self.h), QColor("white"))
        x, room = left + 24, self.w - left - 48
        for name, y, words in (("To", self.TO, self.to), ("Subject", self.SUBJECT, self.subject)):
            write(p, x, y, name, font(14), SOFT)
            end = write(p, x + 66, y, words, font(15, STRONG), INK)
            p.fillRect(QRectF(x, y + 16, room, 1), HAIR)
            if self.at == name:
                caret(p, end, y - 15, 20, t, self.typing)
        for line, y in self._lines():
            end = write(p, x, y, line, font(15), INK)
        if self.at == "Body":
            caret(p, end, y - 15, 20, t, self.typing)
        if self.attached:
            chip = QRectF(x, self.ATTACH.y() - 58, 148, 38)
            fill(p, chip, 9, QColor("#f1f2f6"))
            write(p, x + 12, chip.y() + 25, "\uea90", font(15, family=ICONS), QColor("#c8443a"))
            write(p, x + 36, chip.y() + 24, "report.pdf", font(14, STRONG), INK)
        self._button(p, "attach", self.ATTACH, "Attach", QColor("white"), INK, QColor("#cfd3dc"), "\ue723")
        self._button(p, "send", self.SEND, "Send", ACCENT, QColor("white"))
        if self.files.now > 0.01:
            p.setOpacity(self.files.now)
            top = self.FILE.y() - 6
            box = QRectF(self.FILE.x() - 6, top, self.FILE.width() + 12, 126)
            fill(p, box.adjusted(-1, 2, 1, 5), 12, QColor(20, 28, 50, 26))
            fill(p, box, 11, QColor("white"), QColor("#d9dce4"))
            push = self.pressed.get("file", 0.0)
            fill(p, self.FILE, 7, QColor("#e8ebf8") if push > 0 else QColor("#f4f5f9"))
            for i, name in enumerate(("report.pdf", "budget.xlsx", "team photo.jpg")):
                write(p, self.FILE.x() + 14, self.FILE.y() + 25 + 38 * i, name, font(14), INK)
        p.restore()


class Film:
    def __init__(self) -> None:
        self.sky = paint(W, H, 5)
        self.wall = self.sky.copy()  # the desktop picture
        sign(self.wall, W / K - 34, H / K - 46, 1.45, right=True)
        self.studio = Studio(W, H, K)
        self.bar, self.stage = self.studio.bar, self.studio.stage
        self.letter = Letter(84, 118, 610, 566)
        self.mail = Mail(722, 118, 730, 566)
        self.t = 0.0
        self.you = [Fluid(520.0), Fluid(420.0)]
        self.down = Fluid(0)
        self.grip: tuple[float, float] | None = None
        self.caption, self.shown = "", Fluid(0)
        self.end = Fluid(0)
        self.at, self.hidden = 0, False
        self.logo = QImage(str(ASSETS / "helmet.png"))
        self.actors = [[0.0, act] for act in (self.person(), self.ai(), self.captions())]

    # --- the people and the AI: each yields the seconds until its next move -------------------

    def type_letter(self, count: int, pace: float = 13.0):
        self.letter.typing = True
        for i in range(count):
            self.letter.typed = min(self.letter.typed + 1, len(LETTER))
            yield (1 / pace) * (1.7 if LETTER[self.letter.typed - 1] in ".," else 0.96)
            if i % 17 == 16:
                yield 0.05
        self.letter.typing = False

    def move(self, x: float, y: float, seconds: float) -> float:
        self.you[0].to(x, seconds)
        self.you[1].to(y, seconds)
        return seconds

    def person(self):
        yield 0.35
        yield from self.type_letter(LETTER.index("and this") - self.letter.typed)
        yield self.move(300, 134, 0.62)
        self.down.to(1, 0.08)
        self.grip = 300 - self.letter.x, 134 - self.letter.y
        yield 0.12
        yield self.move(300 + 690, 134 + 8, 1.05)
        self.grip = None
        self.down.to(0, 0.1)
        yield 0.25
        yield self.move(W / K / 2 + 4, 46, 0.62)
        self.bar.hovered = True  # the plan unfolds under the pointer
        self.bar._sync()
        yield 0.1
        while not (self.bar.view == "review" and self.asked):
            yield 0.02
        yield 0.75
        button = self.bar.allow.geometry()
        x, y = self.bar.x() + button.center().x() + 6, self.bar.y() + button.center().y() + 4
        yield self.move(x, y, 0.6)
        yield 0.22
        self.down.to(1, 0.07)
        yield 0.1
        self.down.to(0, 0.12)
        self.allowed = True
        yield 0.3
        yield self.move(300 + 690, 134 + 8, 0.55)
        yield 0.1
        while not self.done:
            yield 0.02
        self.down.to(1, 0.08)
        self.grip = self.you[0].now - self.letter.x, self.you[1].now - self.letter.y
        yield 0.1
        yield self.move(300, 134, 0.9)
        self.grip = None
        self.down.to(0, 0.1)
        yield 0.15
        self.move(420, 520, 0.8)
        yield 0.3
        yield from self.type_letter(22)

    asked = allowed = done = False

    def drive(self, state: str = "working", **more) -> None:
        self.bar.set_drive(
            Drive("Claude", state, PLAN, self.at, id="film", hidden=self.hidden, **more)
        )

    def point(self, box: QRectF, kind: str = "click") -> None:
        """The light goes there, when the person could see it there."""
        if self.covered:
            return self.stage.cursor.go_home()
        x, y = self.mail.x + box.center().x(), self.mail.y + box.center().y()
        if kind == "type":
            self.stage.act("type", x * K, y * K)
        else:
            self.stage.act("click", x * K, y * K, box.width() * K, box.height() * K, True, 0.26)

    @property
    def covered(self) -> bool:
        return self.letter.x > 380

    def click(self, name: str, box: QRectF):
        self.point(box)
        yield 0.30
        self.mail.pressed[name] = 1.0
        yield 0.08

    def enter(self, field: str, words: str, seconds: float):
        def follow():
            self.point(QRectF(self.mail.caret() - QPointF(1, 9), QSizeF(2, 18)), "type")

        self.mail.at, self.mail.typing = field, True
        follow()
        yield 0.12
        name = {"To": "to", "Subject": "subject", "Body": "body"}[field]
        for i in range(1, len(words) + 1):
            setattr(self.mail, name, words[:i])
            follow()
            yield seconds / len(words)
        self.mail.typing = False
        yield 0.16

    def next(self) -> None:
        self.at += 1
        self.drive()

    def ai(self):
        mail, x = self.mail, 168 + 24.0
        yield 0.9
        self.drive()
        yield 0.75
        yield from self.click("new", mail.NEW)
        mail.sheet.to(1, 0.34)
        mail.at = "To"
        yield 0.42
        self.next()
        yield from self.enter("To", "Marina Alves", 0.4)
        self.next()
        yield from self.click("subject", QRectF(x, mail.SUBJECT - 22, 300, 34))
        mail.at = "Subject"
        yield 0.1
        self.next()
        yield from self.enter("Subject", "Quarterly report", 0.46)
        self.next()
        mail.at = "Body"
        yield 0.2
        self.next()
        yield from self.enter("Body", MARINA, 1.6)
        yield 0.25
        while not self.covered:
            yield 0.02
        self.stage.cursor.go_home()  # what it touches has just gone out of sight
        yield 0.5
        self.hidden = True
        self.next()
        while self.bar.view != "plan":
            yield 0.02
        yield 0.35
        yield from self.click("attach", mail.ATTACH)
        mail.files.to(1, 0.16)
        yield 0.3
        self.next()
        yield 0.3
        yield from self.click("file", mail.FILE)
        mail.attached = True
        mail.files.to(0, 0.14)
        yield 0.35
        self.next()
        yield 0.45
        self.bar.hovered = False
        self.drive("review", question="Click “Send”?", detail="Mail")
        self.asked = True
        while not self.allowed:
            yield 0.02
        self.drive()
        yield 0.35
        yield from self.click("send", mail.SEND)
        mail.at = ""
        mail.sheet.to(0, 0.3)
        mail.sent.to(1, 0.4)
        self.at = len(PLAN)
        self.drive("done")
        yield 0.35
        self.done = True
        yield 1.0
        self.bar._expire()

    def captions(self):
        def say(words: str, seconds: float):
            self.caption = words
            self.shown.to(1, 0.4)
            yield seconds
            self.shown.to(0, 0.28)
            yield 0.34

        yield 0.5
        yield from say("Your AI gets its own hands.", 3.1)
        yield from say("Yours stay free.", 2.2)
        yield from say("Cover its window. It keeps going.", 2.5)
        while not self.asked:
            yield 0.02
        yield from say("It asks before it sends.", 2.7)
        while not self.done:
            yield 0.02
        yield 2.9
        self.end.to(1, 0.7)
        yield 3.2
        self.over = True

    over = False

    # --- one picture --------------------------------------------------------------------------

    def step(self, dt: float) -> None:
        self.t += dt
        for actor in self.actors:
            while actor[0] <= self.t:
                actor[0] += next(actor[1], 1e9)
        mail = self.mail
        for value in (*self.you, self.down, self.shown, self.end, mail.sheet, mail.files, mail.sent):
            value.step(dt)
        mail.pressed = {k: v - dt * 5 for k, v in mail.pressed.items() if v > 0}
        if self.grip:
            self.letter.x = self.you[0].now - self.grip[0]
            self.letter.y = self.you[1].now - self.grip[1]
        self.studio.step(dt)

    def frame(self) -> QImage:
        desk = self.wall.copy()
        p = self._painter(desk)
        self.mail.draw(p, self.t)
        self.letter.draw(p, self.t)
        p.end()
        out = self.studio.frame(desk)
        p = self._painter(out)
        self._pointer(p)
        if self.shown.now > 0.005:
            f = font(40, STRONG, "Segoe UI Variable Display")
            wide = QFontMetricsF(f).horizontalAdvance(self.caption)
            p.setOpacity(self.shown.now)
            write(p, (W / K - wide) / 2, 778 + 6 * (1 - self.shown.now), self.caption, f, QColor("white"))
            p.setOpacity(1)
        if self.end.now > 0.002:
            self._end(p)
        p.end()
        return out

    @staticmethod
    def _painter(image: QImage) -> QPainter:
        p = QPainter(image)
        p.setRenderHints(QPainter.Antialiasing | QPainter.TextAntialiasing | QPainter.SmoothPixmapTransform)
        p.scale(K, K)
        return p

    def _pointer(self, p: QPainter) -> None:
        """The person's own mouse pointer."""
        p.save()
        p.translate(self.you[0].now, self.you[1].now)
        size = 1 - 0.09 * self.down.now
        p.scale(size, size)
        arrow = QPainterPath()
        points = ((0, 0), (0, 19), (4.5, 14.9), (7.5, 21.9), (10.8, 20.5), (7.8, 13.7), (13.8, 13.7))
        arrow.moveTo(*points[0])
        for spot in points[1:]:
            arrow.lineTo(*spot)
        arrow.closeSubpath()
        p.setPen(Qt.NoPen)
        p.setBrush(QColor(0, 0, 0, 46))
        p.drawPath(arrow.translated(0.8, 2.2))
        p.setPen(QPen(QColor("#15181f"), 1.5, Qt.SolidLine, Qt.RoundCap, Qt.RoundJoin))
        p.setBrush(QColor("white"))
        p.drawPath(arrow)
        tag = QRectF(15, 20, 40, 23)
        fill(p, tag.translated(0, 1.5), 11.5, QColor(0, 0, 0, 40))
        fill(p, tag, 11.5, QColor("white"))
        write(p, tag.x() + 9, tag.y() + 16, "You", font(12.5, STRONG), INK)
        p.restore()

    def _end(self, p: QPainter) -> None:
        share, wide = self.end.now, W / K
        p.setOpacity(share)
        p.save()
        p.scale(1 / K, 1 / K)
        p.drawImage(0, 0, self.sky)
        p.fillRect(0, 0, W, H, QColor(6, 12, 28, 120))
        p.restore()
        side, rise = 212.0, 10 * (1 - share)
        middle = wide / 2
        p.drawImage(QRectF(middle - side / 2, 168 + rise, side, side), self.logo)
        for words, y, size, weight, color in (
            ("Lightsuit", 478, 84, STRONG, "#ffffff"),
            ("Computer use for every AI app", 536, 30, QFont.Weight.Normal, "#dbe7f5"),
            (CREDIT[1], 612, 30, STRONG, "#ffffff"),
            ("github.com/Pedrowtst/lightsuit", 654, 21, QFont.Weight.Normal, "#9fb6d2"),
        ):
            f = font(size, weight, "Segoe UI Variable Display")
            x = middle - QFontMetricsF(f).horizontalAdvance(words) / 2
            write(p, x, y + rise, words, f, QColor(color))
        p.setOpacity(1)


def main() -> None:
    ask = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ask.add_argument("out", type=Path, help="film.mp4, or a picture with --still")
    ask.add_argument("--still", type=float, nargs="+", help="seconds into the film")
    args = ask.parse_args()
    film = Film()
    if args.still:
        for i, moment in enumerate(sorted(args.still)):
            while film.t < moment:
                film.step(1 / FPS)
            name = args.out if len(args.still) == 1 else args.out.with_stem(f"{args.out.stem}-{i + 1}")
            film.frame().save(str(name), quality=88)
        return
    command = [
        "ffmpeg", "-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "bgr0",
        "-s", f"{W}x{H}", "-r", str(FPS), "-i", "-", "-an", "-c:v", "libx264", "-preset", "slow",
        "-crf", "17", "-pix_fmt", "yuv420p", "-movflags", "+faststart", str(args.out),
    ]  # fmt: skip
    writer = subprocess.Popen(command, stdin=subprocess.PIPE)
    while not film.over:
        film.step(1 / FPS)
        picture = film.frame()  # has to outlive the view of its pixels
        writer.stdin.write(picture.constBits())
    writer.stdin.close()
    if writer.wait():
        raise SystemExit("ffmpeg could not write the film.")
    small = args.out.with_suffix(".webp")  # for the README, in which no film can play
    subprocess.run(
        [
            "ffmpeg", "-y", "-loglevel", "error", "-i", str(args.out), "-an", "-loop", "0",
            "-vf", "fps=30,scale=1200:-2:flags=lanczos", "-c:v", "libwebp_anim", "-lossless", "0",
            "-q:v", "66", "-compression_level", "6", str(small),
        ],
        check=True,
    )  # fmt: skip
    print(f"{args.out}: {film.t:.1f} seconds")


if __name__ == "__main__":
    main()
