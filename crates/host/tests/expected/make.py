# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Writes down what the Python version of the desk says and does, so that the Rust one can be compared with it.

    python crates/host/tests/expected/make.py [how many stories made by chance] [seed] [all]

A story is a made-up desktop, the calls of an AI, what the person does, and what happens when the hands do something.
Many of the calls make no sense, because AIs send such calls, too. src/tests/python.rs plays the same stories. Without
the word all, only those go into the file that are needed for everything that was said in any of them.
"""

from __future__ import annotations

import asyncio
import contextlib
import ctypes
import json
import multiprocessing.connection  # noqa: F401  before anything pretends to be Windows
import random
import re
import subprocess
import sys
import threading
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import AsyncMock, MagicMock, patch

ROOT = Path(__file__).resolve().parents[4]
FILE = Path(__file__).with_name("desk.json")
sys.path[:0] = [str(ROOT / "src"), str(ROOT / "tests")]

if sys.platform != "win32":  # nothing here needs the real one
    def function(*types):
        real = ctypes.CFUNCTYPE(*types)
        return lambda *args: MagicMock() if len(args) == 2 else real(*args)

    for name in ("WinDLL", "OleDLL"):
        setattr(ctypes, name, lambda *_, **__: MagicMock())
    ctypes.windll = ctypes.oledll = MagicMock()
    ctypes.WINFUNCTYPE, ctypes.HRESULT = function, ctypes.c_long
    ctypes.get_last_error, ctypes.set_last_error, ctypes.WinError = lambda: 0, lambda _: 0, lambda *_: OSError("made up")
    for name in ("winreg", "_winapi", "msvcrt", "pythoncom", "win32com", "win32com.shell"):
        sys.modules[name] = MagicMock()

import test_desk as T  # noqa: E402
from fake_windows import Window, WindowPicture  # noqa: E402

from lightsuit import desk as D  # noqa: E402
from lightsuit.hands import Late, Unreachable  # noqa: E402
from lightsuit.program import keys_in, powers  # noqa: E402
from lightsuit.reflex import Refused, Run  # noqa: E402
from lightsuit.vision import Item  # noqa: E402

NAMES = "Save", "Send", "Name", "7", "3", "OK", "Delete all", "Open file", "Área", "+", "", "Save as…", "Next", "cmd.exe", "Enviar"
TITLES = "Form", "Chat", "Mail - Inbox", "Notes about my chat", "Sure?", "Run", "Calculator", "Command Prompt", "Ação", "Settings", ""
APPS = "form", "chat", "chrome", "firefox", "notepad", "explorer", "cmd", "app"
KINDS = *("App",) * 20, "ConsoleWindowClass", "Windows.UI.Core.CoreWindow", "Shell_TrayWnd", "Tooltip"
TEXTS = "hello", "two\nlines", "", "cmd /c dir", "a longer text that has more than thirty-two letters", "olá é ação", " powershell", 7, None
KEYS = "ctrl+s", "enter", "a", "ArrowUp", "left", "win", "ctrl + esc", "", "+", "Delete", "alt+f4", "space", "right", "F5", "win+r", 5
PROGRAMS = (
    "look()", "# Moves the snake\npress('left')\npress('up')", "note(1)", "click(30, 18)", "press('enter')", "again", " Again ", "(",
    "x = see(1)", "def run():\n    look()", "look()\ndef one():\n    pass\ndef two():\n    pass", "look()\nfind('a door')", "explore()",
    "def explore():\n    pass\ndef distance(a, b):\n    return 1\nexplore()\ndistance(1, 2)", "for i in range(9):\n    press('a')",
    "for i in range(9):\n    press('delete')\n    settle()", "# " + "A very long title, " * 6 + "\nthings('#ff0000')", 5, ["look()"],
)  # fmt: skip


class Clock:
    """Time passes when somebody waits, and else hardly."""

    def __init__(self) -> None:
        self.now = 100.0
        self.time = SimpleNamespace(monotonic=self.read, perf_counter=self.read)
        self.asyncio = SimpleNamespace(**{name: getattr(asyncio, name) for name in dir(asyncio) if not name.startswith("__")})
        self.asyncio.sleep = self.sleep

    def read(self) -> float:
        self.now += 1e-6
        return self.now

    async def sleep(self, seconds: float) -> None:
        self.now += seconds
        await asyncio.sleep(0)


class Picture(WindowPicture):
    """The byte that does not count says whose picture it is, and so which words are in it."""

    def grab(self):
        shot = super().grab()
        pixels = bytearray(shot.pixels)
        pixels[3:4] = bytes([self.window & 255])
        return D.replace(shot, pixels=bytes(pixels))


class World:
    """Stands in for the one that lets a program run. It leaves what the story says."""

    KNOWN, READING = D.World.KNOWN, D.World.READING
    stage: Stage
    left: dict

    def __init__(self, eye, _hands, window, _picture, scale, origin, keys, seconds, _stop, judge, _touch, area, shown) -> None:
        self.stage.given.append(["program", window, scale, origin, sorted(keys), seconds, judge is not None, eye.area, area, shown])
        for name in ("why", "looks", "settled", "moves", "notes", "thousandths"):
            setattr(self, name, self.left[name])

    def play(self, script, _memory) -> Run:
        script.broke = self.left["broke"]
        self.film = []
        with contextlib.suppress(D.Unseen):  # it may have closed in this very moment
            now = Picture(self.stage.session.window).grab().array()
            self.film = [(at, now.copy()) for at, _ in enumerate(self.left["film"])]
        for (_, picture), (left, top, right, bottom, shade) in zip(self.film, self.left["film"]):
            picture[top:bottom, left:right, :3] = shade
        self.stage.used |= dict(left=True, during=True)
        self.stage.happen(self.stage.now["during"])
        return Run(**self.left["run"])

    def steps(self) -> str:
        return self.left["steps"]

    def afterwards(self, _script, _memory) -> str:
        return self.left["afterwards"]

    def moments(self) -> list:
        return [(at, D.np.zeros((200, 300, 4), D.np.uint8)) for at in self.left["moments"]]


def spot(x=None, y=None, size=(0.0, 0.0), press=False, kind="point") -> list:
    return [x, y, *size, press, kind]


class Stage(T.Shared):
    """One story on the desktop of test_desk.py."""

    def __init__(self, story: dict) -> None:
        super().__init__()
        self.story, self.results, self.words = story, [], {}

    async def runTest(self) -> None:
        story, clock, World.stage = self.story, Clock(), self
        self.loop, self.session.allowed = asyncio.get_running_loop(), story["allowed"]
        self.desktop.windows = [self.window(w) for w in story["windows"]]
        self.desktop.front = self.desktop.windows[0].id if self.desktop.windows else 0

        def read(image) -> list[Item]:
            whose = int(image[0, 0, 3]) if image.size else 0
            return [Item("text", text, *place) for text, *place in self.words.get(whose, [])]

        def said(script) -> str:
            self.known = [keys_in(script), powers(script)]  # that comes from another crate
            return self.known[1]

        judge = MagicMock()
        judge.name = "Gemini"
        self.desk.judge = judge if story["judge"] else None
        self.desk.reader.tabs.side_effect = lambda window: story["tabs"].get(str(window), [])
        self.desk.reader.choose.side_effect = self.choose
        move, beside = self.desktop.SetWindowPos, self.desktop.GetWindow  # Windows forgives more than its stand-in does
        self.desktop.SetWindowPos = lambda window, behind, *how: move(window, 0 if behind == window else behind, *how)
        self.desktop.GetWindow = lambda window, which: beside(window, which) if self.desktop[window].id else None
        sort = D.np.argsort  # which of two colours comes first that are there equally often is left to chance
        with (
            patch("fake_windows.time", clock.time), patch.object(D.np, "argsort", lambda a, **_: sort(a, kind="stable")),
            patch.multiple(
                D, time=clock.time, asyncio=clock.asyncio, WindowScreen=Picture, SOON_S=1e9, PLAN_LIMIT_S=story["plan"], TAB_S=0.2,
                ANSWER_LIMIT_S=0.01, World=World, open_app_or_url=self.opened, answers=lambda window, *_: not self.now["is_busy"],
                phrases=lambda rows, shot: read(shot.array()) if rows else [], read_labels=AsyncMock(return_value=["rows"]), powers=said, on_sight=self.on_sight,
                by_rule=lambda *args, **how: self.by_rule("words", *args, **how), by_look=lambda *args, **how: self.by_rule("pictures", *args, **how),
                Eye=lambda _, area: SimpleNamespace(area=area), Words=lambda: contextlib.nullcontext(SimpleNamespace(read=read)), caret_of=lambda _: None,
            ),
        ):  # fmt: skip
            for name in ("click", "hold_button", "type", "press", "tap", "hold_for", "scroll", "drag", "draw"):
                getattr(self.hands, name).side_effect = lambda *args, name=name, **_: self.did(name, *args)
            for call in story["calls"]:
                await self.call(call)

    def window(self, w: dict) -> Window:
        self.words[w["id"]] = w["words"]
        controls = {}
        for name, x, y in w["controls"]:
            controls[name] = (x, y)
        more = {k: w[k] for k in ("title", "program", "owner", "look", "kind", "app", "shade", "enabled", "minimized")}
        return Window(w["id"], area=tuple(w["area"]), controls=controls, **more)

    def _person(self, *_, id="", **__) -> None:
        self.stopped.append(self.desk._stop.is_set())
        if id and self.answers and self.answers[0] in ("pause", "stop"):
            return self.person(self.answers.pop(0))
        return super()._person(id=id)

    def person(self, what: str) -> None:
        if what == "pause":
            self.desk._escaped()  # on whatever thread this is
        elif what == "cancel":
            self.loop.call_soon_threadsafe(self.desk.cancel, self.session)
        else:
            self.loop.call_soon_threadsafe(self.desk.on_event, {"event": f"drive_{what}"})
        if threading.current_thread() is not threading.main_thread():  # real hands take longer than that
            asyncio.run_coroutine_threadsafe(asyncio.sleep(0), self.loop).result()

    def happen(self, events: list) -> None:
        for what, window, *how in events:
            if what == "person":
                self.person(how[0])
                continue
            there = self.desktop[window]
            if what == "open" and there.id:
                self.desktop.raise_(window)
            elif what == "open":
                self.desktop.open(self.window(how[0]))
            elif not there.id:
                continue
            elif what == "close":
                self.desktop.close(window)
            elif what == "raise":
                self.desktop.raise_(window)
            elif what == "place":
                there.area = tuple(how[0])
            else:
                setattr(there, what, how[0])

    def did(self, what: str, window, *args) -> str:
        if what == "draw":
            args = ([list(place[:2]) for place in args[0]],)
        elif what == "click":
            args = (*args, *("left", 1)[len(args) - 2 :])
        self.done.append([what, window, *args])
        way, *events = self.now["hands"].pop(0) if self.now["hands"] else ["message"]
        self.happen(events)
        if way == "late":
            raise Late("busy")
        if way.startswith("no: "):
            raise Unreachable(way[4:])
        return way

    def opened(self, target, _own_window) -> dict:
        result, *events = self.story["opens"].get(target, [{"ok": False}])
        self.happen(events)
        return result

    def choose(self, window, title) -> str:
        self.done.append(["choose", window, title])
        self.used["tab"] = True
        turned, *events = self.now["tab"]
        self.happen(events)
        return turned

    def on_sight(self, eye, find, act, _stop, times, seconds) -> Run:
        left, top, right, bottom = eye.area
        thing, _ = find(Picture(self.session.window).grab().array()[top:bottom, left:right], [])
        self.given.append(["sight", eye.area, times, seconds, thing and thing.spot])
        return self.reflex(act)

    def by_rule(self, by, eye, _judge, rule, act, stop, times, seconds, guess, pairs=False) -> Run:
        self.given.append([by, eye.area, times, seconds, rule, guess, pairs])
        return self.reflex(act)

    def reflex(self, act) -> Run:
        run = Run(**self.now["run"])
        self.used |= dict(run=True, acts=True, during=True)
        self.happen(self.now["during"])
        for x, y, text, *size in self.now["acts"]:
            try:
                run.clicks += act(x, y, Item("text", text, 0, 0, *size) if text is not None else None)
            except Refused as no:
                run.trouble = str(no)
                break
        return run

    async def call(self, call: dict) -> None:
        self.now, self.done, self.known = {**call, "hands": list(call["hands"])}, [], None
        self.used = dict.fromkeys(("tab", "run", "acts", "left", "during"), False)
        self.answers = list(call["answers"])
        World.left = call["left"]
        self.happen(call["before"])
        await asyncio.sleep(0)
        D.ANSWER_LIMIT_S = 1.0 if self.answers and not self.session.paused else 0.01
        self.stopped, self.given = [], []
        self.notices = call["notices"]
        self.watch.last_used.return_value, self.watch.since_used.return_value = tuple(call["last_used"]), call["since_used"]
        self.hands.busy_elsewhere.return_value = call["busy_elsewhere"]
        self.overlay.reset_mock()
        try:
            content = await self.desk.call(self.session, call["tool"], call["args"])
            said = content[0]["text"]
        except D.Halt as halt:
            content, said = [], str(halt)
        except Exception as exc:
            content = []
            said = f"Lightsuit hit a problem ({type(exc).__name__}). Look at the screen again before going on."
        # Python still shows that it works right after the person has paused it, so that the button to go on is gone.
        drives = zip(self.overlay.drive.call_args_list, self.stopped)
        drives = [(c.args, c.kwargs) for c, stopped in drives if not (stopped and c.args and c.args[1] == "working")]
        light = [spot(*args, **how) if name == "act" else [name] for name, args, how in self.overlay.mock_calls if name in ("act", "rest")]
        if call["tool"] == "react" or any(what == "draw" for what, *_ in self.done):
            light = None  # there it depends on the time how often it is seen
        self.results.append(dict(
            said=said, kinds=[part["type"] for part in content], film=content[2]["text"] if len(content) > 2 else "",
            did=self.done, window=self.session.window, asked=[[k["question"], k["detail"]] for _, k in drives if k.get("question")],
            shown=[[args[1], args[3], args[2], k["hidden"], k["programs"]] if args else ["", 0, [], False, []] for args, k in drives],
            drawn=[mark for c in self.overlay.draw.call_args_list for mark in c.args[0]], known=self.known,
            stay=sum(c.args[1] for c in self.overlay.draw.call_args_list), given=json.loads(json.dumps(self.given)), light=light,
            order=[self.desktop.front, *(w.id for w in self.desktop.windows)],
            used=self.used | {name: len(call[name]) - len(left) for name, left in (("hands", self.now["hands"]), ("answers", self.answers))},
        ))  # fmt: skip


# --- by chance -----------------------------------------------------------------------------------


class Chance(random.Random):
    there: tuple[list, list] = ([], [])  # the titles and the names that a story really has

    def often(self, share: float) -> bool:
        return self.random() < share

    def number(self, usual) -> object:
        """What an AI writes where a number belongs."""
        return usual if self.often(0.93) else self.choice((None, "5", "five", 0, -3, True, [1], 1e9, "", 2.5, "nan", "-inf", " 1_0 ", 0.5))

    def window(self, id: int) -> dict:
        left, top = self.randrange(-20, 400), self.randrange(0, 200)
        wide, high = self.choice((40, 120, 200, 240, 300)), self.choice((30, 90, 120, 200))
        spot = lambda: (self.randrange(0, wide), self.randrange(0, high))  # noqa: E731
        names = self.sample(NAMES, self.choice((0, 1, 3, 4, 6)))
        words = [[self.choice(NAMES + ("Points: 3", "Total", "word")), *spot(), self.choice((6, 30, 50)), 12] for _ in range(self.choice((0, 0, 1, 4)))]
        return dict(
            id=id, title=self.choice(TITLES), area=[left, top, left + wide, top + high], program=self.choice((1, 2, id)), owner=0,
            look=self.choice(("window",) * 9 + ("menu", "own frame", "click-through", "ghost")), kind=self.choice(KINDS), app=self.choice(APPS),
            shade=self.choice((60, 90, 200)), enabled=self.often(0.93), minimized=self.often(0.06),
            controls=[[name, *spot()] for name in names], words=words,
        )  # fmt: skip

    def events(self) -> list:
        """What can happen while the AI works."""
        out = []
        while self.often(0.25):
            id = self.randrange(1, 8)
            new = self.window(self.randrange(20, 90)) | dict(owner=self.choice((0, 0, id)), look="window", minimized=False)
            out.append(self.choice((
                ["open", new["id"], new], ["open", new["id"], new], ["close", id], ["raise", id], ["minimized", id, True], ["shade", id, 120],
                ["enabled", id, False], ["title", id, self.choice(TITLES)], ["place", id, self.window(1)["area"]],
            )))  # fmt: skip
        return out

    def meddling(self, share: float, *ways: str) -> list:
        return [["person", 0, self.choice(ways)]] if self.often(share) else []

    def target(self) -> object:
        if self.there[1] and self.often(0.7):
            return self.choice(self.there[1])
        return self.choice((*NAMES, *NAMES, "#1", "#2", "#3", "#99", "2", "nowhere", "save", "form", "Points", 7, None, ["Save"]))

    def step(self) -> object:
        x, y = self.randrange(0, 200), self.randrange(0, 90)
        if self.often(0.15):
            x, y = self.randrange(0, 1100), self.randrange(0, 1100)
        what = self.choice((
            {"do": "click"}, {"do": "click"}, {"do": "click"}, {"do": "double_click"}, {"do": "right_click"}, {"do": "type", "text": self.choice(TEXTS)},
            {"do": "type", "text": "hello"}, {"do": "press", "keys": self.choice(KEYS)}, {"do": "press", "keys": self.choice(KEYS)},
            {"do": "open"}, {"do": "focus"}, {"do": "scroll"}, {"do": "drag"}, {"do": "drag"}, {"do": "wait_for", "text": self.choice(NAMES)},
            {"do": "wait"}, {"do": self.choice(("dance", "", None, 5, True, ["click"], {"a": 1}, "it's"))}, {},
        ))  # fmt: skip
        step, do = dict(what), what.get("do")
        if do in ("open", "focus"):
            usual = ("form", "chat", "notes", "notes", "Notes", "nowhere", "mspaint.exe", "powershell", "bank", "mail", *TITLES)
            step["target"] = self.choice(self.there[0] or usual) if self.often(0.5) else self.choice(usual)
        elif do in ("click", "double_click", "right_click", "scroll", "drag") or do == "type" and self.often(0.4):
            if self.often(0.55):
                step["target"] = self.target()
            elif self.often(0.9):
                step |= {"x": self.number(x), "y": self.number(y)}
        if do == "drag":
            if self.often(0.4):
                path = [[self.number(self.randrange(0, 260)), self.randrange(0, 180)] for _ in range(self.choice((0, 1, 2, 3, 5)))]
                step["path"] = path if self.often(0.9) else self.choice(([1, 2], "ab", 5, [[1]], {"a": 1}))
                step.pop("target", None)
            elif self.often(0.6):
                step["to"] = self.target()
            else:
                step |= {"to_x": x, "to_y": self.number(y)}
        for name, usual, share in (("seconds", 1, 0.2), ("times", 2, 0.2), ("amount", 5, 0.1), ("direction", "up", 0.1), ("finished", True, 0.03)):
            if self.often(share):
                step[name] = self.number(usual)
                if name == "times" and step[name] == 1e9:
                    step[name] = 60  # Python would count to a billion here, and hear nothing meanwhile
        return step

    def plan(self) -> dict:
        steps: object = [self.step() for _ in range(self.choice((1, 1, 1, 2, 2, 3, 5)))]
        if self.often(0.12):  # as in a game
            steps = [{"do": "press", "keys": self.choice(("left", "ArrowUp", "a"))} for _ in range(self.choice((2, 4, 7)))]
        if self.often(0.03):
            steps = self.choice((None, [], "click", 5, {"do": "click"}, [1], [{"do": "wait", "seconds": 0}] * 41, [{"finished": True}]))
        return {"steps": steps} | ({"finished": self.choice((True, "yes", False))} if self.often(0.1) else {})

    def area(self) -> object:
        left, top = self.randrange(0, 150), self.randrange(0, 100)
        usual = [left, top, left + self.choice((4, 60, 300)), top + self.choice((4, 40, 200))]
        return self.choice((usual, usual, usual, [0, 0, 1000, 1000], [100, 500, 300, 900], ["1", "2", "50", "60"], [1, 2, 3], "ab", 5, {"a": 1}, []))

    def call(self, first: bool = False) -> dict:
        tool = self.choice(("look", "look", *("act",) * 10, *("react",) * 5, "show", "show"))
        tool = "look" if first else "dance" if self.often(0.01) else tool
        args: dict = {}
        if tool == "look":
            args = self.choice(({}, {"window": self.choice((*TITLES, "form", "screen", "SCREEN", "nowhere", 5))}, {"area": self.area()}))
            if first or self.often(0.3):
                args = {"window": self.choice(self.there[0])} if self.there[0] and self.often(0.8) else {}
        elif tool == "act":
            args = self.plan()
        elif tool == "react":
            args = self.choice((
                {"rule": self.choice(("Click the answer.", "  two \n words ", "x" * 600)), "see": self.often(0.3), "pairs": self.often(0.3)},
                {"when": self.choice(({"color": self.choice(("red", "#1f7ae0", "Blue", "#fff", "1234567", "nothing", 5, "12 345"))},
                                      {"looks_like": self.area()}, {"x": 1}, "red", ["red"]))},
                {"program": self.choice(PROGRAMS)}, {"program": self.choice(PROGRAMS)}, {"rule": "a", "program": "look()"}, {},
            ))  # fmt: skip
            for name, value in (("seconds", 5), ("times", 9), ("press", self.choice(KEYS)), ("area", self.area())):
                if self.often(0.25):
                    args = {**args, name: self.number(value) if name in ("seconds", "times") else value}
        elif tool == "show":
            note = lambda: self.choice((  # noqa: E731
                {"target": self.target(), "say": "Here"}, {"x": self.number(50), "y": self.number(40), "say": " a " * 130}, {"say": "x"}, "Save",
                {"target": "Save", "shape": self.choice(("arrow", "", "box")), "say": 5},
            ))  # fmt: skip
            args = {"notes": self.choice(([note() for _ in range(self.choice((1, 1, 2, 9)))], [], 5))} if self.often(0.9) else {}
            if self.often(0.3):
                args["seconds"] = self.number(20)
        ways = ("message",) * 6 + ("changed", "crossed", "real", "late", "no: That window is gone or does not respond.")
        ways = ("late",) if self.often(0.04) else ways
        box = lambda: [(x := self.randrange(0, 200)), (y := self.randrange(0, 90)), x + self.choice((6, 30, 200)), y + self.choice((6, 40)), 90]  # noqa: E731
        answers = self.choices(("allow", "always", "deny", "pause", "stop"), (50, 40, 10, 2, 2), k=self.choice((0, 3, 3, 3)))
        looks, seconds = self.choice((0, 1, 7, 90)), self.choice((0.04, 0.96, 1.25, 4.95, 15.0))
        delays = self.choice(([], [], [12.5], [3.0, 90.4, 17.5]))
        clicks, keys = self.choice((0, 1, 9)), self.choice((0, 2, 9))
        run = dict(seconds=seconds, delays=delays, paused=self.choice((0.0, 0.0, 2.34)), trouble=self.choice(("", "", "It does not hold still.")))
        return dict(
            tool=tool, args=args, before=self.events() + self.meddling(0.12, "resume", "resume", "pause", "stop"), notices=5 if self.often(0.95) else self.choice((1, 2)),
            last_used=[0, 999.0] if self.often(0.8) else [self.randrange(1, 4), 0.0], since_used=999.0 if self.often(0.93) else 0.0,
            busy_elsewhere=self.often(0.15), is_busy=self.often(0.05), answers=answers, during=self.meddling(0.1, "pause", "stop", "cancel"),
            hands=[[self.choice(ways), *self.events(), *self.meddling(0.02, "pause", "stop", "cancel")] for _ in range(6)], tab=[self.choice(("turned", "there", "")), *self.events()],
            run=run | dict(clicks=0, keys=0), acts=[[self.randrange(0, 600), 99, self.choice((None, "Next", "Send", "cmd", "")), 30, 12] for _ in range(self.choice((0, 1, 3)))],
            left=dict(
                why=self.choice(("", "", "", "it is there.")), looks=looks, settled=self.choice((0, 3)), moves=self.choice((0, 0, 4)),
                notes=self.choice(([], ["[0.1] a note", "[0.2] “two”"])), thousandths=self.often(0.05), broke=self.choice((0, 0, 8)),
                film=[box() for _ in range(self.choice((0, 2, 3)))],
                run=run | dict(clicks=clicks, keys=keys), steps=self.choice(("", "What each of them did, one after the other:\nleft: no change.\n")),
                afterwards=self.choice(("", "\nIt never found #1f7ae0.")), moments=self.choice(([], [], [0.05, 0.55, 1.25])),
            ),
        )  # fmt: skip

    def story(self) -> dict:
        windows = [self.window(id) for id in range(1, self.choice((2, 3, 4, 6)))] if self.often(0.98) else []
        self.there = [w["title"] for w in windows if w["title"]], [name for w in windows for name, *_ in (*w["controls"], *w["words"]) if name]
        for w in windows[:-1]:
            if self.often(0.08):
                w["owner"] = windows[-1]["id"]
        notes = self.window(9) | dict(title="Notes", look="window", minimized=False, kind="App", app="notepad")
        opens = {"notes": [{"ok": True}, ["open", 9, notes]], "form": [{"ok": True}], "nowhere": [{"ok": False, "error": "Empty app/target name."}],
                 "chat": [{"denied": True, "ok": False}], "Form": [{"ok": True}, ["raise", 1]]}  # fmt: skip
        judge, calls = self.often(0.7), [self.call(first=not i and self.often(0.8)) for i in range(self.choice((2, 3, 4, 5)))]
        for call in calls:
            if not judge:
                call["run"]["paused"] = call["left"]["run"]["paused"] = 0.0  # nobody's usage limit
        return dict(windows=windows, judge=judge, allowed=self.often(0.9), tabs={"1": ["Mail", "My bank"], "2": ["Notes"]}, opens=opens, plan=1e9, calls=calls)


def by_hand() -> list[dict]:
    """What nobody finds by chance."""
    some = Chance(0)
    quiet = dict(before=[], during=[], notices=5, last_used=[0, 999.0], since_used=999.0, busy_elsewhere=False, is_busy=False, hands=[], answers=[], tab=[""])
    form = some.window(1) | dict(title="Form", owner=0, program=1, area=[100, 60, 400, 260], look="window", kind="App", app="form", shade=60, minimized=False, enabled=True,
                                 controls=[["Save", 30, 18], ["Send", 80, 18]], words=[])  # fmt: skip
    many = form | dict(words=[[f"word {n}", 5 + n % 7 * 40, 40 + n // 7 * 6, 30, 5] for n in range(160)])
    calls = lambda *calls: [some.call() | quiet | dict(tool=tool, args=args) | (more[0] if more else {}) for tool, args, *more in calls]  # noqa: E731
    story = lambda windows, *given, limit=1e9: some.story() | dict(windows=windows, judge=True, allowed=True, plan=limit, calls=calls(*given))  # noqa: E731
    act = lambda *steps, **more: ("act", {"steps": steps}, more)  # noqa: E731
    screen, look = ("look", {"window": "screen"}), ("look", {})
    ran = some.call()["left"] | dict(film=[[16, 12, 44, 24, 90]], steps="", run=dict(seconds=1.0, delays=[], paused=0.0, trouble="", clicks=0, keys=9))
    yes, send = dict(answers=["always"] * 3), {"do": "click", "target": "Send"}
    menus = [form | dict(id=n, title="", area=[60 + 50 * n, 80, 80 + 50 * n, 92], look="menu", shade=200, controls=[]) for n in range(2, 8)]
    menu = menus[0] | dict(area=[120, 80, 160, 110])
    shell = form | dict(id=9, title="Shell", area=[420, 60, 620, 160], program=9, kind="ConsoleWindowClass", app="conhost")
    notes = form | dict(id=3, title="Notes", area=[200, 100, 500, 300], program=3, app="notepad")
    bar = form | dict(id=4, title="", area=[0, 330, 640, 360], look="own frame", kind="Shell_TrayWnd", program=4, app="explorer")
    named = lambda letters, id=1: form | dict(id=id, title=f"{id:x}" * letters)  # noqa: E731
    from_to = lambda x, y, to_x, to_y: {"do": "drag", "x": x, "y": y, "to_x": to_x, "to_y": to_y}  # noqa: E731
    reacts = [
        {**how, "seconds": seconds, "times": times} for seconds, times in ((0, 0), (100, 5000))
        for how in ({"rule": "a", "pairs": True}, {"rule": "a", "see": True, "unsure": "guess"}, {"when": {"color": "#969696"}}, {"program": "look()"}, {"program": "explore()"})
    ]  # fmt: skip
    return [
        # how long, how many, how large
        story([form], act(*[{"do": "wait", "seconds": 5}] * 3), limit=4.9),
        story([form], *(act(*[{"do": "press", "keys": "a"}] * n) for n in (5, 6)), *(act(*[{"do": "x"}] * n) for n in (40, 41))),
        story([form | dict(words=[[f"word {n}", 5 + n % 7 * 40, 40 + n // 7 * 6, 30, 5] for n in range(160)])], ("look", {"window": "form"}), look),
        story([form], look, *(act({"do": "type", "text": "a" * n}) for n in (32, 33)), *(("react", {"program": f"# {'a' * n}\nlook()"}, yes) for n in (70, 71))),
        *(story([named(n)], ("react", {"program": "look()"}, yes)) for n in (41, 42)),
        story([named(81), named(80, 2), named(61, 3), named(60, 4)], screen, act({"do": "focus", "target": "nowhere"})),
        story([named(9, n) for n in range(1, 14)], screen, act({"do": "focus", "target": "nowhere"})),
        story([form], look, *(act({"do": "drag", "path": [[20, 20]] * n}) for n in (1, 2, 401))),
        story([form], look, *(act({"do": "click", "x": x, "y": 10}) for x in (299, 299.6, 300, 330, -0.5, 330.1))),
        story([form], look, *(("look", {"area": area}) for area in ([5, 5, 330, 220], [5, 5, 8, 8], [0, 0, 5000, 5000], [299, 5, 300, 9], [5, 5, 331, 9]))),
        story([form], look, *(("look", {"area": area}, dict(before=[["place", 1, [100, 60, 140, 90]]])) for area in ([20, 10, 260, 140], [200, 10, 260, 40]))),
        story([form], look, *(("react", {"when": {"looks_like": [0, 0, wide, 200]}}, yes | dict(acts=[])) for wide in (200, 201))),
        *(story([form], look, ("react", how, yes | dict(acts=[]))) for how in reacts),
        story([form], look, *(("show", {"notes": [{"x": 9, "y": 9, "say": "a" * 241}] * 9, "seconds": seconds}) for seconds in (1, 100))),
        story([form], look, act({"do": "press", "keys": "a", "times": 41}), act({"do": "press", "keys": "a", "times": 0}, {"do": "press", "keys": "a", "seconds": 11}),
              act({"do": "scroll", "amount": 31}, {"do": "scroll", "amount": 0}, {"do": "click", "x": 9, "y": 9, "seconds": 11})),
        # numbers that are none
        *(story([form], act({"do": "drag", "path": [[odd, 9], [9, 9]]})) for odd in ("nan", "-inf")),
        *(story([form], look, act({"do": "click", "x": 9, "y": 9, "seconds": odd}), act({"do": "press", "keys": "a", "seconds": odd}),
                act({"do": "wait", "seconds": odd}), act({"do": "scroll", "amount": odd}), act({"do": "press", "keys": "a", "times": odd}),
                act({"do": "click", "x": odd, "y": 9}), *(act({"do": "drag", "path": path}) for path in ([[9, 9], [odd, 9]], [[odd, 9], [9, 9]])), ("look", {"area": [0, 0, odd, 9]}),
                ("show", {"notes": [{"x": 9, "y": odd, "say": "a"}]}), ("show", {"notes": [{"x": 9, "y": 9, "say": "a"}], "seconds": odd}),
                *(("react", {"program": "look()", name: odd}, yes) for name in ("seconds", "times")), ("react", {"rule": "a", "seconds": odd}, yes))
          for odd in ("nan", "inf", "-inf", "1e999", " 1_0 ", "", None, True, [1])),
        story([form], look, ("look", {"area": [0, 0, 300, 200]}, dict(before=[["open", m["id"], m] for m in menus]))),
        story([form], look, ("react", {"program": "look()"}, yes | dict(before=[["open", 2, menu]], left=ran))),
        # what it must not do, and what the person has to allow
        *(story([form, shell], screen, act(step)) for step in (
            from_to(130, 78, 450, 78), from_to(450, 78, 130, 78), {"do": "click", "x": 450, "y": 78}, {"do": "type", "x": 450, "y": 78, "text": "a"},
            {"do": "scroll", "x": 450, "y": 78}, {"do": "focus", "target": "Shell"}, {"do": "drag", "path": [[450, 78], [460, 78]]},
        )),
        *(story([shell, form], ("look", {"window": "Shell"}), *does) for does in (
            [act(step) for step in ({"do": "click", "x": 9, "y": 9}, {"do": "press", "keys": "a"}, {"do": "type", "text": "a"}, {"do": "scroll"})],
            [act(step) for step in (from_to(9, 9, 60, 9), {"do": "drag", "path": [[9, 9], [60, 9]]}, {"do": "focus", "target": "Shell"})],
            [("react", how, yes) for how in ({"rule": "a"}, {"when": {"color": "#969696"}}, {"program": "look()"})],
        )),
        story([form], look, ("react", {"rule": "a"}, dict(before=[["kind", 1, "ConsoleWindowClass"]])), act({"do": "press", "keys": "a"})),
        story([form], look, *(("react", how | {"press": keys}, yes) for how, keys in (
            ({"rule": "a"}, "win+r"), ({"when": {"color": "#969696"}}, " Ctrl + Esc "), ({"when": {"color": "#969696"}}, "ctrl+a"),
        ))),
        story([form, notes], look, *(act({"do": "focus", "target": "Notes"}, busy_elsewhere=busy) for busy in (True, False))),
        story([form, notes | dict(minimized=True)], look, act({"do": "focus", "target": "Notes"}, busy_elsewhere=True)),
        story([form, bar], screen, ("react", {"rule": "a", "area": [0, 330, 640, 360]}, yes), act({"do": "click", "x": 9, "y": 350}, {"do": "press", "keys": "a"})),
        story([form], ("look", {}, yes), ("look", {}, dict(before=[["person", 0, "stop"]]))) | dict(allowed=False),
        story([form], act(send), act(send, notices=2)),
        story([form | dict(area=[0, 0, 640, 360])], act(send, notices=2)),
        story([form | dict(app="chrome")], act({"do": "focus", "target": "bank"})),
        *(story([form], look, act({"do": "drag"} | way, hands=[["late"]] * 3)) for way in ({"path": [[20, 20], [80, 20]]}, {"target": "Save", "to": "Send"})),
    ]  # fmt: skip


def needed(told: list[dict], hand: int) -> list[dict]:
    """The first ones, and as few others as say everything that is said in any of them."""
    begins = [dict(story=one["story"] | dict(calls=one["story"]["calls"][:n]), told=one["told"][:n]) for one in told[hand:] for n in range(1, len(one["told"]) + 1)]
    left = [(len(json.dumps(one)), sentences(one["told"]), one) for one in begins]
    few, said = [], set().union(*(sentences(one["told"]) for one in told[:hand]))
    while left := [one for one in left if one[1] - said]:
        few.append(max(left, key=lambda one: len(one[1] - said) / one[0]))
        said |= few[-1][1]
    return told[:hand] + [one for _, _, one in few]


def play(stories: list[dict]) -> list[list[dict]]:
    out = []
    for story in stories:
        stage = Stage(json.loads(json.dumps(story)))
        stage.debug()
        out.append(stage.results)
    return out


def sentences(told: list[dict]) -> set[str]:
    """All that was said to the AI and to the person, without names and numbers."""
    told = [USUAL["told"] | one for one in told]
    texts = [text for one in told for text in (one["said"], one["film"], *sum(one["asked"], []), *(s for _, _, steps, *_ in one["shown"] for s in steps))]
    return {part for text in texts for part in re.split(r"(?<=[.:]) |\n", re.sub(r"“[^”]*”|#[0-9a-f]{6}|[0-9.]*[0-9]", "_", text))}


# So it is nearly always, and only what is different stands in a story.
USUAL = dict(
    call=dict(notices=5, last_used=[0, 999.0], since_used=999.0, busy_elsewhere=False, is_busy=False, before=[], hands=[], answers=[]),
    window=dict(owner=0, look="window", kind="App", enabled=True, minimized=False, controls=[], words=[]),
    told=dict(kinds=["text", "image"], film="", did=[], asked=[], drawn=[], known=None, stay=0, given=[], light=[]),
)


def lean(kind: str, one: dict) -> dict:
    return {k: v for k, v in one.items() if k not in USUAL[kind] or v != USUAL[kind][k]}


def lean_events(events: list) -> list:
    return [[what, window, lean("window", how[0])] if what == "open" else [what, window, *how] for what, window, *how in events]


def short(story: dict, told: list[dict]) -> dict:
    """A story with no more than what it had a use for."""
    few = []
    for call, one in zip(story["calls"], told):
        use = one.pop("used")
        call = {k: v for k, v in call.items() if use.get(k, True)} | {name: call[name][: use[name]] for name in ("hands", "answers")}
        for name in ("before", "during", "tab"):
            if name in call:
                call[name] = call[name][:1] * (name == "tab") + lean_events(call[name][name == "tab" :])
        few.append(lean("call", call | dict(hands=[[way, *lean_events(events)] for way, *events in call["hands"]])))
    asked = json.dumps([call["args"] for call in few])
    opens = {name: [result, *lean_events(events)] for name, (result, *events) in story["opens"].items() if f'"{name}"' in asked}
    story = story | dict(windows=[lean("window", w) for w in story["windows"]], opens=opens, calls=few)
    return dict(story=story, told=[lean("told", one) for one in told])


if __name__ == "__main__":
    count, seed = [int(n) for n in sys.argv[1:3]] + [3000, 1][len(sys.argv) - 1 :]
    if "--part" in sys.argv:  # one of several processes, because each waits for a while now and then
        print(json.dumps(play(json.load(sys.stdin))))
        raise SystemExit
    some = Chance(seed)
    stories = by_hand() + [some.story() for _ in range(count)]
    parts = [stories[i::8] for i in range(8)]
    workers = [subprocess.Popen([sys.executable, __file__, "0", "0", "--part"], stdin=subprocess.PIPE, stdout=subprocess.PIPE) for _ in parts]
    with contextlib.ExitStack() as _:
        for worker, part in zip(workers, parts):
            worker.stdin.write(json.dumps(part).encode())
            worker.stdin.close()
        results = [json.loads(worker.stdout.read()) for worker in workers]
    told = [short(story, results[i % 8][i // 8]) for i, story in enumerate(stories)]
    told = told if "all" in sys.argv else needed(told, len(by_hand()))
    lines = [json.dumps(one, ensure_ascii=False, separators=(",", ":")) for one in (USUAL, *told)]
    FILE.write_text("[\n" + ",\n".join(lines) + "\n]\n", encoding="utf-8", newline="\n")
    print(FILE.name, len(told), "stories,", sum(len(one["told"]) for one in told), "calls,", FILE.stat().st_size // 1000, "kB")
