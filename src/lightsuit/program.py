# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""The world of a script: what it can see in one window, and what the AI's hands can do there.

A script looks, decides and acts in a loop, up to the speed of the display and without any model.
So an AI that needs seconds for a thought can still play a game it has never seen: it works out
the rules, writes them down once, and Lightsuit carries them out. What a script can reach is what
stands in WORDS below, and nothing else.
"""

from __future__ import annotations

import contextlib
import ctypes as C
import threading
import time
from collections.abc import Callable
from ctypes import wintypes as W
from dataclasses import replace
from functools import partial
from typing import Any

import numpy as np

from .explore import Moved, Steps, Watcher, in_both, what_changed, what_moved
from .fast_input import key_codes
from .finders import Patch, color_mask, likeness, nearest_color, patches, same_colors
from .guard import Alarm
from .hands import Hands, Late, Unreachable, way_along
from .interaction import blocked, sensitive
from .judge import Choice, Judge, Map, Photo
from .reflex import PATIENCE_LOOK_S, SURE, Eye, Refused, Run, Words, _Questions
from .script import Module, Over, Record, Script, Trouble, briefly, in_words, place
from .vision import Item

LOOK_S = 0.1  # a look waits at most this long for something new, so that a script can also count time
AFTER_S = 2.0  # for the last words of a script, once its time is up
STALE_S = 3.0  # what a script reads this long after its last look is about the past
MANY = 400  # things of one colour
NOTES, LETTERS = 60, 240
VALUES = 700  # letters about what its names stand for in the end
EXACT = 4  # so close is a colour to one that was read from the screen, and not guessed
MOMENTS = 12  # pictures that are kept from while it runs
ROOM = 1_000_000_000  # bytes that it may fill
SMALL, WIDE = 700_000, 3_000_000  # pixels, up to which every one, or every second one, is looked at
PAUSE_S, QUIET_S, TRY_S = 0.1, 0.15, 0.25  # explore() lets things end, only watches, and tries something
EFFECT_S = 0.1  # after this, one can see what a key did
USUAL, OTHERS = ("left", "right", "up", "down", "space"), ("w", "a", "s", "d")  # what it tries by itself
WAY_BACK = dict(zip("left right up down w a s d".split(), "right left down up s d w a".split()))


class Spot(Record):
    """Something that a script has found. Its places are pixels of the AI's last screenshot."""

    __slots__ = ("x", "y", "left", "top", "right", "bottom", "width", "height", "size", "color", "text")
    parts = frozenset(__slots__)

    def __init__(self, x: float, y: float, box: tuple[float, ...], size=0.0, color="", text="") -> None:
        self.left, self.top, self.right, self.bottom = (round(side, 1) for side in box)
        self.x, self.y = round(x, 1), round(y, 1)
        self.width, self.height = round(box[2] - box[0], 1), round(box[3] - box[1], 1)
        self.size, self.color, self.text = round(size), color, text

    def __repr__(self) -> str:
        what = f"“{self.text}” " if self.text else f"{self.color} " if self.color else ""
        return f"<{what}at {self.x:g},{self.y:g} size {self.width:g}x{self.height:g}>"


class World:
    """One window for one run of a script."""

    WORDS = (
        "look settle things like color is_color alike words read find ask press hold release click move "
        "drag scroll type wait note stop seconds explore"
    ).split()
    TIMED = "settle things like words read find ask press click drag scroll type wait".split()
    KNOWN = (*WORDS, "numbers", "distance", "width", "height", "memory", "print", "time")
    READING = set("look things like color is_color alike words read find ask explore".split())

    def __init__(
        self, eye: Eye, hands: Hands, window: int, last: np.ndarray, scale: float, origin: tuple[int, int],
        keys: set[str], seconds: float, stop: threading.Event, judge: Judge | None = None,
        touch: Callable[[int, int, tuple[float, float]], None] = lambda x, y, size: None,
        part: tuple[int, int, int, int] | None = None, shown: tuple[int, int] | None = None,
    ) -> None:  # fmt: skip
        """last is the picture that the AI has seen. Its pixels count, whatever the window shows now.

        A place in the AI's screenshot, times scale, is a place in last. Without origin it is one
        in the window, too. origin is what remains, when the AI has seen the whole screen.
        part is where it looks when the script names no other area. shown is how wide and high the
        AI's screenshot is.
        """
        self.run = Run()
        self.looks = self.changes = 0  # how often it has looked, and how often that was something new
        self.settled = 0  # how often it has looked on until nothing moved
        self.notes: list[str] = []
        self.why = ""  # what it said when it stopped itself
        self.film: list[tuple[float, np.ndarray]] = []  # moments from while it runs, with their seconds
        self.moves = 0  # how often it moved the mouse without a click
        self._apart = 0.25  # seconds between two of them
        self._sought: dict[str, bool] = {}  # whether what it looks for was ever there
        self._colors: dict[str, tuple] = {}  # for the colours among that: mask, area, and least size
        self._spent: dict[str, float] = {}  # seconds in each of the things that take a while
        self._restless = 0.0  # and those that it waited in vain for everything to come to rest
        self._eye, self._hands, self._window, self._last = eye, hands, window, last
        self._scale, self._judge, self._touch, self._keys = scale, judge, touch, keys
        self._off = origin[0] + eye.area[0], origin[1] + eye.area[1]
        self._stop, self._start = stop, time.perf_counter()
        self._seen = self._start  # when it looked last
        self._end = self._start + seconds
        self._masks: dict[tuple, Callable] = {}
        self._read: dict[tuple, tuple[np.ndarray, list[Item]]] = {}
        self._words = Words()
        self._held: list[str] = []
        self._rest: Callable[[], None] = lambda: None
        self._all = part
        self._steps = Steps(self._part(None))
        self._shown = shown or tuple(round(side / scale) for side in last.shape[1::-1])
        self.thousandths = False  # whether its AI seems to count from 0 to 1000 and not in pixels
        self._new = False  # whether that was something new, and nothing was done about it yet
        self._full = memory_used() + ROOM
        self._asks: _Questions | None = None
        self._answers: dict[tuple, Choice] = {}  # of the quick model
        self._unsure: set[str] = set()  # what it saw, but not where

    def play(self, script: Script, memory: dict[Any, Any]) -> Run:
        """The whole run. Whatever happens, no key stays down after it."""
        words = {name: getattr(self, name) for name in self.WORDS} | {name: self._timed(name) for name in self.TIMED}
        clock = Module(sleep=self.wait, **dict.fromkeys(("time", "monotonic", "perf_counter"), self.seconds))
        height, width = self._last.shape[:2]
        size = {"width": round(width / self._scale), "height": round(height / self._scale)}
        words |= size | {"print": self.note, "time": clock, "memory": memory}
        self._rest = script.rest
        try:
            with self._words, Alarm():
                script.run(words, self._over)
        except Trouble as no:
            self.run.trouble = str(no)
        except Over as end:
            self.run.trouble = str(end)
        finally:
            self.release()
            if self._asks:
                self._asks.close()
        self.run.trouble = self.run.trouble or self._eye.gone
        self.run.seconds = time.perf_counter() - self._start
        return self.run

    # --- time -------------------------------------------------------------------------------

    def _timed(self, name: str) -> Callable:
        """The same, and it counts how long that takes. An AI has no feeling for it."""
        action = getattr(self, name)

        def timed(*args: Any, **more: Any) -> Any:
            start = time.perf_counter()
            try:
                return action(*args, **more)
            finally:
                self._spent[name] = self._spent.get(name, 0.0) + time.perf_counter() - start

        return timed

    def _over(self) -> bool:
        if memory_used() > self._full:
            raise Refused("it keeps far too much in its lists")
        late = time.perf_counter() > self._end + AFTER_S
        return late or self._stop.is_set() or bool(self._eye.gone)

    def _go_on(self) -> None:
        self._rest()
        if self._over():
            raise Over

    def _use_eyes(self) -> None:
        self._go_on()
        if time.perf_counter() - self._seen > STALE_S:
            raise ValueError("this still reads an old picture. Use look() in that loop, which takes in the new one")

    def _tick(self) -> bool:
        """Repeats the keys that are held down, and tells whether it is time to end."""
        self._hands.keep()
        return self._over() or time.perf_counter() > self._end

    def look(self, most: float = LOOK_S) -> bool:
        """Take in the newest picture. False when the time is up."""
        self._go_on()
        limit, there, new = time.perf_counter() + min(max(most, 0), 5), False, not self.looks
        while not self._tick():
            if self._eye.theirs():
                self.release()  # the person needs their own keys now
                self._eye.wait(lambda: self._tick() or not self._eye.theirs())
                self._eye.blink()
            elif there or new:
                break
            else:
                new = self._eye.wait(lambda: self._tick() or time.perf_counter() > limit)
                there = time.perf_counter() > limit
        if new:
            self._keep()
        self.changes += bool(new and self.looks)
        self.looks, self._seen, self._new = self.looks + 1, time.perf_counter(), new
        if self._tick():
            self.release()
            self._go_on()
            return False
        return True

    def settle(self, quiet: float = 0.12, most: float = 2.0) -> bool:
        """Look on until nothing has moved for a moment. False when it keeps on moving."""
        self._go_on()
        self.settled += 1
        start = moved = time.perf_counter()
        end = start + min(most, 10)
        while time.perf_counter() < min(moved + quiet, end) and not self._tick():
            if self._eye.wait(lambda: self._tick() or time.perf_counter() > min(moved + quiet, end)):
                moved = time.perf_counter()
                self.changes += bool(self.looks)
        self._keep()
        self._rested()
        self._seen = time.perf_counter()
        calm = self._seen - moved >= quiet
        self._restless += 0 if calm else self._seen - start
        return calm

    def wait(self, seconds: float) -> None:
        """Do nothing for a while, and take in what is there after it."""
        self._pass(seconds)
        if seconds >= EFFECT_S:
            self._rested()

    def _rested(self) -> None:
        if not self._held:  # as long as a key is down, there is more to come
            self._steps.rest(self._eye.image)

    def _pass(self, seconds: float) -> None:
        self._go_on()
        end = time.perf_counter() + min(max(seconds, 0), 30)
        while (left := end - time.perf_counter()) > 0 and not self._tick():
            time.sleep(min(left, 0.002))
        self._go_on()
        if self._eye.blink():
            self._keep()
            self.changes += bool(self.looks)
        self._seen = time.perf_counter()

    def seconds(self) -> float:
        """How long it has been running."""
        return round(time.perf_counter() - self._start, 3)

    def _keep(self) -> None:
        """Keep this moment for the AI, which sees nothing while this runs. The longer that takes, the fewer."""
        now = self.seconds()
        if self.film and now < self.film[-1][0] + self._apart:
            return
        self.film.append((now, self._eye.image))
        if len(self.film) > MOMENTS:
            del self.film[1::2]
            self._apart *= 2

    def moments(self, most: int = 4) -> list[tuple[float, np.ndarray]]:
        """Evenly from the whole run, but not its beginning and its end, which the AI sees anyway."""
        if self.run.seconds < 1.5:
            return []
        there = [m for m in self.film[1:] if m[0] < self.run.seconds - 0.3]
        if len(there) <= most:
            return there
        return [there[round(i * (len(there) - 1) / (most - 1))] for i in range(most)]

    # --- seeing -----------------------------------------------------------------------------

    def _there(self, x: float, y: float) -> tuple[float, float]:
        """A place of the AI in the picture of the eye."""
        return x * self._scale - self._off[0], y * self._scale - self._off[1]

    def _here(self, x: float, y: float) -> tuple[float, float]:
        """And back."""
        return (x + self._off[0]) / self._scale, (y + self._off[1]) / self._scale

    def _part(self, inside: Any) -> tuple[int, int, int, int]:
        """The part of the eye's picture that lies in [left, top, right, bottom]."""
        height, width = self._eye.image.shape[:2]
        if inside is None:
            return self._all or (0, 0, width, height)
        if isinstance(inside, Spot):
            inside = inside.left, inside.top, inside.right, inside.bottom
        if not isinstance(inside, list | tuple) or len(inside) != 4:
            raise ValueError(f"an area is [left, top, right, bottom], and not {briefly(inside)}")
        left, top = self._there(*inside[:2])
        right, bottom = self._there(*inside[2:])
        left, top = (max(round(side), 0) for side in (left, top))
        right, bottom = min(round(right), width), min(round(bottom), height)
        if right <= left or bottom <= top:
            raise ValueError(
                f"an area is [left, top, right, bottom], and in {briefly(list(inside))} nothing is in sight, "
                "because your picture is {} wide and {} high".format(*self._shown)
            )
        return left, top, right, bottom

    def _spot(self, x: float, y: float, box: tuple[float, ...], size=0.0, color="", text="") -> Spot:
        around = *self._here(*box[:2]), *self._here(*box[2:])
        return Spot(*self._here(x, y), around, size / self._scale**2, color, text)

    def things(self, color: str, near: int = 30, inside: Any = None, least: float = 20) -> list[Spot]:
        """The connected patches of a colour, the largest first."""
        self._use_eyes()
        left, top, right, bottom = self._part(inside)
        part = self._eye.image[top:bottom, left:right]
        many = part.shape[0] * part.shape[1]
        step = 1 if many < SMALL else 2 if many < WIDE else 3
        if (color, near) not in self._masks:
            self._masks[color, near] = color_mask(_rgb(color), max(int(near), 1))
        mask = self._masks[color, near](np.ascontiguousarray(part), step)
        name = _name(_rgb(color))
        self._colors[name] = self._masks[color, near], (left, top, right, bottom), least * self._scale**2
        there = [
            self._spot(
                left + (p.x + 0.5) * step, top + (p.y + 0.5) * step,
                (left + p.left * step, top + p.top * step, left + p.right * step, top + p.bottom * step),
                p.size * step**2, name,
            )
            for p in patches(mask, max(1, least * self._scale**2 / step**2))[:MANY]
        ]  # fmt: skip
        return self._tell(name, there)

    def _tell(self, what: str, there: Any) -> Any:
        """Remember whether it was ever there, because an AI that is wrong about that is in the dark."""
        self._sought[what] = self._sought.get(what, False) or bool(there)
        return there

    def like(self, area: Any, sure: float = 0.9, inside: Any = None) -> list[Spot]:
        """Everything that looks like a part of the AI's last screenshot, the most alike first."""
        self._use_eyes()
        key = "like", *map(float, area)
        if key not in self._masks:
            left, top, right, bottom = (round(side * self._scale) for side in area)
            sample = self._last[max(top, 0) : bottom, max(left, 0) : right]
            if min(sample.shape[:2]) < 4 or max(sample.shape[:2]) > 300 * self._scale:
                raise ValueError("an example is between 4 and 300 pixels wide and high")
            self._masks[key] = likeness(sample.copy()), same_colors(sample.copy()), sample.shape
        score_of, same, (high, wide, _) = self._masks[key]
        left, top, right, bottom = self._part(inside)
        part = self._eye.image[top:bottom, left:right]
        score, what = score_of(part), f"anything like {[round(side) for side in area]}"
        if score is None:
            return self._tell(what, [])
        rows, columns = np.nonzero(score >= max(sure, 0.5))
        found: list[tuple[int, int]] = []
        for i in np.argsort(-score[rows, columns])[: 50 * MANY].tolist():
            x, y = int(columns[i]), int(rows[i])
            if all(abs(x - a) > wide / 2 or abs(y - b) > high / 2 for a, b in found) and same(part, x, y):
                found.append((x, y))
                if len(found) == MANY // 4:
                    break
        there = [
            self._spot(x + wide / 2, y + high / 2, (x, y, x + wide, y + high), wide * high)
            for x, y in ((left + x, top + y) for x, y in found)
        ]
        return self._tell(what, there)

    def color(self, *where: Any) -> str:
        """The colour of one pixel, such as "#1f7ae0"."""
        self._use_eyes()
        return _name(self._pixel(where))

    def is_color(self, *where: Any, near: int = 30) -> bool:
        """Whether a pixel has nearly this colour: is_color(x, y, "#1f7ae0")."""
        self._use_eyes()
        *spot, color = where
        return _close(self._pixel(spot), _rgb(color), near)

    def alike(self, a: str, b: str, near: int = 30) -> bool:
        return _close(_rgb(a), _rgb(b), near)

    def _pixel(self, where: Any) -> tuple[int, ...]:
        x, y = map(int, self._there(*_xy(where)))
        height, width = self._eye.image.shape[:2]
        if not (0 <= x < width and 0 <= y < height):
            raise ValueError("that place is outside of what this script can see")
        return tuple(self._eye.image[y, x, 2::-1].tolist())

    def words(self, *which: Any, inside: Any = None) -> list[Spot]:
        """What is written there, each phrase with its place. With a text, only where that one stands."""
        self._use_eyes()
        text = " ".join(w for w in which if isinstance(w, str)).strip()
        inside = next((w for w in which if w is not None and not isinstance(w, str)), inside)
        box = left, top, _, _ = self._part(inside)
        found = self._written(box)
        if text:  # where nothing else stands beside it, it is a button or a label of its own
            there = [(len(i.text) - len(part.text), part) for i in found for part in i.parts(text)]
            found = self._tell(f"“{text}”", [part for _, part in sorted(there, key=lambda t: t[0])])
        return [
            self._spot(
                left + i.left + i.width / 2, top + i.top + i.height / 2,
                (left + i.left, top + i.top, left + i.left + i.width, top + i.top + i.height),
                i.width * i.height, text=i.text,
            )
            for i in found
        ]  # fmt: skip

    def read(self, inside: Any = None) -> str:
        """All words there as one text, row by row."""
        self._use_eyes()
        return " ".join(i.text for i in self._written(self._part(inside)))

    def _written(self, box: tuple[int, int, int, int]) -> list[Item]:
        """Reading takes a while, so it is done again only when that part has changed.

        The reader needs some room around a small text, and gets it.
        """
        left, top, right, bottom = box
        above, before = max(top - 20, 0), max(left - 20, 0)
        part = self._eye.image[above : bottom + 20, before : right + 20]
        if box in self._read and np.array_equal(self._read[box][0], part):
            return self._read[box][1]
        found = [
            replace(i, left=i.left + before - left, top=i.top + above - top)
            for i in self._words.read(part)
        ]
        found = [
            i for i in found
            if 0 <= i.left + i.width / 2 < right - left and 0 <= i.top + i.height / 2 < bottom - top
        ]  # fmt: skip
        while len(self._read) >= 24:
            del self._read[next(iter(self._read))]
        self._read[box] = part, found
        return found

    # --- the quick model --------------------------------------------------------------------

    def find(self, what: str, inside: Any = None) -> Spot | None:
        """Where the quick model sees something, in words such as "the red car". None if it does not."""
        left, top, right, bottom = self._part(inside)
        part, name = np.ascontiguousarray(self._eye.image[top:bottom, left:right]), f"“{what}”"
        view = Map(part)
        choice = self._think(lambda judge: judge.find(f"Click {what}.", view), part, "find", what)
        if choice is None or not choice.clicks or choice.sure < SURE:
            if choice and choice.clicks:
                self._unsure.add(name)
            return self._tell(name, None)
        self._tell(name, True)
        x, y, wide, high = choice.box or view.box(choice.clicks[0][0])
        box = left + x, top + y, left + x + wide, top + y + high
        return self._spot(left + x + wide / 2, top + y + high / 2, box, wide * high)

    def ask(self, question: str, options: list[str], inside: Any = None) -> str | None:
        """Let the quick model choose an answer, from what it sees there."""
        left, top, right, bottom = self._part(inside)
        part = np.ascontiguousarray(self._eye.image[top:bottom, left:right])
        view, question, options = Photo(part), in_words(question), [in_words(option) for option in options]
        if len(set(options)) < 2:
            raise ValueError("ask() needs at least two different options")
        choice = self._think(lambda judge: judge.answer(question, options, view), part, "ask", question, *options)
        return choice.clicks[0][0] if choice and choice.clicks else None

    def _think(self, question: Callable[[Judge], Any], picture: np.ndarray, *about: Any) -> Choice | None:
        """Ask the quick model. The same question about the same picture gets the answer from before."""
        self._use_eyes()
        if self._judge is None:
            raise Refused("find() and ask() need the quick model, and Lightsuit has none yet")
        if self._asks is None:
            self._asks = _Questions(
                self._judge, self.run, self._tick, self._stop, self._end, PATIENCE_LOOK_S
            )
        about, start = (*about, picture.shape, hash(picture.tobytes())), time.perf_counter()
        while about not in self._answers and not self._tick():  # again, when the model wanted a pause
            choice = self._asks.ask(partial(question, self._judge), lambda: False)
            if self.run.trouble:
                raise Refused(self.run.trouble)
            if choice:
                self._answers[about] = choice
        self._seen += time.perf_counter() - start  # it was not the script that took so long
        self._rest()
        return self._answers.get(about)

    # --- doing ------------------------------------------------------------------------------

    def _named(self, where: tuple[Any, ...]) -> tuple[Any, ...]:
        """A text stands for the place where it is written, and for nothing when it is not in sight."""
        if len(where) == 1 and isinstance(where[0], str):
            return tuple(self.words(where[0])[:1])
        return where

    def _do(self, action: Callable, *args: Any, name: str = "") -> bool:
        """One thing the hands do. False when it is the person's turn, and then it is left out.

        With a name, the AI gets to know what it did, if there are only a few of them.
        """
        self._go_on()
        if self._eye.theirs() or time.perf_counter() > self._end:
            return False
        try:
            action(self._window, *args)
        except Late:
            return False
        except Unreachable as no:
            self._go_on()  # when the person has stopped it, that is the reason
            raise Refused(str(no))
        if name:
            self._steps.add(name, self._eye.image)
        if self._new:  # this is the first thing it does about what it has seen
            self._new = False
            self.run.delays.append(self._eye.since(self._eye.appeared))
        return True

    def _known(self, keys: Any) -> list[str]:
        """The person has seen on the card which keys it can press. There are no others."""
        text = str(keys).strip().lower() or str(keys)[:1]
        if text not in self._keys:
            raise ValueError(
                f"it cannot press “{text}”. Each key has to stand in the script as a text of its "
                'own, such as "left" or "ctrl+z", and a few shortcuts are not possible'
            )
        return parts_of(text)

    def press(self, keys: str, times: int = 1, seconds: float = 0) -> bool:
        """Press a key, or several together such as "ctrl+z". With seconds it stays down that long."""
        codes, done = self._known(keys), True
        for _ in range(max(1, min(int(times), 100))):
            if seconds:  # on top of what is held down already, as when someone runs and jumps
                done = self._do(self._hands.hold, [*self._held, *codes], name=str(keys))
                self._pass(min(seconds, 10))
                self._hands.hold(self._window, self._held)
            else:
                done = self._do(self._hands.tap, codes, name=str(keys))
            self.run.keys += done
        return done

    def hold(self, *keys: Any) -> bool:
        """Keep exactly these keys down from now on. hold() lets go of all of them."""
        wanted = [part for key in keys if key for part in self._known(key)]
        if wanted == self._held:
            return True
        if not self._do(self._hands.hold, wanted, name=f"hold {'+'.join(wanted)}" if wanted else ""):
            return False
        self.run.keys += len(set(wanted) - set(self._held))
        self._held = wanted
        return True

    def release(self) -> None:
        self._held = []
        self._hands.hold(self._window)

    def click(self, *where: Any, button: str = "left", times: int = 1, seconds: float = 0) -> bool:
        """Click a thing, a place or a text: click(spot), click(x, y) or click("Play").

        With seconds the button stays down that long.
        """
        self._go_on()
        if where and not (where := self._named(where)):
            return False
        name = f"click {_briefly(where)}"
        x, y = self._there(*_xy(where))
        spot, words = self._on_screen(x, y), self._words.beside(self._eye.image, x, y)
        target = {"target_description": words}
        if blocked("click_visual_target", target):
            raise Refused("Lightsuit does not click there")
        if sensitive("click_visual_target", target):
            raise Refused(f"“{words[:60]}” needs the person's OK. Click it with act")
        button = "right" if button == "right" else "left"
        if seconds > 0:
            done = self._do(self._hands.hold_button, *spot, min(seconds, 10), name=name)
        else:
            done = self._do(self._hands.click, *spot, button, max(1, min(int(times), 3)), name=name)
        if done:
            self.run.clicks += 1
            thing = where[0] if isinstance(where[0], Spot) else None
            size = (thing.width * self._scale, thing.height * self._scale) if thing else (0.0, 0.0)
            self._touch(*spot, size)
        return done

    def move(self, *where: Any) -> bool:
        """The AI's own mouse to a place, for what follows it. The person's stays where it is."""
        if where and not (where := self._named(where)):
            return False
        name = f"move {_briefly(where)}"
        done = self._do(self._hands.move, *self._on_screen(*self._there(*_xy(where))), name=name)
        self.moves += done
        return done

    def drag(self, places: list[Any], curve: bool = False) -> bool:
        """With the button down from the first place through all others."""
        if len(places) < 2:
            raise ValueError("a drag needs at least two places")
        way = way_along([self._on_screen(*self._there(*place(p))) for p in places], curve)
        ways: list[str] = []

        def draw(window: int) -> None:
            ways.append(self._hands.draw(window, way, lambda x, y: self._touch(x, y, (0.0, 0.0))))

        done = self._do(draw, name=f"drag {_briefly(places[:1])} to {_briefly(places[-1:])}")
        self.run.clicks += done
        if ways == ["crossed"]:
            self.note("the person's mouse came in between during that drag")
        return done

    def scroll(self, direction: str = "down", amount: int = 3, *where: Any) -> bool:
        height, width = self._eye.image.shape[:2]
        spot = self._there(*_xy(where)) if where else (width / 2, height / 2)
        way = "up" if direction == "up" else "down"
        amount = max(1, min(int(amount), 30))
        return self._do(self._hands.scroll, *self._on_screen(*spot), way, amount, name=f"scroll {way} {amount}")

    def type(self, text: Any) -> bool:
        """Type into the field that has the keyboard."""
        text = in_words(text)
        if not text or len(text) > 500 or not text.isprintable():
            raise ValueError("type() takes one line of up to 500 letters. Use act for more")
        if blocked("type_text", {"text": text}) or sensitive("type_text", {"text": text}):
            raise Refused("Lightsuit does not type that on its own. Use act")
        done = self._do(self._hands.type, text)
        self.run.keys += done and len(text)
        return done

    def _on_screen(self, x: float, y: float) -> tuple[int, int]:
        height, width = self._eye.image.shape[:2]
        if not (0 <= x < width and 0 <= y < height):
            raise ValueError("that place is outside of what this script can use")
        return self._eye.spot(x, y)

    def explore(self, *keys: Any) -> None:
        """Press each key once for a moment, move the mouse, and note what each of them moves.

        Whoever does not know a game begins like this. An AI rarely thinks of it, and the few
        pictures that it gets do not show it.
        """
        watch, nothing, works = Watcher(self._scale), [], []
        went: dict[str, Moved] = {}  # what each of them moved farthest, the last one at the end
        left, top, right, bottom = area = self._part(None)
        steps, self._steps = self._steps, Steps(area)  # it tells what each key did by itself

        def compare(action: Callable[[], Any]) -> tuple[list[np.ndarray], float, float] | None:
            self.wait(PAUSE_S)
            pictures, times = [self._eye.image], [time.perf_counter()]
            for step in (partial(self.wait, QUIET_S), action):
                self._new = False
                if step() is False or self._tick():
                    return None
                pictures.append(self._eye.image)
                times.append(time.perf_counter())
            self.looks += 3
            return [p[top:bottom:2, left:right:2] for p in pictures], times[1] - times[0], times[2] - times[1]

        def attempt(name: str, action: Callable[[], Any], short: str = "") -> None:
            if not (seen := compare(action)):
                return  # the person is using that window, or the time is up
            moved, gone, new = watch.effect(*seen)
            if watch.doubtful(moved) or new and not gone:  # by chance, perhaps
                again, _, came = watch.effect(*seen) if (seen := compare(action)) else ([], [], [])
                moved, new = in_both(moved, again), [n for n in new if n[0] in {color for color, _ in came}]
            if told := self._told(watch, moved, gone, new):
                self.note(f"{name}: {told}.")
            (works if told else nothing).append(short or name)
            if moved:
                went.pop(name, None)
                went[name] = max(moved, key=lambda t: t.far)

        def key(name: str) -> None:
            attempt(name, partial(self.press, name, seconds=TRY_S))

        def how() -> str:
            """Whether a key is one step, or moves something as long as it is down. An AI cannot see that."""
            keys = [name for name in went if name in works][::-1]
            back = [WAY_BACK[k] for k in keys[:1] if k in WAY_BACK]  # that way is free, because it has just come from there
            for name in list(dict.fromkeys(back + keys))[:4]:
                one, far = went.get(name) or went[keys[0]], []
                for held in (0, 2 * TRY_S):
                    seen = compare(lambda held=held: (self.press(name, seconds=held), self.wait(0 if held else TRY_S)))
                    moved = [t for t in watch.effect(*seen)[0] if t.color == one.color] if seen else []
                    if moved and name not in works:
                        works.append(name)
                        self.note(f"{name}: {self._told(watch, moved, [], [])}.")
                    far.append(max((t.far for t in moved), default=0))
                short, long = far
                if short and short >= 0.8 * one.far:
                    more = "" if long <= 1.2 * one.far else " Held down longer, it goes on step by step."
                    return f"Each press is one step of about {short}, and then it stands still.{more}"
                if long > 1.3 * one.far:
                    less = f", and a short press moves it by {short}" if short else ""
                    return f"It moves as long as the key is down, about {(long - one.far) / TRY_S:.0f} a second{less}."
            return ""

        def point(x: float, y: float) -> bool:
            there = self.move(x, y)
            self.wait(TRY_S)
            return there

        if seen := compare(lambda: self.wait(TRY_S)):
            moving = watch.rest(*seen[0][1:])
            self.note(f"By itself: {what_moved(moving, seen[2])}." if moving else "Nothing moves by itself.")
        tries = [*map(in_words, keys)] or [*USUAL]
        for name in tries:
            key(name)
        knew = bool(keys and works)  # an AI can also guess wrong, and then the usual ones follow
        for name in USUAL:
            if not knew and name not in tries:
                key(name)
        if works and nothing:  # something may have been in the way, so try again from another place
            self.press(works[0], seconds=TRY_S)
            again, nothing = nothing, []
            for name in again:
                key(name)
        if not knew:
            for side in (0.25, 0.75):
                x, y = map(round, self._here(left + side * (right - left), (top + bottom) / 2))
                attempt(f"mouse to {x},{y}", partial(point, x, y), "the mouse")
            if not works:
                for name in OTHERS:
                    if name not in tries:
                        key(name)
        if way := how():
            self.note(way)
        if nothing := [name for name in dict.fromkeys(nothing) if name not in works]:
            hint = "" if works else (
                ' Perhaps it has not begun yet, needs a click first, or other keys: explore("e", "enter") tries those.'
            )
            self.note(f"Nothing moved with {', '.join(nothing)}.{hint}")
        self._steps = steps

    def _told(self, watch: Watcher, moved: list[Moved], gone: list, new: list) -> str:
        """What has changed in the area, in words, with places that the AI knows."""
        left, top, _, _ = self._part(None)

        def there(x: float, y: float) -> tuple[float, float]:
            return self._here(left + 2 * x + 1, top + 2 * y + 1)

        return what_changed(watch, moved, gone, new, there)

    # --- telling ----------------------------------------------------------------------------

    def note(self, *values: Any) -> None:
        """Something for the AI to read afterwards."""
        text = " ".join(map(in_words, values))[:LETTERS]
        if self.notes and self.notes[-1].partition("] ")[2] == text:
            return
        self.notes.append(f"[{self.seconds():.1f}] {text}")
        if len(self.notes) > NOTES:  # the beginning and the end say the most
            del self.notes[NOTES // 4]

    def steps(self) -> str:
        """What each key and each click did, when there were only a few."""
        if self._stop.is_set() or self._eye.gone or not self._steps:
            return ""
        if self._steps.waiting:
            time.sleep(EFFECT_S)
            self._eye.blink()
            self._steps.rest(self._eye.image)
        with self._words:
            lines = self._steps.tell(Watcher(self._scale), self._told, self._words.read)
        return "\n".join(["What each of them did, one after the other:", *lines, ""]) if lines else ""

    def afterwards(self, script: Script, memory: dict[Any, Any]) -> str:
        """What the AI needs to find its mistake: what was never there, and what its names stand for."""
        never = [what + self._instead(what) for what, there in self._sought.items() if not there][:6]
        told = f" It never found {', '.join(never)}." if never else ""
        if self.looks > 5 and not self.changes:
            told += " Nothing on the display changed while it ran."
        slow = []
        for name, spent in sorted(self._spent.items(), key=lambda s: -s[1]):
            if spent > max(self.run.seconds / 5, 1):
                why = ", because something always moves here" * (name == "settle" and self._restless > spent / 2)
                slow.append(f"{name}() took {spent:.0f} seconds{why}")
        if slow:
            told += f" Of that time, {', and '.join(slow)}."
        values, left = script.values() | ({"memory": memory} if memory else {}), VALUES
        texts = []
        for name, value in values.items():
            text = f"{name} = {briefly(value)}"
            if (left := left - len(text) - 2) < 0:
                texts.append("…")
                break
            texts.append(text)
        return told + (f"\nIn the end: {', '.join(texts)}" if texts else "")

    def _instead(self, color: str) -> str:
        """Where a colour is that was not found, or which one comes closest. An AI guesses them by eye."""
        if color in self._unsure:
            return (
                " (the quick model saw it, but was not sure where. If there are several, say which one, "
                "or look for it in one part, with inside)"
            )
        if color not in self._colors:
            return ""
        mask, (left, top, right, bottom), least = self._colors[color]
        a, b = self._here(left, top), self._here(right, bottom)
        asked, turned = (*a, *b), (a[1], a[0], b[1], b[0])
        wide, high = self._shown

        def grown(area: tuple[float, ...]) -> tuple[float, ...]:
            """The same numbers, meant as thousandths of the picture."""
            return tuple(side * most / 1000 for side, most in zip(area, (wide, high, wide, high)))

        def away(p: Patch, area: tuple[float, ...] = asked) -> float:
            """How far it is from an area, in the pixels that the AI knows."""
            x, y = self._here(2 * p.x + 1, 2 * p.y + 1)
            return max(area[0] - x, x - area[2], area[1] - y, y - area[3], 0)

        exact = color_mask(_rgb(color), EXACT)
        for _, picture in reversed(self.film):
            px = np.ascontiguousarray(picture)
            if there := patches(exact(px, 2), 5) or patches(mask(px, 2), 5):
                p = min([p for p in there if 4 * p.size >= least] or there[:1], key=away)
                x, y = self._here(2 * p.x + 1, 2 * p.y + 1)
                size = (2 * (b - a) / self._scale for a, b in ((p.left, p.right), (p.top, p.bottom)))
                what = "There was one of {:.0f}x{:.0f}".format(*size) + f" at {x:.0f},{y:.0f}"
                if not away(p):
                    return f" ({what}, so use a smaller least)"
                here = f"from {a[0]:.0f},{a[1]:.0f} to {b[0]:.0f},{b[1]:.0f}"
                # Models learn different ways to name a place. Only a guess, so it is said and not done.
                counts = not away(p, grown(asked))
                turns = not counts and away(p) > 40 and (
                    (counts := not away(p, grown(turned))) or away(p, turned) < away(p) / 4
                )
                advice = ""
                if turns:
                    advice += (
                        " Your area seems to be [top, left, bottom, right], but it has to be "
                        "[left, top, right, bottom]."
                    )
                if counts:
                    self.thousandths = True
                    advice += (
                        f" You seem to count from 0 to 1000, and your picture was {wide} wide and {high} high. From "
                        "now on your pictures are 1000 x 1000, so that this is right. Use only places from the next picture."
                    )
                if advice:
                    return f" {here} ({what}.{advice.rstrip('.')})"
                return f" {here} ({what}, so make that area larger, or leave it out)"
        near = [c for _, picture in self.film if (c := nearest_color(picture, _rgb(color)))]
        if not near:
            return ""
        best = min(near, key=lambda c: max(abs(a - b) for a, b in zip(c, _rgb(color))))
        return f" (the closest there was {_name(best)})"

    def stop(self, why: Any = "") -> None:
        """End the script here."""
        self.why = in_words(why)[:LETTERS]
        raise Over(self.why)


class _Memory(C.Structure):
    _fields_ = [("size", W.DWORD), ("faults", W.DWORD)] + [
        (name, C.c_size_t)
        for name in ("most", "now", "p1", "p2", "p3", "p4", "paged", "most_paged", "own")
    ]


_kernel32 = C.WinDLL("kernel32")
_kernel32.GetCurrentProcess.restype = W.HANDLE
_kernel32.K32GetProcessMemoryInfo.argtypes = [W.HANDLE, C.POINTER(_Memory), W.DWORD]


def memory_used() -> int:
    """How much memory this program has for itself."""
    info = _Memory(size=C.sizeof(_Memory))
    _kernel32.K32GetProcessMemoryInfo(_kernel32.GetCurrentProcess(), C.byref(info), info.size)
    return info.own


def parts_of(keys: str) -> list[str]:
    """ "ctrl+z" as its keys. A space or a plus alone is a key, too."""
    return [k.strip() for k in keys.split("+") if k.strip()] or ["+" if "+" in keys else "space"]


def keys_in(script: Script) -> list[str]:
    """Every key that a script can press, because it is there as a text of its own."""
    if not script.names & {"press", "hold", "explore"}:
        return []
    found = []
    for text in dict.fromkeys(t.strip().lower() or t[0] for t in script.texts if 0 < len(t) < 24):
        with contextlib.suppress(ValueError):
            keys = parts_of(text)
            key_codes(keys)
            alone = len(keys) == 1  # such as Enter, which the person can judge from the card
            if not blocked("press_hotkey", {"keys": keys}) and (
                alone or not sensitive("press_hotkey", {"keys": keys})
            ):
                found.append(text)
    if "explore" in script.names:
        found += [key for key in (*USUAL, *OTHERS) if key not in found]
    return found


def powers(script: Script) -> str:
    """What a script can do, in words for the person. Taken from the script itself."""
    keys, can = keys_in(script), []
    if script.names & {"click", "drag", "move", "scroll"}:
        can.append("click")
    elif "explore" in script.names:
        can.append("move its mouse")
    if "type" in script.names:
        can.append("type")
    if keys:
        shown = ", ".join("Space" if k == " " else k.removeprefix("arrow").title() for k in keys[:12])
        more = f" and {len(keys) - 12} more keys" if len(keys) > 12 else ""
        can.append(f"press {shown}{more}")
    return f"It can {' and '.join(can)}." if can else "It only looks."


def _xy(where: Any) -> tuple[float, float]:
    """A place that was given as a thing, as a pair, or as two numbers."""
    if len(where) == 1:
        if where[0] is None:
            raise ValueError("there is nothing at that place, because the value is None")
        return place(where[0])
    if len(where) != 2:
        raise ValueError("a place is a thing or x, y")
    return where[0], where[1]


def _briefly(where: Any) -> str:
    """The same as a name for it."""
    text = where[0].text if len(where) == 1 and isinstance(where[0], Spot) else ""
    return f"“{text[:30]}”" if text else "{:.0f},{:.0f}".format(*_xy(where))


def _rgb(color: str) -> tuple[int, int, int]:
    text = str(color).strip().lstrip("#")
    try:
        if len(text) == 6:
            return int(text[:2], 16), int(text[2:4], 16), int(text[4:], 16)
    except ValueError:
        pass
    raise ValueError(f"“{color}” is not a colour. Give it as #rrggbb")


def _name(rgb: tuple[int, ...]) -> str:
    return "#%02x%02x%02x" % tuple(rgb)


def _close(a: tuple[int, ...], b: tuple[int, ...], near: int) -> bool:
    return max(abs(p - q) for p, q in zip(a, b)) < near
