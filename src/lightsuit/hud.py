# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Lightsuit's one control: a bar of glass that changes shape instead of opening windows.

It never narrates. A helmet sits in the bar, and what the AI does is visible in its light, which
leaves the visor, touches things on the screen and comes home.
Words appear only when a person has to answer, or asks to see the plan by pointing at it.
"""

from __future__ import annotations

import ctypes
import ctypes.wintypes
import math
import os
import re
import time
from collections.abc import Callable
from dataclasses import dataclass, field

from PySide6.QtCore import (
    QEasingCurve,
    QEvent,
    QPoint,
    QPropertyAnimation,
    QRect,
    QRectF,
    Qt,
    QTimer,
    Signal,
)
from PySide6.QtGui import (
    QColor,
    QFont,
    QFontMetrics,
    QIcon,
    QImage,
    QKeySequence,
    QPainter,
    QPalette,
    QPen,
    QPixmap,
    QShortcut,
)
from PySide6.QtWidgets import (
    QGraphicsOpacityEffect,
    QLineEdit,
    QPushButton,
    QWidget,
)

from .motion import Body, Callout, Cursor, Spring
from .place import ASSETS

STAGE_WIDTH, STAGE_HEIGHT = 620, 460
TOP = 12  # space above the bar
BAR, PILL = 48, 42  # heights
LOGO = 30  # the helmet
CARD, WORDS = 420, 62  # a card: its width, and where its words start
ROW = 38  # one app in the list
SHOW = 54  # the button that brings the window of an AI into sight
CARDS = {"review", "ask", "apps", "key", "news"}
TITLES = {
    "paused": "Paused", "apps": "Connect your AI apps",
    "key": "Talk to Lightsuit with Gemini",
}  # fmt: skip
ABOUT = {
    "apps": "They can then use this computer while you watch. Lightsuit asks you each time one starts.",
    "none": "No AI app was found on this computer yet. Any app that speaks MCP can use Lightsuit.",
    "key": "This needs a key from Google AI Studio. A free one costs nothing. While you use it, Google "
    "receives your screen and your voice, and may use them to improve its products on the free plan.",
}
NEWS = {  # what there is to say about updates, and which of its buttons fit
    "new": ("Lightsuit {} is out", "Updating takes a moment. Your settings stay, and your AI apps stay "
            "connected.", {"allow": "Update", "always": "What is new", "deny": "Not now"}),
    "source": ("Lightsuit {} is out", "This one runs from its source code, so bring it up to date with git "
               "pull and uv sync.", {"allow": "Done", "always": "What is new"}),
    "busy": ("Updating Lightsuit", "", {"deny": "Hide"}),
    "wait": ("Lightsuit {} is ready", "It starts as soon as the AI has finished.", {"deny": "Hide"}),
    "done": ("Lightsuit is up to date again", "This is version {}.", {"allow": "Done", "always": "What is new"}),
    "same": ("Lightsuit is up to date", "Version {} is the newest one.", {"allow": "Done"}),
    "trouble": ("Lightsuit has not changed", "", {"allow": "Done"}),
}  # fmt: skip
REST_LIGHT = math.atan2(-0.866, -0.5)


def text_font(size: int, weight=QFont.Weight.Normal, display=False) -> QFont:
    font = QFont("Segoe UI Variable " + ("Display" if display else "Text"))
    font.setPixelSize(size)
    font.setWeight(weight)
    return font


def icon_font(size: int) -> QFont:
    font = QFont("Segoe Fluent Icons")
    font.setFamilies(["Segoe Fluent Icons", "Segoe MDL2 Assets"])
    font.setPixelSize(size)
    return font


def helmet_pixels(scale: float) -> tuple[bytes, bytes, int]:
    """The helmet with and without its light, at exactly the pixels it takes up."""
    side, pictures = round(LOGO * scale), []
    for name in ("helmet", "helmet-empty"):
        image = QImage(str(ASSETS / f"{name}.png"))
        image = image.convertToFormat(QImage.Format_ARGB32_Premultiplied)
        image = image.scaled(side, side, Qt.IgnoreAspectRatio, Qt.SmoothTransformation)
        pictures.append(bytes(image.constBits()))
    return pictures[0], pictures[1], side


class HudStage:
    """Everything made of glass. Runs on the drawing thread, in physical pixels."""

    def __init__(self, scale: float) -> None:
        self.scale = scale
        self.bar = Body(0.38, 0.80, depth=17 * scale, bright=0)
        self.bar.light = False
        self._toned: list[Body] = []
        self.cursor = Cursor(scale)
        self.notes: list[Callout] = []
        self.level = Spring(0, 0.14, 0.9)
        self.angle = Spring(REST_LIGHT, 0.9, 0.95)
        self.inset = Spring(BAR / 2 * scale, 0.38, 0.80)  # the helmet, from the bar's left
        self.drop = Spring(BAR / 2 * scale, 0.38, 0.80)  # and from its top
        self.lit = Spring(1, 0.30, 0.95)
        self.picture: tuple[bytes, bytes, int] | None = None
        self.busy = self.driving = False
        self.home_in = 0.0

    @property
    def light(self) -> tuple[float, float]:
        return math.cos(self.angle.x), math.sin(self.angle.x)

    @property
    def helmet(self) -> tuple[float, ...] | None:
        """Where the helmet is, its size, how visible it is, and how much light is inside."""
        if not self.picture:
            return None
        bar, side = self.bar, self.picture[2]
        x = bar["x"] - bar["w"] / 2 + self.inset.x - side / 2
        y = bar["y"] - bar["h"] / 2 + self.drop.x - side / 2
        if not self._fast:
            x, y = round(x), round(y)  # sharp whenever it stands still
        return x + side / 2, y + side / 2, side, min(max(bar["opacity"], 0), 1), min(max(self.lit.x, 0), 1)

    @property
    def ambient(self) -> bool:
        """Only the slow light is moving, so half the frame rate is plenty."""
        return self.busy and not self._fast

    _fast = False

    def step(self, dt: float) -> bool:
        if self.home_in > 0:
            self.home_in -= dt
            if self.home_in <= 0:
                self.cursor.go_home()
        bar = self.bar
        if spot := self.helmet:
            self.cursor.home = (spot[0] - 0.05 * spot[2], spot[1])  # the middle of the visor
        else:
            self.cursor.home = (bar["x"], bar["y"] + bar["h"] * 0.25)
        fast = bar.step(dt)
        fast |= self.inset.step(dt, 0.1) | self.drop.step(dt, 0.1)
        fast |= self.cursor.step(dt)
        away = self.cursor.away
        self.lit.goal, self.lit.response = (0, 0.10) if away else (1, 0.30)
        fast |= self.lit.step(dt, 0.004)
        fast |= self.level.step(dt, 0.004)
        for note in self.notes:
            fast |= note.step(dt)
        self.notes = [n for n in self.notes if not n.gone]
        self._fast = fast or self.home_in > 0
        if self.busy:
            self.angle.x += 2.0 * dt  # one turn in about three seconds
            return True
        if self.angle.goal == REST_LIGHT and self.angle.x != REST_LIGHT:
            turns = math.floor((self.angle.x - REST_LIGHT) / math.tau + 0.5)
            self.angle.x -= turns * math.tau
        return self.angle.step(dt, 0.004) or self._fast

    def shapes(self):
        shapes = []
        if self.bar["opacity"] > 0.01:
            bar = self.bar.shape()
            swell = self.level.x * self.scale
            bar.x, bar.w = bar.x - 7 * swell, bar.w + 14 * swell
            bar.y, bar.h = bar.y - 2.5 * swell, bar.h + 5 * swell
            shapes.append(bar)
        shapes += self.cursor.shapes()
        return [s for note in self.notes for s in note.shapes()] + shapes

    def surfaces(self):
        """What carries text, so its colour can follow the desktop behind it."""
        self._toned = [self.bar, *(b for n in self.notes for b in (n.card, n.ring))]
        return [body.shape() for body in self._toned]

    def tone(self, levels: list[float]) -> bool:
        """Switch glass and text between light and dark, without flickering in between."""
        for body, level in zip(self._toned, levels):
            light = level > (0.50 if body.light else 0.62)
            if light != body.light or body.springs["bright"].goal != light:
                body.light = light
                body.to(0.5, 0.95, bright=light)
        return self.bar.light

    def spark(self) -> tuple[float, float]:
        """Where light comes from: the cursor while it is out, else the helmet's visor."""
        cursor = self.cursor
        return (cursor.body["x"], cursor.body["y"]) if cursor.out else cursor.home

    def act(self, kind: str, x=None, y=None, w=0.0, h=0.0, press=False, glide=0.12) -> None:
        """Show an action where it happens. The cursor stays out while an AI drives."""
        cursor = self.cursor
        if kind == "type":
            cursor.type_here(x, y)
        elif kind in {"up", "down"}:
            cursor.roll(x, y, kind == "down")
        else:
            cursor.aim(x, y, w, h, glide)
            if press:
                cursor.press_after(glide)
        self.home_in = 60.0 if self.driving else 1.4


@dataclass
class Drive:
    """What an AI is doing with the computer right now."""

    who: str = ""
    state: str = ""  # working, ask, review, paused, done
    steps: list[str] = field(default_factory=list)
    at: int = 0
    question: str = ""
    detail: str = ""
    id: str = ""
    hidden: bool = False  # the person cannot see the window it works in
    programs: list[int] = field(default_factory=list)  # may have the bar over them in full screen


class Bar(QWidget):
    """Text, icons and input. The glass behind them is drawn by GlassWindow."""

    brightness = Signal(bool)

    def __init__(
        self,
        screen: QRect,
        icon: QIcon,
        emit: Callable[[dict], None],
        glass=None,
        assistant: bool = True,
    ) -> None:
        super().__init__(
            None, Qt.Tool | Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint
        )
        self.setWindowTitle("Lightsuit")
        self.setWindowIcon(icon)
        self.setAttribute(Qt.WA_TranslucentBackground)
        self.setAttribute(Qt.WA_ShowWithoutActivating)
        self.setMouseTracking(True)
        self.setAccessibleName("Lightsuit desktop assistant")
        self.emit, self.glass, self.assistant = emit, glass, assistant
        self.screen_rect = screen
        self.stage = glass.stage if glass else None
        self.scale = self.stage.scale if self.stage else 1.0
        self.state = "READY"
        self.mic_on = self.paused = self.busy = self.sharing = False
        self.approval: tuple[str, str] | None = None
        self.drive = Drive()
        self.trouble = ""
        self.card = ""  # what the person opened: apps, key, or news about updates
        self.news = ("same", "", "")  # which news, about which version, and what else there is to say
        self.apps: list[dict] = []
        self.apps_note = ""
        self.app_buttons: list[QPushButton] = []
        self.closed = self.hovered = self.light = False
        self.quiet = False  # the person plays or watches something in full screen
        self._gone = False  # and the bar has left the screen for that
        self._changed_at = 0.0
        self.bar, self.panel = QRect(), QRect()
        self.view = ""
        self.level = 0.0
        self.prev_hwnd = 0
        self.drag: tuple[QPoint, QPoint] | None = None
        self.home: QPoint | None = None  # where to return after stepping aside
        self.setGeometry(
            screen.center().x() - STAGE_WIDTH // 2, screen.top(), STAGE_WIDTH, 80
        )

        self.content = QWidget(self)
        self.content.setAttribute(Qt.WA_TransparentForMouseEvents, False)
        self.content.setMouseTracking(True)
        self.veil = QGraphicsOpacityEffect(self.content)
        self.content.setGraphicsEffect(self.veil)
        self.fade = QPropertyAnimation(self.veil, b"opacity", self)
        self.fade.setEasingCurve(QEasingCurve.OutCubic)

        self.input = QLineEdit(self.content)
        self.input.setFont(text_font(17))
        self.input.setAccessibleName("Ask Lightsuit or type an instruction")
        self.input.setPlaceholderText("Ask anything")
        self.input.textChanged.connect(self._sync)
        self.input.returnPressed.connect(self._submit)
        self.input.installEventFilter(self)

        self.mic = self._button("\ue720", "Turn on microphone", self._toggle_mic)
        self.mic.setCheckable(True)
        self.close_button = self._button("\ue711", "Close Lightsuit", self._animate_close)
        self.stop = self._button("", "Stop", self.stop_action)
        self.allow = self._button("Allow", "Allow", lambda: self._answer("allow"))
        self.always = self._button(
            "Allow all like this", "Allow for this task", lambda: self._answer("always")
        )
        self.deny = self._button("Not now", "Do not allow", lambda: self._answer("deny"))
        self.resume = self._button("Continue", "Let the AI continue", self._hand_back)
        self.reveal = self._button("Show", "Show the window the AI works in", self._reveal)

        self.hold = QTimer(self, singleShot=True, interval=2600)
        self.hold.timeout.connect(self._expire)
        self.leave_timer = QTimer(self, singleShot=True, interval=220)
        self.leave_timer.timeout.connect(self._left)
        QShortcut(QKeySequence("Escape"), self, self._escape)
        QShortcut(QKeySequence("Ctrl+D"), self, self._toggle_mic)
        self.brightness.connect(self._on_brightness)
        if glass:
            glass.on_brightness = lambda levels: self.brightness.emit(
                self.stage.tone(levels)
            )
        self._paint_controls()
        self._sync()

    # --- what to show ---------------------------------------------------------------

    def _pick_view(self) -> str:
        if self.approval:
            return "review"
        if self.quiet and self.card in {"", "news"}:  # what nobody asked for can wait
            return "hidden"
        if self.drive.state in {"ask", "review", "paused", "done"}:
            return self.drive.state
        if self.drive.state == "working":
            return "plan" if self.hovered and self.drive.steps else "busy"
        if self.card:
            return self.card
        if not self.assistant or self.closed:
            return "hidden"
        if self.trouble:
            return "trouble"
        if self.input.text() or self.input.hasFocus():
            return "ready"
        if self.mic_on:
            return "busy" if self.busy else "voice"
        return "ready"  # also while working, so a task can be redirected by typing

    def _sync(self) -> None:
        view = self._pick_view()
        changed, self.view = view != self.view, view
        if self._gone and view != "hidden":
            self._gone = False
            self.show()
        if changed:
            self._changed_at = time.monotonic()
            self._dress(view)
        self._layout(view)
        if changed:
            self.fade.stop()
            self.fade.setDuration(230)
            self.fade.setStartValue(0.0)
            self.fade.setEndValue(1.0 if view != "hidden" else 0.0)
            self.fade.start()
        self.content.update()

    def _dress(self, view: str) -> None:
        """The same buttons and field serve every card, with the words that fit it."""
        words = NEWS[self.news[0]][2] if view == "news" else {}
        for button, usual in (
            (self.allow, {"apps": "Done", "key": "Save"}.get(view, "Allow")),
            (self.always, "Get a key" if view == "key" else "Allow all like this"),
            (self.deny, "Not now"),
        ):
            button.setText(words.get(self._role(button), usual))
        secret = QLineEdit.Password if view == "key" else QLineEdit.Normal
        if self.input.echoMode() != secret:
            self.input.blockSignals(True)
            self.input.clear()  # a key never shows up in the other field, or the reverse
            self.input.blockSignals(False)
            self.input.setEchoMode(secret)
            self.input.setPlaceholderText("Paste your key here" if view == "key" else "Ask anything")

    def _role(self, button: QPushButton) -> str:
        return {self.allow: "allow", self.always: "always", self.deny: "deny"}[button]

    def _layout(self, view: str) -> None:
        shown = {
            "ready": {self.input, self.mic},
            "voice": {self.stop},
            "busy": {self.stop},
            "plan": {self.stop},
            "review": {self.allow, self.deny, self.always},
            "ask": {self.allow, self.deny},
            "apps": {self.allow, *self.app_buttons[: len(self.apps)]},
            "key": {self.input, self.allow, self.always, self.deny},
            "paused": {self.resume, self.close_button},
            "trouble": {self.close_button},
            "news": {b for b in (self.allow, self.always, self.deny) if self._role(b) in NEWS[self.news[0]][2]},
        }.get(view, set())
        if view == "ready" and self.busy:
            shown.add(self.stop)
        if view == "ready" and self.hovered and not self.busy and not self.input.text():
            shown.add(self.close_button)
        if view == "review" and self.approval:
            shown.discard(self.always)
        if view in {"busy", "plan"} and self.drive.hidden:
            shown.add(self.reveal)
        for control in (
            self.input, self.mic, self.close_button, self.stop,
            self.allow, self.always, self.deny, self.resume, self.reveal, *self.app_buttons,
        ):  # fmt: skip
            control.setVisible(control in shown)

        w, h = self._size(view)
        x = (STAGE_WIDTH - w) // 2
        self.bar = QRect(x, TOP, w, h) if view != "hidden" else QRect()
        self.panel = QRect(self.bar) if view in CARDS else QRect()
        self.content.setGeometry(0, 0, STAGE_WIDTH, STAGE_HEIGHT)
        right, middle = x + w, TOP + h // 2
        if view == "ready":
            edge = right - 9
            for control in (self.stop, self.mic, self.close_button):
                if control in shown:
                    control.setGeometry(edge - 32, middle - 16, 32, 32)
                    edge -= 34
            self.input.setGeometry(x + 44, TOP + 5, edge - x - 48, h - 10)
        elif view in {"busy", "voice", "plan"}:
            self.stop.setGeometry(right - 37, TOP + PILL // 2 - 14, 28, 28)
            self.reveal.setGeometry(right - 43 - SHOW, TOP + PILL // 2 - 13, SHOW, 26)
        elif view == "trouble":
            self.close_button.setGeometry(right - 40, middle - 16, 32, 32)
        elif view == "paused":
            self.close_button.setGeometry(right - 40, middle - 15, 30, 30)
            self.resume.setGeometry(right - 40 - 92, middle - 15, 88, 30)
        elif view in CARDS:
            y, edge = TOP + h - 50, right - 16
            for button, row in zip(self.app_buttons, range(len(self.apps))):
                top = TOP + self._words() + row * ROW
                button.setGeometry(edge - 104, top + (ROW - 30) // 2, 104, 30)
            if view == "key":
                self.input.setGeometry(x + WORDS + 12, TOP + self._words() + 2, CARD - WORDS - 40, 34)
            for control, width in (
                (self.allow, 84), (self.always, 148 if view == "review" else 112 if view == "news" else 96),
                (self.deny, 88),
            ):  # fmt: skip
                if control in shown:
                    control.setGeometry(edge - width, y, width, 34)
                    edge -= width + 8
        self.resize(STAGE_WIDTH, max(self.bar.bottom() + 24, 40))
        self._mold(view)

    def _size(self, view: str) -> tuple[int, int]:
        if view == "ready":
            typed = QFontMetrics(self.input.font()).horizontalAdvance(self.input.text())
            return min(max(320, typed + 136), 580), BAR
        name = QFontMetrics(text_font(15)).horizontalAdvance(self._name())
        more = SHOW + 8 if self.drive.hidden else 0
        if view == "busy":
            return name + 100 + more, PILL
        if view == "voice":
            return 142, PILL
        if view == "done":
            return 80, PILL
        if view == "plan":
            lines = [self._step_text(s) for s in self.drive.steps]
            metrics = QFontMetrics(text_font(15))
            widest = max(map(metrics.horizontalAdvance, lines), default=0)
            wide = max(widest + 84, name + 120 + more, 230)
            return min(wide, 440), 50 + 28 * len(lines) + 8
        if view == "paused":
            return QFontMetrics(text_font(15)).horizontalAdvance(self._title()) + 202, BAR
        if view == "trouble":
            text = QFontMetrics(text_font(15)).horizontalAdvance(self.trouble)
            return min(text + 104, 580), BAR
        if view in CARDS:
            extra = {"apps": len(self.apps) * ROW + 10, "key": 40}.get(view, 0)
            return CARD, self._words() + extra + 58
        return 40, 40

    def _words(self) -> int:
        """How far down a card its title and explanation reach."""
        title = self._measure(self._title(), text_font(18, display=True))
        detail = self._measure(self._detail(), text_font(14))
        return 24 + title + (detail + 5 if detail else 0) + 12

    @staticmethod
    def _measure(text: str, font: QFont) -> int:
        if not text:
            return 0
        box = QFontMetrics(font).boundingRect(
            QRect(0, 0, CARD - WORDS - 22, 400), int(Qt.TextWordWrap), text
        )
        return min(box.height(), 132)

    def _name(self) -> str:
        return self.drive.who or "Lightsuit"

    def _title(self) -> str:
        if self.approval:
            return self.approval[1]
        if self.view == "news":
            return NEWS[self.news[0]][0].format(self.news[1])
        return TITLES.get(self.view) or self.drive.question

    def _detail(self) -> str:
        if self.view == "apps":
            return self.apps_note or ABOUT["apps" if self.apps else "none"]
        if self.view == "news":
            return self.news[2] or NEWS[self.news[0]][1].format(self.news[1])
        return "" if self.approval else ABOUT.get(self.view, self.drive.detail)

    @staticmethod
    def _step_text(step: str) -> str:
        return step if len(step) <= 46 else step[:45].rstrip() + "…"

    # --- glass ----------------------------------------------------------------------

    def _mold(self, view: str) -> None:
        """Give the glass its new shape. It flows there from whatever it was."""
        if not self.stage:
            return
        k, stage = self.scale, self.stage
        busy = view in {"busy", "plan"} or self.busy
        driving = bool(self.drive.state)
        if view == "hidden":
            x = (self.x() + STAGE_WIDTH / 2) * k

            def fold():
                stage.busy = stage.driving = False
                stage.home_in = 0.0
                stage.cursor.go_home()
                stage.bar.to(0.30, 0.95, w=34 * k, h=34 * k, y=-30 * k, x=x)
                stage.bar.to(0.34, 0.95, opacity=0)
                stage.inset.goal = stage.drop.goal = 17 * k

            self.glass.post(fold)
            return
        r = self.bar
        x, y = (self.x() + r.center().x() + 0.5) * k, (self.y() + r.center().y() + 0.5) * k
        w, h = r.width() * k, r.height() * k
        card = view in CARDS or view == "plan"
        radius = (26 if card else r.height() / 2) * k
        frost, depth = (11 if card else 6), (22 if card else 17) * k
        inset = (PILL / 2 if view == "plan" else 36 if card else r.height() / 2) * k

        def flow():
            bar = stage.bar
            if bar["opacity"] < 0.02:  # arrive as a drop falling from the top edge
                bar.jump(x=x, y=-22 * k, w=34 * k, h=34 * k, radius=17 * k, opacity=1)
                stage.inset.x = stage.drop.x = 17 * k
            bar.to(0.38, 0.80, x=x, y=y, w=w, h=h)
            bar.to(0.30, 0.95, radius=radius, frost=frost, depth=depth, opacity=1)
            bar.to(0.30, 0.95, tint=1.35 if card else 1)
            stage.inset.goal = stage.drop.goal = inset
            stage.busy, stage.driving = busy, driving
            if not driving and stage.home_in > 1.4:
                stage.home_in = 0.5

        self.glass.post(flow)

    def _on_brightness(self, light: bool) -> None:
        if light != self.light:
            self.light = light
            self._paint_controls()
            self.update()

    def avoid(self, spot: QRect) -> None:
        """Step aside when the AI needs what is under the bar, and come back after."""
        origin = self.home or self.pos()
        margin = self.bar.adjusted(-10, -10, 10, 10)
        if spot.intersects(margin.translated(origin)):
            if self.home is None:
                self.home = self.pos()
            self.move(origin.x(), spot.bottom() + 20 - TOP)
        elif self.home is not None:
            self.move(self.home)
            self.home = None
        else:
            return
        self._mold(self.view)

    def follow(self, screen: QRect) -> None:
        self.screen_rect = screen
        self.move(screen.center().x() - STAGE_WIDTH // 2, screen.top())
        self._mold(self.view)

    # --- painting -------------------------------------------------------------------

    def _ink(self, alpha: float = 0.96) -> QColor:
        color = QColor("#0E141B") if self.light else QColor("#FFFFFF")
        color.setAlphaF(alpha)
        return color

    def _paint_controls(self) -> None:
        ink, paper = ("#0E141B", "#FFFFFF") if self.light else ("#FFFFFF", "#10161E")
        soft = "rgba(14,20,27,%s)" if self.light else "rgba(255,255,255,%s)"
        self.input.setStyleSheet(
            f"QLineEdit{{background:transparent;border:none;color:{ink};"
            f"selection-background-color:{soft % 60}}}"
        )
        palette = self.input.palette()
        palette.setColor(QPalette.PlaceholderText, self._ink(0.62))
        palette.setColor(QPalette.Text, self._ink())
        self.input.setPalette(palette)
        plain = (
            f"QPushButton{{background:transparent;color:{ink};border:none;border-radius:%dpx}}"
            f"QPushButton:hover,QPushButton:focus{{background:{soft % 34}}}"
            f"QPushButton:pressed{{background:{soft % 60}}}"
        )
        for b in (self.mic, self.close_button):
            b.setFont(icon_font(16 if b is self.mic else 12))
            b.setStyleSheet(plain % 16)
        self.stop.setStyleSheet("QPushButton{background:transparent;border:none}")
        solid = (
            f"QPushButton{{background:{ink};color:{paper};border:none;border-radius:%dpx}}"
            "QPushButton:hover,QPushButton:focus{background:%s}"
        )
        quiet = (
            f"QPushButton{{background:{soft % 30};color:{ink};border:none;border-radius:%dpx}}"
            f"QPushButton:hover,QPushButton:focus{{background:{soft % 58}}}"
        )
        hover = "#2A333D" if self.light else "#DDE3E9"
        rows = [
            (b, (plain if app["on"] else quiet) % 15)
            for b, app in zip(self.app_buttons, self.apps)
        ]
        for b, style in (
            (self.allow, solid % (17, hover)), (self.resume, solid % (15, hover)),
            (self.always, quiet % 17), (self.deny, quiet % 17), (self.reveal, quiet % 13), *rows,
        ):  # fmt: skip
            b.setFont(text_font(13 if b is self.reveal else 14, QFont.Weight.Medium))
            b.setStyleSheet(style)

    def _button(self, title, description, callback) -> QPushButton:
        b = QPushButton(title, self.content)
        b.setAccessibleName(description)
        b.setToolTip(description)
        b.setCursor(Qt.PointingHandCursor)
        b.setAutoDefault(False)
        b.setFocusPolicy(Qt.TabFocus)
        b.clicked.connect(lambda: self._own_click() or callback())
        return b

    @staticmethod
    def _own_click() -> bool:
        """True for a click Lightsuit made itself. An AI must never press these buttons."""
        if os.name != "nt":
            return False
        from .fast_input import MARKER

        return ctypes.windll.user32.GetMessageExtraInfo() & 0xFFFFFFFF == MARKER

    def paintEvent(self, event) -> None:
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)
        if self.bar.isEmpty():
            return
        box, radius = QRectF(self.bar), min(self.bar.height() / 2, 26)
        p.setPen(Qt.NoPen)
        if self.glass:
            p.setBrush(QColor(0, 0, 0, 1))  # invisible, but it catches the mouse
        else:
            p.setBrush(QColor(246, 249, 252, 236) if self.light else QColor(30, 34, 40, 236))
        p.drawRoundedRect(box, radius, radius)
        p.setOpacity(self.veil.opacity())
        self._paint_view(p)

    def _paint_view(self, p: QPainter) -> None:
        view, r = self.view, self.bar
        if view in {"busy", "plan"}:
            p.setFont(text_font(15, QFont.Weight.Medium))
            p.setPen(self._ink())
            row = QRect(r.x() + 43, r.y(), r.width() - 84, PILL)
            p.drawText(row, int(Qt.AlignVCenter | Qt.AlignLeft), self._name())
            self._paint_stop(p)
        if view == "plan":
            self._paint_plan(p)
        elif view == "voice":
            self._paint_voice(p)
            self._paint_stop(p)
        elif view == "ready" and self.stop.isVisible():
            self._paint_stop(p)
        elif view == "done":
            p.setPen(QPen(self._ink(), 2.2, Qt.SolidLine, Qt.RoundCap, Qt.RoundJoin))
            c = QRectF(r).center() + QPoint(16, 0)
            p.drawPolyline(
                [c.toPoint() + QPoint(*q) for q in ((-6, 0), (-2, 5), (7, -5))]
            )
        elif view in {"paused", "trouble"}:
            p.setFont(text_font(15, QFont.Weight.Medium))
            p.setPen(self._ink())
            text = self._title() if view == "paused" else self.trouble
            p.drawText(r.adjusted(46, 0, -46, 0), int(Qt.AlignVCenter), text)
        elif view in CARDS:
            wrap = int(Qt.TextWordWrap)
            title, small = text_font(18, QFont.Weight.Medium, True), text_font(14)
            height = self._measure(self._title(), text_font(18, display=True))
            x, width = r.x() + WORDS, CARD - WORDS - 22
            p.setFont(title)
            p.setPen(self._ink())
            p.drawText(QRect(x, r.y() + 24, width, height + 4), wrap, self._title())
            if self._detail():
                p.setFont(small)
                p.setPen(self._ink(0.72))
                box = QRect(x, r.y() + 29 + height, width, 110)
                p.drawText(box, wrap, self._detail())
            if view == "apps":
                self._paint_apps(p)
            elif view == "key":
                p.setPen(Qt.NoPen)
                p.setBrush(self._ink(0.10))
                field = QRect(x, r.y() + self._words(), width + 6, 38)
                p.drawRoundedRect(field, 19, 19)

    def _paint_apps(self, p: QPainter) -> None:
        font = text_font(15, QFont.Weight.Medium)
        for i, app in enumerate(self.apps):
            row = QRect(self.bar.x() + WORDS, self.bar.y() + self._words() + i * ROW, 200, ROW)
            p.setFont(font)
            p.setPen(self._ink())
            p.drawText(row, int(Qt.AlignVCenter), app["name"])
            if app["on"]:
                p.setPen(QPen(self._ink(), 1.9, Qt.SolidLine, Qt.RoundCap, Qt.RoundJoin))
                at = QPoint(row.x() + QFontMetrics(font).horizontalAdvance(app["name"]) + 14, row.center().y() + 1)
                p.drawPolyline([at + QPoint(*q) for q in ((-4, 0), (-1, 3), (5, -4))])

    def _paint_stop(self, p: QPainter) -> None:
        c = QRectF(self.stop.geometry()).center()
        p.setPen(Qt.NoPen)
        p.setBrush(self._ink(1.0 if self.stop.underMouse() else 0.94))
        p.drawEllipse(c, 13, 13)
        p.setBrush(QColor("#FFFFFF" if self.light else "#10161E"))
        p.drawRoundedRect(QRectF(c.x() - 4.5, c.y() - 4.5, 9, 9), 2.2, 2.2)

    def _paint_voice(self, p: QPainter) -> None:
        p.setPen(Qt.NoPen)
        p.setBrush(self._ink())
        middle = self.bar.y() + PILL / 2
        for i, share in enumerate((0.5, 0.85, 1.0, 0.7, 0.4)):
            h = 4 + 17 * share * min(self.level * 1.6, 1)
            x = self.bar.x() + 45 + i * 8
            p.drawRoundedRect(QRectF(x, middle - h / 2, 3.4, h), 1.7, 1.7)

    def _paint_plan(self, p: QPainter) -> None:
        x, y = self.bar.x() + 20, self.bar.y() + 46
        for i, step in enumerate(self.drive.steps):
            now, done = i == self.drive.at, i < self.drive.at
            p.setFont(text_font(15, QFont.Weight.Medium if now else QFont.Weight.Normal))
            p.setPen(self._ink(0.98 if now else 0.7 if done else 0.82))
            row = QRect(x + 22, y + i * 28, self.bar.width() - 54, 28)
            p.drawText(row, int(Qt.AlignVCenter), self._step_text(step))
            middle = QPoint(x + 6, y + i * 28 + 14)
            if done:
                p.setPen(QPen(self._ink(0.7), 1.7, Qt.SolidLine, Qt.RoundCap))
                p.drawPolyline(
                    [middle + QPoint(*q) for q in ((-4, 0), (-1, 3), (5, -4))]
                )
            else:
                p.setPen(Qt.NoPen)
                p.setBrush(self._ink(0.98 if now else 0.4))
                p.drawEllipse(middle, 4 if now else 2, 4 if now else 2)

    # --- the person's input ---------------------------------------------------------

    def showEvent(self, e):
        super().showEvent(e)
        if os.name == "nt" and not self.testAttribute(Qt.WA_DontShowOnScreen):
            user32, window = ctypes.windll.user32, ctypes.c_void_p(int(self.winId()))
            user32.SetWindowDisplayAffinity(window, 0x11)
            # Otherwise Windows takes the keyboard from the window in front with every click on the bar, also when the
            # bar does not want it, and then nobody has it.
            styles, no_activate = -20, 0x08000000
            user32.SetWindowLongW(window, styles, user32.GetWindowLongW(window, styles) | no_activate)

    def nativeEvent(self, event_type, message):
        if os.name == "nt" and bytes(event_type) == b"windows_generic_MSG":
            msg = ctypes.wintypes.MSG.from_address(int(message))
            if msg.message == 0x21:  # WM_MOUSEACTIVATE
                self._remember_focus()
                return True, 3  # MA_NOACTIVATE
        return super().nativeEvent(event_type, message)

    def eventFilter(self, obj, event):
        if obj is self.input and event.type() == QEvent.MouseButtonPress:
            self.activateWindow()  # nothing else on the bar takes the keyboard
        if obj is self.input and event.type() in {QEvent.FocusIn, QEvent.FocusOut}:
            QTimer.singleShot(0, self._sync)
        return super().eventFilter(obj, event)

    def enterEvent(self, event):
        self.leave_timer.stop()
        if not self.hovered:
            self.hovered = True
            self._sync()

    def leaveEvent(self, event):
        self.leave_timer.start()

    def _left(self):
        self.hovered = False
        self._sync()

    def mousePressEvent(self, event):
        if event.button() == Qt.LeftButton and self.bar.contains(
            event.position().toPoint()
        ):
            self.drag = event.globalPosition().toPoint(), self.pos()

    def mouseMoveEvent(self, event):
        if self.drag:
            start, origin = self.drag
            spot = origin + event.globalPosition().toPoint() - start
            bounds = self.screen_rect
            half = STAGE_WIDTH // 2
            spot.setX(min(max(spot.x(), bounds.left() - half + 90), bounds.right() - half - 90))
            spot.setY(min(max(spot.y(), bounds.top()), bounds.bottom() - 90))
            self.move(spot)
            self._mold(self.view)

    def mouseReleaseEvent(self, event):
        moved = self.drag and (event.globalPosition().toPoint() - self.drag[0])
        self.drag = None
        if self.view == "voice" and (not moved or moved.manhattanLength() < 5):
            self.focus_pill_from_tray()

    def _remember_focus(self):
        if os.name == "nt":
            hwnd = ctypes.windll.user32.GetForegroundWindow()
            if hwnd and hwnd != int(self.winId()):
                self.prev_hwnd = hwnd

    def _return_focus(self):
        self.input.clearFocus()
        if (
            self.prev_hwnd
            and os.name == "nt"
            and ctypes.windll.user32.GetForegroundWindow() == int(self.winId())
        ):
            ctypes.windll.user32.SetForegroundWindow(ctypes.c_void_p(self.prev_hwnd))

    def focus_pill_from_tray(self):
        self._remember_focus()
        self.show()
        self.raise_()
        self.activateWindow()
        target = {"review": self.deny, "ask": self.deny, "apps": self.allow, "news": self.allow}.get(
            self.view, self.input
        )
        target.setFocus(Qt.ShortcutFocusReason)
        self._sync()

    def show_with_entrance(self, calm: bool = False):
        """Calm: the person is in the middle of something else, so leave them the keyboard."""
        self._remember_focus()
        self.show()
        self._sync()
        if self.assistant and not calm and not self.testAttribute(Qt.WA_DontShowOnScreen):
            self.focus_pill_from_tray()

    def _toggle_mic(self):
        self.mic.setChecked(self.mic_on)
        self.emit({"event": "toggle_mic"})

    def _submit(self):
        text = self.input.text().strip()
        if self.view == "key":
            self._save_key(text)
            return
        if text and not self.closed:
            self.input.clear()
            self._return_focus()
            self.trouble = ""
            self.set_status("ACTING")
            self.emit({"event": "user_text", "text": text})

    def _save_key(self, key: str) -> None:
        if re.fullmatch(r"[A-Za-z0-9_.\-]{20,200}", key):
            self.open_card("")
            self._return_focus()
            self.emit({"event": "key", "value": key})
        else:
            self.input.clear()
            self.input.setPlaceholderText("That is not a key. Paste it again")

    def open_card(self, card: str) -> None:
        self.card = card
        self._sync()

    def _escape(self):
        if self.view in {"review", "ask"}:
            self._answer("deny")
        elif self.card:
            self.open_card("")
        elif self.input.text():
            self.input.clear()
        elif self.busy or self.drive.state == "working":
            self.stop_action()
        else:
            self._animate_close()

    def stop_action(self):
        if self.drive.state in {"working", "paused"}:
            self.emit({"event": "drive_stop"})
            self.set_drive(Drive())
        elif self.mic_on and not self.busy:
            self.emit({"event": "toggle_mic"})
        else:
            self.emit({"event": "stop_action"})
            self.set_status("READY")

    def _answer(self, answer: str) -> None:
        if time.monotonic() - self._changed_at < 0.35:
            return  # the card has only just appeared under a hand that meant something else
        if self.view == "key":
            if answer == "allow":
                self._save_key(self.input.text().strip())
            elif answer == "always":
                self.emit({"event": "key_page"})
            else:
                self.open_card("apps" if self.apps else "")
            return
        self._return_focus()
        if self.view == "apps":
            self.open_card("")
            return
        if self.view == "news":
            if answer == "always":
                self.emit({"event": "update_page"})
            elif answer == "allow" and self.news[0] == "new":
                self.emit({"event": "update_now"})
                self.show_news("busy", note="Looking for the download")
            else:
                self.open_card("")
            return
        if self.approval:
            self._review(answer != "deny")
        elif self.drive.state in {"ask", "review"}:
            self.emit(
                {"event": "drive_answer", "id": self.drive.id, "answer": answer}
            )
            self.drive.state = "working" if answer != "deny" else ""
            self._sync()

    def _review(self, approved: bool) -> None:
        if self.approval:
            req_id = self.approval[0]
            self.emit(
                {"event": "approval_response", "id": req_id, "approved": approved}
            )
            self.clear_approval(req_id)

    def _reveal(self):
        self.emit({"event": "drive_show"})

    def _hand_back(self):
        self.emit({"event": "drive_resume"})
        self.drive.state = "working"
        self._sync()

    def _animate_close(self):
        if self.card:
            self.open_card("")
            return
        if self.drive.state == "paused":
            self.stop_action()
            return
        if self.trouble:
            self.trouble = ""
            self._sync()
            return
        if self.assistant:
            self.quit()

    def quit(self) -> None:
        if not self.closed:
            self.closed, self.card = True, ""
            self._return_focus()
            self.emit({"event": "close"})
            self._sync()

    def closeEvent(self, event):
        self._animate_close()
        super().closeEvent(event)

    # --- what the rest of Lightsuit tells the bar ----------------------------------------

    def set_drive(self, drive: Drive) -> None:
        self.drive = drive
        self.hold.stop()
        if self.home is not None and drive.state != "working":
            self.move(self.home)
            self.home = None
        if drive.state == "done":
            self.hold.start(1100)
        self._sync()

    def set_quiet(self, quiet: bool) -> None:
        """Stay away from a game or a film. A window over it, even an empty one, slows it down."""
        self.quiet = quiet
        self._sync()
        if self.view == "hidden" and quiet:
            QTimer.singleShot(450, self._go)  # once it has folded away

    def _go(self) -> None:
        if self.view == "hidden" and self.quiet and self.isVisible():
            self._gone = True
            self.hide()

    def show_apps(self, apps: list[dict], note: str = "") -> None:
        """The list of AI apps, opened from the tray or refreshed after a change."""
        self.apps, self.apps_note = apps, note
        while len(self.app_buttons) < len(apps):
            row = len(self.app_buttons)
            self.app_buttons.append(self._button("", "", lambda row=row: self._press_app(row)))
        for button, app in zip(self.app_buttons, apps):
            words = "Disconnect" if app["on"] else "Connect"
            if app["key"] == "voice":
                words = "Change key" if app["on"] else "Add a key"
            button.setText(words)
            button.setAccessibleName(f"{words}: {app['name']}")
            button.setToolTip("")
            button.setEnabled(True)
        self._paint_controls()
        self.open_card("apps")

    def show_news(self, state: str, version: str = "", note: str = "") -> None:
        """What there is to say about updates. Once hidden, only the end of it comes back."""
        if state in {"busy", "wait"} and self.news[0] in {"busy", "wait"} and self.card != "news":
            self.news = (state, version, note)
            return
        if state != self.news[0]:
            self._changed_at = time.monotonic()
        self.news, self.card = (state, version, note), "news"
        if self._pick_view() == "news":  # or "Update" would stand on the button that allows an AI something
            self._dress("news")
        self._sync()

    def _press_app(self, row: int) -> None:
        app = self.apps[row]
        if app["key"] == "voice":
            self.open_card("key")
            self.focus_pill_from_tray()  # ready to paste
            return
        self.app_buttons[row].setEnabled(False)  # until the answer comes back
        self.app_buttons[row].setText("…")
        kind = "app_disconnect" if app["on"] else "app_connect"
        self.emit({"event": kind, "key": app["key"]})

    def set_status(self, state: str, detail: str = "") -> None:
        self.state = state
        self.busy = state in {"ACTING", "SPEAKING", "APPROVAL", "THINKING"}
        if state == "ERROR":
            self.trouble = detail or "Lightsuit lost its connection"
        elif state in {"LISTENING", "ACTING"}:
            self.trouble = ""
        self._sync()

    def _expire(self):
        if self.drive.state == "done":
            self.set_drive(Drive())

    def set_sharing(self, active: bool) -> None:
        self.sharing = bool(active)
        self.setAccessibleDescription(
            "Screen shared with Gemini" if active else "Screen sharing off"
        )

    def set_pause_state(self, paused: bool) -> None:
        self.paused = paused
        self.input.setPlaceholderText("Paused" if paused else "Ask anything")

    def set_mic_state(self, active: bool) -> None:
        if active and not self.mic_on and not self.input.text():
            self._return_focus()
        self.mic_on = active
        self.mic.setChecked(active)
        name = "Mute microphone" if active else "Turn on microphone"
        self.mic.setAccessibleName(name)
        self.mic.setToolTip(name + "  (Ctrl+D)")
        self.set_audio_level(0.0)
        self._sync()

    def set_audio_level(self, value: float) -> None:
        self.level = max(0.0, min(1.0, value))
        if self.view == "voice":
            level = self.level
            if self.glass:
                self.glass.post(lambda: setattr(self.stage.level, "goal", level))
            self.update(self.bar)

    def show_approval(self, req_id: str, tool: str, summary: str) -> None:
        self.approval = (req_id, summary)
        self._sync()

    def clear_approval(self, req_id: str) -> None:
        if self.approval and self.approval[0] == req_id:
            self.approval = None
            self._sync()

    def grab_full_hud(self) -> QPixmap:
        return self.grab(self.bar.adjusted(-4, -4, 4, 4))
