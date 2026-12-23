# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Writes down what the Python version does in made-up windows, so that the Rust one can be compared with it.

    python crates/reflex/src/tests/expected/make.py        on any computer, with "src" on PYTHONPATH

../as_in_python.rs carries out the same programs in the same windows, which are those of ../made_up.rs, step for step.
Nothing in here needs a screen, a model or Windows, and the clock only goes on when somebody waits. So both have to do
the same at the same moment, and to be told the same.

Some programs are written by hand, and most are put together by chance: every word with every kind of value.
"""

from __future__ import annotations

import contextlib
import ctypes
import json
import math
import random
import sys
import types
from pathlib import Path
from unittest.mock import MagicMock

import numpy as np

HERE = Path(__file__).parent

if sys.platform != "win32":  # nothing here calls Windows, but the modules look for it when they are imported
    def prototype(*kinds, **_):
        function = ctypes.CFUNCTYPE(*kinds)
        return lambda *args: function(args[0]) if callable(args[0]) else MagicMock()

    ctypes.WinDLL = ctypes.OleDLL = lambda *_, **__: MagicMock()
    ctypes.windll, ctypes.WINFUNCTYPE, ctypes.HRESULT = MagicMock(), prototype, ctypes.c_long
    for name in ("winreg", "_winapi", "msvcrt"):
        sys.modules[name] = MagicMock()

from lightsuit import explore as E  # noqa: E402
from lightsuit import finders as F  # noqa: E402
from lightsuit import program as P  # noqa: E402
from lightsuit import reflex as R  # noqa: E402
from lightsuit.fast_input import VK_MAP  # noqa: E402
from lightsuit.judge import Busy, Choice  # noqa: E402
from lightsuit.screen import Shot  # noqa: E402
from lightsuit.script import Script  # noqa: E402
from lightsuit.vision import Item  # noqa: E402

CORNER, PICTURES, TAP_S, THINKS_S = (1000, 500), 100.0, 0.04, 0.3


class Clock:
    """In place of the module "time"."""

    now = 0.0

    def perf_counter(self) -> float:
        return self.now

    monotonic = perf_counter

    def sleep(self, seconds: float) -> None:
        self.now += max(seconds, 0.0)


class Stop:
    """In place of a threading.Event that nobody sets, or that somebody sets at some time."""

    def __init__(self, clock: Clock, at: float) -> None:
        self.clock, self.at = clock, at

    def is_set(self) -> bool:
        return self.clock.now >= self.at

    def wait(self, seconds: float) -> None:
        end = self.clock.now + seconds
        while not self.is_set() and self.clock.now < end:  # in the same steps as in Rust
            self.clock.sleep(min(end - self.clock.now, 0.01))


class Threads:
    """In place of those that ask the quick model. Each answer comes after the same time."""

    clock: Clock

    def __init__(self, *_) -> None: ...

    def submit(self, question):
        due, answer, no = self.clock.now + THINKS_S, None, None
        try:
            answer = question()
        except Exception as why:
            no = why

        def result():
            if no:
                raise no
            return answer

        return types.SimpleNamespace(done=lambda: self.clock.now >= due, exception=lambda: no, result=result)

    def shutdown(self, **_) -> None: ...


def rgb(text: str) -> tuple[int, int, int]:
    return int(text[1:3], 16), int(text[3:5], 16), int(text[5:7], 16)


def corner(at, size) -> tuple[int, int]:
    return math.floor(at[0]) - size[0] // 2, math.floor(at[1]) - size[1] // 2


class Made:
    """The board in its window, seen and used from outside. made_up.rs says what each part of it means."""

    window = 7

    def __init__(self, clock: Clock, board: dict, gone: float) -> None:
        self.clock, self.board, self.gone = clock, board, gone
        self.did, self.down, self.inputs = [], [], []

    # --- how it looks

    def places(self, now: float) -> list[tuple[dict, tuple[float, float]]]:
        things = self.board["things"]
        at, there, down, since = [list(t["at"]) for t in things], [True] * len(things), [], 0.0

        def run(seconds: float) -> None:
            for spot, thing in zip(at, things):
                for key in down:
                    spot[0] += thing.get("runs", {}).get(key, 0.0) * seconds
                if room := thing.get("room"):
                    spot[0] = min(max(spot[0], room[0]), room[1])

        for when, kind, *what in self.inputs:
            if when > now:
                break
            run(when - since)
            since = when
            if kind == "down":
                down.append(what[0])
                for spot, thing in zip(at, things):
                    x, y = thing.get("steps", {}).get(what[0], (0, 0))
                    spot[0], spot[1] = spot[0] + x, spot[1] + y
            elif kind == "up":
                down = [key for key in down if key != what[0]]
            elif kind == "mouse":
                for spot, thing in zip(at, things):
                    if thing.get("mouse"):
                        spot[0] = what[0] * 0.8 + 30.0
            else:
                for n, thing in enumerate(things):
                    left, top = corner(at[n], thing["size"])
                    hit = left <= what[0] < left + thing["size"][0] and top <= what[1] < top + thing["size"][1]
                    if thing.get("click") and hit and thing.get("from", 0) <= when < thing.get("until", math.inf):
                        there[n] = False
            for n, thing in enumerate(things):
                if thing.get("food") and list(thing["at"]) == at[-1]:
                    there[n] = False
        run(now - since)
        high = self.board["size"][1]
        for spot, thing in zip(at, things):
            if falls := thing.get("falls"):
                half = float(thing["size"][1] // 2)
                spot[1] = (thing["at"][1] + half + falls * now) % (high + thing["size"][1]) - half
        return [
            (thing, tuple(spot)) for thing, spot, is_there in zip(things, at, there)
            if is_there and thing.get("from", 0) <= now < thing.get("until", math.inf)
        ]  # fmt: skip

    def draw(self, now: float) -> np.ndarray:
        width, height = self.board["size"]
        px = np.full((height, width, 4), 255, np.uint8)
        px[:, :, 2::-1] = rgb(self.board["ground"])
        for thing, at in self.places(now):
            color, then = thing["color"], thing.get("then")
            if then and then[0] <= now:
                color = then[1]
            left, top = corner(at, thing["size"])
            right, bottom = left + thing["size"][0], top + thing["size"][1]
            px[max(top, 0) : max(bottom, 0), max(left, 0) : max(right, 0), 2::-1] = rgb(color)
        return px

    def number(self) -> int:
        return int(self.clock.now * PICTURES + 1e-6)

    def grab(self) -> Shot:
        px = self.draw(self.number() / PICTURES)
        return Shot(px.tobytes(), px.shape[1], px.shape[0])

    def watch(self, area, seen):
        if self.clock.now >= self.gone:
            raise R.Unseen("“Game” was closed.")
        if seen == self.number() + 1:
            return None
        left, top, right, bottom = area
        at = self.number() / PICTURES
        return self.draw(at)[top:bottom, left:right].tobytes(), at, self.number() + 1

    def read(self, image: np.ndarray) -> list[Item]:
        found = []
        for thing in self.board["things"]:
            if not (text := thing.get("text")):
                continue
            rows, columns = np.nonzero((image[:, :, 2::-1] == rgb(thing["color"])).all(-1))
            if not len(rows):
                continue
            left, top, width = float(columns.min()), float(rows.min()), float(columns.max() + 1 - columns.min())
            letter, words, at = width / len(text), [], 0.0
            for word in text.split(" "):
                words.append((word, at * letter, len(word) * letter))
                at += len(word) + 1.0
            found.append(Item("text", text, left, top, width, float(rows.max() + 1) - top, tuple(words)))
        return found

    # --- what the hands do there

    def input(self, kind: str, *what) -> None:
        self.inputs.append((self.clock.now, kind, *what))

    def tap(self, _, keys) -> None:
        self.did.append(f"tap {'+'.join(keys)}")
        for key in keys:
            self.input("down", key)
        self.clock.sleep(TAP_S)
        for key in keys:
            self.input("up", key)

    def hold(self, _, keys=()) -> None:
        if (keys := list(keys)) == self.down:
            return
        self.did.append(f"hold {'+'.join(keys)}".rstrip())
        for key in self.down:
            if key not in keys:
                self.input("up", key)
        for key in keys:
            if key not in self.down:
                self.input("down", key)
        self.down = keys

    def keep(self) -> None: ...

    def click(self, _, x, y, button="left", count=1) -> None:
        self.input("click", x - CORNER[0], y - CORNER[1])
        self.did.append(f"click {x},{y} {button} {count}")

    def hold_button(self, _, x, y, seconds) -> None:
        self.did.append(f"hold_button {x},{y} {seconds:g}")
        self.clock.sleep(seconds)

    def move(self, _, x, y) -> None:
        self.input("mouse", x - CORNER[0])
        self.did.append(f"move {x},{y}")

    def draw_line(self, _, way, seen) -> str:
        for x, y, _ in way:
            seen(x, y)
        (a, b, _), (x, y, _), takes = way[0], way[-1], sum(pause for *_, pause in way)
        self.did.append(f"draw {a},{b} {x},{y} in {len(way)} steps and {takes:.4f} s")
        return "message"

    def scroll(self, _, x, y, way, amount) -> None:
        self.did.append(f"scroll {x},{y} {way} {amount}")

    def type(self, _, text) -> None:
        self.did.append(f"type {text}")


class Oracle:
    """In place of the quick model. It says what the story tells it to say."""

    name = "Test"

    def __init__(self, story: dict) -> None:
        self.answers, self.troubles, self.asked = story.get("answers", {}), list(story.get("troubles", [])), []

    def say(self, about: str) -> Choice:
        self.asked.append(about)
        if self.troubles:
            seconds = self.troubles.pop(0)
            raise Busy(seconds) if seconds else ValueError("no")
        clicks, sure, rival, box = self.answers.get(about, ([], 1.0, "", None))
        return Choice([tuple(group) for group in clicks], sure, rival, tuple(box) if box else None)

    def pick(self, _rule, screen, _options):
        return self.say(screen.split("\n")[0])

    def match(self, _rule, screen, _options, apart):
        for a, b in self.answers["pairs"]:
            if frozenset((a, b)) not in apart and a in screen and b in screen:
                self.asked.append(f"{a} and {b}")
                return Choice([(a, b)], 0.9)
        self.asked.append("nothing")
        return Choice([], 0.9)

    def find(self, rule, _view):
        return self.say(rule)

    def answer(self, question, _options, _view):
        return self.say(question)


def without_ties(sample: np.ndarray):
    """Python rounds on its way, so of two places that are equally alike either one can come first."""
    score = F.likeness(sample)
    return lambda px: None if (found := score(px)) is None else np.round(found, 6)


def begin(story: dict) -> tuple[Clock, Made, Oracle, Stop, object]:
    """Everything that a story needs, in place of the real things."""
    clock = Clock()
    made, judge = Made(clock, story["board"], story.get("gone", 1e9)), Oracle(story)
    stop, busy = Stop(clock, story.get("stop", 1e9)), story.get("theirs", [])
    for module in (R, P, E, F):
        module.time = clock
    Threads.clock = clock
    R.ThreadPoolExecutor = Threads
    R.frame_of = lambda _: (*CORNER, 0, 0)
    R.Words.read = lambda _, image: made.read(image)
    P.memory_used, P.likeness = lambda: 0, without_ties
    P.np = types.SimpleNamespace(**{name: getattr(np, name) for name in dir(np)})
    P.np.argsort = lambda values: np.argsort(values, kind="stable")
    P.Alarm = contextlib.nullcontext
    P.Hands = Made
    return clock, made, judge, stop, lambda: any(a < clock.now < b for a, b in busy)


def short(number: float) -> float:
    return round(number, 6)


def about(run: R.Run) -> dict:
    return dict(
        clicks=run.clicks, keys=run.keys, seconds=short(run.seconds), delays=[short(d) for d in run.delays],
        paused=short(run.paused), trouble=run.trouble,
    )  # fmt: skip


def play(story: dict) -> dict:
    """A program that an AI could have written, and all that it is told afterwards."""
    clock, made, judge, stop, theirs = begin(story)
    script, memory = Script(story["program"]), {}
    area = tuple(story.get("area") or (0, 0, *story["board"]["size"]))
    scale, touched = story.get("scale", 1.0), []
    hands = types.SimpleNamespace(**{n: getattr(made, n) for n in "tap hold keep click hold_button move scroll type".split()})
    hands.draw = made.draw_line
    seen = made.grab().array()
    world = P.World(
        R.Eye(made, area, theirs), hands, 7, seen, scale, tuple(story.get("origin", (0, 0))), set(P.keys_in(script)),
        story.get("seconds", 2.0), stop, judge if story.get("model", True) else None,
        lambda x, y, size: touched.append([x, y, short(size[0]), short(size[1])]),
        tuple(story["part"]) if "part" in story else None,
    )  # fmt: skip
    run = world.play(script, memory)
    steps = world.steps()
    return dict(
        run=about(run), why=world.why, broke=script.broke, looks=world.looks, settled=world.settled, moves=world.moves,
        notes=world.notes, steps=steps, afterwards=world.afterwards(script, memory), film=len(world.film),
        moments=[short(at) for at, _ in world.moments()], thousandths=world.thousandths, did=made.did, touched=touched,
        asked=judge.asked,
    )  # fmt: skip


def react(story: dict) -> dict:
    """One of the reflexes that are always there."""
    clock, made, judge, stop, theirs = begin(story)
    clicked = []

    def act(x, y, item=None) -> bool:
        if len(clicked) in story.get("late", []):
            story["late"].remove(len(clicked))
            return False
        if item is not None and item.text in story.get("refuses", []):
            raise R.Refused(f"“{item.text}” needs the person's OK.")
        made.click(0, x, y)
        clicked.append([x, y, item.text if item is not None else "", short(clock.now)])
        return True

    eye = R.Eye(made, tuple(story.get("area") or (0, 0, *story["board"]["size"])), theirs)
    how = act, stop, story.get("times", 100), story.get("seconds", 8.0)
    if color := story.get("color"):
        run = R.on_sight(eye, F.color_finder(rgb(color)), *how)
    elif story.get("see"):
        run = R.by_look(eye, judge, "r", *how, story.get("guess", False))
    else:
        run = R.by_rule(eye, judge, "r", story.get("pairs", False), *how, story.get("guess", False))
    return dict(run=about(run), clicked=clicked, asked=judge.asked)


# --- stories ----------------------------------------------------------------------------------------------------------

RED, BLUE, DARK, GREEN = "#dc2828", "#1e5adc", "#16202e", "#14a014"
WAYS = {"left": [-10, 0], "right": [10, 0], "up": [0, -10], "down": [0, 10]}


def board(*things: dict, size=(300, 200), ground="#ffffff") -> dict:
    return dict(size=list(size), ground=ground, things=list(things))


def piece(color: str, size, at, **more) -> dict:
    return dict(color=color, size=list(size), at=list(at), **more)


def label(n: int, text: str, at, **more) -> dict:
    return piece(f"#0{n:x}0{n:x}0{n:x}", (10 * len(text), 12), at, text=text, **more)


TABLE = board(
    piece(BLUE, (20, 20), (150, 60), food=True), piece(BLUE, (20, 20), (150, 160), food=True),
    piece(RED, (20, 20), (50, 60), steps=WAYS),
)  # fmt: skip
DROPS = [piece(BLUE, (14, 14), (57 + 60 * i, 20 + 57 * i), falls=120) for i in range(4)]
GAME = board(
    *DROPS, piece("#3c3c3c", (300, 20), (150, 10)), label(1, "Points: 12", (60, 10)), label(2, "Play again", (220, 10), click=True),
    piece(DARK, (60, 12), (150, 186), runs={"left": -200, "right": 200}, room=[40, 260]),
)  # fmt: skip
PAGES = board(
    label(1, "hot", (60, 20), until=2.0), label(2, "France", (60, 20), **{"from": 2.0, "until": 4.5}), label(3, "Japan", (60, 20), **{"from": 4.5}),
    label(4, "cold", (50, 80)), label(5, "Paris", (150, 80)), label(6, "Tokyo", (250, 80)), label(7, "Send", (50, 150)),
)  # fmt: skip
CAPITALS = {
    "hot": [[["cold"]], 0.99, "", None], "France": [[["Paris"]], 0.8, "Tokyo", None], "Japan": [[["Tokyo"]], 0.41, "Paris", None],
}  # fmt: skip
PAIRS = board(*(label(n + 1, word, (60 + 90 * (n % 3), 40 + 70 * (n // 3)), click=n not in (1, 4)) for n, word in
                enumerate(("hot", "Paris", "wet", "cold", "France", "dry"))))  # fmt: skip
FIELDS = board(
    *(piece("#c8c8c8", (100, 100), (50 + 100 * x, 50 + 100 * y), **{"from": start, "until": end})
      for x, y, start, end in ((1, 1, 0.0, 1.0), (0, 0, 1.0, 1.6), (2, 1, 2.0, 9.0))),
    label(1, "Next", (150, 145)), size=(300, 300), ground="#000000",
)  # fmt: skip

BY_HAND = {
    "it plays a game to the end": dict(board=TABLE, seconds=9.0, program="""
# Eats all the blue ones
def step(a, b):
    return "right" if b.x > a.x + 4 else "left" if b.x < a.x - 4 else "down" if b.y > a.y + 4 else "up"
while look():
    food = things("#1e5adc")
    if not food:
        stop("all eaten")
    me = things("#dc2828")[0]
    press(step(me, min(food, key=lambda f: f.y)))
"""),
    "it catches drops": dict(board=GAME, seconds=6.0, program="""
click("Play again")
while look():
    bowl, drops = things("#16202e"), things("#1e5adc", inside=[0, 20, 300, 180])
    if not bowl or not drops: continue
    x, to = bowl[0].x, max(drops, key=lambda d: d.y).x
    if abs(to - x) > 12:
        hold("left" if to < x else "right")
    else:
        release()
note(len(memory), width, height, round(time.time(), 1))
"""),
    "it explores what moves": dict(board=GAME, seconds=20.0, program="explore()"),
    "it explores with keys of its own": dict(board=GAME, seconds=20.0, program="explore('x', 'right')\nnote('done')"),
    "exploring takes too long": dict(board=GAME, seconds=3.0, program="explore()"),
    "it explores steps": dict(board=TABLE, seconds=20.0, program="explore()"),
    "nothing can be explored": dict(board=board(*DROPS), seconds=20.0, program="explore()"),
    "the mouse moves it": dict(
        board=board(piece(DARK, (60, 12), (150, 186), mouse=True)), seconds=20.0, program="explore()\nmove(20, 20)\nwait(0.1)"),
    "what each key did": dict(board=TABLE, program="""
for key in ["down", "down", "right", "right", "left"]:
    press(key)
    settle()
press("up", 2)
press("right", seconds=0.2)
wait(0.2)
click(150, 60)
"""),
    "far away by hand": dict(board=TABLE, area=[20, 10, 280, 190], scale=2.0, origin=[40, 20], program="""
look()
ball = things("#dc2828")[0]
note(ball, ball.x, ball.y, ball.size, color(ball), is_color(ball.x, ball.y, "#dd2929"), ball.left, ball.bottom)
note(like([87.5, 32.5, 102.5, 47.5]), things("#dc2828", inside=ball))
click(ball); click(ball, button="right", times=9); drag([ball, (90, 50)], curve=True); scroll("up", 99); scroll()
move(ball); move(60, 60)
"""),
    "words and places": dict(board=GAME, program="""
look()
note(words(), words("play AGAIN"), words("points"), read(), read([0, 0, 130, 30]), numbers(read()))
note(words([100, 0, 300, 40]), words("12", inside=[0, 0, 300, 30]), words("nowhere"))
note(click("Play again"), click("Points"), click("Stop"), press("a"))
look()
note(read(), type("Hello, you"), alike("#101010", "#202020"), alike("#101010", "#202020", 17))
"""),
    "the quick model helps": dict(
        board=TABLE, troubles=[0.7], answers={
            "Which way?": [[["left"]], 0.9, "right", None], "Click the door.": [[["B2"]], 0.9, "", [140, 50, 20, 20]],
            "Click a stone.": [[["B2"]], 0.4, "", [140, 50, 20, 20]],
        }, seconds=9.0, program="""
look()
note(ask("Which way?", ["left", "right"]), find("the door"), find("a stone"), find("a car", inside=[0, 0, 100, 100]))
note(ask("Which way?", ["left", "right"]), ask("Which?", ("a", 1)))
click(find("the door"))
"""),
    "the quick model fails": dict(board=TABLE, troubles=[0], program="""
look()
try:
    find("the door")
except:
    note("no door")
hold("left")
wait(0.3)
"""),
    "there is no quick model": dict(board=TABLE, model=False, program="look()\nask('Which?', ['a', 'b'])"),
    "a refusal has no name of its own": dict(
        board=board(piece(DARK, (60, 12), (150, 186)), label(1, "Send it", (60, 20))), model=False, program="""
tries = [
    lambda: click("Send it"), lambda: type("powershell"), lambda: ask("a", ["b", "c"]), lambda: press("no" + "ne"),
    lambda: things("red"), lambda: click(400, 5), lambda: color([7]), lambda: click(None), lambda: like([1, 2]), lambda: read(5),
    lambda: color("ab"), lambda: like([20, 100, 90, 120]), lambda: type(""), lambda: words()[9], lambda: things("#16202e")[0].z,
]
for n, attempt in enumerate(tries):
    try: attempt()
    except IndexError as e: note(n, "index", e)
    except (TypeError, AttributeError) as e: note(n, "type", e)
    except ValueError as e: note(n, "value", e)
    except Exception as e: note(n, "other", e)
    else: note(n, "fine")
tries = attempt = None
"""),
    "the person comes in between": dict(board=GAME, theirs=[[0.3, 0.9], [1.2, 1.25]], program="""
hold("left")
while look():
    if not press("up"): note("not now", round(seconds(), 2))
    wait(0.05)
"""),
    "the person stops it": dict(board=GAME, stop=0.5, seconds=9.0, program="while look(): hold('right')"),
    "the window goes": dict(board=GAME, gone=0.7, seconds=9.0, program="hold('right')\nwhile look(): pass"),
    "it is slow": dict(board=GAME, seconds=4.0, program="while look():\n    settle(0.1, 1)\n    wait(0.2)"),
    "it only settles": dict(board=GAME, seconds=5.0, program="while look(): settle()"),
    "it goes on after its time": dict(board=TABLE, seconds=0.5, program="while look(): pass\nnote(press('up'), look(), wait(9))"),
    "a break is named": dict(board=GAME, program="n = 0\nwhile look():\n    n += 1\n    if n > 20:\n        break\nx = {'a': [n]}"),
    "it runs for long": dict(board=GAME, seconds=40.0, program="while look(): wait(0.5)"),
    "many notes": dict(board=TABLE, program="for i in range(200): note(i // 2, 'x' * i)"),
    "colours that are not there": dict(board=GAME, program="""
look()
things("#12b456"); things("#1e5a90"); things("#1e5adc", least=5000); things("#16202e", inside=[0, 30, 300, 100])
things("#3c3c3c", inside=[100, 40, 110, 90]); things("#ffffff", near=1, inside=[0, 0, 5, 5]); things("#010203")
things("#16202e", inside=[150, 60, 200, 160]); like([0, 0, 40, 18], inside=[0, 100, 300, 200])
"""),
    "an area in another order": dict(
        board=board(piece(DARK, (60, 10), (130, 185))), program='look()\nthings("#16202e", inside=[180, 100, 190, 160])'),
    "an area in thousandths": dict(
        board=board(piece(DARK, (60, 10), (130, 85))), scale=0.25, program='look()\nthings("#16202e", inside=[380, 400, 480, 450], least=5)'),
    "both at once": dict(
        board=board(piece(DARK, (10, 10), (75, 150))), scale=0.25, program='look()\nthings("#16202e", inside=[730, 230, 770, 270], least=5)'),
    "an area for all": dict(board=TABLE, part=[0, 0, 100, 200], program="""
look()
note(len(things("#1e5adc")), len(things("#1e5adc", inside=[100, 0, 300, 200])), len(things("#dc2828")))
press("right"); settle()
"""),
}  # fmt: skip

REFLEXES = {
    "one page after the other": dict(board=PAGES, answers=CAPITALS),
    "it may guess": dict(board=PAGES, answers=CAPITALS, guess=True, times=3),
    "nothing changes any more": dict(board=board(label(1, "hot", (60, 20)), label(4, "cold", (50, 80))), answers=CAPITALS),
    "the model wants a pause": dict(board=PAGES, answers=CAPITALS, troubles=[1.1, 0.2]),
    "the model fails": dict(board=PAGES, answers=CAPITALS, troubles=[0]),
    "a click comes too late": dict(board=PAGES, answers=CAPITALS, late=[0, 1]),
    "a word needs an ok": dict(board=PAGES, answers=CAPITALS, refuses=["Paris"]),
    "the person is busy there": dict(board=PAGES, answers=CAPITALS, theirs=[[0.1, 0.5], [2.1, 2.2]]),
    "the window goes": dict(board=PAGES, answers=CAPITALS, gone=2.1),
    "somebody stops it": dict(board=PAGES, answers=CAPITALS, stop=2.4),
    "pairs": dict(board=PAIRS, answers={"pairs": [["hot", "cold"], ["Paris", "France"], ["wet", "dry"]]}, pairs=True, seconds=4.0),
    "pairs up to a number": dict(board=PAIRS, answers={"pairs": [["wet", "dry"], ["hot", "cold"]]}, pairs=True, times=3),
    "the lit field": dict(board=FIELDS, see=True, answers={"r": [[["5"]], 0.99, "", [100, 100, 100, 100]]}),
    "the lit field for a guess": dict(board=FIELDS, see=True, guess=True, answers={"r": [[["1"]], 0.3, "", [0, 0, 100, 100]]}),
    "no lit field": dict(board=FIELDS, see=True, answers={"r": [[], 0.9, "", None]}, seconds=3.0),
    "a doubtful field": dict(board=FIELDS, see=True, answers={"r": [[["1"]], 0.3, "", None]}),
    "blue drops": dict(board=board(*DROPS), color=BLUE, seconds=3.0),
    "blue things that go": dict(
        board=board(*(piece(BLUE, (30, 20), (40 + 70 * n, 60 + 20 * n), click=True, **{"from": n * 0.3}) for n in range(4))), color=BLUE),
    "blue things while the person is there": dict(board=board(*DROPS), color=BLUE, theirs=[[0.0, 0.5]], times=4),
}  # fmt: skip


def by_chance(pick: random.Random) -> dict:
    """A program that uses a few words in some way, right or wrong."""
    number = lambda: pick.choice([0, 1, 2, 0.5, -3, 15.25, 60, 99.5, 150, 199, 250, 400, True])  # noqa: E731
    color = lambda: pick.choice([f'"{c}"' for c in (RED, BLUE, DARK, GREEN, "#3c3c3c", "#FFFFFF", "1e5adc", "red", " #dc2828 ")])  # noqa: E731
    text = lambda: pick.choice(['"Play"', '"points"', '"again"', '"12"', '"Stop"', '""', '"Play again"'])  # noqa: E731
    key = lambda: pick.choice(['"left"', '"right"', '"up"', '"Down"', '"space"', '" "', '"a"', '"ctrl+z"', '"win"', '"k" + "ey"'])  # noqa: E731
    area = lambda: pick.choice([  # noqa: E731
        f"[{number()}, {number()}, {number()}, {number()}]", "[0, 0, 300, 200]", "[20, 20, 280, 190]", "(0, 150, 300, 200)", "None",
        "[1, 2]", "5", "[0, 0, 150, 100]", "spot", "[135, 45, 165, 75]",
    ])  # fmt: skip
    where = lambda: pick.choice([  # noqa: E731
        f"{number()}, {number()}", "spot", "(150, 60)", "[50, 60]", "None", "50, 60", "150.7, 160.2", "", "all[0]", "[7]", text(),
    ])  # fmt: skip

    def maybe(*parts: str) -> str:
        return "".join(f", {part}" for part in parts if pick.random() < 0.35)

    def call() -> str:
        return pick.choice([
            lambda: f"look({pick.choice(['', '0', '0.05', '9', '-1'])})", lambda: f"settle({pick.choice(['', '0.05', '0.3, 0.5', 'most=0.4'])})",
            lambda: f"wait({pick.choice([0, 0.05, 0.1, 0.33, -1])})", lambda: "seconds()", lambda: "release()",
            lambda: f"things({color()}{maybe(f'near={number()}', f'inside={area()}', f'least={number()}')})",
            lambda: f"things({color()}, {number()}, {area()}, {number()})",
            lambda: f"like({area()}{maybe('sure=0.95', f'inside={area()}')})", lambda: f"color({where()})",
            lambda: f"is_color({where()}, {color()}{maybe('near=60')})", lambda: f"alike({color()}, {color()}{maybe('200')})",
            lambda: f"words({pick.choice(['', text(), area(), f'{text()}, {area()}', f'inside={area()}'])})", lambda: f"read({pick.choice(['', area()])})",
            lambda: f"press({key()}{maybe(f'times={pick.choice([1, 2, 3])}', f'seconds={pick.choice([0, 0.1, 0.25])}')})",
            lambda: f"hold({pick.choice(['', key(), f'{key()}, {key()}', 'None'])})",
            lambda: f"click({where()}{maybe('button=%s' % pick.choice(['1', chr(39) + 'right' + chr(39)]), 'times=2', 'seconds=0.2')})",
            lambda: f"move({where()})", lambda: f"drag([{where() or '1'}, {where() or '2'}])", lambda: f"drag([({number()}, 60), [90, 50], spot])",
            lambda: f"scroll({pick.choice(['', key(), chr(34) + 'up' + chr(34) + ', 50', f'{key()}, 2, {where()}'])})",
            lambda: f"type({pick.choice([text(), '5', chr(34) + 'abc' + chr(34)])})",
        ])()  # fmt: skip

    lines = ["look()", "spot = (things('#dc2828') + things('#16202e') + [None])[0]", "all = things('#1e5adc')"]
    for _ in range(pick.randrange(3, 9)):
        line = f"note({call()})".replace("(, ", "(")
        if pick.random() < 0.75:  # most mistakes do not end it, or few programs would get far
            line = f"try:\n    {line}\nexcept Exception as no:\n    note(no)"
        if pick.random() < 0.15:
            line = "for n in range(3):\n    " + line.replace("\n", "\n    ")
        lines.append(line)
    made = pick.choice([TABLE, GAME])
    story = dict(board=made, program="\n".join(lines))
    if pick.random() < 0.3:
        story |= dict(area=[20, 10, 280, 190], scale=2.0, origin=[40, 20])
    if pick.random() < 0.15:
        story |= dict(part=[0, 0, 100, 200])
    if pick.random() < 0.2:
        story |= dict(theirs=[[0.2, 0.5]])
    return story


def key_stories() -> list[dict]:
    """Which keys a program can press, and what the card says about it."""
    found, names = [], [*VK_MAP, "a", "z", "7", " ", "ctrl+c", "shift+left", "alt+f4", "win+r", "ctrl+enter", "ctrl+shift+esc", "nothing", "+", "", "a+", "Ctrl + Z"]
    for start in range(0, len(names), 4):
        text = "\n".join(f"press({name!r})" for name in names[start : start + 4])
        found.append(dict(program=text))
    for text in ("explore()", "move(1, 2)", "scroll()\ntype('a')", "x = 'left'", "hold(*'wasd')", "press('a' * 30)", *(b["program"] for b in BY_HAND.values())):
        found.append(dict(program=text))
    for story in found:
        script = Script(story["program"])
        story |= dict(keys=P.keys_in(script), powers=P.powers(script))
    return found


def lines(stories: list[dict]) -> str:
    return "[\n" + ",\n".join(json.dumps(s, ensure_ascii=False, separators=(",", ":")) for s in stories) + "\n]"


def main() -> None:
    boards = {"table": TABLE, "game": GAME}
    programs = [dict(name=name, **story) for name, story in BY_HAND.items()]
    for seed in range(int(sys.argv[1]) if len(sys.argv) > 1 else 240):
        programs.append(dict(name=f"by chance {seed}", **by_chance(random.Random(seed))))
    for story in programs:
        story["told"] = play(story)
        story["board"] = next((name for name, made in boards.items() if made is story["board"]), story["board"])
    reflexes = [dict(name=name, **story) for name, story in REFLEXES.items()]
    for story in reflexes:
        story["told"] = react({**story, "late": list(story.get("late", []))})
    text = (
        f'{{"boards":{json.dumps(boards, separators=(",", ":"))},\n"programs":{lines(programs)},\n'
        f'"reflexes":{lines(reflexes)},\n"cards":{lines(key_stories())}}}\n'
    )
    (HERE / "told.json").write_text(text, encoding="utf-8", newline="\n")
    print(f"told.json: {len(programs)} programs, {len(reflexes)} reflexes, {len(text) // 1000} kB")


if __name__ == "__main__":
    main()
