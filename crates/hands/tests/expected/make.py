# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Writes down what the Python version of the hands does, so that the Rust one can be compared with it.

    uv run python crates/hands/tests/expected/make.py        on any computer

Each story has a made-up computer, what the person and the apps do meanwhile, and what the hands are told to do. Out come
their answers and everything they have sent, with the time and the window that was in front. The clock is made up, too: it
only moves while somebody waits. The tests in ../../src/tests.rs play the same stories. Where the Rust version does
something else on purpose, the story is not in here but in tests of its own.
"""

import ctypes
import json
import math
import os
import re
import sys
import threading
import time
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import MagicMock, patch

HERE = Path(__file__).parent
sys.path[:0] = [str(HERE.parents[3] / "src"), str(HERE.parents[3] / "tests")]

if os.name != "nt":  # what is needed to load the files. Nothing of it answers anything
    last, cast = [0], ctypes.cast
    ctypes.WinDLL = ctypes.OleDLL = lambda *_, **__: MagicMock()
    ctypes.windll, sys.modules["winreg"], ctypes.HRESULT = MagicMock(), MagicMock(), ctypes.c_long
    ctypes.WINFUNCTYPE = lambda *_, **__: lambda does, *_: does if callable(does) else MagicMock()
    ctypes.get_last_error, ctypes.set_last_error = lambda: last[0], lambda n: last.__setitem__(0, n)
    ctypes.cast = lambda what, kind: kind(1) if callable(what) else cast(what, kind)

from fake_windows import Desktop, Window  # noqa: E402

from lightsuit import fast_input as F  # noqa: E402
from lightsuit import hands as H  # noqa: E402
from lightsuit import win_control as W  # noqa: E402

BEGAN = 1000.0  # seconds that this computer has been on when a story begins
INSIDE = 1 << 20  # the number of a window plus this is the one inside it
GONE = 1400


def write(name: str, data) -> None:
    text = json.dumps(data, ensure_ascii=False, separators=(",", ":"))
    text = re.sub(r'(?<=[\[,])(\{"name"|\{"story")', r"\n\1", text) + "\n"  # one story in a line
    (HERE / name).write_text(text, encoding="utf-8", newline="\n")
    print(name, len(text) // 1000, "kB")


# --- a made-up computer ------------------------------------------------------------------------


class Clock:
    def __init__(self) -> None:
        self.time, self.later = BEGAN, []

    def sleep(self, seconds: float) -> None:
        end = self.time + max(seconds, 0.0)
        while due := min((e for e in self.later if e[0] <= end), key=lambda e: e[0], default=None):
            self.later.remove(due)
            self.time = max(self.time, due[0])
            due[1]()
        self.time = end

    def milliseconds(self) -> float:
        return round((self.time - BEGAN) * 1000, 3)


class Computer(Desktop):
    """What is asked and sent here is the same as in src/fake.rs."""

    def __init__(self, story: dict, clock: Clock) -> None:
        self.cleanups, self.clock = [], clock
        super().__init__(SimpleNamespace(addCleanup=self.cleanups.append), *(Window(**w) for w in story["windows"]))
        self.front, self.notices = story["front"], story["notices"]
        self.keyboard = {int(program): focus for program, focus in story["keyboard"].items()}
        self.held, self.pointer = set(story["held"]), tuple(story["pointer"])
        self.used, self.typed = [(w, BEGAN + when) for w, when in story["used"]], BEGAN + story["typed"]
        self.ours, self.busy, self.carrier, self.stopped = [], [0.0, 0.0], 0, False
        self.log, self.beliefs, self.joined = [], {}, 0
        self.unread, self.read, self.asked = 0, 0, 0
        for when, what, *more in story["meanwhile"]:
            clock.later.append((BEGAN + when, lambda what=what, more=more: getattr(self, "then_" + what)(*more)))

    def note(self, *what) -> None:
        self.log.append([self.clock.milliseconds(), self.front, *what])

    # --- what happens by itself

    def then_holds(self, *keys):
        self.held = set(keys)

    def then_uses(self, window):
        self.used = [u for u in self.used if u[0] != window] + [(window, self.clock.time)]

    def then_types(self):
        self.typed = self.clock.time
        self.then_uses(self.GetAncestor(self.front, W.GA_ROOTOWNER))

    def then_points(self, x, y):
        self.pointer = x, y

    def then_raises(self, window):
        self.raise_(window)

    def then_stops(self):
        self.stopped = True

    def then_moves(self, window, *area):
        self[window].area = tuple(area)

    def then_closes(self, window):
        self.close(window)

    def then_carries(self, window):
        self.carrier = window

    def then_is_busy(self, seconds):
        self.busy = [self.clock.time, self.clock.time + seconds]

    # --- the person

    def last_used(self):
        window, when = max(self.used, key=lambda u: u[1], default=(0, -math.inf))
        return window, self.clock.time - when

    def since_used(self, window):
        root = W.root_window(window)
        return self.clock.time - next((when for used, when in self.used if used == root), -math.inf)

    def since_typed(self):
        return self.clock.time - self.typed

    # --- what the hands ask Windows

    def __getitem__(self, window):
        return super().__getitem__(window - INSIDE if window and window > INSIDE else window)

    def GetClassNameW(self, window, text, _size):
        text.value = self[window].inside if window and window > INSIDE else self[window].kind

    def GetAncestor(self, window, which):
        return super().GetAncestor(window - INSIDE if window > INSIDE else window, which)

    def ChildWindowFromPointEx(self, window, _spot, _flags):
        return window + INSIDE if window < INSIDE and self[window].inside else window

    def ScreenToClient(self, window, spot):
        spot._obj.x -= self[window].area[0]
        spot._obj.y -= self[window].area[1]

    def GetClientRect(self, window, rect):
        left, top, right, bottom = self[window].area
        rect._obj.right, rect._obj.bottom = right - left, bottom - top

    def GetWindowThreadProcessId(self, window, process):
        if process:
            process._obj.value = self[window].program
        return self[window].program

    def GetGUIThreadInfo(self, program, info):
        info._obj.focus, info._obj.capture = self.keyboard.get(program, 0), self.carrier

    def GetClassLongW(self, _window, _which):
        return H._DOUBLE_CLICKS

    def PostMessageW(self, window, message, what, where):
        there = bool(self[window].id)
        self.note("post" if there else "lost", window, message, what, where)
        ctypes.set_last_error(0 if there else GONE)
        if message == H._KEY_UP and what == H._ESCAPE:
            self.carrier = 0
        return there

    def SendMessageTimeoutW(self, window, _message, _what, _where, _how, limit, _answer):
        if not self[window].id:
            ctypes.set_last_error(GONE)
            return 0
        busy = self.busy[1] - self.clock.time if self.busy[0] <= self.clock.time else 0.0
        self.clock.sleep(min(max(busy, 0.0), limit / 1000))
        ctypes.set_last_error(H._TIMED_OUT if busy > limit / 1000 else 0)
        return busy <= limit / 1000

    def GetAsyncKeyState(self, key):
        return -1 if key in self.held or key in self.ours else 0

    def GetKeyState(self, _key):
        """Changes when the app has read that key, for which it takes its time."""
        self.asked += 1
        if self.asked % 4 == 0:
            self.read, self.unread = self.read + self.unread, 0
        return self.read & 1

    def AttachThreadInput(self, _ours, theirs, join):
        self.joined = theirs if join else 0
        self.note("joins" if join else "leaves", theirs)
        return True

    def GetKeyboardState(self, state): ...

    def SetKeyboardState(self, state):
        self.note("believes", self.joined, [key for key in range(256) if state[key] & 0x80])

    def MapVirtualKeyW(self, key, _):
        return key + 100

    # --- the real mouse and keyboard

    def send(self, events: list) -> int:
        events = [e for e in events if e != ["nothing"]]
        if events:
            self.note("sends", *events)
        for kind, *more in events:
            if kind == "key":
                key, down = more
                self.unread += down and key == H._NO_KEY
                self.ours = [k for k in self.ours if k != key] + [key] * down
            elif kind == "pointer":
                self.pointer = tuple(more)
            elif kind == "button" and more[3]:
                if window := self.WindowFromPoint(SimpleNamespace(x=more[0], y=more[1])):
                    self.raise_(window)
        return len(events)


def mouse(flags: int, x: int | None = None, y: int = 0, data: int = 0) -> list:
    if flags & (F.MOUSEEVENTF_WHEEL | F.MOUSEEVENTF_HWHEEL):
        return ["wheel", bool(flags & F.MOUSEEVENTF_HWHEEL), data]
    if x is None:
        return ["nothing"]
    for button, (down, up) in F._BUTTONS.items():
        if flags in (down, up):
            return ["button", x, y, button, flags == down]
    return ["pointer", x, y]


def letters(events: list) -> list:
    """Letters are the only ones that come as they go to Windows."""
    return [e if isinstance(e, list) else ["letter", e.union.ki.wScan, not e.union.ki.dwFlags & F.KEYEVENTF_KEYUP] for e in events]


class Timer:
    def __init__(self, seconds, does, args=()) -> None:
        self.seconds, self.does, self.args = seconds, does, args

    def start(self) -> None:
        self.due = clock.time + self.seconds
        self.is_done = False
        clock.later.append((self.due, self.do))

    def do(self) -> None:
        self.is_done = True
        self.does(*self.args)

    def join(self) -> None:
        if not self.is_done:
            clock.sleep(self.due - clock.time)


def play(story: dict) -> dict:
    global clock
    clock = Clock()
    computer = Computer(story, clock)

    def press(window, x, y, double=False, heard=True):
        computer.note("presses", window, x, y, double, heard)
        return story["press"] if heard else story["ticks"]

    def fill(window, x, y, text):
        computer.note("fills", window, x, y, text)
        return story["fills"]

    controls = SimpleNamespace(press=press, write=fill)
    hands = H.Hands(computer, controls, lambda: computer.stopped)
    hands.home = frozenset(story["home"])
    said, names = [], {"write": "type", "go": "move"}
    with (
        patch.object(H, "_user32", computer), patch.object(H, "pointer", lambda: computer.pointer),
        patch.object(F, "pointer", lambda: computer.pointer), patch.object(F, "_mouse", mouse),
        patch.object(F, "_key", lambda key, up=False: ["key", key, not up]),
        patch.object(F, "_send_inputs", lambda events: computer.send(letters(events))),
        patch.object(W, "_notices", lambda: computer.notices), patch.object(threading, "Timer", Timer),
        patch.object(time, "monotonic", lambda: clock.time), patch.object(time, "sleep", clock.sleep),
        patch.object(F, "ensure_dpi_aware", lambda: None),
    ):  # fmt: skip
        for do, *how in story["do"]:
            seen = []
            if do == "wait":
                clock.sleep(*how)
                continue
            if do == "draw":
                how = [how[0], [tuple(step) for step in how[1]], lambda x, y: seen.append([x, y])]
            if do in {"tap", "press", "hold", "hold_for"}:  # Rust gives each key as a text of its own
                how[1] = list(how[1])
            try:
                answer = getattr(hands, names.get(do, do))(*how)
            except H.Late as no:
                answer = {"late": str(no)}
            except (H.Unreachable, ValueError) as no:
                answer = {"no": str(no)}
            said.append([clock.milliseconds(), answer, *([seen] if seen else [])])
        hands._until_up()
    for clean in computer.cleanups:
        clean()
    return {**story, "said": said, "log": computer.log}


# --- the stories ---------------------------------------------------------------------------------

SHIFT, CTRL, ALT, LEFT = 0x10, 0x11, 0x12, 0x01


def window(id: int, title: str, area: tuple, program: int, kind: str, **more) -> dict:
    return dict(id=id, title=title, area=list(area), program=program, kind=kind) | more


PAGE = window(1, "Page", (0, 0, 300, 200), 1, "Chrome_WidgetWin_1")
LETTER = window(2, "Letter", (0, 0, 640, 360), 2, "OpusApp")
OLD = window(3, "Old app", (300, 0, 640, 200), 3, "Custom")  # it draws everything itself
NOTES = window(4, "Notes", (0, 200, 300, 360), 4, "Qt6112QWindowIcon")
EDITOR = window(5, "Editor", (0, 200, 300, 360), 5, "Notepad", inside="Edit")
BESIDE = LETTER | dict(area=[0, 200, 640, 360])  # so that nothing covers the old app
BAR = window(99, "Lightsuit", (200, 0, 440, 60), 9, "QtLightsuitBar", look="menu")
MENU = window(11, "", (20, 20, 120, 90), 1, "Chrome_WidgetWin_2", owner=1, look="menu")

WAY = [[40, 30, 0.0], [60, 30, 0.017], [60, 50, 0.017]]
LONG = [[40, 30, 0.0], *([40 + i, 30, 0.01] for i in range(1, 40))]


def story(name: str, *do: list, **more) -> dict:
    return dict(
        name=name, windows=[LETTER, PAGE, OLD], front=2, keyboard={}, held=[], pointer=[5, 5], notices=5, home=[],
        used=[[2, -0.2]], typed=-99.0, press="", ticks="", fills=False, meanwhile=[],
    ) | more | dict(do=list(do))  # fmt: skip


away = dict(used=[[2, -60.0]])  # they have not touched anything for a minute
aside = dict(windows=[BESIDE, PAGE, OLD])
busy = dict(typed=-0.1)
CLICK, CLICK_OLD = ["click", 1, 40, 30, "left", 1], ["click", 3, 400, 50, "left", 1]

STORIES = [
    # clicks as messages
    story("a click in a covered page", CLICK),
    story("a double click", ["click", 1, 40, 30, "left", 2]),
    story("three clicks", ["click", 1, 40, 30, "left", 3]),
    story("the right button", ["click", 1, 40, 30, "right", 1]),
    story("the wheel button", ["click", 1, 40, 30, "middle", 1]),
    story("a click beside the inside of a window", ["click", 1, 299, 199, "left", 1], ["click", 1, 300, 30, "left", 1]),
    story("a click in an open menu", CLICK, windows=[MENU, LETTER, PAGE, OLD]),
    story("the person holds shift for a game", CLICK, held=[SHIFT]),
    story("and lets go of it meanwhile", CLICK, held=[SHIFT, ALT], meanwhile=[[0.02, "holds", ALT]]),
    story("they hold it in a window of the same app", CLICK, CLICK, windows=[LETTER | dict(program=1), PAGE, OLD],
          held=[SHIFT], meanwhile=[[0.2, "holds"]]),
    story("only for an instant", CLICK, windows=[LETTER | dict(program=1), PAGE, OLD], held=[CTRL], meanwhile=[[0.1, "holds"]]),
    story("and they never let go", CLICK, windows=[LETTER | dict(program=1), PAGE, OLD], held=[SHIFT]),
    story("they stop it while it waits", CLICK, windows=[LETTER | dict(program=1), PAGE, OLD], held=[SHIFT], meanwhile=[[0.05, "stops"]]),
    story("the app is busy for a while", CLICK, held=[SHIFT], meanwhile=[[0.0, "is_busy", 3.2]]),
    story("the app hangs", CLICK, held=[SHIFT], meanwhile=[[0.0, "is_busy", 60.0]]),
    story("Lightsuit's own bar", ["click", 99, 300, 30, "left", 1], ["write", 99, "x"], ["press", 99, ["enter"]],
          ["scroll", 99, 300, 30, "down", 1], ["drag", 1, 40, 30, 99, 300, 30], ["go", 99, 300, 30], ["hold", 99, ["a"]],
          ["draw", 99, WAY], windows=[BAR, LETTER, PAGE, OLD]),
    # through controls
    story("a button in an app of Windows", CLICK_OLD, press="button"),
    story("twice", ["click", 3, 400, 50, "left", 2], press="item"),
    story("the right button needs the mouse", ["click", 3, 400, 50, "right", 1], press="button", **aside),
    # with the real mouse
    story("a real click beside their window", CLICK_OLD, **aside),
    story("a real double click", ["click", 3, 400, 50, "left", 2], **aside),
    story("they have been away for a minute", CLICK_OLD, **(aside | away)),
    story("they have just typed", CLICK_OLD, **(aside | busy)),
    story("they typed a moment ago", CLICK_OLD, **(aside | dict(typed=-0.7))),
    story("they hold a mouse button", CLICK_OLD, held=[LEFT], **aside),
    story("their window covers it while they work", CLICK_OLD),
    story("and while they are away", CLICK_OLD, **away),
    story("while they watch a film", CLICK_OLD, notices=2, **away),
    story("the film is the app of the AI", CLICK_OLD, notices=2, home=[2], **away),
    story("they have asked the AI in that app", CLICK_OLD, home=[2], used=[[2, -5.0]]),
    story("and still type there", CLICK_OLD, home=[2], used=[[2, -1.0]]),
    story("the window moves away", CLICK_OLD, meanwhile=[[0.1, "moves", 3, 310, 10, 650, 210]]),
    story("their window goes away in time", CLICK_OLD, meanwhile=[[0.2, "closes", 2]]),
    story("it is off the screen", ["click", 3, 645, 50, "left", 1], windows=[BESIDE, PAGE, OLD | dict(area=[300, 0, 700, 200])]),
    story("a box that the mouse cannot reach", CLICK_OLD, ticks="checkbox"),
    story("a box that it can", CLICK_OLD, ticks="checkbox", **aside),
    story("a box, and they are typing", CLICK_OLD, ticks="checkbox", **(aside | busy)),
    story("a box twice", ["click", 3, 400, 50, "left", 2], ticks="checkbox"),
    story("a box after a stop", CLICK_OLD, ticks="checkbox", meanwhile=[[0.05, "stops"]], **(aside | busy)),
    # typing
    story("text as messages", ["write", 1, "a\tb\r\nc\rd"], keyboard={1: 1}),
    story("text without a focus", ["write", 1, "Olá 🙂"]),
    story("while they hold ctrl", ["write", 1, "ab\nc"], ["press", 1, ["shift", "tab"]], held=[CTRL], keyboard={1: 1}),
    story("two windows of one program", ["write", 1, "a"], keyboard={1: 6}, windows=[LETTER, window(6, "Another page", (0, 0, 300, 200), 1, "Chrome_WidgetWin_1"), PAGE]),
    story("an open list has the focus", ["write", 1, "a"], keyboard={1: 11}, windows=[LETTER, MENU, PAGE]),
    story("a classic editor", ["write", 5, "a"], ["press", 5, ["enter"]], windows=[LETTER, EDITOR]),
    story("Tk only borrows the names", ["write", 5, "a"], windows=[LETTER, EDITOR | dict(kind="TkTopLevel")], **away),
    story("real typing", ["write", 3, "a\n🙂"], keyboard={3: 3}, **away),
    story("real typing while they work", ["write", 3, "a"], keyboard={3: 3}),
    story("and they are typing", ["write", 3, "a"], keyboard={3: 3}, meanwhile=[[t / 10, "types"] for t in range(0, 250, 5)], **busy),
    story("the window in front", ["write", 2, "a"]),
    story("a field is filled", CLICK_OLD, ["write", 3, "hello"], press="field", fills=True),
    story("a field that has to be typed into", CLICK_OLD, ["write", 3, "hello"], press="field", **(aside | away)),
    story("an emoji in a Qt app", ["write", 4, "ok"], ["write", 4, "ok 🙂"], keyboard={4: 4}, windows=[LETTER, NOTES]),
    story("no message overtakes it", ["write", 4, "Peter 🙂"], ["press", 4, ["tab"]], keyboard={4: 4}, windows=[LETTER, NOTES]),
    # keys
    story("one key", ["press", 1, ["left"]], keyboard={1: 1}),
    story("a key while the script goes on", ["tap", 1, ["left"]], ["wait", 0.01], ["tap", 1, ["up"]], keyboard={1: 1}),
    story("the same key twice", ["tap", 1, ["left"]], ["tap", 1, ["left"]], ["press", 1, ["left"]], keyboard={1: 1}),
    story("a shortcut", ["press", 1, ["ctrl", "s"]], ["press", 1, ["ctrl", "shift", "t"]], keyboard={1: 1}),
    story("a shortcut that has to be real", ["press", 1, ["alt", "f"]], keyboard={1: 1}),
    story("a shortcut of Windows", ["press", 1, ["win", "d"]], keyboard={1: 1}),
    story("and they are typing", ["press", 1, ["win", "d"]], keyboard={1: 1}, **busy),
    story("only shift", ["press", 1, ["shift"]], keyboard={1: 1}),
    story("keys that do not exist", ["press", 1, ["ctrl", "nonsense"]], ["hold", 1, ["it's"]], ["press", 1, []]),
    story("a game in front that takes only real keys", ["press", 3, ["left"]], ["tap", 3, ["left"]], keyboard={3: 3}, front=3),
    story("a shortcut there", ["press", 3, ["ctrl", "z"]], keyboard={3: 3}, front=3),
    story("a real key in a window behind", ["press", 3, ["f5"]], keyboard={3: 3}),
    # held keys
    story("two keys are held", ["hold", 1, ["left", "up"]], ["hold", 1, ["up", "right"]], ["hold", 1, []], keyboard={1: 1}),
    story("for some seconds", ["hold_for", 1, ["right"], 0.7], keyboard={1: 1}),
    story("until they stop it", ["hold_for", 1, ["right"], 9], keyboard={1: 1}, meanwhile=[[0.6, "stops"]]),
    story("while they hold shift", ["hold_for", 1, ["w"], 0.6], keyboard={1: 1}, held=[SHIFT]),
    story("a real key is held", ["hold_for", 3, ["left"], 0.6], keyboard={3: 3}, front=3),
    story("and they turn away", ["hold_for", 3, ["left"], 0.6], keyboard={3: 3}, front=3, meanwhile=[[0.2, "raises", 2]]),
    story("a real key in a window that is not in front", ["hold", 3, ["left"]], keyboard={3: 3}),
    story("running and jumping", ["hold", 1, ["left"]], ["tap", 1, ["space"]], ["hold", 1, ["left"]], ["tap", 1, ["left"]],
          ["hold", 1, []], keyboard={1: 1}),
    story("a press that becomes longer", ["tap", 1, ["left"]], ["hold", 1, ["left"]], ["hold", 1, []], keyboard={1: 1}),
    # lines
    story("a line in a covered page", ["draw", 1, WAY]),
    story("a line while they hold ctrl", ["draw", 1, WAY], held=[CTRL]),
    story("the button stays down", ["hold_button", 1, 40, 30, 0.1]),
    story("a line that picks something up", ["draw", 1, LONG], meanwhile=[[0.2, "carries", 8]],
          windows=[LETTER, PAGE, window(8, "", (0, 0, 1, 1), 1, "CLIPBRDWNDCLASS")]),
    story("only at its end", ["draw", 1, WAY], meanwhile=[[0.07, "carries", 8]],
          windows=[LETTER, PAGE, window(8, "", (0, 0, 1, 1), 1, "CLIPBRDWNDCLASS")]),
    story("their mouse crosses it", ["draw", 1, LONG], front=1, windows=[PAGE, LETTER], meanwhile=[[0.6, "points", 6, 6]]),
    story("their mouse moves somewhere else", ["draw", 1, LONG], meanwhile=[[0.3, "points", 6, 6]]),
    story("their mouse moves there before it begins", ["draw", 1, WAY], ["draw", 1, WAY], front=1, windows=[PAGE, LETTER],
          meanwhile=[[t / 20, "points", t, t] for t in range(12)]),
    story("they stop a line", ["draw", 1, LONG], meanwhile=[[0.3, "stops"]]),
    story("a real line", ["draw", 3, [[400, 50, 0.0], [450, 50, 0.017], [500, 80, 0.017]]], **aside),
    story("and they move the mouse", ["draw", 3, [[400, 50, 0.0], [450, 50, 0.1], [500, 80, 0.1], [510, 90, 0.1]]],
          meanwhile=[[0.65, "points", 5, 5]], **aside),
    story("a real line in a window behind", ["draw", 3, [[400, 50, 0.0], [450, 50, 0.017]]]),
    # the wheel, the mouse, and carrying something
    story("the wheel", ["scroll", 1, 40, 30, "down", 3], ["scroll", 1, 40, 30, "up", 1], ["scroll", 1, 40, 30, "right", 2],
          ["scroll", 1, 40, 30, "left", 2], held=[CTRL]),
    story("a real wheel", ["scroll", 3, 400, 50, "down", 3], ["scroll", 3, 400, 50, "left", 99], **aside),
    story("the mouse of the AI", ["go", 1, 40, 30], ["go", 3, 400, 50]),
    story("something is carried", ["drag", 3, 400, 50, 3, 500, 80], **aside),
    story("something is carried while they move the mouse", ["drag", 3, 400, 50, 3, 500, 80], ["drag", 3, 400, 50, 3, 500, 80],
          meanwhile=[[t / 20, "points", t, t] for t in range(14)], **aside),
    story("it is their turn", ["wait_turn", 2], ["wait_turn", 1]),
    story("and they go on", ["wait_turn", 2], used=[[2, -0.1]], meanwhile=[[t / 2, "uses", 2] for t in range(60)]),
    story("nothing is held where nobody answers", ["is_their_turn", 1], ["is_their_turn", 2], ["must_wait"], ["busy_elsewhere", 1],
          ["busy_elsewhere", 2], ["busy_elsewhere", 0], held=[LEFT]),
]  # fmt: skip


# --- ways, names of keys, and kinds of windows -------------------------------------------------

POINTS = [
    [(0, 0), (90, 0), (90, 90), (0, 90), (0, 0)], [(10, 10), (10, 10)], [(5.5, 6.5), (100.5, 33.3)], [(0, 0), (1, 1)],
    [(-40, 7), (300, -90), (12, 400)], [(3, 4)], [(100 * math.cos(a), 100 * math.sin(a)) for a in (i * math.pi / 4 for i in range(9))],
    [(0.5, 1.5), (2.5, 3.5), (0.5, 1.5)],
]  # fmt: skip
KEYS = [
    *F.VK_MAP, *"abcxyzABZ0189", " Ctrl ", "ENTER", "F12", "f13", "f0", "f01", "", " ", "ab", "nonsense", "it's", "enter return", "ARROWLEFT",
]  # fmt: skip
CLASSES = """
Chrome_WidgetWin_1 Chrome_RenderWidgetHostHWND MozillaWindowClass Qt6112QWindowIcon Qt5152QWindowIcon QtLightsuitBar Qt
WindowsForms10.EDIT.app.0.141b42a_r8_ad1 WindowsForms10 RichEdit20W RICHEDIT50W RichEditD2DPT richedit Scintilla scintilla #32770 #32768
Button Edit EDIT Static ListBox ComboBox ComboLBox Buttons MyEdit EditControl SysListView32 SysTreeView32 Sys32 SysListView SysTabControl32a
msctls_progress32 msctls_ msctls_trackbar32 ToolbarWindow32 ToolbarWindow320 TkTopLevel TkChild Notepad OpusApp CabinetWClass Custom
HwndWrapper[App;;a] Windows.UI.Core.CoreWindow ApplicationFrameWindow SunAwtFrame SDL_app UnityWndClass
""".split()


def key(name: str) -> int | None:
    with patch.object(ctypes, "windll", MagicMock(**{"user32.VkKeyScanW.return_value": -1})):
        return F._resolve_vk(name)


if __name__ == "__main__":
    write("stories.json", [play(one) for one in STORIES])
    write("ways.json", [dict(points=p, curve=c, way=H.way_along(p, c)) for p in POINTS for c in (False, True)])
    write("keys.json", {name: key(name) for name in KEYS})
    write("classes.json", {
        name: [bool(H._TAKES_MESSAGES.match(name)), bool(H._ONE_PIECE.match(name)), bool(H._EDITOR.search(name))] for name in CLASSES
    })  # fmt: skip
