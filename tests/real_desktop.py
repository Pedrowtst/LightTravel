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
import os
import sys
import tempfile
import time
import winreg
from pathlib import Path

import bench_clicks as B  # it also chooses a pipe of its own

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
    trial.do("explorer closed", {"do": "press", "keys": "escape"}, {"do": "press", "keys": "alt+f4"})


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


def opened(trial: Trial) -> str:
    """Until the page is there, and until its browser is done with its own first start."""
    end = time.monotonic() + 40
    while "of “Grid test" not in (said := trial.app.call("look", window="Grid test")):
        if time.monotonic() > end:
            return said
        time.sleep(0.5)
    window = next(w for w in open_windows() if title_of(w).startswith("Grid test"))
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
                    report["clicks"] >= 2 * seconds and not report["missed"], said)  # fmt: skip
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
                *((name, part, name) for name in filter(installed, BROWSERS) for part in (first_start, grid, form)),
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
