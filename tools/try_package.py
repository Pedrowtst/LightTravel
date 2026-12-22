# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Does with a package what people do with it: install it, update to it, use it, remove it.

    python tools/try_package.py dist [--before an-older-Lightsuit-Windows.zip]

This changes the computer it runs on. So it only runs on a test machine, where CI is set, or with
LIGHTSUIT_PORTABLE and LIGHTSUIT_FOLDER, which keep everything inside one folder.
"""

import argparse
import json
import os
import subprocess
import sys
import tempfile
import threading
import time
import winreg
import zipfile
from collections.abc import Callable
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))
from lightsuit import update as U  # noqa: E402

PORTABLE = bool(os.environ.get("LIGHTSUIT_PORTABLE") and os.environ.get("LIGHTSUIT_FOLDER"))
HOME = Path(os.environ.get("LIGHTSUIT_FOLDER") or Path(os.environ["LOCALAPPDATA"]) / "Programs" / "Lightsuit")
PROGRAMS = HOME / "current" / ".venv" / "Scripts"


class Quiet(SimpleHTTPRequestHandler):
    def log_message(self, *_) -> None:
        pass


def until(what: str, true: Callable[[], bool], seconds: float = 60) -> None:
    began = time.monotonic()
    while not true():
        if time.monotonic() - began > seconds:
            raise SystemExit(f"NOT WITHIN {seconds} SECONDS: {what}")
        time.sleep(0.3)
    print(f"  {what} ({time.monotonic() - began:.1f} s)", flush=True)


def run(*words: str | Path, say: str = "", **env: str) -> str:
    done = subprocess.run(
        [str(w) for w in words], input=say, env=os.environ | env, cwd=tempfile.gettempdir(),
        capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=1500,
    )  # fmt: skip
    if done.returncode:
        raise SystemExit(f"{words} ended with {done.returncode}:\n{done.stdout}\n{done.stderr}")
    return done.stdout.strip()


def is_open() -> bool:
    """An open Lightsuit answers, and does not make room for something older."""
    import socket

    try:
        with socket.create_connection(U.DOOR, timeout=1):
            return True
    except OSError:
        return False


def listed() -> str:
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, U.LISTED) as key:
            return winreg.QueryValueEx(key, "DisplayVersion")[0]
    except OSError:
        return ""


def size() -> str:
    """What it takes on the disk. uv gives one file several names, and that counts once."""
    files = {}
    for folder, _, names in os.walk(HOME):
        for name in names:
            about = os.stat(os.path.join(folder, name))
            files[about.st_dev, about.st_ino] = about.st_size
    return f"{sum(files.values()) / 1e6:.0f} MB"


def install(package: Path, place: Path) -> str:
    """As with a double click."""
    with zipfile.ZipFile(package) as packed:
        packed.extractall(place)
    version = U.version_in(place / "Lightsuit")
    print(f"Installing {version}", flush=True)
    began = time.monotonic()
    said = run("cmd", "/c", place / "Lightsuit" / "Install Lightsuit.cmd")
    took = f"{time.monotonic() - began:.0f} s"
    print("  " + "\n  ".join(said.splitlines()) + f" ({took}, {size()})", flush=True)
    return version


def opens_a_console(program: Path) -> bool:
    data = program.read_bytes()
    return data[int.from_bytes(data[0x3C:0x40], "little") + 92] == 3


def check(version: str) -> None:
    said = run(PROGRAMS / "lightsuit.exe", "--version")
    assert said == f"Lightsuit {version}", said
    asked = [
        {"id": 1, "method": "initialize", "params": {"clientInfo": {"name": "try"}}},
        {"id": 2, "method": "tools/list"},
    ]
    lines = "".join(json.dumps({"jsonrpc": "2.0", **a}) + "\n" for a in asked)
    hello, tools = map(json.loads, run(PROGRAMS / "lightsuit-mcp.exe", say=lines).splitlines())
    assert hello["result"]["serverInfo"]["version"] == version, hello
    names = [t["name"] for t in tools["result"]["tools"]]
    assert names == ["look", "act", "react", "show"], names
    for name in ("pythonw.exe", "lightsuit-gui.exe", "lightsuit-mcp.exe"):
        assert not opens_a_console(PROGRAMS / name), f"{name} opens a black window"
    if not PORTABLE:
        assert listed() == version, listed()
        assert all(file.is_file() for file in U._shortcuts()), "a shortcut is missing"
        until("it is open", is_open)
    print(f"  {version} works: version, connector, tools" + ("" if PORTABLE else ", shortcuts, list of apps"))


def update(dist: Path, place: Path) -> None:
    """The one that is installed gets the new one, from a server on this computer."""
    old, new = U.in_use(HOME), json.loads((dist / "latest.json").read_text(encoding="utf-8"))
    print(f"Updating {old} to {new['version']}", flush=True)
    server = ThreadingHTTPServer(("127.0.0.1", 0), partial(Quiet, directory=place))
    threading.Thread(target=server.serve_forever, daemon=True).start()
    here = f"http://127.0.0.1:{server.server_port}"
    (place / "l.zip").write_bytes((dist / "Lightsuit-Windows.zip").read_bytes())
    (place / "latest.json").write_text(json.dumps(new | {"url": f"{here}/l.zip"}), encoding="utf-8")
    said = run(PROGRAMS / "lightsuit.exe", "update", LIGHTSUIT_NEWEST=f"{here}/latest.json")
    print("  " + "\n  ".join(said.splitlines()), flush=True)
    server.shutdown()
    assert U.in_use(HOME) == new["version"], U.in_use(HOME)
    if not PORTABLE:
        U.start(HOME, updated=True)
        until(f"{old} has made room for it", lambda: not U.runs_in(HOME / "versions" / old))


def remove() -> None:
    print("Removing it", flush=True)
    said = run(PROGRAMS / "lightsuit.exe", "remove", say="y\n")
    print("  " + "\n  ".join(said.splitlines()), flush=True)
    until("its folder is gone", lambda: not HOME.exists(), 90)
    if not PORTABLE:
        assert not listed(), "it is still in the list of apps"
        assert not any(file.exists() for file in U._shortcuts()), "a shortcut is left"
        until("it is closed", lambda: not is_open())


def main() -> None:
    ask = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ask.add_argument("dist", type=Path, help="the folder with Lightsuit-Windows.zip and latest.json")
    ask.add_argument("--before", type=Path, help="the package of an older version, to update from")
    args = ask.parse_args()
    if not (PORTABLE or os.environ.get("CI")):
        raise SystemExit("This installs and removes Lightsuit for real, so it only runs on a test machine.")
    if HOME.exists():
        raise SystemExit(f"{HOME} is already there.")
    with tempfile.TemporaryDirectory(prefix="try lightsuit ", ignore_cleanup_errors=True) as place:
        for name in ("new", "old", "site"):
            (Path(place) / name).mkdir()
        check(install(args.dist / "Lightsuit-Windows.zip", Path(place) / "new"))
        remove()
        if args.before:
            check(install(args.before, Path(place) / "old"))
            update(args.dist, Path(place) / "site")
            check(U.in_use(HOME))
            remove()
    print("Everything worked.")


if __name__ == "__main__":
    main()
