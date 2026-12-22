# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""How an AI app's MCP server reaches the host. Standard library only.

An MCP server waits on stdin. On Windows, loading a library such as numpy meanwhile can
freeze for good, because its start-up code asks about the same stdin handle. So nothing
heavy may be imported on that side.
"""

from __future__ import annotations

import json
import os
import secrets
import subprocess
import sys
import time
from multiprocessing import AuthenticationError
from multiprocessing.connection import Client, Connection
from pathlib import Path

from .place import DATA

PIPE = os.environ.get("LIGHTSUIT_PIPE", r"\\.\pipe\lightsuit-desktop")


def host_key() -> bytes:
    path = DATA / ".noca-creds" / "host-key"
    path.parent.mkdir(parents=True, exist_ok=True)
    try:
        with path.open("xb") as f:
            f.write(secrets.token_bytes(32))
    except FileExistsError:
        pass
    return path.read_bytes()


def connect(who: str, wait_s: float = 12.0) -> Connection:
    """A connection to the host, starting it first when it is not running."""
    end, started = time.monotonic() + wait_s, False
    while True:
        try:
            pipe = Client(PIPE, "AF_PIPE", authkey=host_key())
            pipe.send_bytes(json.dumps({"who": who}).encode())
            return pipe
        except AuthenticationError:
            raise RuntimeError(
                "another copy of it is open. Quit that one, or connect this app from its list."
            ) from None
        except FileNotFoundError:
            if not started:
                started = True
                _launch()
            if time.monotonic() > end:
                raise TimeoutError("Lightsuit did not start. See logs/host.log.") from None
            time.sleep(0.1)


def _launch() -> None:
    python = Path(sys.executable).with_name("pythonw.exe")
    command = [str(python if python.is_file() else sys.executable), "-m", "lightsuit.host"]
    detached, own_group, leave_job = 0x8, 0x200, 0x01000000
    for flags in (detached | own_group | leave_job, detached | own_group):
        try:
            subprocess.Popen(
                command, creationflags=flags, close_fds=True, cwd=DATA,
                stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )  # fmt: skip
            return
        except PermissionError:  # the app keeps its helpers in a job
            continue
