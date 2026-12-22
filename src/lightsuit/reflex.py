# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Loops fast enough to live beside a window: see a change, decide, click.

on_sight() reacts to a colour or a look-alike within milliseconds. by_rule() reads the words,
and a quick model decides what the rule calls for, every single time. by_look() shows that model
the picture itself, for things without words. When these two cannot go on, they hand back to the
AI in charge and say why, instead of waiting for a change that never comes.
"""

from __future__ import annotations

import asyncio
import math
import threading
import time
from collections import Counter
from collections.abc import Callable
from concurrent.futures import Future, ThreadPoolExecutor
from dataclasses import dataclass, field, replace
from functools import partial

import httpx
import numpy as np

from .judge import Busy, Choice, Judge, Map
from .screen import Shot
from .vision import Item, phrases, read_labels
from .win_control import frame_of
from .window_screen import Unseen, WindowScreen

SURE = 0.6  # below this the model hesitates between two things
PATIENCE_S = 0.9  # a reply this late is probably lost, so the question is asked once more
PATIENCE_LOOK_S = 1.6  # the same for a picture, which takes the model longer
UNSURE_S = 0.6  # how long an unclear screen gets to become a clear one
SILENT_S = 5.0  # how long the words may stay the same after a click that should change them
STAYS_S = 0.25  # how long something clicked may take to go away
MOST, MOST_PAIRS = 255, 80  # words in the area, so that a decision stays quick
MOVED = 10  # the average change of a spot's pixels, of 255, that means it is not the same
BESIDE = 110, 28  # pixels around a place, within which the words say what a click there does


@dataclass
class Reading:
    """The words in an area, and where they are."""

    image: np.ndarray
    appeared: float
    items: dict[str, Item]
    text: str


@dataclass
class Run:
    """What a reflex did, measured."""

    clicks: int = 0
    seconds: float = 0.0
    delays: list[float] = field(default_factory=list)  # ms, from a change to its first click
    paused: float = 0.0  # seconds the model's provider made it wait
    trouble: str = ""


class Refused(Exception):
    """A click that Lightsuit will not make on its own. The text says why."""


class Eye:
    """The newest picture of one area of one window, wherever that window is."""

    def __init__(
        self, source: WindowScreen, area: tuple[int, int, int, int],
        theirs: Callable[[], bool] = lambda: False,
    ) -> None:  # fmt: skip
        left, top, right, bottom = self.area = area
        self.theirs = theirs  # whether the person is clicking or typing in it right now
        self.image = source.grab().array()[top:bottom, left:right]
        self.appeared = time.perf_counter()
        self.gone = ""  # why the window can no longer be seen
        self._source, self._seen = source, 0

    def blink(self) -> bool:
        """Take in the newest picture. False when nothing in the area changed."""
        try:
            news = self._source.watch(self.area, self._seen)
        except Unseen as why:
            self.gone = str(why)
            return False
        if news is None:
            return False
        raw, appeared, self._seen = news
        new = np.frombuffer(raw, np.uint8).reshape(self.image.shape)
        if np.array_equal(new, self.image):
            return False
        self.image, self.appeared = new, appeared
        return True

    def wait(self, enough: Callable[[], bool]) -> bool:
        """Until the area changes, which is True, or until there has been enough waiting."""
        while not self.blink():
            if self.gone or enough():
                return False
            time.sleep(0.0004)
        return True

    def spot(self, x: float, y: float) -> tuple[int, int]:
        """Where a place in the picture is on the screen now. The window may have been moved."""
        left, top, _, _ = frame_of(self._source.window)
        return int(left + self.area[0] + x), int(top + self.area[1] + y)

    def since(self, appeared: float) -> float:
        """Milliseconds since a picture was on the display. It can get here even earlier."""
        return max(0.0, (time.perf_counter() - appeared) * 1000)

    def same(self, before: np.ndarray, item: Item) -> bool:
        x, y = max(int(item.left), 0), max(int(item.top), 0)
        box = np.s_[y : y + max(int(item.height), 4), x : x + max(int(item.width), 4), :3]
        change = np.abs(before[box].astype(np.int16) - self.image[box])
        return change.mean(axis=(0, 1)).max() < MOVED


def lay_out(found: list[Item]) -> tuple[dict[str, Item], str]:
    """Give every item a name of its own, and write them down the way they are placed."""
    name_of = {id(i): " ".join(i.text.split())[:100].strip() for i in found}
    twice = Counter(name_of.values())
    seen: Counter[str] = Counter()
    names, lines, last = {}, [], None
    for item in sorted(found, key=lambda i: i.middle[1]):
        if last is None or item.middle[1] - last > 0.6 * item.height:
            lines.append([])
            last = item.middle[1]
        lines[-1].append(item)
    rows = []
    for line in lines:
        row = []
        for item in sorted(line, key=lambda i: i.left):
            name = name_of[id(item)]
            if twice[name] > 1:
                seen[name] += 1
                name += f" ({seen[name]})"
            names[name] = item
            row.append(name)
        rows.append(" | ".join(row))
    return names, "\n".join(rows)


def on_sight(
    eye: Eye, find, act, stop: threading.Event, times: int, seconds: float
) -> Run:
    """React each time find() sees something in a new image."""
    run, start, handled = Run(), time.perf_counter(), None
    over = lambda: (  # noqa: E731
        stop.is_set() or run.clicks >= times or time.perf_counter() - start > seconds
    )
    while not (over() or eye.gone):
        if eye.theirs():
            eye.wait(lambda: over() or not eye.theirs())
            continue
        spot = find(eye.image)
        # Something that stays in place has been dealt with already.
        if spot and not (handled and math.dist(handled, spot) < 6):
            try:
                if not act(*eye.spot(*spot)):
                    continue  # too late for this one, so look again
            except Refused as no:
                run.trouble = str(no)
                break
            run.delays.append(eye.since(eye.appeared))
            run.clicks += 1
        handled = spot
        eye.wait(over)
    run.trouble = run.trouble or eye.gone
    run.seconds = time.perf_counter() - start
    return run


class _Questions:
    """Asks the quick model without standing still, so that the screen stays in sight."""

    def __init__(
        self, judge: Judge, run: Run, over, stop: threading.Event, end: float, patience: float
    ) -> None:  # fmt: skip
        self._judge, self._run, self._over, self._stop, self._end = judge, run, over, stop, end
        self._patience = patience
        self._threads = ThreadPoolExecutor(3, "lightsuit-judge")

    def ask(self, question: Callable[[], Choice], outdated: Callable[[], bool]) -> Choice | None:
        """The answer. None when it is about the past, or when there was not one.

        A model that asks for a pause gets it. One that fails puts an end to the run.
        """
        asked, replies = time.perf_counter(), [self._threads.submit(question)]
        while not (reply := _first(replies)):
            if outdated() or self._over():
                return None
            if len(replies) == 1 and time.perf_counter() - asked > self._patience:
                replies.append(self._threads.submit(question))
            time.sleep(0.0004)
        try:
            return reply.result()
        except Busy as busy:
            began = time.perf_counter()
            self._stop.wait(min(busy.seconds, max(0, self._end - began)))
            self._run.paused += time.perf_counter() - began
        except (httpx.HTTPError, KeyError, ValueError) as exc:
            self._run.trouble = f"{self._judge.name} did not answer ({type(exc).__name__})."
        return None

    def close(self) -> None:
        self._threads.shutdown(wait=False, cancel_futures=True)


def by_rule(
    eye: Eye, judge: Judge, rule: str, pairs: bool, act, stop: threading.Event,
    times: int, seconds: float, guess: bool = False,
) -> Run:  # fmt: skip
    """Read the area, let the model decide, click, and again whenever the words change.

    act(x, y, item) clicks. It says False when the moment has passed, and raises Refused to end
    the run. With pairs, the model matches everything on screen at once. With guess, it clicks
    its favourite when it hesitates.
    """
    run, start = Run(), time.perf_counter()
    over = lambda: (  # noqa: E731
        stop.is_set() or run.clicks >= times or time.perf_counter() - start > seconds
    )
    apart: set[frozenset[str]] = set()  # pairs that did not go together after all
    done = ""  # words that need nothing more, unless they stay for too long
    until, why = math.inf, ""  # how long that is, and what to say then
    known: tuple[str, Choice] | None = None  # an answer that could not be carried out yet
    moved = 0
    model = _Questions(judge, run, over, stop, start + seconds, PATIENCE_S)
    with asyncio.Runner() as reader:

        def read() -> Reading:
            height, width = eye.image.shape[:2]
            shot = Shot(eye.image.tobytes(), width, height)
            words = phrases(reader.run(read_labels(shot)), shot)
            return Reading(eye.image, eye.appeared, *lay_out(words))

        def rest(limit: float = math.inf, reason: str = "") -> None:
            nonlocal done, until, why, known
            done, until, why, known = now.text, time.perf_counter() + limit, reason, None

        now: Reading | None = None
        while not (over() or eye.gone):
            if eye.theirs():  # the person is busy in there, so wait and look again
                eye.wait(lambda: over() or not eye.theirs())
                eye.blink()
                now = None
                continue
            if now is None:
                now = read()
            if now.text == done or len(now.items) < 2:
                late = lambda: now.text == done and time.perf_counter() > until  # noqa: E731
                if eye.wait(lambda: over() or late()):
                    now = read()
                elif late() and not over():
                    run.trouble = why
                    break
                continue
            if len(now.items) > (MOST_PAIRS if pairs else MOST):
                run.trouble = "There are too many words in that area. Choose a smaller one."
                break

            if known and known[0] == now.text:
                choice = known[1]
            else:
                moved, fresh = 0, now

                def moved_on() -> bool:
                    nonlocal fresh
                    if eye.blink():
                        fresh = read()
                    return bool(eye.gone) or fresh.text != now.text

                ask = partial(judge.match, apart=frozenset(apart)) if pairs else judge.pick
                choice = model.ask(partial(ask, rule, now.text, list(now.items)), moved_on)
                if run.trouble:
                    break
                if moved_on() or choice is None:
                    now = fresh
                    continue
                now = replace(fresh, appeared=now.appeared)  # the same words, seen last
            if choice.sure < SURE and not (guess and choice.clicks):
                rest(UNSURE_S, _doubt(judge.name, choice))
                continue

            clicked, steady = [], True
            for group in choice.clicks:
                items = [now.items[name] for name in group]
                eye.blink()
                steady = not (eye.gone or eye.theirs())
                steady = steady and all(eye.same(now.image, item) for item in items)
                if over() or not steady:
                    break
                try:
                    for item in items:
                        steady = act(*eye.spot(*item.middle), item)
                        if not steady:
                            break
                        run.clicks += 1
                except Refused as no:
                    run.trouble = str(no)
                    break
                if not steady:
                    break
                if not clicked:
                    run.delays.append(eye.since(now.appeared))
                clicked.append(group)
                if pairs:  # see each pair take effect before the next
                    limit = time.perf_counter() + 0.06
                    eye.wait(lambda: over() or time.perf_counter() > limit)
            if run.trouble:
                break
            if not steady and not clicked:  # it moved or changed colour, so look again
                known, moved = (now.text, choice), moved + 1
                if moved > 20:
                    run.trouble = f"“{choice.clicks[0][0]}” does not hold still."
                    break
                pause = time.perf_counter() + 0.05
                eye.wait(lambda: over() or time.perf_counter() > pause)
                now = None
                continue
            if pairs and clicked:
                before, now, limit = now, read(), time.perf_counter() + STAYS_S
                stay = lambda: [g for g in clicked if _stays(before, now, g)]  # noqa: E731
                while stay() and eye.wait(lambda: over() or time.perf_counter() > limit):
                    now = read()
                apart |= {frozenset(group) for group in stay()}
                continue
            last = clicked[-1][0] if clicked else ""
            silence = f"Nothing there has changed since the click on “{last}”."
            rest(SILENT_S, silence) if clicked else rest()
    model.close()
    run.trouble = run.trouble or eye.gone
    run.seconds = time.perf_counter() - start
    return run


def by_look(
    eye: Eye, judge: Judge, rule: str, act, stop: threading.Event,
    times: int, seconds: float, guess: bool = False,
) -> Run:  # fmt: skip
    """Show the model the area, click where it says, and again whenever the picture changes.

    act(x, y, item) is the same as for by_rule(). The item's text is what stands beside that
    place, read here, so that act can refuse what needs the person.
    """
    run, start = Run(), time.perf_counter()
    over = lambda: (  # noqa: E731
        stop.is_set() or run.clicks >= times or time.perf_counter() - start > seconds
    )
    model = _Questions(judge, run, over, stop, start + seconds, PATIENCE_LOOK_S)
    clicked: tuple[np.ndarray, Item] | None = None  # the last place, as it looked before
    moved = 0

    def rest(limit: float = math.inf, reason: str = "") -> None:
        """Until the picture changes. When that takes too long, the run ends with the reason."""
        end = time.perf_counter() + limit
        if not eye.wait(lambda: over() or time.perf_counter() > end) and not over():
            run.trouble = reason

    with asyncio.Runner() as reader:

        def beside(x: float, y: float) -> str:
            """The words within reach of a place."""
            height, width = eye.image.shape[:2]
            left, right = max(int(x) - 2 * BESIDE[0], 0), min(int(x) + 2 * BESIDE[0], width)
            top, bottom = max(int(y) - 2 * BESIDE[1], 0), min(int(y) + 2 * BESIDE[1], height)
            part = eye.image[top:bottom, left:right]
            shot = Shot(part.tobytes(), right - left, bottom - top)
            return " ".join(
                item.text
                for item in phrases(reader.run(read_labels(shot)), shot)
                if abs(left + item.left + item.width / 2 - x) < BESIDE[0] + item.width / 2
                and abs(top + item.top + item.height / 2 - y) < BESIDE[1] + item.height / 2
            )

        while not (over() or eye.gone or run.trouble):
            if eye.theirs():  # the person is busy in there, so wait and look again
                eye.wait(lambda: over() or not eye.theirs())
                eye.blink()
                continue
            if clicked and not eye.same(*clicked):
                clicked = None  # it has changed since, so it may be clicked again
            image, appeared, view = eye.image, eye.appeared, Map(eye.image)
            choice = model.ask(partial(judge.find, rule, view), lambda: bool(eye.gone))
            if choice is None:
                continue
            if choice.sure < SURE and not (guess and choice.clicks):
                rest(UNSURE_S, f"{judge.name} was not sure here. Look at it and decide with act.")
                continue
            if not choice.clicks:
                rest()
                continue
            place = Item("place", choice.clicks[0][0], *view.box(choice.clicks[0][0]))
            eye.blink()
            if over() or eye.gone or eye.theirs():
                continue
            if not eye.same(image, place):  # what was there has gone or moved, so look again
                moved += 1
                if moved > 20:
                    run.trouble = "It does not hold still long enough to be clicked."
                continue
            if clicked and clicked[1] == place:
                rest(SILENT_S, "Nothing there has changed since the last click.")
                continue
            x, y = place.middle
            try:
                if not act(*eye.spot(x, y), replace(place, text=beside(x, y))):
                    continue
            except Refused as no:
                run.trouble = str(no)
                break
            run.clicks += 1
            run.delays.append(eye.since(appeared))
            clicked, moved, end = (image, place), 0, time.perf_counter() + STAYS_S
            while eye.same(*clicked) and eye.wait(lambda: over() or time.perf_counter() > end):
                pass  # until the click shows
    model.close()
    run.trouble = run.trouble or eye.gone
    run.seconds = time.perf_counter() - start
    return run


def _stays(before: Reading, now: Reading, group: tuple[str, ...]) -> bool:
    """Whether these are still where they were. The same words elsewhere are new ones."""
    return all(
        name in now.items
        and math.dist(before.items[name].middle, now.items[name].middle) < before.items[name].height
        for name in group
    )


def _doubt(name: str, choice: Choice) -> str:
    if not choice.clicks:
        return f"{name} could not tell what the rule means for this screen. Decide with act."
    best = " with ".join(f"“{word}”" for word in choice.clicks[0])
    other = f", or perhaps “{choice.rival}”" if choice.rival else ""
    return f"{name} was not sure here. Its best guess is {best}{other}. Decide with act."


def _first(replies: list[Future]) -> Future | None:
    """The reply that came first. A failure counts only when no other can still come."""
    done = [r for r in replies if r.done()]
    good = [r for r in done if r.exception() is None]
    return good[0] if good else done[0] if len(done) == len(replies) else None


def color_finder(rgb: tuple[int, int, int], tolerance: int = 26):
    """The middle of the first patch of a colour."""
    want = np.array(rgb[::-1], np.int16)

    def find(px: np.ndarray) -> tuple[int, int] | None:
        step = 2 if px.shape[0] * px.shape[1] < 1_000_000 else 3
        near = np.abs(px[::step, ::step, :3].astype(np.int16) - want) < tolerance
        ys, xs = np.nonzero(near.all(axis=2))
        if len(ys) < 6:
            return None
        patch = (ys - ys[0] < 90 // step) & (np.abs(xs - xs[0]) < 90 // step)
        return int(xs[patch].mean() * step), int(ys[patch].mean() * step)

    return find


def image_finder(sample: np.ndarray, threshold: float = 0.90):
    """The middle of the best match for a small picture, by normalized correlation."""
    gray = lambda px: px[..., :3].astype(np.float32) @ (0.114, 0.587, 0.299)  # noqa: E731
    want = gray(sample)
    want = want - want.mean()
    power, (h, w) = float((want**2).sum()), want.shape
    if power < 10 * h * w:
        raise ValueError("That area is one flat colour. React to the colour instead.")
    kernel: dict[tuple[int, int], np.ndarray] = {}

    def find(px: np.ndarray) -> tuple[int, int] | None:
        image = gray(px)
        if image.shape[0] < h or image.shape[1] < w:
            return None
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
        y, x = np.unravel_index(int(score.argmax()), score.shape)
        return (int(x) + w // 2, int(y) + h // 2) if score[y, x] >= threshold else None

    return find
