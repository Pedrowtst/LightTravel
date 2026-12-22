# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Two limits that Windows watches over, because at that moment nothing in here could.

A small program that an AI has written is stopped between two of its steps. But one step can be a single
call into Python's own machine code. Until that is over, nothing else in this process runs, not even Stop,
and it can ask for all the memory that the computer has.
"""

from __future__ import annotations

import ctypes as C
import logging
import threading
from ctypes import wintypes as W

log = logging.getLogger(__name__)

ROOM = 4_000_000_000  # bytes. Lightsuit needs less than a tenth of that
STILL_S = 20.0  # no single step of anything useful takes that long, also not on a slow computer

_kernel32 = C.WinDLL("kernel32", use_last_error=True)
_kernel32.GetCurrentProcess.restype = _kernel32.CreateJobObjectW.restype = W.HANDLE
_kernel32.SetInformationJobObject.argtypes = [W.HANDLE, C.c_int, C.c_void_p, W.DWORD]
_kernel32.AssignProcessToJobObject.argtypes = [W.HANDLE, W.HANDLE]
_kernel32.CreateTimerQueueTimer.argtypes = [
    C.POINTER(W.HANDLE), W.HANDLE, C.c_void_p, W.HANDLE, W.DWORD, W.DWORD, W.ULONG,
]  # fmt: skip
_kernel32.ChangeTimerQueueTimer.argtypes = [W.HANDLE, W.HANDLE, W.ULONG, W.ULONG]
_kernel32.DeleteTimerQueueTimer.argtypes = [W.HANDLE, W.HANDLE, W.HANDLE]


class _Limits(C.Structure):
    """JOBOBJECT_EXTENDED_LIMIT_INFORMATION, of which two fields matter here."""

    _fields_ = [
        ("_1", C.c_int64 * 2), ("flags", W.DWORD), ("_2", C.c_size_t * 2), ("_3", W.DWORD), ("_4", C.c_size_t),
        ("_5", W.DWORD * 2), ("_6", C.c_uint64 * 6), ("memory", C.c_size_t), ("_7", C.c_size_t * 3),
    ]  # fmt: skip


def limit_memory(room: int = ROOM) -> None:
    """Whatever asks for more than that fails, and not the whole computer. Apps that Lightsuit opens are free."""
    for_each_process, but_not_for_its_children = 0x100, 0x1000
    job, limits = _kernel32.CreateJobObjectW(None, None), _Limits(flags=for_each_process | but_not_for_its_children, memory=room)
    if not (
        _kernel32.SetInformationJobObject(job, 9, C.byref(limits), C.sizeof(limits))
        and _kernel32.AssignProcessToJobObject(job, _kernel32.GetCurrentProcess())
    ):
        log.warning("There is no limit for memory: %s", C.WinError(C.get_last_error()))


class Alarm:
    """Ends this process when it stands still. To be put around a program that an AI has written.

    A thread says again and again that all is well. While one step keeps Python to itself, that thread cannot
    run either. Then Windows ends the process, without any help from Python: the bar goes away, and the AI is
    told that Lightsuit has closed.
    """

    def __init__(self, seconds: float = STILL_S) -> None:
        self._seconds, self._over, self._timer = seconds, threading.Event(), W.HANDLE()

    def __enter__(self) -> Alarm:
        end, this_process = C.cast(_kernel32.TerminateProcess, C.c_void_p), W.HANDLE(-1)
        _kernel32.CreateTimerQueueTimer(C.byref(self._timer), None, end, this_process, round(self._seconds * 1000), 0, 0)
        self._thread = threading.Thread(target=self._all_is_well, name="lightsuit-alarm", daemon=True)
        self._thread.start()
        return self

    def _all_is_well(self) -> None:
        while not self._over.wait(self._seconds / 10):
            _kernel32.ChangeTimerQueueTimer(None, self._timer, round(self._seconds * 1000), 0)

    def __exit__(self, *_) -> None:
        self._over.set()
        self._thread.join()
        until_it_cannot_go_off = W.HANDLE(-1)
        _kernel32.DeleteTimerQueueTimer(None, self._timer, until_it_cannot_go_off)
