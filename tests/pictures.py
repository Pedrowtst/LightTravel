# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Draws the pictures in the README, with Lightsuit's own interface code (see studio.py).

    python tests/pictures.py docs/pictures

The two apps in them are the made-up ones from the film.
"""

import base64
import io
import sys
from pathlib import Path

import film
from PIL import Image
from PySide6.QtCore import QPoint, QRect, QRectF
from PySide6.QtGui import QImage, QPainter, QRegion
from PySide6.QtWidgets import QWidget

from lightsuit.hud import Drive
from lightsuit.overlay import _load_pyside_widgets
from lightsuit.screen import edge_density

film.K, film.W, film.H = 2.0, 3072, 1728  # sharp on every display
TOP = QRect(408, 0, 720, 480)  # where the bar is, in units of the desktop


class Scene(film.Film):
    """One moment, instead of a story."""

    canvas = None

    def __init__(self) -> None:
        super().__init__()
        self.actors, self.mouse = [], False
        self.letter.x, self.mail.x, self.letter.y, self.mail.y = 60, 706, 250, 250
        self.letter.typed = 170

    def _pointer(self, p) -> None:
        if self.mouse:
            super()._pointer(p)

    def compose(self) -> None:
        self.mail.sheet.now = 1
        self.mail.to, self.mail.subject, self.mail.body = "Marina Alves", "Quarterly report", film.MARINA
        self.mail.attached = True

    def write_notes(self, notes: list[tuple[str, QRectF, str]]) -> None:
        """As when an AI app calls "show"."""
        self.canvas = _load_pyside_widgets()[1](QRect(0, 0, 1536, 864), self.studio)
        self.canvas.attach_hud(self.bar)
        desk = self.desk().convertToFormat(QImage.Format_RGB888)
        size = desk.width(), desk.height()
        picture = Image.frombytes("RGB", size, bytes(desk.constBits()), "raw", "RGB", desk.bytesPerLine())
        self.canvas.ink.space.load(base64.b64encode(edge_density(picture)))
        self.canvas.annotate(
            [
                dict(
                    shape=shape, text=text, w=1000 * (box.width() + 16) / 1536, h=1000 * (box.height() + 12) / 864,
                    x=1000 * (self.mail.x + box.center().x()) / 1536, y=1000 * (self.mail.y + box.center().y()) / 864,
                )
                for shape, box, text in notes
            ],
            90,
        )  # fmt: skip

    def desk(self) -> QImage:
        out = self.wall.copy()
        p = self._painter(out)
        self.mail.draw(p, 0.1)
        self.letter.draw(p, 0.1)
        p.end()
        return out

    def save(self, name: str, part: QRect, credit: tuple[float, float], right: bool = False) -> None:
        film.sign(self.wall, part.x() + credit[0], part.y() + credit[1], right=right)
        self.studio.settle()
        self.frame()  # the glass sees now how bright it is behind it
        self.studio.settle()
        out = self.frame()
        if self.canvas:
            words = QImage(film.W, film.H, QImage.Format_ARGB32_Premultiplied)
            words.setDevicePixelRatio(film.K)
            words.fill(0)
            for m in self.canvas.ink.marks:
                m.started -= 5
            self.canvas.render(words, QPoint(), QRegion(), QWidget.RenderFlag.DrawChildren)
            words.setDevicePixelRatio(1)
            p = QPainter(out)
            p.drawImage(0, 0, words)
            p.end()
        k = round(film.K)
        part = out.copy(part.x() * k, part.y() * k, part.width() * k, part.height() * k)
        part = part.convertToFormat(QImage.Format_RGB888)
        size = part.width(), part.height()
        packed = io.BytesIO()
        picture = Image.frombytes("RGB", size, bytes(part.constBits()), "raw", "RGB", part.bytesPerLine())
        picture.save(packed, "WEBP", quality=88, method=6)
        file = Path(sys.argv[1]) / f"{name}.webp"
        file.write_bytes(packed.getvalue())
        print(f"{file}: {size[0]} x {size[1]}, {file.stat().st_size / 1000:.0f} kB")


def permission() -> None:
    s = Scene()
    detail = "It can see your screen, click and type. Keep using your mouse and your other windows. Hold Esc to pause it."
    s.bar.set_drive(Drive("Claude", "ask", [], 0, "Let Claude use this computer?", detail, id="1"))
    s.save("permission", TOP, (17, 32))


def plan() -> None:
    s = Scene()
    s.letter.x, s.mail = -700, film.Mail(36, 74, 560, 366)
    s.compose()
    s.mail.attached = False
    s.mail.body, s.mail.at, s.at = film.MARINA[:61], "Body", 5
    s.drive()
    s.bar.hovered = True
    s.bar._sync()
    s.studio.settle()
    spot = s.mail.caret()
    s.stage.act("type", (s.mail.x + spot.x()) * film.K, (s.mail.y + spot.y()) * film.K)
    s.save("plan", TOP.translated(-188, 0), (700, 440), right=True)


def question() -> None:
    s = Scene()
    s.letter.x, s.mail = -700, film.Mail(403, 178, 730, 392)
    s.compose()
    s.at = 8
    s.drive("review", question="Click “Send”?", detail="Mail")
    s.save("question", QRect(318, 0, 900, 600), (22, 36))


def notes() -> None:
    s = Scene()
    s.letter.x, s.mail = -700, film.Mail(403, 250, 730, 400)
    s.compose()
    s.mail.attached = False
    s.write_notes(
        [
            ("circle", s.mail.ATTACH, "Your report goes in here."),
            ("circle", QRectF(186, s.mail.SUBJECT - 24, 212, 34), "People answer sooner when this says what you need."),
        ]
    )
    s.save("notes", QRect(470, 225, 720, 480), (700, 446), right=True)


def apps() -> None:
    s = Scene()
    s.letter.y = s.mail.y = 372
    names = {"Claude": True, "ChatGPT and Codex": True, "Cursor": False, "VS Code": False, "Antigravity": False}
    s.bar.show_apps([{"key": n, "name": n, "on": on} for n, on in names.items()])
    s.save("apps", TOP, (17, 32))


def update() -> None:
    s = Scene()
    s.bar.show_news("new", "0.5.0")
    s.save("update", TOP, (17, 32))


if __name__ == "__main__":
    Path(sys.argv[1]).mkdir(parents=True, exist_ok=True)
    for picture in (permission, plan, question, notes, apps, update):
        picture()
