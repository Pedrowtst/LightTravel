# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""A race for anyone who can use a computer: people, Lightsuit, or any other AI.

Every click needs a thought: find the card that belongs with another one. Nothing can be
prepared, because each deal is drawn from the system's randomness, and nothing can be read
except pixels, because the window tells accessibility tools nothing. The window keeps its
own time and score. A wrong click counts against you, so guessing loses.
"""

from __future__ import annotations

import argparse
import json
import random
import statistics
import sys
import time
from dataclasses import dataclass, field
from pathlib import Path

COLUMNS, ROWS = 6, 4
CARDS = COLUMNS * ROWS

_POOL = {
    # No "buy": Lightsuit asks a person before clicking that word, wherever it is.
    "opposite": "hot-cold day-night up-down big-small fast-slow rich-poor wet-dry open-closed "
    "first-last above-below win-lose push-pull full-empty early-late love-hate north-south "
    "black-white hard-soft strong-weak happy-sad war-peace before-after arrive-depart "
    "laugh-cry sweet-sour true-false begin-end deep-shallow expensive-cheap ancient-modern",
    "capital": "France-Paris Japan-Tokyo Italy-Rome Spain-Madrid Germany-Berlin Egypt-Cairo "
    "Portugal-Lisbon Greece-Athens Russia-Moscow China-Beijing Cuba-Havana Peru-Lima "
    "Canada-Ottawa Austria-Vienna Ireland-Dublin Norway-Oslo Kenya-Nairobi Poland-Warsaw "
    "Hungary-Budapest Thailand-Bangkok England-London Turkey-Ankara Iraq-Baghdad "
    "Sweden-Stockholm Nepal-Kathmandu Colombia-Bogota Chile-Santiago Iran-Tehran",
    "young": "dog-puppy cat-kitten cow-calf horse-foal sheep-lamb pig-piglet goat-kid "
    "duck-duckling hen-chick deer-fawn frog-tadpole swan-cygnet goose-gosling owl-owlet",
    "Portuguese": "house-casa book-livro milk-leite window-janela cheese-queijo street-rua "
    "green-verde blue-azul friend-amigo city-cidade school-escola door-porta fish-peixe "
    "snow-neve fire-fogo rain-chuva chair-cadeira table-mesa sea-mar star-estrela "
    "flower-flor strawberry-morango butter-manteiga shoe-sapato",
    "together": "lock-key needle-thread hammer-nail salt-pepper sun-moon king-queen "
    "doctor-hospital teacher-classroom pilot-airplane bee-honey spider-web bird-nest "
    "baker-bread farmer-tractor thunder-lightning toothbrush-toothpaste camera-photo "
    "author-novel judge-court chef-recipe sailor-boat tailor-suit",
}
POOL = [
    (kind, *pair.split("-")) for kind, pairs in _POOL.items() for pair in pairs.split()
]


def _sum(rng: random.Random) -> tuple[str, str]:
    a, b = rng.randrange(3, 13), rng.randrange(3, 13)
    return rng.choice(
        [
            (f"{a} times {b}", str(a * b)),
            (f"{a * 3} plus {b * 2}", str(a * 3 + b * 2)),
            (f"{a * 4 + b} minus {b}", str(a * 4)),
        ]
    )


def deal_one(rng: random.Random) -> tuple[str, str, list[str]]:
    """A question, its answer, and 24 cards of which exactly one is the answer."""
    if rng.random() < 0.25:
        question, answer = _sum(rng)
        n = int(answer)
        near = {n + d for d in (-10, -4, -3, -2, -1, 1, 2, 3, 4, 10)} - {n}
        cards = {str(v) for v in rng.sample(sorted(v for v in near if v > 0), 6)}
        kind = ""
    else:
        kind, *pair = rng.choice(POOL)
        rng.shuffle(pair)
        question, answer = pair
        # Several cards of the same sort, so knowing the topic is not enough.
        side = 1 if any(p[2] == answer for p in POOL) else 0
        same = [p[1 + side] for p in POOL if p[0] == kind and question not in p]
        cards = set(rng.sample(same, 8))
    others = [p for p in POOL if question not in p and not cards & set(p)]
    for p in rng.sample(others, CARDS - 1 - len(cards)):
        cards.add(rng.choice(p[1:]))
    dealt = [*cards, answer]
    rng.shuffle(dealt)
    return question, answer, dealt


def deal_board(rng: random.Random) -> tuple[dict[str, str], list[str]]:
    """Twelve pairs, shuffled. The dictionary gives each card's partner."""
    pairs = [p[1:] for p in rng.sample(POOL, 9)]
    while len(pairs) < 12:
        new = _sum(rng)
        if not any(set(new) & set(p) for p in pairs):
            pairs.append(new)
    partner = {a: b for a, b in pairs} | {b: a for a, b in pairs}
    dealt = list(partner)
    rng.shuffle(dealt)
    return partner, dealt


@dataclass
class Score:
    right: int = 0
    wrong: int = 0
    boards: int = 0
    thoughts: list[float] = field(default_factory=list)  # ms from a deal to its first hit

    def report(self, mode: str, seconds: float) -> dict:
        t = sorted(self.thoughts)
        return {
            "mode": mode,
            "seconds": round(seconds, 2),
            "right": self.right,
            "wrong": self.wrong,
            "right_per_minute": round(60 * self.right / seconds, 1),
            "net_per_minute": round(60 * (self.right - self.wrong) / seconds, 1),
            "deals": len(t),
            "think_ms_average": round(statistics.mean(t), 1) if t else None,
            "think_ms_median": round(statistics.median(t), 1) if t else None,
            "think_ms_p95": round(t[int(0.95 * len(t))], 1) if t else None,
        }


class Game:
    """The rules, without a window, so they can be tested on their own."""

    def __init__(self, board: bool, rng: random.Random | None = None) -> None:
        self.board, self.rng = board, rng or random.SystemRandom()
        self.score = Score()
        self.question = ""
        self.cards: list[str | None] = []
        self.picked: int | None = None
        self.deal()

    def deal(self) -> None:
        self.picked, self.fresh = None, True
        self.shown: float | None = None  # when the person could first see this deal
        if self.board:
            self._partner, cards = deal_board(self.rng)
        else:
            self.question, self._answer, cards = deal_one(self.rng)
        self.cards = list(cards)

    def click(self, index: int | None) -> None:
        """A click on a card, or beside them all."""
        now, card = time.perf_counter(), None if index is None else self.cards[index]
        if card is None or self.shown is None:
            self.score.wrong += 1
        elif not self.board:
            self._count(card == self._answer, 1, now)
            self.deal()
        elif self.picked is None:
            self.picked = index
        else:
            first, self.picked = self.picked, None
            hit = first != index and self._partner[self.cards[first]] == card
            self._count(hit, 2, now)
            if hit:
                self.cards[first] = self.cards[index] = None
                if not any(self.cards):
                    self.score.boards += 1
                    self.deal()

    def _count(self, hit: bool, clicks: int, now: float) -> None:
        if not hit:
            self.score.wrong += clicks
            return
        self.score.right += clicks
        if self.fresh:
            self.score.thoughts.append((now - self.shown) * 1000)
            self.fresh = False


def main(argv: list[str] | None = None) -> None:
    parser = argparse.ArgumentParser(prog="lightsuit pairs", description=__doc__)
    parser.add_argument("--board", action="store_true", help="match a full board of pairs")
    parser.add_argument("--seconds", type=float, default=60)
    parser.add_argument("--out", type=Path, help="save the result here, then close")
    parser.add_argument("--picture", type=Path, help=argparse.SUPPRESS)
    parser.add_argument("--unseen", action="store_true", help=argparse.SUPPRESS)
    args = parser.parse_args(argv)

    from PySide6.QtCore import QRectF, Qt, QTimer
    from PySide6.QtGui import QColor, QFont, QPainter, QRadialGradient
    from PySide6.QtWidgets import QApplication, QWidget

    app = QApplication.instance() or QApplication(sys.argv[:1])

    class Table(QWidget):
        CARD_W, CARD_H, GAP, EDGE, TOP = 126.0, 54.0, 9.0, 26.0, 156.0

        def __init__(self) -> None:
            on_top = Qt.WindowType.WindowStaysOnTopHint
            super().__init__(None, Qt.WindowType.Window if args.unseen else on_top)
            self.setAttribute(Qt.WidgetAttribute.WA_ShowWithoutActivating)
            self.setWindowTitle("Pairs")
            width = 2 * self.EDGE + COLUMNS * self.CARD_W + (COLUMNS - 1) * self.GAP
            height = self.TOP + ROWS * self.CARD_H + (ROWS - 1) * self.GAP + 62
            self.setFixedSize(int(width), int(height))
            self.game: Game | None = None
            self.began = self.ended = 0.0
            self.clock = QTimer(self, interval=1000, timeout=self._tick)

        def _place(self, index: int) -> QRectF:
            column, row = index % COLUMNS, index // COLUMNS
            x = self.EDGE + column * (self.CARD_W + self.GAP)
            return QRectF(
                x, self.TOP + row * (self.CARD_H + self.GAP), self.CARD_W, self.CARD_H
            )

        def _start_button(self) -> QRectF:
            return QRectF(self.width() / 2 - 90, self.height() / 2 - 32, 180, 64)

        def _tick(self) -> None:
            if time.perf_counter() - self.began < args.seconds:
                self.update(0, self.height() - 50, self.width(), 50)
                return
            self.clock.stop()
            self.ended = time.perf_counter()
            if args.out:
                mode = "board" if args.board else "one"
                result = self.game.score.report(mode, self.ended - self.began)
                args.out.write_text(json.dumps(result), encoding="utf-8")
                QTimer.singleShot(1500, self.close)
            self.update()

        def mousePressEvent(self, event) -> None:
            spot = event.position()
            if self.game is None:
                if self._start_button().contains(spot):
                    self.game = Game(args.board)
                    self.began = time.perf_counter()
                    self.clock.start()
            elif not self.ended:
                hit = (i for i in range(CARDS) if self._place(i).contains(spot))
                self.game.click(next(hit, None))
            self.update()

        def paintEvent(self, _event) -> None:
            p = QPainter(self)
            p.setRenderHints(QPainter.Antialiasing | QPainter.TextAntialiasing)
            felt = QRadialGradient(self.width() / 2, 0, self.width() * 0.8)
            felt.setColorAt(0, QColor("#1C6B52"))
            felt.setColorAt(1, QColor("#0D3F31"))
            p.fillRect(self.rect(), felt)
            if self.game is None:
                self._card(p, self._start_button(), "Start", "#FFD04A", 24)
                self._say(p, 60, "Every click needs a thought. Wrong ones count against you.")
            elif self.ended:
                self._result(p)
            else:
                self._play(p)
                if self.game.shown is None:
                    self.game.shown = time.perf_counter()
            p.end()

        def _play(self, p) -> None:
            g = self.game
            if g.board:
                self._say(p, 72, "Click the two cards that belong together.", 21)
            else:
                self._say(p, 26, "Click the card that belongs with this one.")
                box = QRectF(self.width() / 2 - 170, 50, 340, 80)
                self._card(p, box, g.question, "#FFD04A", 36)
            for i, word in enumerate(g.cards):
                if word is not None:
                    colour = "#FFD04A" if i == g.picked else "#FFFFFF"
                    self._card(p, self._place(i), word, colour, 19)
            left = max(0, args.seconds - (time.perf_counter() - self.began))
            score = f"{g.score.right} right, {g.score.wrong} wrong"
            self._say(p, self.height() - 30, f"{score}, {left:.0f} s left")

        def _result(self, p) -> None:
            r = self.game.score.report("", self.ended - self.began)
            self._say(p, self.height() / 2 - 60, f"{r['right_per_minute']:.0f}", 84)
            self._say(p, self.height() / 2 + 20, "right clicks a minute", 21)
            if r["deals"]:
                think = f"{r['think_ms_average']:.0f} ms to decide, {r['wrong']} wrong"
                self._say(p, self.height() / 2 + 60, think)

        def _card(self, p, box, text: str, colour: str, size: int) -> None:
            p.setPen(Qt.PenStyle.NoPen)
            p.setBrush(QColor(0, 0, 0, 70))
            p.drawRoundedRect(box.translated(0, 2.5), 7, 7)
            p.setBrush(QColor(colour))
            p.drawRoundedRect(box, 7, 7)
            p.setPen(QColor("#10201A"))
            p.setFont(self._font(size, QFont.Weight.DemiBold))
            p.drawText(box, Qt.AlignmentFlag.AlignCenter, text)

        def _say(self, p, y: float, text: str, size: int = 16) -> None:
            p.setPen(QColor("#D8EFE4"))
            p.setFont(self._font(size, QFont.Weight.Normal))
            line = QRectF(0, y - size, self.width(), size * 2)
            p.drawText(line, Qt.AlignmentFlag.AlignCenter, text)

        @staticmethod
        def _font(size: int, weight) -> QFont:
            font = QFont("Segoe UI Variable Display")
            font.setPixelSize(size)
            font.setWeight(weight)
            return font

    table = Table()
    if args.picture:  # for the documentation: one frame, no window
        table.game, table.began = Game(args.board), time.perf_counter()
        table.grab().save(str(args.picture))
        return
    screen = app.primaryScreen()
    if args.unseen:  # for tests: beyond the edge of the last screen
        table.move(screen.virtualGeometry().right() + 200, 100)
    else:
        room = screen.availableGeometry()
        table.move(room.center().x() - table.width() // 2, room.top() + 150)
    table.show()
    app.exec()


if __name__ == "__main__":
    main()
