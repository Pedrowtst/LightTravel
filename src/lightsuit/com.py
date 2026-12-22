# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""The few COM helpers shared by screen capture, the glass renderer and UI Automation."""

from __future__ import annotations

import ctypes as C
import uuid

PTR, U32, HR = C.c_void_p, C.c_uint32, C.HRESULT
OUT = C.POINTER(PTR)


class Guid(C.Structure):
    _fields_ = [("raw", C.c_ubyte * 16)]


def guid(text: str) -> Guid:
    return Guid.from_buffer_copy(uuid.UUID(text).bytes_le)


def method(slot: int, *args, returns=HR):
    """A COM method by vtable slot. HRESULT failures raise OSError."""
    return C.WINFUNCTYPE(returns, *args)(slot, f"slot{slot}")


_query_interface = method(0, C.POINTER(Guid), OUT)
release = method(2, returns=C.c_ulong)


def query(ptr: C.c_void_p, iid: Guid) -> C.c_void_p:
    out = PTR()
    _query_interface(ptr, C.byref(iid), C.byref(out))
    return out
