# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""The picture of one window, also while other windows cover it.

Windows hands over a new picture each time the window draws, with its open menus and lists in
it. No other window can ever be part of it. So an AI that works beside the person sees the
window it works in, and nothing of theirs.

Not every version of Windows does that for dialogs and menus. Those are printed (printer.py).
"""

from __future__ import annotations

import ctypes as C
import logging
import threading
import time
from collections.abc import Callable
from dataclasses import replace

import numpy as np

from .com import HR, OUT, PTR, U32, Guid, guid, method, query, release
from .printer import print_parts, print_window
from .screen import (
    _BGRA8,
    _CPU_READ,
    _MAP_READ,
    _USAGE_STAGING,
    Shot,
    _copy_resource,
    _create_texture2d,
    _get_texture_desc,
    _ids,
    _map,
    _Mapped,
    _TextureDesc,
    _unmap,
)
from .win_control import app_inside, frame_of, menus_of, title_of, why_unseen

log = logging.getLogger(__name__)

FIRST_PICTURE_S = 1.0  # a window that has just opened may take a moment to draw
WAKES_S = 0.8  # and so may a page that was asleep
PRINT_AGAIN_S = 0.015  # printing keeps the other program busy, so not more often


class Unseen(Exception):
    """There is no picture of the window. The text says why, and the hint what an AI can do about it."""

    HINT = ' Use focus to bring it back, or call look with window "screen" to see everything.'

    def __init__(self, text: str, hint: str = HINT) -> None:
        super().__init__(text)
        self.hint = hint


class _Size(C.Structure):
    _fields_ = [("width", C.c_int), ("height", C.c_int)]


# Interface ids and slots from the Windows SDK and from this system's own metadata.
_IID_DXGI_DEVICE = guid("54ec77fa-1377-44e6-8c32-88fd5f44c84c")
_IID_DIRECT3D_DEVICE = guid("a37624ab-8d5f-4650-9d3e-9eae3d9bc670")
_IID_DXGI_ACCESS = guid("a9b3d012-3df2-4ee3-b8d1-8695f457d3c1")
_IID_TEXTURE2D = guid("6f15aaf2-d208-4e89-9ab4-489535d34f9c")
_IID_ITEM = guid("79c3f95b-31f7-4ec2-a464-632ef5d30760")
_IID_ITEM_INTEROP = guid("3628e81b-3cac-4c60-b7f4-23ce0e0c3356")
_IID_POOL_STATICS2 = guid("589b103f-6bbc-5df5-a991-02e28b3b66d5")
_IID_CLOSABLE = guid("30d5a829-7fa4-4026-83bb-d75bae4ea99e")
_IID_MARSHAL = guid("00000003-0000-0000-c000-000000000046")
_FLAGS = (  # session settings, which newer versions of Windows have more of
    (guid("2c39ae40-7d2e-5044-804e-8b6799d4cf9e"), False),  # the person's pointer in the picture
    (guid("f2cdd966-22ae-5ea1-9596-3a289344c3be"), False),  # a yellow border on the screen
)
_IID_MIN_INTERVAL = guid("67c0ea62-1f85-5061-925a-239be0ac09cb")

_create_for_window = method(3, PTR, C.POINTER(Guid), OUT)
_get_item_size = method(7, C.POINTER(_Size))
_create_free_threaded = method(6, PTR, C.c_int, C.c_int, _Size, OUT)
_recreate = method(6, PTR, C.c_int, C.c_int, _Size)
_try_get_next_frame = method(7, OUT)
_add_frame_arrived = method(8, PTR, C.POINTER(C.c_int64))
_create_session = method(10, PTR, OUT)
_start_capture = method(6)
_put_flag, _put_interval = method(7, C.c_ubyte), method(7, C.c_int64)
_get_surface = method(6, OUT)
_get_frame_time = method(7, C.POINTER(C.c_int64))
_get_content_size = method(8, C.POINTER(_Size))
_get_interface = method(3, C.POINTER(Guid), OUT)
_close = method(6)

_combase = C.OleDLL("combase")
_combase.WindowsCreateString.argtypes = [C.c_wchar_p, U32, OUT]
_combase.WindowsDeleteString.argtypes = [PTR]
_combase.RoGetActivationFactory.argtypes = [PTR, C.POINTER(Guid), OUT]


def _factory(name: str, iid: Guid) -> C.c_void_p:
    text, factory = PTR(), PTR()
    _combase.WindowsCreateString(name, len(name), C.byref(text))
    try:
        _combase.RoGetActivationFactory(text, C.byref(iid), C.byref(factory))
    finally:
        _combase.WindowsDeleteString(text)
    return factory


class _Gpu:
    """What every window's capture needs. Making it takes half a second, so it is kept."""

    def __init__(self) -> None:
        # These objects die with the last thread that uses COM, unless Windows is asked to wait.
        _combase.CoIncrementMTAUsage(C.byref(PTR()))
        d3d11, hardware, bgra = C.WinDLL("d3d11"), 1, 0x20
        d3d11.D3D11CreateDevice.restype = HR
        d3d11.CreateDirect3D11DeviceFromDXGIDevice.restype = HR
        self.device, self.context, inspectable = PTR(), PTR(), PTR()
        d3d11.D3D11CreateDevice(
            None, hardware, None, bgra, None, 0, 7,
            C.byref(self.device), None, C.byref(self.context),
        )  # fmt: skip
        dxgi = query(self.device, _IID_DXGI_DEVICE)
        d3d11.CreateDirect3D11DeviceFromDXGIDevice(dxgi, C.byref(inspectable))
        release(dxgi)
        self.winrt = query(inspectable, _IID_DIRECT3D_DEVICE)
        release(inspectable)
        capture = "Windows.Graphics.Capture."
        self.items = _factory(capture + "GraphicsCaptureItem", _IID_ITEM_INTEROP)
        self.pools = _factory(capture + "Direct3D11CaptureFramePool", _IID_POOL_STATICS2)
        self.lock = threading.Lock()  # its context serves one thread at a time


_gpu: _Gpu | None = None
_gpu_lock = threading.Lock()


def prepare() -> _Gpu:
    """The first call takes half a second. Call it early, from a thread that can wait."""
    global _gpu
    with _gpu_lock:
        if _gpu is None:
            _gpu = _Gpu()
        return _gpu


_QUERY = C.WINFUNCTYPE(C.c_long, PTR, C.POINTER(Guid), OUT)
_COUNT = C.WINFUNCTYPE(C.c_ulong, PTR)
_INVOKE = C.WINFUNCTYPE(C.c_long, PTR, PTR, PTR)
_NO_INTERFACE = C.c_long(0x80004002).value


def _ask(this, iid, out):
    if bytes(iid.contents.raw) == bytes(_IID_MARSHAL.raw):
        out[0] = None
        return _NO_INTERFACE
    out[0] = this
    return 0


def _invoke(this, *_):
    try:
        if told := _told.get(this):
            told()
    except Exception as exc:  # nothing may escape into Windows
        log.warning("A picture was lost: %s", exc)
    return 0


# A COM object with one method, which Windows calls for every new picture. Windows lets go of it on
# a thread of its own, a moment after the recording has ended. So none is ever taken back: they
# share their methods, and what stays of each is the size of a pointer.
_METHODS = _QUERY(_ask), _COUNT(lambda _: 2), _COUNT(lambda _: 1), _INVOKE(_invoke)
_TABLE = (PTR * len(_METHODS))(*[C.cast(m, PTR) for m in _METHODS])
_listeners: list[C.c_void_p] = []
_told: dict[int, Callable[[], None]] = {}  # who hears of a new picture, by the listener's address


def _listener(told: Callable[[], None]) -> C.c_void_p:
    _listeners.append(PTR(C.addressof(_TABLE)))
    address = C.addressof(_listeners[-1])
    _told[address] = told
    return PTR(address)


class WindowScreen:
    """Reads one window from any thread, the way Screen reads a monitor."""

    def __init__(self, window: int) -> None:
        self.window, self.title, self._gpu = window, title_of(window), prepare()
        self._inside = app_inside(window)
        self._check()
        self._first = threading.Event()
        self._staging = self._pool = self._session = None
        self._listener = PTR()
        self._printed: np.ndarray | None = None  # the picture, if Windows does not record it
        self._prints, self._print_at, self._closed = False, 0.0, False
        self._menus_too = True
        self._room = self._size = (0, 0)  # of the texture, and of the picture in it
        self._frames = self._read = 0
        self._when = 0.0
        self._last: Shot | None = None
        self._open()

    def _open(self) -> None:
        gpu, item, size = self._gpu, PTR(), _Size()
        pool, session, token = PTR(), PTR(), C.c_int64()
        try:
            _create_for_window(gpu.items, self.window, C.byref(_IID_ITEM), C.byref(item))
        except OSError:  # a dialog, in many versions of Windows
            self._prints = True
            self._print(FIRST_PICTURE_S)
            return
        _get_item_size(item, C.byref(size))
        self._asked = (size.width, size.height)
        _create_free_threaded(gpu.pools, gpu.winrt, _BGRA8, 2, size, C.byref(pool))
        self._listener = _listener(self._arrived)
        _add_frame_arrived(pool, self._listener, C.byref(token))
        _create_session(pool, item, C.byref(session))
        release(item)
        self._pool, self._session = pool, session
        for iid, wanted in _FLAGS:
            self._set(iid, _put_flag, wanted)
        # Never IncludeSecondaryWindows. Windows 11 24H2 leaves the open menus out all the same, and lets other windows in
        # that open above this one. So the menus are printed over the picture.
        self._menus_too = False
        self._set(_IID_MIN_INTERVAL, _put_interval, 10_000)  # up to 1,000 pictures a second
        _start_capture(session)

    def _set(self, iid: Guid, put, value) -> bool:
        try:
            setting = query(self._session, iid)
        except OSError:
            return False  # this version of Windows does not have it
        put(setting, value)
        release(setting)
        return True

    def _print(self, patience: float = 0.3) -> None:
        """What _keep does with a picture from Windows, for a window that has to be asked."""
        if self._closed:
            return
        end = time.monotonic() + patience
        while (picture := print_window(self.window)) is None:
            self._check()
            if time.monotonic() >= end:
                raise Unseen(f"Windows does not show “{self.title}” to other apps.")
            time.sleep(0.03)
        when = time.perf_counter()
        with self._gpu.lock:
            self._print_at = when + PRINT_AGAIN_S
            if self._printed is None or not np.array_equal(self._printed, picture):
                self._printed, self._size = picture, picture.shape[1::-1]
                self._when = when
                self._frames += 1
        self._first.set()

    def _arrived(self) -> None:
        """Keep a copy of the newest picture on the GPU. Runs on a thread of Windows."""
        with self._gpu.lock:
            while self._pool:
                frame = PTR()
                _try_get_next_frame(self._pool, C.byref(frame))
                if not frame:
                    return
                try:
                    self._keep(frame)
                finally:
                    _shut(frame)

    def _keep(self, frame: C.c_void_p) -> None:
        size, when, desc = _Size(), C.c_int64(), _TextureDesc()
        surface, texture = PTR(), PTR()
        _get_content_size(frame, C.byref(size))
        _get_frame_time(frame, C.byref(when))
        _get_surface(frame, C.byref(surface))
        access = query(surface, _IID_DXGI_ACCESS)
        _get_interface(access, C.byref(_IID_TEXTURE2D), C.byref(texture))
        _get_texture_desc(texture, C.byref(desc))
        if (desc.width, desc.height) != self._room:
            if self._staging:
                release(self._staging)
            self._room, staging = (desc.width, desc.height), PTR()
            like = _TextureDesc(*self._room, 1, 1, _BGRA8, 1, 0, _USAGE_STAGING, 0, _CPU_READ, 0)
            _create_texture2d(self._gpu.device, C.byref(like), None, C.byref(staging))
            self._staging = staging
        _copy_resource(self._gpu.context, self._staging, texture)
        for part in (texture, access, surface):
            release(part)
        whole = size.width, size.height
        self._size = min(whole[0], self._room[0]), min(whole[1], self._room[1])
        self._when = when.value / 1e7  # the same clock as time.perf_counter()
        self._frames += 1
        self._first.set()
        if whole != self._asked:  # the window was resized, so the next pictures need more room
            self._asked = whole
            _recreate(self._pool, self._gpu.winrt, _BGRA8, 2, size)

    def wake(self, action: Callable[[], bool]) -> bool:
        """Do what may wake the window up. When it did, wait for the first thing it draws."""
        if self._prints:
            return action()
        self._first.wait(0.15)  # what it drew before it fell asleep
        seen, end = self._frames, time.monotonic() + WAKES_S
        if not action():
            return False
        while self._frames == seen and time.monotonic() < end:
            time.sleep(0.003)
        return True

    def grab(self) -> Shot:
        """The window as it is now, and where it is on the screen."""
        self._check()
        if self._prints:
            self._print()
        if not self._first.wait(FIRST_PICTURE_S):
            raise Unseen(f"“{self.title}” has not drawn anything yet.")
        left, top, _, _ = frame_of(self.window)
        with self._gpu.lock:
            now = time.monotonic()
            if self._last and self._read == self._frames:
                self._last = replace(self._last, left=left, top=top, at=now)
            else:
                pixels = self._pixels((0, 0, *self._size))
                self._read = self._frames
                self._last = Shot(pixels, *self._size, left, top, next(_ids), now)
            shot = self._last
        if self._menus_too or not menus_of(self.window):
            return shot
        picture = shot.array().copy()
        print_parts(self.window, picture, (left, top, left + shot.width, top + shot.height))
        return replace(shot, pixels=picture.tobytes(), frame_id=next(_ids))

    def watch(
        self, area: tuple[int, int, int, int], seen: int = 0
    ) -> tuple[bytes, float, int] | None:
        """One area (left, top, right, bottom) if the window has drawn since picture seen.

        Also says when that picture was made, on time.perf_counter()'s clock, and its number.
        """
        if self._prints:
            time.sleep(max(0.0, self._print_at - time.perf_counter()))
            self._print()
        if self._frames == seen or not self._first.is_set():
            self._check()
            return None
        with self._gpu.lock:
            if area[2] > self._size[0] or area[3] > self._size[1]:
                raise Unseen(f"“{self.title}” has become smaller.")
            return self._pixels(area), self._when, self._frames

    def _check(self) -> None:
        if why := why_unseen(self.window):
            raise Unseen(f"“{self.title}” {why}.")
        self.title = title_of(self.window) or self.title
        if (inside := app_inside(self.window)) != self._inside:
            self._inside = inside  # what was recorded until now stays a frame with a start picture
            self._end()
            self._open()

    def _pixels(self, area: tuple[int, int, int, int]) -> bytes:
        left, top, right, bottom = area
        if self._printed is not None:
            return self._printed[top:bottom, left:right].tobytes()
        if not self._staging:
            raise Unseen(f"Lightsuit has stopped looking at “{self.title}”.")
        row, view = (right - left) * 4, _Mapped()
        context = self._gpu.context
        _map(context, self._staging, 0, _MAP_READ, 0, C.byref(view))
        try:
            if row == view.row_pitch:
                return C.string_at(view.data + top * row, row * (bottom - top))
            start = view.data + left * 4
            return b"".join(
                C.string_at(start + y * view.row_pitch, row) for y in range(top, bottom)
            )
        finally:
            _unmap(context, self._staging, 0)

    def close(self) -> None:
        self._closed = True
        self._end()

    def _end(self) -> None:
        self._first.clear()
        with self._gpu.lock:
            pool, session, staging = self._pool, self._session, self._staging
            self._pool = self._session = self._staging = self._printed = None
            self._room = (0, 0)
        _told.pop(self._listener.value, None)
        for part in (session, pool):
            if part:
                _shut(part)
        if staging:
            release(staging)


def _shut(part: C.c_void_p) -> None:
    closable = query(part, _IID_CLOSABLE)
    _close(closable)
    release(closable)
    release(part)
