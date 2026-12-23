# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Draws the film of an AI that finds its own way in a game, from the log of a real run in docs/runs.

    python -m pip install --require-hashes -r tests/requirements.txt
    python tests/replay.py learn.mp4                 needs Chrome or Edge, and ffmpeg, and also writes a smaller learn.webp
    python tests/replay.py learn.jpg --still 23.4    one picture of it, after that many seconds

The game in it is the real page of the test. It gets the keys of the run in their real pace, and it has to
end like the run, or there is no film. tests/replay.html holds what stands beside it, word for word.
"""

import argparse
import asyncio
import base64
import json
import subprocess
import tempfile
import threading
import time
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

import websockets
from bench_clicks import browser

HERE = Path(__file__).parent
DOCS = HERE.parent / "docs"
LOG = DOCS / "runs/fox-11-gemini-4-hydrogen.txt"
ENDED = {"goal": "fox", "reached": True, "moves": 39, "hearts": 3, "tries": 1}
FPS, PORT = 30, 9377
reports: list[dict] = []


def program() -> list[str]:
    """The program that won, as far as the log holds it."""
    line = [line for line in LOG.read_text(encoding="utf-8").splitlines() if line.startswith("  > react ")][-1]
    text = line.split('"program": "', 1)[1].replace("\\n", "\n").replace('\\"', '"')
    return text.splitlines()[:-1]  # the last line is cut


class Pages(BaseHTTPRequestHandler):
    def do_GET(self) -> None:
        html = "text/html; charset=utf-8"
        body, kind = {
            "/film": lambda: ((HERE / "replay.html").read_bytes(), html),
            "/night": lambda: ((DOCS / "pictures/night.webp").read_bytes(), "image/webp"),
            "/program": lambda: (json.dumps(program()).encode(), "application/json"),
        }.get(self.path, lambda: ((HERE / "goals.html").read_bytes(), html))()
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self) -> None:
        reports.append(json.loads(self.rfile.read(int(self.headers["Content-Length"]))))
        self.send_response(204)
        self.end_headers()

    def log_message(self, *_) -> None:
        pass


class Tab:
    """A page in a browser that nobody sees, moved on picture by picture."""

    def __init__(self, line) -> None:
        self.line, self.count = line, 0

    async def ask(self, method: str, **params) -> dict:
        self.count += 1
        await self.line.send(json.dumps({"id": self.count, "method": method, "params": params}))
        while (answer := json.loads(await self.line.recv())).get("id") != self.count:
            pass
        if "error" in answer:
            raise SystemExit(f"The browser refuses {method}: {answer['error']}")
        return answer["result"]

    async def run(self, code: str):
        done = await self.ask("Runtime.evaluate", expression=code, awaitPromise=True, returnByValue=True)
        return done["result"].get("value")

    async def picture(self, second: float, kind: str) -> bytes:
        await self.run(f"show({second})")
        return base64.b64decode((await self.ask("Page.captureScreenshot", format=kind))["data"])


def address() -> str:
    """Where the browser's only page listens."""
    for _ in range(100):
        try:
            with urllib.request.urlopen(f"http://127.0.0.1:{PORT}/json") as pages:
                return next(p for p in json.load(pages) if p["type"] == "page")["webSocketDebuggerUrl"]
        except (OSError, StopIteration):
            time.sleep(0.1)
    raise SystemExit("Chrome did not start.")


async def draw(out: Path, still: float | None) -> None:
    async with websockets.connect(await asyncio.to_thread(address), max_size=None) as line:
        tab = Tab(line)
        await tab.ask("Emulation.setDeviceMetricsOverride", width=1920, height=1080, deviceScaleFactor=1, mobile=False)
        if not await tab.run("window.ready"):
            raise SystemExit("The page is not ready.")
        if still is not None:
            for i in range(round(still * FPS)):
                await tab.run(f"show({i / FPS})")
            out.write_bytes(await tab.picture(still, "jpeg"))
            return
        ffmpeg = subprocess.Popen(
            [
                "ffmpeg", "-y", "-loglevel", "error", "-f", "image2pipe", "-framerate", str(FPS), "-c:v", "png", "-i", "-",
                "-c:v", "libx264", "-preset", "slow", "-crf", "17", "-pix_fmt", "yuv420p", "-movflags", "+faststart", str(out),
            ],
            stdin=subprocess.PIPE,
        )  # fmt: skip
        for i in range(round(await tab.run("LAST") * FPS)):
            ffmpeg.stdin.write(await tab.picture(i / FPS, "png"))
        ffmpeg.stdin.close()
        if ffmpeg.wait():
            raise SystemExit("ffmpeg could not write the film.")
    if [{k: r[k] for k in ENDED} for r in reports] != [ENDED]:
        out.unlink()
        raise SystemExit(f"The game did not end like the run: {reports}")
    small = out.with_suffix(".webp")  # for the README, in which no film can play
    subprocess.run(
        [
            "ffmpeg", "-y", "-loglevel", "error", "-i", str(out), "-an", "-loop", "0", "-vf", "fps=30,scale=1200:-2:flags=lanczos",
            "-c:v", "libwebp_anim", "-lossless", "0", "-q:v", "60", "-compression_level", "5", str(small),
        ],
        check=True,
    )  # fmt: skip


def main() -> None:
    ask = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ask.add_argument("out", type=Path, help="learn.mp4, or a picture with --still")
    ask.add_argument("--still", type=float, metavar="SECONDS")
    args = ask.parse_args()
    server = ThreadingHTTPServer(("127.0.0.1", 0), Pages)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as profile:
        unseen = subprocess.Popen(
            [
                browser(), "--headless=new", "--disable-gpu", "--no-first-run", "--no-default-browser-check", "--hide-scrollbars",
                f"--remote-debugging-port={PORT}", f"--user-data-dir={profile}", "--window-size=1920,1080",
                f"http://127.0.0.1:{server.server_port}/film",
            ],
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        )  # fmt: skip
        try:
            asyncio.run(draw(args.out, args.still))
        finally:
            unseen.terminate()
            unseen.wait()


if __name__ == "__main__":
    main()
