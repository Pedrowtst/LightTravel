# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Works in real programs the way an AI app would: Notepad, Settings, Explorer and browsers.

    python tests/real_desktop.py folder-for-the-pictures

This opens windows, clicks and types, so it only runs on a test machine, where CI is set. There
it runs with every change. It needs no model and no key: the steps are written down here, and
the grid test is played by its colour.
"""

import asyncio
import base64
import contextlib
import ctypes
import math
import os
import sys
import tempfile
import time
import winreg
from pathlib import Path

import bench_clicks as B  # it also chooses a pipe of its own
import numpy as np

from lightsuit import about  # noqa: E402
from lightsuit import desk as D  # noqa: E402
from lightsuit import host as H  # noqa: E402
from lightsuit.audit import AuditLog  # noqa: E402
from lightsuit.config import Settings  # noqa: E402
from lightsuit.fast_input import ensure_dpi_aware  # noqa: E402
from lightsuit.overlay import ScreenOverlay  # noqa: E402
from lightsuit.place import DATA  # noqa: E402
from lightsuit.screen import shared_screen  # noqa: E402
from lightsuit.win_control import open_windows, title_of  # noqa: E402

BROWSERS = "chrome.exe", "msedge.exe", "firefox.exe"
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
<script>
if (location.search === "?mail") document.title = "Mail";
const log = { lines: [], keys: [], carried: 0, dropped: 0 }, pen = paper.getContext("2d"), down = {};
let line = null, x = 20;
const at = e => [Math.round(e.offsetX), Math.round(e.offsetY)];
paper.onpointerdown = e => { log.lines.push(line = [at(e)]); pen.beginPath(); pen.moveTo(...at(e)) };
paper.onpointermove = e => {
  if (!(e.buttons & 1)) return line = null;
  for (const c of line ? e.getCoalescedEvents() : []) { line.push(at(c)); pen.lineTo(...at(c)); pen.stroke() }
};
paper.onpointerup = () => line = null;
onkeydown = e => {
  if (e.repeat) return down[e.key].again++;
  log.keys.push(down[e.key] = { key: e.key, again: 0, from: performance.now(), seconds: 0 });
};
onkeyup = e => { down[e.key].seconds = (performance.now() - down[e.key].from) / 1000; delete down[e.key] };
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
  fetch("/", { method: "POST", body: JSON.stringify({ ...log, ball: x }) });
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


class Trial:
    def __init__(self, folder: Path) -> None:
        self.folder, self.app, self.failed = folder, B.App(), []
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
        said += trial.app.call("react", program=ROLL, seconds=12)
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


async def main(folder: Path) -> int:
    settings, loop = Settings.load(), asyncio.get_running_loop()
    print(about.setup(settings))
    overlay = ScreenOverlay(True, loop=loop, assistant=False)
    await asyncio.to_thread(overlay.start, 30)
    print(f"The bar is there. The desktop is {overlay.screen_w} x {overlay.screen_h}.")
    desk = D.Desk(overlay, AuditLog(Path(tempfile.mkdtemp()) / "trial.sqlite3"), shared_screen(), None)
    overlay.set_event_handler(desk.on_event, loop)

    async def agreed(*_args, **_more):
        """Nobody is at this computer, and nothing on it is anybody's."""

    desk._ask = agreed
    H.Host(desk, loop, stay=True).open()

    def everything() -> list[str]:
        trial, papers = Trial(folder), Path(tempfile.mkdtemp())
        try:
            for name, part, *more in (
                ("Notepad", notepad, papers), ("Settings", settings_app), ("Explorer", explorer, papers),
                ("Paint", paint),
                *((name, part, name) for name in filter(installed, BROWSERS)
                  for part in (first_start, grid, form, playground)),
            ):  # fmt: skip
                print(name, flush=True)
                try:
                    part(trial, *more)
                except Exception as trouble:
                    trial.check(f"{name}: the trial gets to its end", False, repr(trouble))
        finally:
            trial.app.close()
        return trial.failed

    try:
        failed = await asyncio.to_thread(everything)
    finally:
        desk.watch.stop()
        overlay.stop()
    errors = DATA / "logs" / "overlay.stderr.log"
    print(errors.read_text(encoding="utf-8", errors="replace")[-2000:] if errors.exists() else "")
    print("Everything worked." if not failed else f"{len(failed)} did not work: {'; '.join(failed)}")
    return bool(failed)


if __name__ == "__main__":
    if not os.environ.get("CI"):
        raise SystemExit("This opens windows, clicks and types, so it only runs on a test machine.")
    ensure_dpi_aware()
    sys.exit(asyncio.run(main(Path(sys.argv[1]))))
