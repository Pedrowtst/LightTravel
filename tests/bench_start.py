# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""How long each version takes until its bar can be used, and how much memory it needs then.

    python tests/bench_start.py [times]        after cargo build --release

This opens and ends Lightsuit again and again, so it only runs on a test machine, where CI is set. The bar counts as there
once Windows shows it and its buttons can be read. The first start of each version only warms up.
"""

import ctypes as C
import json
import os
import socket
import statistics
import subprocess
import sys
import time
from ctypes import wintypes as W
from pathlib import Path

from lightsuit.fast_input import ensure_dpi_aware
from lightsuit.uia import Reader
from lightsuit.win_control import is_ours, program_of, top_windows

ROOT = Path(__file__).parents[1]
BUILT = ROOT / "target" / "release"
APPS = {
    "Python": [str(Path(sys.executable).with_name("pythonw.exe")), "-X", "utf8", "-m", "lightsuit.gui_launcher"],
    "Rust": [str(BUILT / "lightsuit.exe")],
}
CONNECTORS = {"Python": [sys.executable, "-m", "lightsuit.mcp_server"], "Rust": [str(BUILT / "lightsuit-mcp.exe")]}


class Memory(C.Structure):
    _fields_ = [("size", W.DWORD), ("faults", W.DWORD)] + [
        (name, C.c_size_t)
        for name in ("peak_working", "working", "peak_paged", "paged", "peak_other", "other", "page_file", "peak_page_file", "private")
    ]


def family(root: int) -> list[int]:
    """A program and all that it has started."""
    said = subprocess.run(
        ["powershell", "-NoProfile", "-Command",
         "Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId | ConvertTo-Json -Compress"],
        capture_output=True, text=True, check=True,
    ).stdout  # fmt: skip
    parents = {p["ProcessId"]: p["ParentProcessId"] for p in json.loads(said)}
    found = [root]
    for one in found:
        found += [p for p, parent in parents.items() if parent == one and p not in found]
    return found


def private(process: int) -> int:
    kernel32 = C.WinDLL("kernel32")
    kernel32.OpenProcess.restype = W.HANDLE
    handle, counters = W.HANDLE(kernel32.OpenProcess(0x1000 | 0x10, False, process)), Memory()
    try:
        done = C.windll.psapi.GetProcessMemoryInfo(handle, C.byref(counters), C.sizeof(counters))
        return counters.private if done else 0
    finally:
        kernel32.CloseHandle(handle)


def start(words: list[str], reader: Reader) -> tuple[float, float, int]:
    with socket.socket() as free:
        free.bind(("127.0.0.1", 0))
        door = free.getsockname()[1]
    own = os.environ | {"LIGHTSUIT_DOOR": str(door), "LIGHTSUIT_PIPE": rf"\\.\pipe\lightsuit-start-{door}"}
    own = {name: value for name, value in own.items() if name not in {"GEMINI_API_KEY", "GOOGLE_API_KEY"}}
    began = time.perf_counter()
    app = subprocess.Popen(words, env=own, cwd=ROOT)
    try:
        while True:
            bars = [w for w in top_windows() if is_ours(w)]
            if any(c.kind == "button" for w in bars for c in reader.controls(w)):
                break
            if time.perf_counter() - began > 60:
                raise SystemExit("There is no bar.")
            time.sleep(0.002)
        there = time.perf_counter() - began
        time.sleep(6)  # until everything has come to rest
        all_of_it = family(app.pid)
        return there * 1000, sum(map(private, all_of_it)) / 1e6, len(all_of_it)
    finally:
        subprocess.run(["taskkill", "/T", "/F", "/PID", str(app.pid)], capture_output=True)
        for window in top_windows():
            if is_ours(window):
                subprocess.run(["taskkill", "/T", "/F", "/PID", str(program_of(window))], capture_output=True)
        time.sleep(1)


def answer(words: list[str]) -> float:
    """From starting the connector to its first answer, as an AI app does it."""
    began = time.perf_counter()
    app = subprocess.Popen(words, stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    hello = {"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "bench", "version": "1"}}
    app.stdin.write((json.dumps({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": hello}) + "\n").encode())
    app.stdin.flush()
    app.stdout.readline()
    took = time.perf_counter() - began
    app.stdin.close()
    app.wait(20)
    return took * 1000


def main(times: int) -> None:
    ensure_dpi_aware()
    reader, middle = Reader(), {}
    for version, words in APPS.items():
        runs = [start(words, reader) for _ in range(times + 1)][1:]
        said = [answer(CONNECTORS[version]) for _ in range(3 * times + 1)][1:]
        middle[version] = *(statistics.median(run[i] for run in runs) for i in range(3)), statistics.median(said)
        print(version, [round(run[0]) for run in runs], [round(run[1]) for run in runs], [round(s) for s in said], flush=True)
    python, rust = middle["Python"], middle["Rust"]
    print("\n| | Python | Rust |\n|---|---:|---:|")
    print(f"| From opening Lightsuit to a bar that can be used | {python[0]:,.0f} ms | {rust[0]:,.0f} ms |")
    print(f"| Memory of all its programs, at rest | {python[1]:,.0f} MB | {rust[1]:,.0f} MB |")
    print(f"| Programs | {python[2]:.0f} | {rust[2]:.0f} |")
    print(f"| First answer of the connector for an AI app | {python[3]:,.0f} ms | {rust[3]:,.0f} ms |")


if __name__ == "__main__":
    if not os.environ.get("CI"):
        raise SystemExit("This opens and ends Lightsuit again and again, so it only runs on a test machine.")
    main(int(sys.argv[1]) if len(sys.argv) > 1 else 7)
