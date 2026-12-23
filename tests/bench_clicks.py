# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""How many clicks a minute, the way another AI app would make them: through the MCP server.

    python tests/bench_clicks.py [--unseen] [look:60] [color:60] [one:30] [board:11]

look   the grid test of docs/grid.html, with the rules of the one that OpenAI shows for Skydive.
       The quick model sees a picture of every new square and says where it is.
color  the same page, with a reflex: Lightsuit is told the colour once and no model looks again.
       Do not compare it with the others as if one did.
one    Pairs, a card at a time: every click needs a thought.
board  Pairs, everything on the table at once.

The person at the computer allows it once for all the rounds and goes on working meanwhile. It
uses neither their mouse nor their keyboard, and in the end it says how much they used them. The
only picture it can get is that of the test's own window. With --unseen nobody is asked and
nothing shows: Pairs lies behind the window the person works in, the page beyond the edge of the
screen, in a browser that is told to stay awake there.

Page and window keep time and score on their own, in their own process. Between rounds there is
a minute's rest, because the model's free plan counts what it reads per minute.
"""

import asyncio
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
from unittest.mock import MagicMock

import numpy as np
from PIL import Image

os.environ["LIGHTSUIT_PIPE"] = r"\\.\pipe\lightsuit-pairs-race"

from lightsuit import desk as D  # noqa: E402
from lightsuit import host as H  # noqa: E402
from lightsuit.audit import AuditLog  # noqa: E402
from lightsuit.config import Settings  # noqa: E402
from lightsuit.fast_input import MARKER, ensure_dpi_aware  # noqa: E402
from lightsuit.judge import make_judge  # noqa: E402
from lightsuit.overlay import ScreenOverlay  # noqa: E402
from lightsuit.win_control import (  # noqa: E402
    frame_of,
    is_shell,
    open_windows,
    program_of,
    showing,
    title_of,
)
from lightsuit.window_screen import Unseen  # noqa: E402

# What an AI would write after one look at the window. No hints about the kinds of pairs.
RULES = {
    "one": "The first line is a card. Click the other card that belongs with it.",
    "board": "Every card belongs with exactly one other card. Click the two that belong together.",
    "look": "Click the Start button if there is one. Otherwise click the lit square.",
}
REST_S = 60.0
PAGE = Path(__file__).parents[1] / "docs" / "grid.html"
LINES = 0x2C, 0x3D, 0x5E  # the colour of the grid's lines
FIREFOX = """\
user_pref("browser.aboutwelcome.enabled", false);
user_pref("browser.preonboarding.enabled", false);
user_pref("browser.shell.checkDefaultBrowser", false);
user_pref("datareporting.policy.dataSubmissionEnabled", false);
user_pref("termsofuse.bypassNotification", true);
"""  # straight to the page and nothing sent, as in the tests of its makers


class App:
    """Stands in for Claude, ChatGPT and so on. It only knows the MCP server."""

    def __init__(self, *connector: str) -> None:
        self.server = subprocess.Popen(
            connector or [sys.executable, "-m", "lightsuit.mcp_server"],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        )  # fmt: skip
        self.count = 0
        hello = {"name": "claude-ai", "version": "1"}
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
        return result["content"][0]["text"]

    def close(self) -> None:
        self.server.stdin.close()
        self.server.wait(5)


class OnlyTheRace:
    """In place of the whole screen: what the person has open is none of the race's business."""

    def grab(self):
        raise Unseen("The race window has closed.")


class Meanwhile:
    """How much the person used their own mouse and keyboard. Never what they did with them."""

    def __init__(self, watch) -> None:
        self.watch, self.see = watch, watch._see
        watch._see = self.count
        self.start()

    def start(self) -> None:
        self.moving, self.clicks, self.keys = set(), 0, 0

    def count(self, event) -> None:
        mouse, key = event.data.mouse, event.data.keyboard
        if event.header.type == 0 and mouse.extra != MARKER:
            if mouse.dx or mouse.dy:
                self.moving.add(int(time.monotonic() * 10))
            pressed = 0x1 | 0x4 | 0x10
            self.clicks += bool(mouse.buttons & pressed)
        elif event.header.type == 1 and key.extra != MARKER:
            self.keys += not key.flags & 1
        self.see(event)

    def __str__(self) -> str:
        return (
            f"their mouse moved for {len(self.moving) / 10:.1f} s, "
            f"{self.clicks} clicks, {self.keys} keys"
        )


def hide(window: int) -> None:
    """Put the race at the very back, where one of the person's windows covers all of it."""
    left, top, right, bottom = frame_of(window)
    width, height = right - left, bottom - top
    for other, (left, top, right, bottom) in showing():
        room = right - left - width, bottom - top - height
        if other != window and min(room) >= 0 and not is_shell(other):
            x, y = left + room[0] // 2, top + room[1] // 2
            at_the_back, same_size_not_active = 1, 0x1 | 0x10
            ctypes.windll.user32.SetWindowPos(
                window, at_the_back, x, y, 0, 0, same_size_not_active
            )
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


def grid(mode: str, seconds: float, unseen: bool, meanwhile: Meanwhile) -> dict:
    page, app = Page(seconds, unseen), App()
    try:
        end = time.monotonic() + 30
        while "of “Grid test”" not in (said := app.call("look", window="Grid test")):
            if time.monotonic() > end:
                raise SystemExit("The page did not open. Lightsuit says: " + said[:300])
            time.sleep(0.3)
        app.call("act", steps=[{"do": "wait_for", "text": "Start"}])
        area = grid_in(app.picture)
        print(f"The grid is at {area} in the picture that the AI gets.")
        meanwhile.start()
        # One call covers the start and the whole minute.
        what = {"when": {"color": "#00d5f5"}}
        if mode == "look":
            what = {"rule": RULES["look"], "see": True, "unsure": "guess"}
        done, left = 0, seconds + 2
        while not page.reports.qsize() and left > 0:  # a reflex lasts 40 or 60 seconds at most
            began = time.monotonic()
            said = app.call("react", area=area, seconds=min(left, 60), times=2000, **what)
            left -= time.monotonic() - began
            print("Lightsuit says:  ", said.split("Screenshot")[0].strip())
            done += 1
        print("The person:      ", meanwhile)
        report = page.reports.get(timeout=15)
        report.pop("log"), report.pop("beside")
        return report | {"calls": done}
    finally:
        app.close()
        page.close()


def race(mode: str, seconds: float, unseen: bool, meanwhile: Meanwhile) -> dict:
    out = Path(tempfile.mkdtemp()) / "score.json"
    command = [sys.executable, "-m", "lightsuit.pairs", "--seconds", str(seconds), "--out", str(out)]
    command += ["--board"] * (mode == "board") + ["--unseen"] * unseen
    window = subprocess.Popen(command)
    app = App()
    try:
        end = time.monotonic() + 20
        while not (table := [w for w in open_windows() if title_of(w) == "Pairs"]):
            if time.monotonic() > end or window.poll() is not None:
                raise SystemExit("The race window did not open.")
            time.sleep(0.1)
        if unseen:
            hide(table[0])
        app.call("look", window="Pairs")
        said = app.call("act", steps=[{"do": "wait_for", "text": "Start"}])
        size = re.search(r"Screenshot (\d+)x\d+ of “Pairs”, the window you work in", said)
        start = re.search(r"“Start” (\d+),(\d+)", said)
        if not size or not start:
            raise SystemExit("Lightsuit does not see the race. It says: " + said[:300])
        x, y = int(start[1]), int(start[2])
        unit = int(size[1]) / 853  # the window's width before Windows makes it larger
        # The cards around the button, without the score and the clock below them.
        area = [x - 406 * unit, y - (184 if mode == "one" else 80) * unit]
        area += [x + 406 * unit, y + 172 * unit]
        said = app.call("act", steps=[{"do": "click", "target": "Start"}])
        if "1. Done" not in said:
            raise SystemExit("The race did not start. Lightsuit says: " + said[:300])
        meanwhile.start()
        pairs = {"pairs": True} if mode == "board" else {}
        rules = {"rule": RULES[mode], "unsure": "guess", **pairs}  # a game, so guessing is fine
        said = app.call("react", area=area, seconds=seconds, times=2000, **rules)
        print("Lightsuit says:  ", said.split("Screenshot")[0].strip())
        print("The person:      ", meanwhile)
        window.wait(30)
        return json.loads(out.read_text())
    finally:
        app.close()
        if window.poll() is None:
            window.kill()


async def main() -> None:
    unseen = "--unseen" in sys.argv
    rounds = [a.split(":") for a in sys.argv[1:] if ":" in a] or [["look", "60"], ["one", "30"]]
    minutes = (sum(float(s) + 6 for _, s in rounds) + REST_S * (len(rounds) - 1)) / 60
    loop = asyncio.get_running_loop()
    if unseen:
        overlay = MagicMock()
        overlay.act.return_value = 0.0
    else:
        overlay = ScreenOverlay(True, loop=loop, assistant=False)
        await asyncio.to_thread(overlay.start, 12)
    audit = AuditLog(Path(tempfile.mkdtemp()) / "race.sqlite3")
    desk = D.Desk(overlay, audit, OnlyTheRace(), make_judge(Settings.load()))
    if unseen:
        desk.awake = MagicMock()  # that browser stays awake by itself
        desk.awake.keep.return_value = False
    meanwhile = Meanwhile(desk.watch)
    if not unseen:
        overlay.set_event_handler(desk.on_event, loop)
        desk._driver = D.Session("The clicking test")
        detail = (
            f"It takes about {max(minutes, 1):.0f} minutes. Keep using your mouse, it has its own. "
            "It sees only the test's own window. Hold Esc to stop it."
        )
        D.ANSWER_LIMIT_S = 900.0
        try:
            await desk._ask(desk._driver, "", "Start the clicking test now?", detail, "ask")
        except D.Halt as no:
            print("Not started.", no)
            desk.watch.stop()
            overlay.stop()
            return

    async def agreed(*_args, **_more):
        """The answer on the card covers this whole race."""

    desk._ask = agreed
    H.Host(desk, loop, stay=True).open()
    try:
        for i, (mode, seconds) in enumerate(rounds):
            if i:
                overlay.drive()
                await asyncio.sleep(REST_S)
            print(f"--- {mode}, {seconds} s", flush=True)
            try:
                play = grid if mode in ("look", "color") else race
                score = await asyncio.to_thread(play, mode, float(seconds), unseen, meanwhile)
                print("The test says:   ", json.dumps(score), flush=True)
            except SystemExit as trouble:
                print("Round lost:", trouble, flush=True)
    finally:
        desk.watch.stop()
        overlay.stop()


if __name__ == "__main__":
    ensure_dpi_aware()
    asyncio.run(main())
