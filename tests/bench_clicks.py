# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""How many clicks a minute, the way another AI app would make them: through Lightsuit's connector.

    python tests/bench_clicks.py [python | rust] [--unseen] [look:60] [color:60] [one:30] [board:11]

look   the grid test of docs/grid.html, with the rules of the one that OpenAI shows for Skydive.
       The quick model sees a picture of every new square and says where it is.
color  the same page, with a reflex: Lightsuit is told the colour once and no model looks again.
       Do not compare it with the others as if one did.
one    Pairs, a card at a time: every click needs a thought.
board  Pairs, everything on the table at once.

Lightsuit asks the person at the computer, as it does for every AI app: once whether this test may use the computer,
and once for each kind of round whether it may click on its own. They go on working meanwhile. It uses neither their
mouse nor their keyboard, and in the end it says how much they used them. With --unseen, Pairs lies behind the window
that they work in, and the page beyond the edge of the screen. Two of its pixels show in a corner then, because a
browser that nobody sees falls asleep.

No model gets to see anything but the race. There is only one, Lightsuit's quick model, and it gets something only
while Lightsuit follows a rule. That happens in one window, the one in the last picture that Lightsuit gave: the model
gets a part of that window's own picture, without what lies over it or beside it, and nothing any more once it has
closed. So before every rule, Race.do() makes sure that the last picture is one of the race, and that the window which
was opened for it is the only one with that name. Pictures for this test itself go no further.

Page and window keep time and score on their own, in their own process. Between rounds there is a minute's rest, because
the model's free plan counts what it reads per minute.
"""

import base64
import ctypes
import io
import json
import os
import queue
import re
import subprocess
import sys
import tempfile
import threading
import time
import winreg
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import NamedTuple

import numpy as np
from PIL import Image
from windows import (
    count_in_pixels,
    frame_of,
    last_input,
    open_windows,
    pointer,
    program_of,
    title_of,
)

PIPE = r"\\.\pipe\lightsuit-pairs-race"  # a host of its own, also while Lightsuit is open
os.environ["LIGHTSUIT_PIPE"] = PIPE

# What an AI would write after one look at the window. No hints about the kinds of pairs.
RULES = {
    "one": "The first line is a card. Click the other card that belongs with it.",
    "board": "Every card belongs with exactly one other card. Click the two that belong together.",
    "look": "Click the Start button if there is one. Otherwise click the lit square.",
}
REST_S = 60.0
PATIENCE_S = 900.0  # so long the person may take to answer
STOPS = re.compile(r"The person (said no|stopped|paused|has paused|closed|has not answered|uses)")
PAGE = Path(__file__).parents[1] / "docs" / "grid.html"
LINES = 0x2C, 0x3D, 0x5E  # the colour of the grid's lines
FIREFOX = """\
user_pref("browser.aboutwelcome.enabled", false);
user_pref("browser.preonboarding.enabled", false);
user_pref("browser.shell.checkDefaultBrowser", false);
user_pref("datareporting.policy.dataSubmissionEnabled", false);
user_pref("termsofuse.bypassNotification", true);
"""  # straight to the page and nothing sent, as in the tests of its makers


class Programs(NamedTuple):
    """One version of Lightsuit."""

    connector: list[str]  # what an AI app starts. It starts the host by itself, as on any computer
    bar: list[str]
    commands: str  # check, pairs and so on


def programs(version: str) -> Programs:
    if version == "python":
        beside = Path(sys.executable).with_name
        connector, bar = [sys.executable, "-m", "lightsuit.mcp_server"], ["-X", "utf8", "-m", "lightsuit.overlay"]
        return Programs(connector, [str(beside("pythonw.exe")), *bar], str(beside("lightsuit.exe")))
    about = subprocess.run(
        ["cargo", "metadata", "--no-deps", "--offline", "--format-version", "1"], capture_output=True, check=True,
        cwd=Path(__file__).parents[1],
    )  # fmt: skip
    built = Path(json.loads(about.stdout)["target_directory"]) / "release"
    connector, bar, commands = (str(built / f"lightsuit{name}.exe") for name in ("-mcp", "-bar", ""))
    return Programs([connector], [bar], commands)


class App:
    """Stands in for Claude, ChatGPT and so on. It only knows the connector."""

    def __init__(self, *connector: str, name: str = "claude-ai") -> None:
        self.server = subprocess.Popen(
            connector or programs("python").connector, stdin=subprocess.PIPE, stdout=subprocess.PIPE
        )
        self.count = 0
        hello = {"name": name, "version": "1"}
        self.ask("initialize", protocolVersion="2025-11-25", capabilities={}, clientInfo=hello)

    def ask(self, method: str, **params):
        self.count += 1
        message = {"jsonrpc": "2.0", "id": self.count, "method": method, "params": params}
        self.server.stdin.write((json.dumps(message) + "\n").encode())
        self.server.stdin.flush()
        return json.loads(self.server.stdout.readline())["result"]

    def call(self, tool: str, **args) -> str:
        result = self.ask("tools/call", name=tool, arguments=args)
        self.picture = next((c["data"] for c in result["content"] if c["type"] == "image"), "")
        self.refused = result.get("isError", False)
        return result["content"][0]["text"]

    def close(self) -> None:
        self.server.stdin.close()
        self.server.wait(5)


class No(Exception):
    """The person does not want this, or not any more."""


def called(title: str) -> list[int]:
    return [window for window in open_windows() if title_of(window) == title]


class Race:
    """The window of one round, and Lightsuit at work in it and nowhere else."""

    def __init__(self, app: App, title: str) -> None:
        self.app, self.title, self.window, self.said = app, title, 0, ""
        if called(title):
            raise SystemExit(f"There is a “{title}” already. Close it, or Lightsuit could take it for the race.")

    def begin(self, hidden: bool = False) -> None:
        """Until it is there, Lightsuit looks at it, and there is something to press."""
        end = time.monotonic() + 30
        while not (self.window and self.is_all_that_it_sees()):
            if time.monotonic() > end:
                raise SystemExit("The race did not open. Lightsuit says: " + self.said[:300])
            time.sleep(0.3)
            if not self.window and (found := called(self.title)):
                self.window = found[0]
                if hidden:
                    hide(self.window)
            if self.window:
                self.do("look", window=self.title)
        self.do("act", steps=[{"do": "wait_for", "text": "Start"}])

    def is_all_that_it_sees(self) -> bool:
        return f"of “{self.title}”, the window you work in" in self.said and called(self.title) == [self.window]

    def do(self, tool: str, **args) -> str:
        """What Lightsuit says to that. The person may take their time to allow it."""
        end = time.monotonic() + PATIENCE_S
        while True:
            if tool == "react" and not self.is_all_that_it_sees():
                raise SystemExit("Lightsuit does not look at the race any more, so no model gets to see what it sees.")
            said = self.app.call(tool, **args)
            if not (self.app.refused and STOPS.search(said)):
                self.said = said
                return said
            if "all this again" not in said or time.monotonic() > end:  # they have only not answered yet
                raise No(said)


class Meanwhile(threading.Thread):
    """For how long the person used their own mouse and keyboard. Never what they did with them."""

    def __init__(self) -> None:
        super().__init__(name="meanwhile", daemon=True)
        self.begin()
        self.start()

    def begin(self) -> None:
        self.moved = self.used = 0  # tenths of a second

    def run(self) -> None:
        now = pointer(), last_input()
        while True:
            time.sleep(0.1)
            before, now = now, (pointer(), last_input())
            self.moved += before[0] != now[0]
            self.used += before[1] != now[1]

    def __str__(self) -> str:
        used, moved = self.used / 10, self.moved / 10
        return f"they used their mouse or keyboard for {used:.1f} s, and their mouse moved for {moved:.1f} s"


def hide(window: int) -> None:
    """At the very back, where one of the person's windows covers all of it. Beyond the edge of the screen, no window of
    Pairs would draw itself."""
    left, top, right, bottom = frame_of(window)
    width, height, at_the_back, same_size_not_active = right - left, bottom - top, 1, 0x1 | 0x10
    for other in open_windows():
        left, top, right, bottom = frame_of(other)
        x, y = (left + right - width) // 2, (top + bottom - height) // 2
        if x >= left and y >= top and other != window and title_of(other) != "Program Manager":  # that is the desktop
            put = ctypes.windll.user32.SetWindowPos
            put(ctypes.c_void_p(window), ctypes.c_void_p(at_the_back), x, y, 0, 0, same_size_not_active)
            return
    raise SystemExit("No open window is large enough to hide the race.")


class Page:
    """The grid test in a browser of its own, which reports here when its time is over.

    Another page takes its place with page, asked for with query. With tabs the browser has its
    usual tabs: these questions first, of which the first one shows, and the page behind them.
    """

    def __init__(
        self, seconds: float, unseen: bool, program: str = "", page: bytes = b"", query: str = "",
        tabs: tuple[str, ...] = (), size: tuple[int, int] = (700, 860),
    ) -> None:  # fmt: skip
        page = page or PAGE.read_bytes()
        self.reports = reports = queue.Queue()

        class Serve(BaseHTTPRequestHandler):
            def do_GET(self):
                self.answer(200, page)

            def do_POST(self):
                reports.put(json.loads(self.rfile.read(int(self.headers["Content-Length"]))))
                self.answer(204, b"")

            def answer(self, code: int, body: bytes) -> None:
                self.send_response(code)
                self.send_header("Content-Type", "text/html; charset=utf-8")
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *_):
                pass

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Serve)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        here = f"http://127.0.0.1:{self.server.server_address[1]}/"
        self.folder = tempfile.TemporaryDirectory(ignore_cleanup_errors=True)
        beyond = 200 + sum(ctypes.windll.user32.GetSystemMetrics(i) for i in (76, 78))
        address = f"{here}?{query or f'seconds={seconds:g}&report={here}'}"
        flags = [
            f"--user-data-dir={self.folder.name}", "--no-first-run", "--no-default-browser-check",
            f"--window-size={size[0]},{size[1]}", f"--window-position={beyond if unseen else 80},60",
            *([*(f"{here}?{tab}" for tab in tabs), address] if tabs else [f"--app={address}"]),
        ]  # fmt: skip
        if unseen:
            flags += ["--disable-features=CalculateNativeWinOcclusion"]
        if "firefox" in program.lower():
            Path(self.folder.name, "user.js").write_text(FIREFOX)
            pages = [*(f"{here}?{tab}" for tab in tabs), address] if tabs else ["-new-window", address]
            flags = [
                "-no-remote", "-profile", self.folder.name, "-width", "820", "-height", "940", *pages,
            ]  # fmt: skip
        shown_not_active = subprocess.STARTUPINFO(dwFlags=1, wShowWindow=4)
        self.process = subprocess.Popen(
            [program or browser(), *flags], startupinfo=shown_not_active
        )

    def windows(self) -> list[int]:
        def is_it(window: int) -> bool:
            return program_of(window) == self.process.pid or title_of(window).startswith("Grid test")

        return [w for w in open_windows() if is_it(w)]

    def close(self) -> None:
        for window in self.windows():
            ctypes.windll.user32.PostMessageW(window, 0x10, 0, 0)  # as with its close button
        try:
            self.process.wait(8)
        except subprocess.TimeoutExpired:
            self.process.kill()
        self.server.shutdown()
        self.folder.cleanup()


def browser() -> str:
    for name in ("chrome.exe", "msedge.exe"):
        for root in (winreg.HKEY_CURRENT_USER, winreg.HKEY_LOCAL_MACHINE):
            try:
                paths = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths"
                return winreg.QueryValue(root, rf"{paths}\{name}")
            except OSError:
                continue
    raise SystemExit("The grid test needs Chrome or Edge.")


def pixels_of(picture: str) -> np.ndarray:
    return np.asarray(Image.open(io.BytesIO(base64.b64decode(picture))).convert("RGB"), np.int16)


def grid_in(picture: str) -> list[int]:
    """Where the grid is in a screenshot. An AI sees that for itself."""
    pixels = pixels_of(picture)
    line = (np.abs(pixels - LINES) < 24).all(axis=2)
    across, down = (np.flatnonzero(line.mean(axis=axis) > 0.4) for axis in (0, 1))
    if len(across) < 2 or len(down) < 2:
        raise SystemExit("Lightsuit does not see the grid.")
    return [int(across[0]), int(down[0]), int(across[-1]) + 1, int(down[-1]) + 1]


class Rounds:
    """One app plays all of them, so that the person has to allow it only once."""

    def __init__(self, app: App, commands: str, unseen: bool = False) -> None:
        self.app, self.commands, self.unseen, self.meanwhile = app, commands, unseen, Meanwhile()

    def play(self, mode: str, seconds: float) -> dict:
        return (self.grid if mode in {"look", "color"} else self.pairs)(mode, seconds)

    def grid(self, mode: str, seconds: float) -> dict:
        race, page = Race(self.app, "Grid test"), Page(seconds, self.unseen)
        try:
            race.begin()
            area = grid_in(self.app.picture)
            print(f"The grid is at {area} in the picture that the AI gets.")
            self.meanwhile.begin()
            what = {"when": {"color": "#00d5f5"}}
            if mode == "look":
                what = {"rule": RULES["look"], "see": True, "unsure": "guess"}
            # One call covers the start and the whole minute.
            done, left = 0, seconds + 2
            while not page.reports.qsize() and left > 0:  # a reflex lasts 40 or 60 seconds at most
                said = race.do("react", area=area, seconds=min(left, 60), times=2000, **what)
                print("Lightsuit says:  ", said.split("Screenshot")[0].strip())
                ran = re.search(r" in ([\d.]+) seconds", said)  # without the time in which the person was asked
                if not ran:
                    raise SystemExit("It did not go on.")
                left, done = left - max(float(ran[1]), 1), done + 1
            print("The person:      ", self.meanwhile)
            report = page.reports.get(timeout=15)
            report.pop("log"), report.pop("beside")
            return report | {"calls": done}
        except queue.Empty:
            raise SystemExit("The page has not counted anything.") from None
        finally:
            page.close()

    def pairs(self, mode: str, seconds: float) -> dict:
        race, out = Race(self.app, "Pairs"), Path(tempfile.mkdtemp()) / "score.json"
        command = [self.commands, "pairs", "--seconds", str(seconds), "--out", str(out)]
        game = subprocess.Popen(command + ["--board"] * (mode == "board") + ["--unseen"] * self.unseen)
        try:
            race.begin(self.unseen)
            size, start = re.search(r"Screenshot (\d+)x", race.said), re.search(r"“Start” (\d+),(\d+)", race.said)
            if not size or not start:
                raise SystemExit("Lightsuit does not see the cards. It says: " + race.said[:300])
            x, y = int(start[1]), int(start[2])
            unit = int(size[1]) / 853  # the window's width before Windows makes it larger
            rule = {"rule": RULES[mode], "unsure": "guess"} | ({"pairs": True} if mode == "board" else {})  # a game
            # The question to the person comes before the clock runs. Under the button there is nothing to click yet.
            race.do("react", area=[x - 40 * unit, y + 60 * unit, x + 40 * unit, y + 100 * unit], seconds=1, **rule)
            if "1. Done" not in race.do("act", steps=[{"do": "click", "target": "Start"}]):
                raise SystemExit("The race did not start. Lightsuit says: " + race.said[:300])
            self.meanwhile.begin()
            # The cards around the button, without the score and the clock below them.
            area = [x - 406 * unit, y - (184 if mode == "one" else 80) * unit, x + 406 * unit, y + 172 * unit]
            said = race.do("react", area=area, seconds=seconds, times=2000, **rule)
            print("Lightsuit says:  ", said.split("Screenshot")[0].strip())
            print("The person:      ", self.meanwhile)
            game.wait(seconds + 30)
            if not out.exists():
                raise SystemExit("The game has not counted anything.")
            return json.loads(out.read_text())
        finally:
            game.kill()


def main(words: list[str]) -> None:
    version = programs("rust" if "rust" in words else "python")
    rounds = [word.split(":") for word in words if ":" in word] or [["look", "60"], ["one", "30"]]
    minutes = (sum(float(seconds) + 6 for _, seconds in rounds) + REST_S * (len(rounds) - 1)) / 60
    print(
        "Lightsuit asks at the top of your screen whether “The clicking test” may use this computer, and then whether\n"
        "it may click on its own. With “Allow all like this”, it asks only once for each kind of round.\n"
        f"It takes about {max(minutes, 1):.0f} minutes. Keep using your mouse, it has its own. It sees only the test's\n"
        "own window. Hold Esc to pause it.", flush=True,
    )  # fmt: skip
    app = App(*version.connector, name="The clicking test")
    play = Rounds(app, version.commands, "--unseen" in words)
    try:
        for i, (mode, seconds) in enumerate(rounds):
            time.sleep(REST_S if i else 0)
            print(f"--- {mode}, {seconds} s", flush=True)
            try:
                print("The test says:   ", json.dumps(play.play(mode, float(seconds))), flush=True)
            except SystemExit as trouble:
                print("Round lost:", trouble, flush=True)
    except No as no:
        print("That was all.", no)
    finally:
        app.close()


if __name__ == "__main__":
    count_in_pixels()
    main(sys.argv[1:])
