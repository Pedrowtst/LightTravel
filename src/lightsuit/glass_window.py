# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""The click-through layer that shows the glass over the real desktop.

It runs on its own thread at the display's refresh rate, and draws only while the glass
moves or the desktop behind it changes. Everything stays on the GPU.
"""

from __future__ import annotations

import ctypes as C
import logging
import queue
import threading
import time
from collections.abc import Callable
from ctypes import wintypes as W
from typing import Protocol

from .com import HR, OUT, PTR, U32, Guid, guid, method, query, release
from .glass import Glass, Shape
from .screen import Duplication

log = logging.getLogger(__name__)

_IID_DEVICE1 = guid("77db970f-6276-48ba-ba28-070143b4392c")
_IID_FACTORY2 = guid("50c83a1c-e072-4c48-87b0-3630fa36a6d0")
_IID_TEXTURE2D = guid("6f15aaf2-d208-4e89-9ab4-489535d34f9c")
_IID_COMPOSITION = guid("c37ea93a-e7aa-450d-b16f-9746cb0407f3")


class _SwapDesc(C.Structure):
    _fields_ = [
        (n, U32)
        for n in (
            "width height format stereo samples quality usage buffers scaling "
            "effect alpha flags"
        ).split()
    ]


# Slots from dxgi.h, dxgi1_2.h and dcomp.h.
_get_parent = method(6, C.POINTER(Guid), OUT)
_get_adapter = method(7, OUT)
_set_latency = method(12, U32)
_create_swap_chain = method(24, PTR, C.POINTER(_SwapDesc), PTR, OUT)
_present = method(8, U32, U32)
_get_buffer = method(9, U32, C.POINTER(Guid), OUT)
_commit = method(3)
_create_composition_target = method(6, PTR, W.BOOL, OUT)
_create_visual = method(7, OUT)
_set_content = method(15, PTR)
_set_root = method(3, PTR)

_user32 = C.WinDLL("user32", use_last_error=True)
_user32.CreateWindowExW.restype = PTR
_user32.CreateWindowExW.argtypes = [
    W.DWORD, W.LPCWSTR, W.LPCWSTR, W.DWORD, *[C.c_int] * 4, PTR, PTR, PTR, PTR,
]  # fmt: skip
_user32.DestroyWindow.argtypes = [PTR]
_user32.ShowWindow.argtypes = [PTR, C.c_int]
_user32.SetWindowDisplayAffinity.argtypes = [PTR, W.DWORD]
_user32.SetLayeredWindowAttributes.argtypes = [PTR, W.DWORD, C.c_ubyte, W.DWORD]
_user32.SetWindowPos.argtypes = [PTR, PTR, *[C.c_int] * 4, W.UINT]

_NO_REDIRECTION, _LAYERED, _TRANSPARENT = 0x00200000, 0x00080000, 0x20
_TOPMOST, _TOOL, _NO_ACTIVATE, _POPUP = 0x8, 0x80, 0x08000000, 0x80000000
_EXCLUDE_FROM_CAPTURE = 0x11


class Stage(Protocol):
    def step(self, dt: float) -> bool: ...
    def shapes(self) -> list[Shape]: ...
    def surfaces(self) -> list[Shape]: ...


class GlassWindow(threading.Thread):
    def __init__(self, stage: Stage, area: tuple[int, int, int, int], scale: float):
        super().__init__(name="lightsuit-glass", daemon=True)
        self.stage, self.area, self.scale = stage, area, scale
        self.after_draw: Callable[[GlassWindow], None] | None = None
        self.on_brightness: Callable[[list[float]], None] | None = None
        self.below: int | None = None  # keep the glass under this window
        self.frames = 0
        self._moving = False
        self._posts: queue.SimpleQueue[Callable[[], None]] = queue.SimpleQueue()
        self._wake = threading.Event()
        self._quit, self._moved = threading.Event(), threading.Event()
        self.ready = threading.Event()
        self._owned: list[C.c_void_p] = []

    def post(self, change: Callable[[], None]) -> None:
        """Run a change to the stage on the drawing thread, before the next frame."""
        self._posts.put(change)
        self._wake.set()

    def move_to(self, area: tuple[int, int, int, int]) -> None:
        """The display changed size or place: start over on the new one."""
        if area != self.area:
            self.area = area
            self._moved.set()
            self._wake.set()

    def close(self) -> None:
        self._quit.set()
        self._wake.set()

    def run(self) -> None:
        while not self._quit.is_set():
            try:
                self._session()
            except OSError as exc:  # the GPU was reset or the display changed
                log.warning("Glass restarted: %s", exc)
                self._quit.wait(1.0)

    def _session(self) -> None:
        self._moved.clear()
        left, top, width, height = self.area
        # One pixel short of the screen, so Windows does not treat it as a full-screen app.
        self.hwnd = _user32.CreateWindowExW(
            _NO_REDIRECTION | _LAYERED | _TRANSPARENT | _TOPMOST | _TOOL | _NO_ACTIVATE,
            "STATIC", "Lightsuit glass", _POPUP, left, top, width, height - 1,
            None, None, None, None,
        )  # fmt: skip
        if not self.hwnd:
            raise C.WinError(C.get_last_error())
        capture = self._capture = Duplication()
        try:
            _user32.SetLayeredWindowAttributes(self.hwnd, 0, 255, 2)
            if not _user32.SetWindowDisplayAffinity(self.hwnd, _EXCLUDE_FROM_CAPTURE):
                raise C.WinError(C.get_last_error())
            capture.start(self.area)
            self.glass = Glass(
                capture.device, capture.context, width, height, self.scale
            )
            if picture := getattr(self.stage, "picture", None):
                self.glass.set_helmet(*picture)
            self._attach(capture.device, width, height)
            self.ready.set()
            self._loop(capture)
        finally:
            while self._owned:
                release(self._owned.pop())
            capture.close()
            _user32.DestroyWindow(self.hwnd)

    def _own(self, ptr: C.c_void_p) -> C.c_void_p:
        self._owned.append(ptr)
        return ptr

    def _attach(self, device: C.c_void_p, width: int, height: int) -> None:
        """A transparent swap chain, composed by Windows straight onto the desktop."""
        dxgi = self._own(query(device, _IID_DEVICE1))
        _set_latency(dxgi, 1)
        adapter, factory = PTR(), PTR()
        _get_adapter(dxgi, C.byref(adapter))
        self._own(adapter)
        _get_parent(adapter, C.byref(_IID_FACTORY2), C.byref(factory))
        self._own(factory)
        flip, premultiplied, render_target = 3, 1, 0x20
        desc = _SwapDesc(
            width, height, 87, 0, 1, 0, render_target, 2, 0, flip, premultiplied, 0
        )
        self.chain, self.buffer = PTR(), PTR()
        _create_swap_chain(factory, device, C.byref(desc), None, C.byref(self.chain))
        self._own(self.chain)
        _get_buffer(self.chain, 0, C.byref(_IID_TEXTURE2D), C.byref(self.buffer))
        self._own(self.buffer)
        self.target = self._own(self.glass.target(self.buffer))

        create = C.WinDLL("dcomp").DCompositionCreateDevice
        create.restype = HR
        composition, target, visual = PTR(), PTR(), PTR()
        create(dxgi, C.byref(_IID_COMPOSITION), C.byref(composition))
        self._own(composition)
        _create_composition_target(composition, self.hwnd, True, C.byref(target))
        self._own(target)
        _create_visual(composition, C.byref(visual))
        self._own(visual)
        _set_content(visual, self.chain)
        _set_root(target, visual)
        _commit(composition)

    def _loop(self, capture: Duplication) -> None:
        message = W.MSG()
        last, shown, attached = time.perf_counter(), False, True
        retry_at = settle_at = probe_at = 0.0
        asked = False
        while not (self._quit.is_set() or self._moved.is_set()):
            while _user32.PeekMessageW(C.byref(message), None, 0, 0, 1):
                _user32.DispatchMessageW(C.byref(message))
            changed = self._run_posts()
            now = time.perf_counter()
            moving = self.stage.step(min(now - last, 1 / 30))
            last = now
            self._moving = moving
            shapes = self.stage.shapes()
            if not shapes and not moving:
                if shown:
                    self.glass.draw(self.target, [])
                    _present(self.chain, 1, 0)
                    _user32.ShowWindow(self.hwnd, 0)
                    shown = False
                self._wake.wait()  # nothing to show: no capture and no drawing
                self._wake.clear()
                last = time.perf_counter()
                continue

            fresh = False
            if attached or now >= retry_at:
                try:
                    if not attached:
                        capture.start(self.area)
                        attached = True
                    wait_ms = 0 if moving or changed or not shown else 12
                    fresh = bool(capture.poll(self._take, wait_ms))
                except OSError as exc:
                    if capture.device is None or not attached:
                        raise
                    log.info("Glass lost the desktop image: %s", exc)
                    capture.stop()
                    attached, retry_at = False, now + 0.5
            if self.on_brightness and shapes and now >= probe_at:
                if not asked:
                    self.glass.ask_brightness()
                    asked = True
                else:
                    wanted = self.stage.surfaces()
                    levels = [self.glass.brightness(s) for s in wanted]
                    if None not in levels:
                        self.on_brightness(levels)
                        asked, probe_at = False, now + 0.2
            if moving or changed or fresh or not shown:
                settle_at = now + 0.12
            elif settle_at and now >= settle_at:
                settle_at = 0.0  # one last draw, with whatever changed meanwhile
            else:
                continue
            light = getattr(self.stage, "light", (-0.5, -0.866))
            self.glass.draw(self.target, shapes, light, getattr(self.stage, "helmet", None))
            if self.after_draw:
                self.after_draw(self)
            _present(self.chain, 2 if getattr(self.stage, "ambient", False) else 1, 0)
            self.frames += 1
            if not shown:
                _user32.ShowWindow(self.hwnd, 4)  # without taking focus
                keep_place_and_size = 0x10 | 0x1 | 0x2
                for after in (-1, self.below):  # topmost, then under the text
                    if after:
                        _user32.SetWindowPos(
                            self.hwnd, after, 0, 0, 0, 0, keep_place_and_size
                        )
                shown = True

    def _run_posts(self) -> bool:
        ran = False
        while True:
            try:
                self._posts.get_nowait()()
                ran = True
            except queue.Empty:
                self._wake.clear()
                return ran

    def _take(self, texture: C.c_void_p) -> bool:
        """Copy the new desktop image. True when something other than this window changed.

        Windows reports each of our own frames as a change of exactly our window. Treating
        those as news would make the glass redraw itself for ever.
        """
        width, height = self.area[2:]
        ours = self._capture.changed_areas() == [(0, 0, width, height - 1)]
        if not (ours and self._moving and self.frames % 4):
            self.glass.set_desk(texture)
        return not ours
