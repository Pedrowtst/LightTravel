# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Draws Lightsuit over a picture of a desktop, without a screen and with a clock of its own.

Windows leaves Lightsuit out of every screenshot and recording, so that an AI never sees it. The
pictures and the film of it are made here, with the same glass, motion and text as on a screen.
"""

import ctypes as C
import math

from PySide6.QtCore import QEasingCurve, QPoint, QRect, Qt
from PySide6.QtGui import QIcon, QImage, QPainter, QRegion
from PySide6.QtWidgets import QApplication, QWidget

from lightsuit.com import HR, PTR
from lightsuit.glass import Glass
from lightsuit.hud import Bar, HudStage, helmet_pixels

app = QApplication.instance() or QApplication([])
C.windll.kernel32.SetPriorityClass(C.c_void_p(-1), 0x4000)  # it can wait, other work comes first


class Fade:
    """In place of Qt's animation, which follows the real clock."""

    def __init__(self, veil) -> None:
        self.veil, self.at, self.length = veil, 0.0, 0.0
        self.first = self.last = 1.0

    def stop(self) -> None:
        self.length = 0.0

    def setDuration(self, ms: int) -> None:  # noqa: N802
        self.length = ms / 1000

    def setStartValue(self, value: float) -> None:  # noqa: N802
        self.first = value

    def setEndValue(self, value: float) -> None:  # noqa: N802
        self.last = value

    def start(self) -> None:
        self.at = 0.0
        self.step(0.0)

    def step(self, dt: float) -> None:
        if self.length:
            self.at = min(self.at + dt, self.length)
            share = QEasingCurve(QEasingCurve.OutCubic).valueForProgress(self.at / self.length)
            self.veil.setOpacity(self.first + (self.last - self.first) * share)


class Studio:
    """The bar, the light and their glass. To the bar, this is the window that draws glass."""

    on_brightness = None

    def __init__(self, width: int, height: int, scale: float = 1.25, assistant=False) -> None:
        self.size, self.scale = (width, height), scale
        device, context = PTR(), PTR()
        create = C.WinDLL("d3d11").D3D11CreateDevice
        create.restype = HR
        create(None, 1, None, 0, None, 0, 7, C.byref(device), None, C.byref(context))
        self.glass = Glass(device, context, width, height, scale)
        self.stage = HudStage(scale)
        self.stage.picture = helmet_pixels(scale)
        self.glass.set_helmet(*self.stage.picture)
        self.texture = self.glass.texture(width, height, bind=0x20)
        self.target = self.glass.target(self.texture)
        self.events: list[dict] = []
        area = QRect(0, 0, round(width / scale), round(height / scale))
        self.bar = Bar(area, QIcon(), self.events.append, self, assistant)
        self.bar.setAttribute(Qt.WA_DontShowOnScreen)
        self.bar.show()
        self.bar.fade = self.fade = Fade(self.bar.veil)
        self.bar.hold.setInterval(10**8)

    def post(self, change) -> None:
        change()

    def step(self, dt: float) -> None:
        for _ in range(4):
            self.stage.step(dt / 4)
        self.fade.step(dt)

    def settle(self, seconds: float = 2.5) -> None:
        for _ in range(int(seconds * 60)):
            self.step(1 / 60)

    def frame(self, desk: QImage) -> QImage:
        """The desktop with Lightsuit over it."""
        width, height = self.size
        self._match_brightness(desk)
        self.glass.set_desk(pixels=bytes(desk.constBits()))
        self.glass.draw(self.target, self.stage.shapes(), self.stage.light, self.stage.helmet)
        pixels = self.glass.read(self.texture)
        glass = QImage(pixels, width, height, 4 * width, QImage.Format_ARGB32_Premultiplied)
        bar = self.bar
        words = QImage(
            math.ceil(bar.width() * self.scale), math.ceil(bar.height() * self.scale),
            QImage.Format_ARGB32_Premultiplied,
        )  # fmt: skip
        words.setDevicePixelRatio(self.scale)
        words.fill(0)
        bar.render(words, QPoint(), QRegion(), QWidget.RenderFlag.DrawChildren)
        words.setDevicePixelRatio(1)
        out = desk.copy()
        painter = QPainter(out)
        painter.drawImage(0, 0, glass)
        painter.drawImage(round(bar.x() * self.scale), round(bar.y() * self.scale), words)
        painter.end()
        return out

    def _match_brightness(self, desk: QImage) -> None:
        """Dark text on a bright desktop and the other way round, as on the real screen."""
        surfaces, (width, height) = self.stage.surfaces(), self.size
        levels = []
        for s in surfaces:
            box = QRect(round(s.x - s.w / 2), round(s.y - s.h / 2), max(1, round(s.w)), max(1, round(s.h)))
            box = box.intersected(QRect(0, 0, width, height))
            if box.isEmpty():
                levels.append(0.5)
                continue
            dot = desk.copy(box).scaled(1, 1, Qt.IgnoreAspectRatio, Qt.SmoothTransformation)
            levels.append(dot.pixelColor(0, 0).lightnessF())
        self.bar._on_brightness(self.stage.tone(levels))
