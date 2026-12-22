# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""The current desktop image, read straight from the GPU.

DXGI Desktop Duplication returns the desktop as it is now on every read, however long ago
the last read was. Windows.Graphics.Capture queues frames instead, so the first read after
a pause can be old, which is unsafe for an agent that clicks on what it sees.
GDI (mss) is the fallback when duplication is unavailable.
"""

from __future__ import annotations

import ctypes as C
import io
import itertools
import logging
import threading
import time
from ctypes import wintypes as W
from collections.abc import Callable
from dataclasses import dataclass, replace
from typing import TypeVar

import mss
import numpy as np
from PIL import Image

from .com import HR, OUT, PTR, U32, guid, method, query, release
from .fast_input import ensure_dpi_aware

log = logging.getLogger(__name__)
T = TypeVar("T")

RETRY_S = 2.0  # wait before trying duplication again after it could not start
SETTLED_DIFF = 0.002  # two looks this similar mean the screen stopped moving
BUSY_S = 5.0  # how long to wait for an app that does not answer
FIRST_IMAGE_MS = 200  # a new duplication can report the pointer before its first image
_ids = itertools.count(1)  # one count for all readers, so that equal ids always mean equal pixels


@dataclass(frozen=True, slots=True)
class Shot:
    """One full-resolution image of a monitor or a window. Equal frame_ids mean equal pixels."""

    pixels: bytes  # BGRA rows, top to bottom, no padding
    width: int
    height: int
    left: int = 0
    top: int = 0
    frame_id: int = 0
    at: float = 0.0  # time.monotonic() when this was known to be current

    @classmethod
    def from_jpeg(cls, jpeg: bytes) -> Shot:
        with Image.open(io.BytesIO(jpeg)) as im:
            pixels = im.convert("RGBA").tobytes("raw", "BGRA")
            return cls(pixels, *im.size, at=time.monotonic())

    @property
    def area(self) -> tuple[int, int, int, int]:
        return self.left, self.top, self.width, self.height

    def array(self) -> np.ndarray:
        return np.frombuffer(self.pixels, np.uint8).reshape(self.height, self.width, 4)

    def image(self, max_width: int) -> Image.Image:
        size = (self.width, self.height)
        img = Image.frombytes("RGB", size, self.pixels, "raw", "BGRX")
        if self.width > max_width:
            new_h = max(1, int(self.height * (max_width / self.width)))
            img = img.resize((max_width, new_h), Image.Resampling.BILINEAR)
        return img

    def in_square(self, side: int) -> Image.Image:
        """At the top left of a grey square, and made smaller if it has to be."""
        ground = Image.new("RGB", (side, side), "grey")
        ground.paste(self.image(round(self.width / max(self.width / side, self.height / side, 1.0))))
        return ground

    @staticmethod
    def side_by_side(pictures: list[np.ndarray], width: int, gap: int = 8) -> Image.Image:
        """Several pictures of the same size in one row, each at most this wide."""
        small = [Shot(p.tobytes(), p.shape[1], p.shape[0]).image(width) for p in pictures]
        wide, high = small[0].size
        row = Image.new("RGB", (len(small) * (wide + gap) - gap, high), "white")
        for i, picture in enumerate(small):
            row.paste(picture, (i * (wide + gap), 0))
        return row

    def thumbnail(self) -> np.ndarray:
        """96x54 grayscale in 0..1 for change detection. Sampling first keeps it under 1 ms."""
        step = max(1, self.width // 480)
        sample = self.array()[::step, ::step, 2::-1]
        small = Image.fromarray(np.ascontiguousarray(sample)).convert("L")
        small = small.resize((96, 54), Image.Resampling.BOX)
        return np.asarray(small, dtype=np.float32) / 255.0


def same_spot(
    before: Shot, spot: tuple[float, float], after: Shot, to: tuple[float, float]
) -> bool:
    """Whether two pictures show the same thing around a place, wherever it is in each."""
    x, y, to_x, to_y = map(round, (*spot, *to))
    left, right = min(x, to_x, 44), min(before.width - x, after.width - to_x, 44)
    up, down = min(y, to_y, 32), min(before.height - y, after.height - to_y, 32)
    if left + right < 8 or up + down < 8 or min(left, right, up, down) < 0:
        return False
    old = before.array()[y - up : y + down, x - left : x + right, :3].astype(np.int16)
    new = after.array()[to_y - up : to_y + down, to_x - left : to_x + right, :3]
    return np.abs(old - new).mean(axis=(0, 1)).max() < 10


def edge_density(img: Image.Image) -> bytes:
    """Summarize text and edges locally. Pool high-frequency features before shrinking."""
    gray = np.asarray(
        img.convert("L").resize((384, 216), Image.Resampling.BILINEAR), dtype=np.int16
    )
    edge = np.maximum(
        np.abs(np.diff(gray, axis=1, prepend=gray[:, :1])),
        np.abs(np.diff(gray, axis=0, prepend=gray[:1, :])),
    )
    grid = np.minimum(edge * 6, 255).reshape(54, 4, 96, 4)
    return (
        (0.7 * grid.mean(axis=(1, 3)) + 0.3 * grid.max(axis=(1, 3)))
        .astype("uint8")
        .tobytes()
    )


# --- DXGI and Direct3D 11, limited to what one read needs ---------------------------------

_WAIT_TIMEOUT = C.c_long(0x887A0027).value
_IDENTITY_ROTATIONS = (0, 1)
_BGRA8, _USAGE_STAGING, _CPU_READ, _MAP_READ = 87, 3, 0x20000, 1


_IID_FACTORY1 = guid("770aae78-f26f-4dba-a829-253c83d1b387")
_IID_OUTPUT1 = guid("00cddea8-939b-4b83-a340-a685226666cc")
_IID_TEXTURE2D = guid("6f15aaf2-d208-4e89-9ab4-489535d34f9c")


class _OutputDesc(C.Structure):
    _fields_ = [
        ("name", W.WCHAR * 32),
        ("rect", W.RECT),
        ("attached", W.BOOL),
        ("rotation", U32),
        ("monitor", PTR),
    ]


class _AdapterDesc(C.Structure):
    _fields_ = [
        ("description", W.WCHAR * 128),
        ("ids", U32 * 4),
        ("memory", C.c_size_t * 3),
        ("luid", C.c_int64),
        ("flags", U32),
    ]


class _FrameInfo(C.Structure):
    _fields_ = [
        ("last_present_time", C.c_int64),  # 0 when only the pointer changed
        ("last_mouse_update_time", C.c_int64),
        ("accumulated_frames", U32),
        ("rects_coalesced", W.BOOL),
        ("protected_content_masked_out", W.BOOL),
        ("pointer_position", W.POINT),
        ("pointer_visible", W.BOOL),
        ("metadata_size", U32),
        ("pointer_shape_size", U32),
    ]


class _TextureDesc(C.Structure):
    _fields_ = [
        (name, U32)
        for name in (
            "width height mip_levels array_size format sample_count sample_quality "
            "usage bind_flags cpu_access misc_flags"
        ).split()
    ]


class _Mapped(C.Structure):
    _fields_ = [("data", PTR), ("row_pitch", U32), ("depth_pitch", U32)]


# Slots and IIDs come from dxgi.h, dxgi1_2.h and d3d11.h in the Windows SDK.
_enum_adapters1 = method(12, U32, OUT, returns=C.c_long)
_enum_outputs = method(7, U32, OUT, returns=C.c_long)
_get_adapter_desc1 = method(10, C.POINTER(_AdapterDesc))
_get_output_desc = method(7, C.POINTER(_OutputDesc))
_duplicate_output = method(22, PTR, OUT)
_acquire_next_frame = method(8, U32, C.POINTER(_FrameInfo), OUT, returns=C.c_long)
_get_dirty_rects = method(9, U32, C.POINTER(W.RECT), C.POINTER(U32), returns=C.c_long)
_release_frame = method(14, returns=C.c_long)
_create_texture2d = method(5, C.POINTER(_TextureDesc), PTR, OUT)
_get_device_removed_reason = method(39, returns=C.c_long)
_get_texture_desc = method(10, C.POINTER(_TextureDesc), returns=None)
_map = method(14, PTR, U32, U32, U32, C.POINTER(_Mapped))
_unmap = method(15, PTR, U32, returns=None)
_copy_resource = method(47, PTR, PTR, returns=None)


def _find_output(area: tuple[int, int, int, int]) -> tuple[C.c_void_p, C.c_void_p]:
    """The adapter and output showing this area. On a hybrid laptop it is often the slower GPU."""
    create_factory = C.WinDLL("dxgi").CreateDXGIFactory1
    create_factory.restype = HR
    factory = PTR()
    create_factory(C.byref(_IID_FACTORY1), C.byref(factory))
    try:
        for a in itertools.count():
            adapter = PTR()
            if _enum_adapters1(factory, a, C.byref(adapter)) < 0:
                raise OSError(f"No GPU output shows the monitor at {area}")
            for o in itertools.count():
                output, desc = PTR(), _OutputDesc()
                if _enum_outputs(adapter, o, C.byref(output)) < 0:
                    break
                _get_output_desc(output, C.byref(desc))
                r = desc.rect
                if (r.left, r.top, r.right - r.left, r.bottom - r.top) == area:
                    if desc.rotation in _IDENTITY_ROTATIONS:
                        return adapter, output
                    release(output)
                    release(adapter)
                    raise OSError("Rotated displays use GDI")
                release(output)
            release(adapter)
    finally:
        release(factory)


class Duplication:
    """Desktop Duplication of one monitor. Screen serializes every call."""

    def __init__(self) -> None:
        self._luid: int | None = None
        self.device = self.context = self._dup = self._staging = None
        self._has_image = False

    def start(self, area: tuple[int, int, int, int]) -> None:
        """Attach to a monitor. The device is kept: creating one takes about 0.4 s."""
        self.stop()
        if self.device and _get_device_removed_reason(self.device) < 0:
            self.close()
        adapter, output = _find_output(area)
        output1 = None
        try:
            desc = _AdapterDesc()
            _get_adapter_desc1(adapter, C.byref(desc))
            if desc.luid != self._luid:
                self.close()
                self._create_device(adapter)
                self._luid = desc.luid
            output1 = query(output, _IID_OUTPUT1)
            dup = PTR()
            _duplicate_output(output1, self.device, C.byref(dup))
            self._dup = dup
        finally:
            for ptr in (output1, output, adapter):
                if ptr:
                    release(ptr)
        self.area = area

    def _create_device(self, adapter: C.c_void_p) -> None:
        create_device = C.WinDLL("d3d11").D3D11CreateDevice
        create_device.restype = HR
        device, context = PTR(), PTR()
        create_device(
            adapter, 0, None, 0, None, 0, 7, C.byref(device), None, C.byref(context)
        )
        self.device, self.context = device, context

    def refresh(self) -> bool:
        """Copy the desktop aside on the GPU if it changed since the last call."""
        return bool(self.poll(self._set_aside))

    def poll(self, use: Callable[[C.c_void_p], T], wait_ms: int = 0) -> T | None:
        """Pass the desktop texture to use() if it changed since the last call."""
        deadline = time.monotonic() + FIRST_IMAGE_MS / 1000
        while True:
            if not self._has_image:
                wait_ms = max(0, round((deadline - time.monotonic()) * 1000))
            info, resource = _FrameInfo(), PTR()
            hr = _acquire_next_frame(
                self._dup, wait_ms, C.byref(info), C.byref(resource)
            )
            if hr == _WAIT_TIMEOUT and self._has_image:
                return None
            if hr < 0:
                raise OSError(f"AcquireNextFrame failed (0x{hr & 0xFFFFFFFF:08x})")
            try:
                # The first frame of a duplication, and every pointer-only update,
                # carries no new image.
                if info.last_present_time:
                    result = self._use(resource, use)
                    self._has_image = True
                    return result
            finally:
                release(resource)
                _release_frame(self._dup)
            wait_ms = 0

    def changed_areas(self) -> list[tuple[int, int, int, int]]:
        """Where this image differs from the last one. Only valid inside poll()."""
        rects, size = (W.RECT * 64)(), U32()
        if _get_dirty_rects(self._dup, C.sizeof(rects), rects, C.byref(size)) < 0:
            return [(0, 0, *self.area[2:])]
        count = size.value // C.sizeof(W.RECT)
        return [(r.left, r.top, r.right, r.bottom) for r in rects[:count]]

    def _use(self, resource: C.c_void_p, use: Callable[[C.c_void_p], T]) -> T:
        texture = query(resource, _IID_TEXTURE2D)
        try:
            desc = _TextureDesc()
            _get_texture_desc(texture, C.byref(desc))
            # Copies silently do nothing when the sizes differ.
            if (desc.width, desc.height, desc.format) != (*self.area[2:], _BGRA8):
                raise OSError("The desktop image does not match the monitor")
            return use(texture)
        finally:
            release(texture)

    def _set_aside(self, texture: C.c_void_p) -> bool:
        if self._staging is None:
            desc = _TextureDesc(
                *self.area[2:], 1, 1, _BGRA8, 1, 0, _USAGE_STAGING, 0, _CPU_READ, 0
            )
            staging = PTR()
            _create_texture2d(self.device, C.byref(desc), None, C.byref(staging))
            self._staging = staging
        _copy_resource(self.context, self._staging, texture)
        return True

    def pixels(self) -> bytes:
        """The image set aside last."""
        _, _, width, height = self.area
        row, view = width * 4, _Mapped()
        _map(self.context, self._staging, 0, _MAP_READ, 0, C.byref(view))
        try:
            if view.row_pitch == row:
                return C.string_at(view.data, row * height)
            return b"".join(
                C.string_at(view.data + y * view.row_pitch, row) for y in range(height)
            )
        finally:
            _unmap(self.context, self._staging, 0)

    def stop(self) -> None:
        """Detach from the monitor but keep the device."""
        for ptr in (self._staging, self._dup):
            if ptr:
                release(ptr)
        self._staging = self._dup = None
        self._has_image = False

    def close(self) -> None:
        self.stop()
        for ptr in (self.context, self.device):
            if ptr:
                release(ptr)
        self.context = self.device = self._luid = None


class Screen:
    """Reads one monitor from any thread, and always returns its current image."""

    def __init__(self, monitor_index: int = 1) -> None:
        ensure_dpi_aware()
        self.monitor_index = monitor_index
        self.backend = "gdi"
        self._lock = threading.Lock()
        self._dup = Duplication()
        self._last: Shot | None = None
        self._retry_at = 0.0
        self._warned = False

    def grab(self) -> Shot:
        with self._lock:
            # Resolution changes, the lock screen and UAC prompts end a duplication.
            # Reattach once at once, then use GDI for a while before trying again.
            for attempt in range(2):
                if self.backend == "gdi" and time.monotonic() < self._retry_at:
                    break
                try:
                    if self.backend == "gdi":
                        with mss.MSS() as sct:
                            self._dup.start(self._area(sct))
                        self.backend = "dxgi"
                    pixels = self._dup.pixels() if self._dup.refresh() else None
                except OSError as exc:
                    self._detach(exc, final=attempt == 1)
                    continue
                if pixels is None:
                    self._last = replace(self._last, at=time.monotonic())
                else:
                    self._last = self._shot(pixels, self._dup.area)
                return self._last
            return self._grab_gdi()

    def close(self) -> None:
        with self._lock:
            self._dup.close()
            self.backend, self._last = "gdi", None

    def _detach(self, exc: OSError, final: bool) -> None:
        self._dup.stop()
        self.backend = "gdi"
        if final:
            self._retry_at = time.monotonic() + RETRY_S
            if not self._warned:
                self._warned = True
                log.warning("Fast screen capture unavailable, using GDI: %s", exc)

    def _shot(self, pixels: bytes, area: tuple[int, int, int, int]) -> Shot:
        left, top, width, height = area
        return Shot(
            pixels, width, height, left, top, next(_ids), time.monotonic()
        )

    def _area(self, sct: mss.MSS) -> tuple[int, int, int, int]:
        monitors = sct.monitors
        index = self.monitor_index if 0 <= self.monitor_index < len(monitors) else 1
        mon = monitors[index]
        return mon["left"], mon["top"], mon["width"], mon["height"]

    def _grab_gdi(self) -> Shot:
        with mss.MSS() as sct:
            area = self._area(sct)
            keys = ("left", "top", "width", "height")
            raw = sct.grab(dict(zip(keys, area)))
            self._last = self._shot(bytes(raw.raw), area)
            return self._last


def settled(
    screen: Screen, since: Shot, limit_s: float = 1.6, answers: Callable[[], bool] = lambda: True
) -> Shot:
    """The screen once it has reacted to an action and stopped moving.

    An app that is busy, with saving for example, stands still as well. So that only counts from when it answers.
    """
    start = still_from = time.monotonic()
    end = start + limit_s
    before, seen, seen_id = since.thumbnail(), since.thumbnail(), since.frame_id
    while True:
        time.sleep(0.03)
        asked = time.monotonic()
        if not answers():
            end = max(end, min(asked + limit_s, start + BUSY_S))
        if (now := time.monotonic()) - asked > 0.03:
            still_from = now
        shot, now = screen.grab(), time.monotonic()
        if shot.frame_id != seen_id:
            look = shot.thumbnail()
            if np.abs(look - seen).mean() >= SETTLED_DIFF:
                still_from = now
            seen, seen_id = look, shot.frame_id
        reacted = np.abs(seen - before).mean() >= SETTLED_DIFF
        patience = 0.14 if reacted else 0.34  # some apps need a moment to respond
        if now >= end or now - still_from >= patience:
            return shot


_screens: dict[int, Screen] = {}
_screens_lock = threading.Lock()


def shared_screen(monitor_index: int = 1) -> Screen:
    """Windows allows one duplication of a monitor per process, so every reader shares it."""
    with _screens_lock:
        if monitor_index not in _screens:
            _screens[monitor_index] = Screen(monitor_index)
        return _screens[monitor_index]


def grab_screen(monitor_index: int = 1) -> Shot:
    return shared_screen(monitor_index).grab()
