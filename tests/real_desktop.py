# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Works in real programs the way an AI app would: Notepad, Settings, Explorer and browsers.

    python tests/real_desktop.py folder-for-the-pictures [python | rust] [only these, such as Paint chrome.exe]

It starts the connector of that version, which starts everything else, and it asks both the same. This opens windows, clicks and types, so it only runs on a test machine, where CI is set. There
it runs with every change. It needs no model and no key: the steps are written down here, and
the grid test is played by its colour.
"""

import base64
import contextlib
import ctypes
import json
import math
import os
import queue
import subprocess
import sys
import tempfile
import threading
import time
import winreg
from collections.abc import Callable
from pathlib import Path
from typing import Any

import bench_clicks as B  # it also chooses a pipe of its own
import numpy as np

from lightsuit import about, host  # noqa: E402
from lightsuit.config import Settings  # noqa: E402
from lightsuit.fast_input import ensure_dpi_aware, pointer  # noqa: E402
from lightsuit.overlay import ScreenOverlay  # noqa: E402
from lightsuit.place import DATA  # noqa: E402
from lightsuit.uia import Reader  # noqa: E402
from lightsuit.win_control import (  # noqa: E402
    class_of,
    frame_of,
    front_window,
    is_ours,
    open_windows,
    raise_window,
    title_of,
    top_windows,
)

BROWSERS = "chrome.exe", "msedge.exe", "firefox.exe"
BUSY_S = 10.5  # so long after somebody has clicked or typed, Lightsuit works behind their windows
FORM = b"""<!doctype html><meta charset="utf-8"><title>Grid test</title>
<body style="font: 22px system-ui; margin: 60px">
<p><label>Your name <input id="name" style="font: inherit"></label></p>
<p><label>Your city <input id="city" style="font: inherit"></label></p>
<p><button id="send" style="font: inherit">Send it</button></p>
<p id="end"></p>
<script>
send.onclick = () => {
  end.textContent = "Thank you!";
  fetch("/", { method: "POST", body: JSON.stringify([name_(), city.value]) });
};
const name_ = () => document.getElementById("name").value;
</script>"""

# A page to draw on, to roll a ball with held keys, and to carry a card into a box. It writes down what it noticed.
PLAYGROUND = b"""<!doctype html><meta charset="utf-8"><title>Grid test playground</title>
<style>
  body { font: 20px system-ui; margin: 20px; user-select: none }
  canvas { border: 4px solid #7048e8; display: block; margin: 12px 0 }
  #road { position: relative; width: 600px; height: 60px; background: #eee }
  #road i { position: absolute; width: 24px }
  #ball { height: 24px; border-radius: 12px; background: #e03131; top: 10px; left: 20px }
  #goal { height: 10px; background: #2f9e44; top: 44px; left: 431px }
  #card, #box { display: inline-block; padding: 14px 22px }
  #card { background: #f2c14e }
  #box { margin-left: 200px; border: 2px dashed #888 }
</style>
<div>Drawing area</div>
<canvas id="paper" width="600" height="320"></canvas>
<div id="road"><i id="ball"></i><i id="goal"></i></div>
<p><span id="card" draggable="true">Yellow card</span><span id="box">Put it here</span></p>
<p><button id="done" style="font: inherit">I am done</button> <span id="end"></span></p>
<p><input id="words" aria-label="Some words" style="font: inherit"></p>
<script>
if (location.search === "?mail") document.title = "Mail";
const log = { lines: [], keys: [], carried: 0, dropped: 0, noticed: [] }, pen = paper.getContext("2d"), down = {};
let line = null, x = 20;
const at = e => [Math.round(e.offsetX), Math.round(e.offsetY)];
const note = what => log.noticed.push([Date.now() / 1000, `the page: ${what}`]);
onfocus = () => note("has the keyboard");
onblur = () => { note("has lost the keyboard"); for (const key in down) delete down[key] };  // as in most games
document.onvisibilitychange = () => note(document.visibilityState);
paper.onpointerdown = e => { log.lines.push(line = [at(e)]); pen.beginPath(); pen.moveTo(...at(e)) };
paper.onpointermove = e => {
  if (!(e.buttons & 1)) return line = null;
  for (const c of line ? e.getCoalescedEvents() : []) { line.push(at(c)); pen.lineTo(...at(c)); pen.stroke() }
};
paper.onpointerup = () => line = null;
onkeydown = e => {
  if (e.repeat) return down[e.key] && down[e.key].again++;
  log.keys.push(down[e.key] = { key: e.key, again: 0, from: performance.now(), seconds: 0 });
  note(`${e.key} goes down, the ball is at ${x}`);
};
onkeyup = e => {
  note(`${e.key} comes up, the ball is at ${x}`);
  if (!down[e.key]) return;
  down[e.key].seconds = (performance.now() - down[e.key].from) / 1000;
  delete down[e.key];
};
requestAnimationFrame(function roll() {
  x = Math.max(0, Math.min(576, x + 2 * (!!down.ArrowRight - !!down.ArrowLeft)));
  ball.style.left = x + "px";
  requestAnimationFrame(roll);
});
card.ondragstart = e => { log.carried++; e.dataTransfer.setData("text", "card") };
box.ondragover = e => e.preventDefault();
box.ondrop = e => { e.preventDefault(); log.dropped++; box.textContent = "It is here" };
done.onclick = () => {
  end.textContent = "Thank you!";
  fetch("/", { method: "POST", body: JSON.stringify({ ...log, ball: x, words: words.value }) });
};
</script>"""
ROLL = """
# Rolls the red ball to the green mark
def away():
    ball, goal = things("#e03131", least=100), things("#2f9e44", least=100)
    return goal[0].x - ball[0].x if ball and goal else 0
while look():
    if abs(away()) > 60:
        hold("right" if away() > 0 else "left")
        continue
    release()
    settle()
    if abs(away()) < 4:
        stop("it is there")
    press("right" if away() > 0 else "left")
"""


class Witness(threading.Thread):
    """Writes down which window is in front from when on, and what else happens. It explains what went wrong."""

    def __init__(self) -> None:
        super().__init__(name="the witness", daemon=True)
        self.noticed: list[tuple[float, str]] = []

    def run(self) -> None:
        before = -1
        while True:
            if (front := front_window()) != before:
                before = front
                name = title_of(front) or class_of(front) or "nothing"
                self.note(f"in front: {name}{' (Lightsuit itself)' * is_ours(front)}")
            time.sleep(0.005)

    def note(self, what: str) -> None:
        self.noticed.append((time.time(), what))

    def tell(self, since: float) -> None:
        print("       What happened, with the seconds since this part began:")
        for at, what in sorted(self.noticed):
            if at >= since:
                print(f"       {at - since:7.2f}  {what}")


class Trial:
    def __init__(self, folder: Path, connector: list[str]) -> None:
        self.folder, self.app, self.failed, self.witness = folder, B.App(*connector), [], Witness()
        self.witness.start()
        folder.mkdir(parents=True, exist_ok=True)

    def do(self, name: str, *steps: dict) -> str:
        """Some steps in one call, as an AI sends them. Keeps the picture that it gets back."""
        said = self.app.call("act", steps=list(steps))
        self.keep(name)
        return said

    def keep(self, name: str) -> None:
        if self.app.picture:
            file = self.folder / f"{name}.jpg"
            file.write_bytes(base64.b64decode(self.app.picture))

    def check(self, what: str, true: object, said: str = "") -> None:
        print(f"  {'yes' if true else 'NO '}  {what}", flush=True)
        if not true:
            self.failed.append(what)
            print("       It said: " + said[:1500].replace("\n", "\n       "), flush=True)


def the_bar(trial: Trial, program: str = "") -> None:
    """A click on the bar leaves the keyboard where it is. Only its field takes it, and gives it back."""
    os.environ["LIGHTSUIT_BAR"] = program
    said: queue.Queue = queue.Queue()
    bar = ScreenOverlay(True, on_event=said.put, assistant=True, calm=True)
    ask = lambda id: bar.drive("Claude", "review", ["A plan"], 0, "Let Claude act on its own?", "Only in Notepad.", id)  # noqa: E731

    def heard(kind: str) -> dict:
        """What the bar says next about that. Then everything has a moment to come to rest."""
        while (event := said.get(timeout=20))["event"] != kind:
            pass
        time.sleep(0.4)
        return event

    in_front = lambda: f"in front: {title_of(front_window()) or 'nothing'}"  # noqa: E731
    subprocess.Popen(["notepad.exe"])
    letter = wait_until(lambda: "Notepad" in title_of(front_window()) and front_window())
    bar.start()
    try:
        ask("1")
        answer = heard("drive_answer")["answer"]
        trial.check("the bar: a click on Allow leaves the keyboard where it is",
                    answer == "always" and front_window() == letter, f"{answer}, {in_front()}")  # fmt: skip
        bar.drive()
        time.sleep(1)
        reader = Reader()
        field = wait_until(lambda: next(
            (c for w in top_windows() if is_ours(w) for c in reader.controls(w) if c.kind == "field"), None
        ))  # fmt: skip
        trial.person.click((field.left + field.right) // 2, (field.top + field.bottom) // 2)
        time.sleep(0.5)
        trial.check("the bar: a click into its field takes the keyboard", is_ours(front_window()), in_front())
        trial.person.press(0x48, 0x49, 0x0D)  # h, i, Enter
        text = heard("user_text")["text"]
        trial.check("the bar: what the person writes there arrives, and the keyboard goes back",
                    text == "hi" and front_window() == letter, f"{text}, {in_front()}")  # fmt: skip
        trial.person.away = True
        ask("2")
        time.sleep(1)
        bar.focus()
        time.sleep(0.5)
        there = is_ours(front_window())
        trial.person.press(0x1B)
        answer = heard("drive_answer")["answer"]
        trial.check("the bar: it can be used with the keyboard alone, which goes back as well",
                    there and answer == "deny" and front_window() == letter, f"{there}, {answer}, {in_front()}")  # fmt: skip
    except (queue.Empty, TimeoutError) as trouble:
        trial.check("the bar: it answers", False, f"{trouble!r}, {in_front()}")
    finally:
        trial.person.away = False
        bar.stop()
        ctypes.windll.user32.PostMessageW(letter, 0x10, 0, 0)
        time.sleep(BUSY_S)


def wait_until(there: Callable, seconds: float = 20) -> Any:
    end = time.monotonic() + seconds
    while not (found := there()):
        if time.monotonic() > end:
            raise TimeoutError
        time.sleep(0.1)
    return found


def notepad(trial: Trial, folder: Path) -> None:
    file = folder / "shopping list.txt"
    said = trial.do("notepad", {"do": "open", "target": "notepad"}, {"do": "type", "text": "Bread\nMilk"})
    trial.check("it opens Notepad and types", "Notepad" in said and "1. Done" in said, said)
    said = trial.do("save as", {"do": "press", "keys": "ctrl+s"}, {"do": "wait_for", "text": "File name"})
    trial.check("it sees the dialog that opens", "of “Save" in said and "Cancel" in said, said)
    said = trial.do("saved", {"do": "type", "text": str(file)}, {"do": "press", "keys": "enter"})
    text = file.read_text(encoding="utf-8-sig") if file.exists() else ""
    trial.check("the file is there with both lines", text.split() == ["Bread", "Milk"], said + repr(text))
    trial.check("it is back in the main window", "of “shopping list" in said, said)
    said = trial.do("menu", {"do": "click", "target": "File"}, {"do": "wait_for", "text": "Print"})
    trial.check("it sees the menu that it opened", "Print" in said, said)
    trial.do("menu closed", {"do": "press", "keys": "escape"}, {"do": "press", "keys": "alt+f4"})


def settings_app(trial: Trial) -> None:
    said, end = trial.do("settings", {"do": "open", "target": "settings"}), time.monotonic() + 60
    while "Personalization" not in said and time.monotonic() < end:  # its first start takes long
        said = trial.do("settings", {"do": "wait_for", "text": "Personalization"})
    trial.check("it opens Settings and reads it", "of “Settings" in said and "Accessibility" in said, said)
    said = trial.do("settings turned", {"do": "click", "target": "Personalization"}, {"do": "wait_for", "text": "Colors"})
    trial.check("it turns to another page", "Colors" in said, said)
    trial.do("settings closed", {"do": "press", "keys": "alt+f4"})


def explorer(trial: Trial, folder: Path) -> None:
    said = trial.do("explorer", {"do": "open", "target": str(folder)}, {"do": "wait_for", "text": "shopping list"})
    trial.check("it opens a folder and reads it", "shopping list" in said, said)
    said = trial.do("explorer menu", {"do": "right_click", "target": "shopping list"}, {"do": "wait_for", "text": "Properties"})
    trial.check("it sees the menu of the right mouse button", "Properties" in said, said)
    trial.do("menu gone", {"do": "press", "keys": "escape"})
    other = folder / "Second place"
    other.mkdir()
    said = trial.do(
        "explorer tabs", {"do": "press", "keys": "ctrl+t"}, {"do": "wait", "seconds": 2}, {"do": "press", "keys": "alt+d"},
        {"do": "type", "text": str(other)}, {"do": "press", "keys": "enter"}, {"do": "wait", "seconds": 2},
    )  # fmt: skip
    if "of “Second place" in said:  # this Explorer has tabs
        said = trial.do("explorer turned", {"do": "focus", "target": folder.name})
        trial.check("it turns to another tab of Explorer", f"of “{folder.name}" in said, said)
    trial.do("explorer closed", {"do": "press", "keys": "alt+f4"})


def paint(trial: Trial) -> None:
    said = trial.do("paint", {"do": "open", "target": "paint"}, {"do": "wait", "seconds": 3})
    if "of “Untitled - Paint" not in said:
        return print("       This computer has no Paint: " + said[:200].replace("\n", " "))
    before = trial.app.picture
    height, width = B.pixels_of(before).shape[:2]
    house = [(0.3, 0.75), (0.3, 0.5), (0.4, 0.35), (0.5, 0.5), (0.5, 0.75), (0.3, 0.75)]
    said = trial.do("paint house", {"do": "drag", "path": [[round(x * width), round(y * height)] for x, y in house]})
    changed = (abs(B.pixels_of(trial.app.picture) - B.pixels_of(before)) > 60).any(axis=2)
    inside = changed[int(0.34 * height) : int(0.77 * height), int(0.29 * width) : int(0.51 * width)].sum()
    trial.check("it draws a house in Paint", inside > 1.2 * width * 0.6, f"{inside} pixels of {width}x{height}\n{said}")
    trial.do("paint closed", {"do": "press", "keys": "alt+f4"}, {"do": "wait", "seconds": 1})
    trial.do("paint gone", {"do": "click", "target": "Don't save"})


def installed(name: str) -> str:
    with contextlib.suppress(OSError):
        paths = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths"
        return winreg.QueryValue(winreg.HKEY_LOCAL_MACHINE, rf"{paths}\{name}")
    return ""


def first_start(trial: Trial, name: str) -> None:
    """Browsers ask Windows and their person for things once, and here nobody would answer."""
    page = B.Page(1, False, installed(name))
    opened(trial)
    time.sleep(8)
    page.close()


def opened(trial: Trial, title: str = "Grid test") -> str:
    """Until the page is there, and until its browser is done with its own first start."""
    end = time.monotonic() + 40
    while f"of “{title}" not in (said := trial.app.call("look", window=title)):
        if time.monotonic() > end:
            return said
        time.sleep(0.5)
    window = next(w for w in open_windows() if title_of(w).startswith(title))
    quiet = time.monotonic()
    while time.monotonic() - quiet < 3 and time.monotonic() < end:
        began = time.monotonic()
        ctypes.windll.user32.SendMessageTimeoutW(window, 0, 0, 0, 0, 10_000, None)
        if time.monotonic() - began > 0.1:
            quiet = time.monotonic()
        time.sleep(0.02)
    return said


def grid(trial: Trial, name: str, seconds: float = 10) -> None:
    page = B.Page(seconds, False, installed(name))
    app = trial.app
    try:
        said = opened(trial)
        app.call("act", steps=[{"do": "wait_for", "text": "Start"}])
        trial.keep(f"grid {name}")
        area = B.grid_in(app.picture)
        said = app.call("react", when={"color": "#00d5f5"}, area=area, seconds=seconds + 2, times=2000)
        report = page.reports.get(timeout=15)
        trial.keep(f"grid {name} afterwards")
        log = report.pop("log")
        print("      ", report)
        waits = sorted(((wait, at) for at, _, wait in log if wait), reverse=True)[:4]
        print("       longest waits:", ", ".join(f"{wait:.0f} ms at {at / 1000:.1f} s" for wait, at in waits))
        for n, (at, square, wait) in enumerate(log):
            if wait is None:
                last, lit = ([entry[1] for entry in part if entry[2]][:1] for part in (log[n::-1], log[n:]))
                print(f"       beside at {at / 1000:.1f} s: square {square}. Before it {last} was hit, after it {lit}.")
        trial.check(f"{name}: many hits, and none missed",
                    report["clicks"] > seconds and not report["missed"], said)  # fmt: skip
    except (SystemExit, Exception) as trouble:
        trial.check(f"{name}: the test runs", False, f"{type(trouble).__name__}: {trouble}\n{said}")
    finally:
        page.close()


def form(trial: Trial, name: str) -> None:
    """Fills in a page: clicks into fields, types, changes its mind, and presses the button."""
    page = B.Page(1, False, installed(name), FORM)
    try:
        said = opened(trial)
        said = trial.do(
            f"form {name}",
            {"do": "wait_for", "text": "Your city"},
            {"do": "click", "target": "Your name"},
            {"do": "type", "text": "Peter Müller 🚀"},
            {"do": "press", "keys": "tab"},
            {"do": "type", "text": "Londn"},
            {"do": "press", "keys": "ctrl+a"},
            {"do": "type", "text": "Lisbon"},
            {"do": "click", "target": "Send it"},
            {"do": "wait_for", "text": "Thank you!"},
        )
        got = page.reports.get(timeout=10)
        trial.check(f"{name}: a form is filled in and sent", got == ["Peter Müller 🚀", "Lisbon"], f"{got}\n{said}")
    except (SystemExit, Exception) as trouble:
        trial.check(f"{name}: the form is sent", False, f"{type(trouble).__name__}: {trouble}\n{said}")
    finally:
        page.close()


def playground(trial: Trial, name: str) -> None:
    """Finds a page in a hidden tab, draws in it, holds keys, lets a program play, and carries a card."""
    page = B.Page(1, False, installed(name), PLAYGROUND, "play", tabs=("mail",))
    log = {}
    try:
        said = opened(trial, "Mail")
        said = trial.do(f"tab {name}", {"do": "focus", "target": "Grid test playground"}, {"do": "wait_for", "text": "I am done"})
        trial.check(f"{name}: it finds the page in a hidden tab", "of “Grid test playground" in said, said)
        frame = (abs(B.pixels_of(trial.app.picture) - (0x70, 0x48, 0xE8)) < 40).all(axis=2)
        down, across = np.flatnonzero(frame.sum(axis=1) > 250), np.flatnonzero(frame.sum(axis=0) > 120)
        left, top, scale = across[0], down[0], (across[-1] + 1 - across[0]) / 608
        place = lambda x, y: [round(left + (4 + x) * scale), round(top + (4 + y) * scale)]  # noqa: E731
        house = [(60, 280), (60, 150), (150, 60), (240, 150), (240, 280), (60, 280)]
        circle = [(430 + 100 * math.cos(a), 170 + 100 * math.sin(a)) for a in (i * math.pi / 4 for i in range(9))]
        said = trial.do(
            f"drawing {name}",
            {"do": "drag", "path": [place(*p) for p in house]},
            {"do": "drag", "path": [place(*p) for p in circle], "curve": True},
            {"do": "press", "keys": "left", "seconds": 1},
        )  # fmt: skip
        trial.witness.note("a program shall roll the ball")
        said += trial.app.call("react", program=ROLL, seconds=45)  # it stops by itself, and the page may be slow
        trial.witness.note("it has ended")
        trial.keep(f"ball {name}")
        away = trial.do(f"card held {name}", {"do": "drag", "path": [place(60, 440), place(400, 440)]})
        kept = trial.do(f"card carried {name}", {"do": "drag", "target": "Yellow card", "to": "Put it here"})
        kept += trial.do(f"playground {name}", {"do": "click", "target": "I am done"}, {"do": "wait_for", "text": "Thank you!"})
        log = page.reports.get(timeout=10)
        lines, keys = log["lines"], log["keys"]
        near = [min(math.dist(corner, spot) for spot in lines[0]) for corner in house] if lines else [999]
        trial.check(f"{name}: it draws a line through all its places", len(lines) == 2 and max(near) < 3,
                    f"{len(lines)} lines, {near}\n{said}")  # fmt: skip
        far = [math.dist((430, 170), spot) for spot in lines[1]] if len(lines) > 1 else [0]
        trial.check(f"{name}: and a round one", 97 < min(far) and max(far) < 103, f"{min(far)} to {max(far)}")
        held = keys[0] if keys else {}
        trial.check(f"{name}: a key stays down for a second and repeats",
                    held.get("key") == "ArrowLeft" and 0.9 < held["seconds"] < 1.5 and held["again"] > 8, str(keys[:3]))
        trial.check(f"{name}: a program rolls the ball to its mark", abs(log["ball"] - 431) <= 6, f"{log['ball']}\n{said}")
        # The first time was by messages, and then it has to put it back. A slow browser begins only when the line has
        # ended already, so nobody notices. Windows ends that at once and drops nothing: tried 540 times.
        noticed = "picked something up" in away
        trial.check(f"{name}: messages carry nothing away", log["dropped"] == 1 and 1 + noticed <= log["carried"] <= 2,
                    f"dropped {log['dropped']}, carried {log['carried']}\n{away}")  # fmt: skip
        trial.check(f"{name}: a card is carried into its box", log["dropped"] > 0, kept)
    except (SystemExit, Exception) as trouble:
        trial.check(f"{name}: the playground works", False, f"{type(trouble).__name__}: {trouble}\n{said}")
    finally:
        page.close()
        trial.witness.noticed += map(tuple, log.get("noticed", []))


def behind(trial: Trial, name: str) -> None:
    """The person turns to their letter while the AI is at work in a page. Nothing that it types or holds down gets lost."""
    page = B.Page(1, False, installed(name), PLAYGROUND, "play", tabs=("front",))
    log, letter, user32 = {}, 0, ctypes.windll.user32
    try:
        said = opened(trial, "Grid test playground")
        window = next(w for w in open_windows() if title_of(w).startswith("Grid test playground"))
        subprocess.Popen(["notepad.exe"])
        letter = wait_until(lambda: "Notepad" in title_of(front_window()) and front_window())
        user32.MoveWindow(letter, 900, 60, 700, 700, True)  # beside the page

        def turn_away() -> None:
            left, top, right, bottom = frame_of(letter)
            trial.witness.note("the person clicks into their letter")
            trial.person.click((left + right) // 2, (top + bottom) // 2)

        raise_window(window)
        for _ in range(5):  # a browser tells what is in a page only some seconds after it was asked for the first time
            if "1. Done" in (said := trial.do(f"field {name}", {"do": "click", "target": "Some words"})):
                break
        turn_away()
        said += trial.do(f"behind {name}", {"do": "type", "text": "Bread"}, {"do": "press", "keys": "right", "seconds": 1})
        stays = front_window() == letter
        raise_window(window)
        turning = threading.Timer(1.5, turn_away)
        turning.start()
        trial.witness.note("a key shall stay down for four seconds")
        said += trial.do(f"turned away {name}", {"do": "press", "keys": "right", "seconds": 4})
        turning.join()
        stays = stays and front_window() == letter
        trial.do(f"behind done {name}", {"do": "click", "target": "I am done"})
        log = page.reports.get(timeout=10)
        trial.check(f"{name}: it types on after the person has turned away", log["words"] == "Bread", f"{log['words']}\n{said}")
        keys = [key["seconds"] for key in log["keys"] if key["key"] == "ArrowRight"]
        trial.check(f"{name}: and holds down a key", bool(keys) and 0.8 < keys[0] < 1.6, f"{log['keys']}\n{said}")
        trial.check(f"{name}: also when they turn away in the middle of it", len(keys) > 1 and 1.8 < keys[-1] < 4.6,
                    f"{log['keys']}\n{said}")  # fmt: skip
        trial.check(f"{name}: and their window stays in front", stays, title_of(front_window()))
    except (SystemExit, Exception) as trouble:
        trial.check(f"{name}: it works behind another window", False, f"{type(trouble).__name__}: {trouble}\n{said}")
    finally:
        page.close()
        trial.witness.noticed += map(tuple, log.get("noticed", []))
        user32.PostMessageW(letter, 0x10, 0, 0)
        time.sleep(BUSY_S)


class Person(threading.Thread):
    """Sits at this computer and answers the bar with the real mouse. Lightsuit has no other way to be allowed anything,
    and nothing in it knows that this is a trial."""

    YES = "Allow for this task", "Allow"  # the first of them that is there

    def __init__(self, witness: Witness) -> None:
        super().__init__(name="the person", daemon=True)
        self.answers, self.seen, self.reader, self.witness = 0, 0.0, Reader(), witness
        self.away = False

    def run(self) -> None:
        while True:
            time.sleep(0.2)
            if not self.away:
                with contextlib.suppress(Exception):  # a bar that is just going away
                    self.look()

    @staticmethod
    def click(x: int, y: int) -> None:
        user32, before = ctypes.windll.user32, pointer()
        user32.SetCursorPos(x, y)
        for what in (0x2, 0x4):  # down and up, without Lightsuit's mark
            user32.mouse_event(what, 0, 0, 0, 0)
        time.sleep(0.5)  # nobody's hand is gone sooner, and Lightsuit looks at where it was
        user32.SetCursorPos(*before)

    @staticmethod
    def press(*keys: int) -> None:
        for key in keys:
            for up in (0, 2):
                ctypes.windll.user32.keybd_event(key, 0, up, 0)
                time.sleep(0.03)

    def look(self) -> None:
        there = {c.name: c for bar in top_windows() if is_ours(bar) for c in self.reader.controls(bar) if c.kind == "button"}
        button = next((there[name] for name in self.YES if name in there), None)
        if button is None:
            self.seen = 0.0
            return
        self.seen = self.seen or time.monotonic()
        if time.monotonic() - self.seen < 0.6:  # nobody reads faster, and the bar would not believe it
            return
        self.witness.note(f"the person clicks “{button.name}”")
        self.click((button.left + button.right) // 2, (button.top + button.bottom) // 2)
        self.answers, self.seen = self.answers + 1, 0.0


def connector(version: str) -> list[str]:
    """What an AI app starts. It starts the host by itself, as on any computer."""
    if version == "python":
        return [sys.executable, "-m", "lightsuit.mcp_server"]
    about = json.loads(subprocess.run(
        ["cargo", "metadata", "--no-deps", "--offline", "--format-version", "1"], capture_output=True, check=True,
        cwd=Path(__file__).parents[1],
    ).stdout)  # fmt: skip
    built = Path(about["target_directory"]) / "release"
    os.environ["LIGHTSUIT_HOST"] = f'"{built / "lightsuit.exe"}" host'
    return [str(built / "lightsuit-mcp.exe")]


def main(folder: Path, version: str, only: list[str]) -> int:
    print(about.setup(Settings.load()))
    print(f"The version in {version.capitalize()}.")
    trial, papers = Trial(folder, connector(version)), Path(tempfile.mkdtemp())
    person = trial.person = Person(trial.witness)
    person.start()
    began = time.monotonic()
    said = trial.app.call("look")
    trial.check("the bar comes, the person allows it, and the screen is there", "Notepad" in said or "window" in said.lower(), said[:300])
    print(f"From the first question of the AI to its first picture: {time.monotonic() - began:.1f} s, with {person.answers} answers")
    try:
        for name, part, *more in (
            ("The bar", the_bar), ("Notepad", notepad, papers), ("Settings", settings_app),
            ("Explorer", explorer, papers), ("Paint", paint),
            *((name, part, name) for name in filter(installed, BROWSERS)
              for part in (first_start, grid, form, playground, behind)),
        ):  # fmt: skip
            if only and name not in only:
                continue
            print(name, flush=True)
            began, failed = time.time(), len(trial.failed)
            try:
                part(trial, *more)
            except Exception as trouble:
                trial.check(f"{name}: the trial gets to its end", False, repr(trouble))
            if len(trial.failed) > failed:
                trial.witness.tell(began)
    finally:
        trial.app.close()
        host._ask_to_leave()
    for log in ("overlay.stderr.log", "host.log"):
        if (file := DATA / "logs" / log).exists():
            print(f"--- {log}\n" + file.read_text(encoding="utf-8", errors="replace")[-2500:])
    print("Everything worked." if not trial.failed else f"{len(trial.failed)} did not work: {'; '.join(trial.failed)}")
    return bool(trial.failed)


if __name__ == "__main__":
    if not os.environ.get("CI"):
        raise SystemExit("This opens windows, clicks and types, so it only runs on a test machine.")
    ensure_dpi_aware()
    sys.exit(main(Path(sys.argv[1]), *(sys.argv[2:3] or ["python"]), sys.argv[3:]))
