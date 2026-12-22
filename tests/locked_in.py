# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""For tests that start programs: where the built ones are, and at most 1 GB of memory for each process.

Without that limit, one line such as deque([1]) * 10 ** 18 in the Python version fills the memory of the whole computer
within seconds, and other programs of the person who works on it crash.
"""

import ctypes as C
import json
import subprocess
import unittest
from ctypes import wintypes as W
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MOST = 1 << 30  # bytes
_PROCESS_MEMORY, _END_WITH_THE_JOB = 0x100, 0x2000


class _Limits(C.Structure):
    _fields_ = [
        ("times", C.c_int64 * 2), ("flags", W.DWORD), ("sets", C.c_size_t * 2), ("active", W.DWORD), ("affinity", C.c_size_t),
        ("classes", W.DWORD * 2), ("io", C.c_uint64 * 6), ("process", C.c_size_t), ("job", C.c_size_t), ("peaks", C.c_size_t * 2),
    ]  # fmt: skip


_kernel32 = C.WinDLL("kernel32", use_last_error=True)
_kernel32.CreateJobObjectW.restype = W.HANDLE
_kernel32.SetInformationJobObject.argtypes = [W.HANDLE, C.c_int, C.c_void_p, W.DWORD]
_kernel32.AssignProcessToJobObject.argtypes = [W.HANDLE, W.HANDLE]
_kernel32.CloseHandle.argtypes = [W.HANDLE]


def lock_in(process: subprocess.Popen | None = None) -> int:
    """At most 1 GB for this process, and it ends with us. None stands for ourselves and all that we start from now on.

    What comes back has to be closed with let_go(), when the process has ended.
    """
    job, itself = _kernel32.CreateJobObjectW(None, None), -1
    limits = _Limits(flags=_PROCESS_MEMORY | (_END_WITH_THE_JOB if process else 0), process=MOST)
    if not _kernel32.SetInformationJobObject(job, 9, C.byref(limits), C.sizeof(limits)):
        raise C.WinError(C.get_last_error())
    if not _kernel32.AssignProcessToJobObject(job, int(process._handle) if process else itself):
        raise C.WinError(C.get_last_error())
    return job


def let_go(job: int) -> None:
    _kernel32.CloseHandle(job)


def quietly(*command, **how) -> bytes:
    """Without a black window on the screen of whoever runs the tests."""
    return subprocess.run(
        command, check=True, capture_output=True, timeout=60, creationflags=subprocess.CREATE_NO_WINDOW, **how
    ).stdout  # fmt: skip


def built(package: str, program: str) -> Path:
    """A program of ours, if somebody has built it."""
    how = f" --example {Path(program).stem}" if program.startswith("examples") else ""
    try:
        said = quietly("cargo", "metadata", "--no-deps", "--offline", "--format-version", "1", cwd=ROOT)
        path = Path(json.loads(said)["target_directory"]) / "release" / program
        path.stat()
    except FileNotFoundError:
        raise unittest.SkipTest(f"{program} is not built: cargo build --release -p {package}{how}") from None
    return path
