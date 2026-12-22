# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""How long an AI app waits for its connector, and how much memory that takes: Python beside Rust.

    python tests/bench_connector.py

Each number is the median of several runs. No host is started, except for a small one that only answers.
"""

import asyncio
import base64
import ctypes as C
import json
import os
import statistics
import subprocess
import sys
import tempfile
import threading
import time
from ctypes import wintypes as W
from pathlib import Path

from test_connector import ROOT, EchoDesk, built

from lightsuit import host, link

RUNS = 15
HELLO = b'{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"clientInfo":{"name":"claude-ai"}}}\n'
PICTURE = base64.b64encode(os.urandom(300_000)).decode()  # as large as a screenshot


class Entry(C.Structure):
    _fields_ = [
        ("size", W.DWORD), ("usage", W.DWORD), ("pid", W.DWORD), ("heap", C.c_size_t), ("module", W.DWORD),
        ("threads", W.DWORD), ("parent", W.DWORD), ("priority", W.LONG), ("flags", W.DWORD), ("name", W.WCHAR * 260),
    ]  # fmt: skip


def memory(pid: int) -> float:
    """What a program and those that it has started need for themselves, in MB."""
    kernel = C.WinDLL("kernel32")
    kernel.CreateToolhelp32Snapshot.restype = kernel.OpenProcess.restype = W.HANDLE
    entry, them, all_ = Entry(size=C.sizeof(Entry)), {pid}, []
    snapshot = W.HANDLE(kernel.CreateToolhelp32Snapshot(2, 0))
    while (kernel.Process32NextW if all_ else kernel.Process32FirstW)(snapshot, C.byref(entry)):
        all_.append((entry.pid, entry.parent))
    kernel.CloseHandle(snapshot)
    for _ in range(4):
        them |= {child for child, parent in all_ if parent in them}
    total = 0
    for one in them:
        handle, info = W.HANDLE(kernel.OpenProcess(0x1000, False, one)), (C.c_size_t * 10)()
        kernel.K32GetProcessMemoryInfo(handle, C.byref(info), C.sizeof(info))
        total += info[9]  # PrivateUsage. The first place holds two smaller numbers
        kernel.CloseHandle(handle)
    return total / 1e6


class DeskWithAPicture(EchoDesk):
    async def call(self, session, tool, args) -> list[dict]:
        return [{"type": "image", "data": PICTURE, "mimeType": "image/jpeg"}] if args else [{"type": "text", "text": "ok"}]


def measure(command: list) -> dict[str, float]:
    first, small, large, need = [], [], [], []
    for _ in range(RUNS):
        start = time.perf_counter()
        app = subprocess.Popen(
            command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, creationflags=subprocess.CREATE_NO_WINDOW
        )
        app.stdin.write(HELLO)
        app.stdin.flush()
        app.stdout.readline()
        first.append(1000 * (time.perf_counter() - start))
        need.append(memory(app.pid))
        for args, times in (({}, small), ({"picture": 1}, large)):
            for n in range(6):
                ask = {"id": n, "method": "tools/call", "params": {"name": "look", "arguments": args}}
                start = time.perf_counter()
                app.stdin.write(json.dumps(ask).encode() + b"\n")
                app.stdin.flush()
                app.stdout.readline()
                if n:  # the first one also connects
                    times.append(1000 * (time.perf_counter() - start))
        app.stdin.close()
        app.wait(20)
        app.stdout.close()
    return {
        "first answer, ms": statistics.median(first), "memory, MB": statistics.median(need),
        "a call and its answer, ms": statistics.median(small), "the same with a picture, ms": statistics.median(large),
    }


def main() -> None:
    with tempfile.TemporaryDirectory() as folder:
        link.DATA = Path(folder)
        os.environ["LIGHTSUIT_PIPE"] = link.PIPE = host.PIPE = rf"\\.\pipe\lightsuit-bench-{os.getpid()}"
        os.environ["PYTHONPATH"] = str(ROOT / "src")
        loop = asyncio.new_event_loop()
        threading.Thread(target=loop.run_forever, daemon=True).start()

        async def serve() -> None:
            host.Host(DeskWithAPicture(), loop, stay=True).open()

        asyncio.run_coroutine_threadsafe(serve(), loop).result()
        (scripts := Path(folder, ".venv", "Scripts")).mkdir(parents=True)
        (rust := scripts / "lightsuit-mcp.exe").write_bytes(built("lightsuit-connector", "lightsuit-mcp.exe").read_bytes())
        python = Path(sys.executable).with_name("pythonw.exe")
        code = f"import pathlib; from lightsuit import link; link.DATA = pathlib.Path({folder!r}); from lightsuit.mcp_server import main; main()"
        both = {"Python": measure([python, "-c", code]), "Rust": measure([rust])}
        for what, before in both["Python"].items():
            print(f"{what:30} Python {before:8.2f}   Rust {both['Rust'][what]:8.2f}")


if __name__ == "__main__":
    main()
