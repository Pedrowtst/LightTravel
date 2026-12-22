# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Overlay process, annotation canvas and event bridge.

Runs in an isolated PySide6 subprocess communicating via JSON lines over stdin/stdout.
"""

from __future__ import annotations

import asyncio
import contextlib
import ctypes
import ctypes.wintypes
import datetime
import json
import math
import os
import queue
import subprocess
import sys
import threading
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Callable

from .place import ASSETS, DATA

WDA_EXCLUDEFROMCAPTURE = 0x00000011
WM_MOUSEACTIVATE = 0x0021
MA_NOACTIVATE = 3
APP_USER_MODEL_ID = "Lightsuit.Desktop"
LOGS_DIR = DATA / "logs"
HANGS_S = 90.0  # after this long, a bar that is still not there never comes


def _set_windows_app_id() -> None:
    if os.name != "nt":
        return
    try:
        ctypes.windll.shell32.SetCurrentProcessExplicitAppUserModelID(APP_USER_MODEL_ID)
    except Exception:
        pass


def _exclude_from_capture(hwnd: int) -> None:
    if os.name != "nt" or not hwnd:
        return
    try:
        ctypes.windll.user32.SetWindowDisplayAffinity(
            ctypes.c_void_p(hwnd), ctypes.c_uint(WDA_EXCLUDEFROMCAPTURE)
        )
    except Exception:
        pass


class ScreenOverlay:
    """Parent-side async-friendly bridge to the process that shows the glass bar and the AI's cursor."""

    def __init__(
        self,
        enabled: bool = True,
        on_event: Callable[[dict[str, Any]], None] | None = None,
        loop: asyncio.AbstractEventLoop | None = None,
        assistant: bool = True,
        calm: bool = False,
    ) -> None:
        self.assistant = assistant
        self.calm = calm  # start without taking the keyboard from what the person does
        self._cursor: tuple[float, float] | None = None  # where the glass cursor is
        self.enabled = enabled and (os.name == "nt")
        self._on_event = on_event
        self._listeners: list[Callable[[dict[str, Any]], None]] = []
        self._loop = loop
        self._proc: subprocess.Popen[str] | None = None
        self._reader_thread: threading.Thread | None = None
        self._writer_thread: threading.Thread | None = None
        self._stderr_file: Any = None
        self._lock = threading.Lock()
        self._audio_lock = threading.Lock()
        self._pending_audio_level: float | None = None
        self._audio_flush_queued = False
        self._send_queue: queue.Queue[dict[str, Any] | None] = queue.Queue(maxsize=256)
        self._ready_event = threading.Event()  # it is there, or it has ended
        self._opened = False
        self._stopping = False
        self.screen_w = 1920
        self.screen_h = 1080
        self.dpr = 1.0

    def set_event_handler(
        self,
        on_event: Callable[[dict[str, Any]], None],
        loop: asyncio.AbstractEventLoop | None = None,
    ) -> None:
        self._on_event = on_event
        if loop is not None:
            self._loop = loop

    def listen(self, on_event: Callable[[dict[str, Any]], None]) -> None:
        """Another part of Lightsuit that wants to know what the person pressed."""
        self._listeners.append(on_event)

    def _log_stderr_note(self, message: str) -> None:
        stamp = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
        line = f"[{stamp}] {message}\n"
        try:
            LOGS_DIR.mkdir(parents=True, exist_ok=True)
            with (LOGS_DIR / "overlay.stderr.log").open("a", encoding="utf-8") as fh:
                fh.write(line)
        except Exception:
            pass

    def _deliver_event(self, event):
        # The agent may replace the startup queue while imports block the loop.
        for listener in (self._on_event, *self._listeners):
            if listener:
                listener(event)

    def _dispatch_event(self, event: dict[str, Any]) -> None:
        if self._loop is not None and self._loop.is_running():
            try:
                self._loop.call_soon_threadsafe(self._deliver_event, event)
            except Exception:
                pass
        else:
            try:
                self._deliver_event(event)
            except Exception:
                pass

    def start(self) -> None:
        """Open the bar, however long this computer takes. Once more if it ends before it is there."""
        if not self.enabled or self._proc is not None:
            return
        for again in (True, False):
            self._launch()
            self._ready_event.wait(HANGS_S)
            if self._opened:
                return
            with contextlib.suppress(subprocess.TimeoutExpired):
                self._proc.wait(0.5)
            code = self._proc.returncode
            why = f"was not there after {HANGS_S:g} s" if code is None else f"ended with {code}"
            self._log_stderr_note(f"The bar {why}")
            self.stop()
            if code is None or not again:
                raise RuntimeError(f"The bar {why}. Its own words are in {LOGS_DIR / 'overlay.stderr.log'}")

    def _launch(self) -> None:
        self._stopping = self._opened = False
        self._ready_event.clear()

        # Drain any stale commands from a previous run
        while True:
            try:
                self._send_queue.get_nowait()
            except queue.Empty:
                break
        with self._audio_lock:
            self._pending_audio_level = None
            self._audio_flush_queued = False

        stderr_target: Any = subprocess.DEVNULL
        try:
            LOGS_DIR.mkdir(parents=True, exist_ok=True)
            log_path = LOGS_DIR / "overlay.stderr.log"
            fh = log_path.open("a", encoding="utf-8")
            stamp = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
            fh.write(f"\n=== Overlay worker launch {stamp} ===\n")
            fh.flush()
            self._stderr_file = fh
            stderr_target = fh
        except Exception:
            self._stderr_file = None
            stderr_target = subprocess.DEVNULL

        exe = sys.executable
        if os.name == "nt":
            pyw = Path(sys.executable).with_name("pythonw.exe")
            if pyw.is_file():
                exe = str(pyw)

        creationflags = subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0
        rust = os.environ.get("LIGHTSUIT_BAR")  # the same bar as a program of its own, see docs/rust.md
        self._proc = subprocess.Popen(
            ([rust] if rust else [exe, "-X", "utf8", "-m", "lightsuit.overlay"])
            + ([] if self.assistant else ["--guest"])
            + (["--calm"] if self.calm else []),
            env={
                k: v
                for k, v in os.environ.items()
                if k not in {"GEMINI_API_KEY", "GOOGLE_API_KEY"}
            },
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=stderr_target,
            text=True,
            encoding="utf-8",
            bufsize=1,
            creationflags=creationflags,
        )
        self._writer_thread = threading.Thread(
            target=self._writer_loop, name="lightsuit-hud-writer", daemon=True
        )
        self._writer_thread.start()
        self._reader_thread = threading.Thread(
            target=self._read_events, name="lightsuit-hud-reader", daemon=True
        )
        self._reader_thread.start()

    def _writer_loop(self) -> None:
        while True:
            item = self._send_queue.get()
            if item is None:
                return
            if item.get("cmd") == "_flush_audio":
                with self._audio_lock:
                    lvl = self._pending_audio_level
                    self._pending_audio_level = None
                    self._audio_flush_queued = False
                if lvl is None:
                    continue
                item = {"cmd": "audio_level", "level": lvl}

            with self._lock:
                proc = self._proc
                if proc is None or proc.poll() is not None or proc.stdin is None:
                    if item.get("cmd") == "quit":
                        return
                    continue
                try:
                    proc.stdin.write(json.dumps(item, ensure_ascii=False) + "\n")
                    proc.stdin.flush()
                except Exception:
                    return
                if item.get("cmd") == "quit":
                    return

    def _read_events(self) -> None:
        proc = self._proc
        if proc is None or proc.stdout is None:
            return
        try:
            for raw in proc.stdout:
                line = raw.strip()
                if not line:
                    continue
                try:
                    event = json.loads(line)
                except Exception:
                    continue
                if event.get("event") == "ready":
                    self.screen_w = int(event.get("screen_w", 1920))
                    self.screen_h = int(event.get("screen_h", 1080))
                    self.dpr = max(0.5, float(event.get("dpr", 1.0)))
                    self._opened = True
                    self._ready_event.set()
                    continue
                self._dispatch_event(event)
        finally:
            self._ready_event.set()
            if self._opened and not self._stopping:
                with contextlib.suppress(Exception):
                    proc.wait(timeout=0.5)
                rc = proc.returncode
                self._log_stderr_note(
                    f"Overlay worker exited unexpectedly (returncode={rc})"
                )
                self._dispatch_event({"event": "overlay_exited", "code": rc})

    def _send(self, payload: dict[str, Any]) -> None:
        if not self.enabled or self._stopping:
            return
        proc = self._proc
        if proc is None or proc.poll() is not None:
            return
        try:
            self._send_queue.put_nowait(payload)
        except queue.Full:
            # Drop the oldest queued message to keep the event loop 100% non-blocking
            with contextlib.suppress(queue.Empty):
                self._send_queue.get_nowait()
            with contextlib.suppress(queue.Full):
                self._send_queue.put_nowait(payload)

    def close(self) -> None:
        """End everything, as if the person had chosen Quit."""
        self._dispatch_event({"event": "close"})

    def stop(self) -> None:
        self._stopping = True
        with self._lock:
            proc = self._proc
            self._proc = None

        # Wake & exit writer cleanly
        while True:
            try:
                self._send_queue.get_nowait()
            except queue.Empty:
                break
        with contextlib.suppress(queue.Full):
            self._send_queue.put_nowait(None)

        if self._writer_thread is not None and self._writer_thread.is_alive():
            self._writer_thread.join(timeout=0.6)
        self._writer_thread = None

        if proc is not None:
            try:
                if proc.stdin is not None and not proc.stdin.closed:
                    proc.stdin.write(json.dumps({"cmd": "quit"}) + "\n")
                    proc.stdin.flush()
                    proc.stdin.close()
            except Exception:
                pass
            try:
                proc.wait(timeout=2.5)
            except subprocess.TimeoutExpired:
                proc.terminate()
                try:
                    proc.wait(timeout=1.0)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait()
            if (
                self._reader_thread is not None
                and self._reader_thread is not threading.current_thread()
            ):
                self._reader_thread.join(timeout=0.6)
            self._reader_thread = None
            for pipe in (proc.stdin, proc.stdout):
                if pipe:
                    with contextlib.suppress(OSError):
                        pipe.close()

        if self._stderr_file is not None:
            with contextlib.suppress(Exception):
                self._stderr_file.close()
            self._stderr_file = None

    # ---- High-level commands sent to the Lightsuit HUD ----

    def set_status(self, state: str, detail: str = "") -> None:
        self._send({"cmd": "status", "state": state, "detail": detail})

    def set_mic_state(self, active: bool) -> None:
        self._send({"cmd": "mic_state", "active": bool(active)})

    def set_audio_level(self, level: float) -> None:
        if not self.enabled or self._stopping:
            return
        proc = self._proc
        if proc is None or proc.poll() is not None:
            return
        clamped = max(0.0, min(1.0, float(level)))
        should_queue = False
        with self._audio_lock:
            self._pending_audio_level = clamped
            if not self._audio_flush_queued:
                self._audio_flush_queued = True
                should_queue = True
        if should_queue:
            try:
                self._send_queue.put_nowait({"cmd": "_flush_audio"})
            except queue.Full:
                with self._audio_lock:
                    self._audio_flush_queued = False

    def set_pause_state(self, paused: bool) -> None:
        self._send({"cmd": "pause_state", "paused": bool(paused)})

    def focus(self) -> None:
        self._send({"cmd": "focus"})

    def set_sharing(self, active: bool) -> None:
        self._send({"cmd": "sharing", "active": active})

    def clear_answer(self) -> None:
        self._send({"cmd": "clear_answer"})

    def set_caption_style(self, bg_color="", text_color="") -> None:
        self._send({"cmd": "style", "bg": bg_color, "fg": text_color})

    def append_assistant_chunk(self, text: str) -> None:
        self._send({"cmd": "assistant_chunk", "text": text})

    def finish_assistant_message(self) -> None:
        self._send({"cmd": "assistant_done"})

    def request_approval(self, req_id: str, tool: str, summary: str) -> None:
        self._send(
            {"cmd": "approval_request", "id": req_id, "tool": tool, "summary": summary}
        )

    def clear_approval(self, req_id: str) -> None:
        self._send({"cmd": "approval_clear", "id": req_id})

    # ---- The glass cursor that shows where an action lands ----

    def act(self, x=None, y=None, size=(0.0, 0.0), press=False, kind="point") -> float:
        """Send the glass cursor to a place in physical pixels. Returns how long it takes.

        With a size, glass wraps the control. kind is point, type, up or down.
        """
        spot = {"x": x, "y": y, "w": size[0], "h": size[1]}
        glide = 0.12  # from the bar, or into a caret whose place is not known
        if x is not None:
            if self._cursor:
                glide = 0.045 + 0.075 * min(math.dist(self._cursor, (x, y)) / 1100, 1.0)
            self._cursor = (x, y)
        self._send({"cmd": "act", "kind": kind, "press": press, "glide": glide, **spot})
        return glide

    def rest(self) -> None:
        """Nothing to touch any more: the cursor flows back into the bar."""
        self._cursor = None
        self._send({"cmd": "rest"})

    def drive(
        self, who="", state="", steps=(), at=0, question="", detail="", id="", hidden=False,
        programs=(),
    ):  # fmt: skip
        """Show which AI is using the computer. An empty state ends it.

        With hidden, the person cannot see the window it works in and can ask for it. In full
        screen, the bar only shows in front of these programs.
        """
        self._send(
            {
                "cmd": "drive", "who": who, "state": state, "steps": list(steps),
                "at": at, "question": question, "detail": detail, "id": id, "hidden": hidden,
                "programs": list(programs),
            }
        )  # fmt: skip

    def show_apps(self, apps: list[dict], note: str = "") -> None:
        """Open the list of AI apps on the bar, or refresh it."""
        self._send({"cmd": "apps", "apps": apps, "note": note})

    def show_update(self, state: str, version: str = "", note: str = "") -> None:
        """Say something about updates: new, source, busy, wait, done, same or trouble."""
        self._send({"cmd": "news", "state": state, "version": version, "note": note})

    def become_assistant(self) -> None:
        """From a bar that only shows other AIs at work to one the person can talk to."""
        self.assistant = True
        self._send({"cmd": "assistant"})

    def screen_density(self, data: bytes) -> None:
        import base64

        self._send({"cmd": "density", "map": base64.b64encode(data).decode("ascii")})

    def draw(
        self, items: list[dict], duration: float = 14, replace: bool = True
    ) -> None:
        self._send(
            {"cmd": "draw", "items": items, "seconds": duration, "replace": replace}
        )

    def clear(self) -> None:
        self._send({"cmd": "clear_annotations"})


# =============================================================================
# The process that shows the bar, the drawings and the cursor
# =============================================================================


def _emit_event(payload: dict[str, Any]) -> None:
    try:
        sys.stdout.write(json.dumps(payload, ensure_ascii=False) + "\n")
        sys.stdout.flush()
    except Exception:
        pass


def _load_pyside_widgets() -> tuple[type, type, type]:
    """Lazily build PySide6 widget classes so parent-side imports never pull in Qt."""
    from PySide6.QtCore import QObject, QRect, QRectF, Qt, QTimer, Signal
    from PySide6.QtGui import QPainter
    from PySide6.QtWidgets import QWidget

    from .hud import Bar
    from .ink import AROUND, ScreenInk
    from .motion import Callout

    class CommandBridge(QObject):
        received = Signal(dict)

    class DesktopOverlayCanvas(QWidget):
        """Drawings and answers, placed on the desktop beside what they are about."""

        def __init__(self, screen_geom: QRect, glass=None) -> None:
            super().__init__(
                None,
                Qt.WindowType.FramelessWindowHint
                | Qt.WindowType.WindowStaysOnTopHint
                | Qt.WindowType.Tool
                | Qt.WindowType.WindowTransparentForInput,
            )
            self.setWindowTitle("Lightsuit Canvas")
            self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)
            self.setAttribute(Qt.WidgetAttribute.WA_ShowWithoutActivating, True)
            self.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
            self.setGeometry(screen_geom)
            self._hud_ref: Any = None
            self.glass = glass
            self.ink = ScreenInk(self.width(), self.height())
            self.ink.on_glass = glass is not None
            self.answer = ""
            self.answer_done = True
            self.quiet = self._gone = False  # as in the bar
            self._callouts: dict[Any, Callout] = {}
            self._timer = QTimer(self)
            self._timer.setInterval(16)
            self._timer.timeout.connect(self._tick)

        def attach_hud(self, hud: Any) -> None:
            self._hud_ref = hud
            hud.brightness.connect(lambda _: self.update())

        def showEvent(self, event) -> None:  # noqa: N802
            super().showEvent(event)
            if not self.testAttribute(Qt.WA_DontShowOnScreen):
                _exclude_from_capture(int(self.winId()))

        def set_quiet(self, quiet: bool) -> None:
            self.quiet = quiet
            if quiet and not self.ink.marks and self.isVisible():
                self._gone = True
                self.hide()
            elif not quiet:
                self._return()

        def _return(self) -> None:
            if self._gone:
                self._gone = False
                self.show()

        def _start(self) -> None:
            self._return()
            self._timer.setInterval(16)
            self._timer.start()
            self.update()

        def annotate(self, items, seconds=14, replace=True):
            hud = self._hud_ref
            if hud:
                rect = hud.bar.united(hud.panel).translated(hud.pos() - self.pos())
                self.ink.hud = QRectF(rect.adjusted(-20, -12, 20, 18))
            self.ink.draw(items, seconds, replace)
            self._mold_notes()
            self._start()

        def clear_answer(self):
            self.answer, self.answer_done = "", True
            self.ink.marks = [m for m in self.ink.marks if m.shape != "answer"]
            self._mold_notes()
            self.update()

        def append_answer(self, text):
            if self.answer_done:
                self.answer = ""
            self.answer_done = False
            self.answer += text
            previous = next((m for m in self.ink.marks if m.shape == "answer"), None)
            self.ink.marks = [m for m in self.ink.marks if m.shape != "answer"]
            self.annotate(
                [dict(shape="answer", text=self.answer)],
                max(12, len(self.answer) * 0.07),
                False,
            )
            if previous:
                current = self.ink.marks[-1]
                current.started, current.seen = previous.started, previous.seen
                if previous.note and current.note:
                    self._keep_place(previous.note, current)
                self._mold_notes()

        def _keep_place(self, before: QRectF, current) -> None:
            """A growing answer stays where it is while it fits there."""
            candidate = QRectF(current.note)
            candidate.moveCenter(before.center())
            frame = QRectF(10, 10, self.width() - 20, self.height() - 50)
            others = self.ink.marks[:-1]
            if (
                frame.contains(candidate)
                and not self.ink.hud.intersects(candidate)
                and not any(
                    candidate.intersects(m.rect)
                    or (m.note and candidate.intersects(m.note))
                    for m in others
                )
                and self.ink.space.cost(*candidate.getRect()) < 35
            ):
                current.note = candidate

        def clear_all(self) -> None:
            self.ink.marks.clear()
            self.answer_done = True
            self._mold_notes()
            if self.glass:
                self.glass.post(self.glass.stage.cursor.go_home)
            self.update()

        def _mold_notes(self) -> None:
            """Give every mark its light and every note its glass card."""
            if not self.glass:
                return
            stage, seen = self.glass.stage, set()
            for m in self.ink.marks:
                around = m.shape in AROUND and m.plain
                card = m.note if not self.ink.bg else None
                if not (around or card):
                    continue
                key = "answer" if m.shape == "answer" else id(m)
                seen.add(key)
                new = key not in self._callouts
                callout = self._callouts.setdefault(key, Callout(self.glass.scale))
                m.body = callout.card
                ring = self._ring(m) if around else None
                if card:
                    c = card.center()
                    card = self._pixels(x=c.x(), y=c.y(), w=card.width(), h=card.height())

                def mold(callout=callout, new=new, ring=ring, card=card):
                    if new:
                        callout.tone(stage.bar.light)
                        stage.notes.append(callout)
                    callout.show(stage.spark(), ring, card)

                self.glass.post(mold)
            for key in [k for k in self._callouts if k not in seen]:
                self.glass.post(self._callouts.pop(key).leave)

        def _pixels(self, **sizes) -> dict:
            return {n: v * self.glass.scale for n, v in sizes.items()}

        def _ring(self, m) -> dict:
            """The light around a thing, under it, or at the edge nearest to its note."""
            r, c = m.rect, m.rect.center()
            if m.shape == "point":
                at = self.ink.edge(m) if m.note else c
                return self._pixels(x=at.x(), y=at.y(), w=9, h=9, radius=4.5) | {"tint": 1}
            if m.shape == "underline":
                line = dict(x=c.x(), y=r.bottom(), w=r.width(), h=3.2, radius=1.6)
                return self._pixels(**line) | {"tint": 1}
            h = max(r.height(), 26)
            radius = h / 2 if m.shape == "circle" else min(12, h / 2)
            size = dict(x=c.x(), y=c.y(), w=max(r.width(), 26), h=h, radius=radius)
            return self._pixels(**size) | {"tint": 0}

        def _tick(self) -> None:
            now = time.monotonic()
            kept = [m for m in self.ink.marks if m.until > now]
            if len(kept) != len(self.ink.marks):
                self.ink.marks = kept
                self._mold_notes()
            if not kept:
                self._timer.stop()
                self.set_quiet(self.quiet)
            moving = any(now - m.started < 0.9 or m.until - now < 0.35 for m in kept)
            self._timer.setInterval(16 if moving else 160)
            self.update()

        def paintEvent(self, event) -> None:  # noqa: N802
            if not self.ink.marks:
                return
            p = QPainter(self)
            p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
            p.setRenderHint(QPainter.RenderHint.TextAntialiasing, True)
            self.ink.paint(p, time.monotonic())

    return CommandBridge, DesktopOverlayCanvas, Bar


def _run_pyside_overlay() -> None:
    _set_windows_app_id()

    from PySide6.QtCore import QRect, QTimer
    from PySide6.QtGui import QIcon
    from PySide6.QtWidgets import QApplication, QMenu, QSystemTrayIcon

    CommandBridge, DesktopOverlayCanvas, Bar = _load_pyside_widgets()
    from .awake import rescue
    from .hud import Drive
    from .win_control import in_full_screen

    app = QApplication(sys.argv)
    app.setQuitOnLastWindowClosed(False)
    app.setApplicationDisplayName("Lightsuit")

    app_icon = QIcon(str(ASSETS / "lightsuit.ico"))
    app.setWindowIcon(app_icon)

    screen = app.primaryScreen()
    geom = screen.geometry() if screen else QRect(0, 0, 1920, 1080)

    glass = None
    if app.platformName() != "offscreen":
        from .fast_input import get_primary_screen_bounds
        from .glass_window import GlassWindow
        from .hud import HudStage, helmet_pixels

        ratio = screen.devicePixelRatio()
        stage = HudStage(ratio)
        stage.picture = helmet_pixels(ratio)
        glass = GlassWindow(stage, get_primary_screen_bounds(), ratio)
        glass.start()  # the graphics chip takes a moment, so it starts first

    canvas = DesktopOverlayCanvas(geom, glass)

    def send_event(event):
        if event["event"] == "stop_action":
            canvas.clear_answer()
        _emit_event(event)

    assistant = "--guest" not in sys.argv  # a guest bar appears only while an AI works
    hud = Bar(geom, app_icon, send_event, glass, assistant)
    canvas.attach_hud(hud)

    if app.platformName() == "offscreen":
        from PySide6.QtCore import Qt

        for widget in (canvas, hud):
            widget.setAttribute(Qt.WA_DontShowOnScreen)
            widget.show()
    else:
        canvas.show()
        glass.below = int(canvas.winId())
        glass.ready.wait(1.5)  # words never show without their glass
        hud.show_with_entrance(calm="--calm" in sys.argv)

        def follow_display(rect) -> None:
            hud.follow(rect)
            canvas.setGeometry(rect)
            canvas.ink.space.resize(rect.width(), rect.height())
            glass.move_to(get_primary_screen_bounds())

        screen.geometryChanged.connect(follow_display)

    # Minimal Windows System Tray Icon (Show/Focus Pill, Toggle microphone, Quit)
    tray: QSystemTrayIcon | None = None
    tray_menu: QMenu | None = None
    if app.platformName() != "offscreen" and QSystemTrayIcon.isSystemTrayAvailable():
        tray = QSystemTrayIcon(app_icon, app)
        tray.setToolTip("Lightsuit")
        tray_menu = QMenu()
        tray_menu.setStyleSheet(
            """
            QMenu {
                background-color: #1A1D25;
                color: #F4F6FA;
                border: 1px solid rgba(255, 255, 255, 38);
                border-radius: 8px;
                padding: 4px;
                font-family: 'Segoe UI';
                font-size: 12px;
            }
            QMenu::item {
                padding: 6px 18px;
                border-radius: 5px;
            }
            QMenu::item:selected {
                background-color: rgba(56, 189, 248, 56);
                color: #FFFFFF;
            }
            QMenu::separator {
                height: 1px;
                background: rgba(255, 255, 255, 24);
                margin: 4px 8px;
            }
            """
        )
        talking = []  # only for a bar the person can talk to
        for text, act, talk in (
            ("Ask Lightsuit", hud.focus_pill_from_tray, True),
            ("Microphone on or off", lambda: _emit_event({"event": "toggle_mic"}), True),
            ("Pause or resume actions", lambda: _emit_event({"event": "toggle_pause"}), True),
            ("Connect AI apps", lambda: _emit_event({"event": "apps_open"}), False),
            ("Clear the notes on screen", canvas.clear_all, False),
            ("Check for updates", lambda: _emit_event({"event": "update_look"}), False),
            ("Give feedback", lambda: _emit_event({"event": "feedback_page"}), False),
            (None, None, False),
            ("Quit Lightsuit", hud.quit, False),
        ):
            action = tray_menu.addAction(text) if text else tray_menu.addSeparator()
            if act:
                action.triggered.connect(lambda _=False, act=act: act())
            if talk:
                action.setVisible(assistant)
                talking.append(action)

        tray.setContextMenu(tray_menu)

        def _on_tray_activated(reason: QSystemTrayIcon.ActivationReason) -> None:
            if reason in (
                QSystemTrayIcon.ActivationReason.Trigger,
                QSystemTrayIcon.ActivationReason.DoubleClick,
            ):
                if hud.assistant:
                    hud.focus_pill_from_tray()
                else:
                    _emit_event({"event": "apps_open"})

        tray.activated.connect(_on_tray_activated)
        tray.show()

    bridge = CommandBridge()

    def handle_cmd(msg: dict[str, Any]) -> None:
        cmd = msg.get("cmd")
        if cmd == "quit":
            hud.closed = True
            if glass:
                glass.close()
            if tray is not None:
                tray.hide()
            canvas.close()
            hud.close()
            app.quit()
        elif cmd == "status":
            hud.set_status(
                str(msg.get("state", "LISTENING")), str(msg.get("detail", ""))
            )
        elif cmd == "mic_state":
            hud.set_mic_state(bool(msg.get("active", False)))
        elif cmd == "audio_level":
            hud.set_audio_level(float(msg.get("level", 0.0)))
        elif cmd == "pause_state":
            hud.set_pause_state(bool(msg.get("paused", False)))
        elif cmd == "focus":
            hud.focus_pill_from_tray()
        elif cmd == "sharing":
            hud.set_sharing(msg["active"])
        elif cmd == "clear_answer":
            canvas.clear_answer()
        elif cmd == "style":
            canvas.ink.restyle(msg["bg"], msg["fg"])
            canvas.update()
        elif cmd == "assistant_chunk":
            canvas.append_answer(str(msg.get("text", "")))
        elif cmd == "assistant_done":
            canvas.answer_done = True
        elif cmd == "approval_request":
            hud.show_approval(
                str(msg["id"]), str(msg.get("tool", "")), str(msg.get("summary", ""))
            )
        elif cmd == "approval_clear":
            hud.clear_approval(str(msg.get("id", "")))
        elif cmd == "act":
            if glass and not hud.quiet:
                spot = {k: msg[k] for k in ("kind", "x", "y", "w", "h", "press", "glide")}
                glass.post(lambda: glass.stage.act(**spot))
                if spot["x"] is not None:
                    k = glass.scale
                    w, h = max(spot["w"], 40) / k, max(spot["h"], 30) / k
                    x, y = spot["x"] / k, spot["y"] / k
                    hud.avoid(QRect(int(x - w / 2), int(y - h / 2), int(w), int(h)))
        elif cmd == "rest":
            if glass:
                glass.post(glass.stage.cursor.go_home)
        elif cmd == "apps":
            hud.show_apps(msg["apps"], msg["note"])
        elif cmd == "news":
            hud.show_news(msg["state"], msg["version"], msg["note"])
        elif cmd == "assistant":
            hud.assistant = True
            if tray is not None:
                for action in talking:
                    action.setVisible(True)
            hud.focus_pill_from_tray()
        elif cmd == "drive":
            hud.set_drive(Drive(**{k: v for k, v in msg.items() if k != "cmd"}))
        elif cmd == "draw":
            canvas.annotate(msg["items"], msg["seconds"], msg["replace"])
        elif cmd == "density":
            canvas.ink.space.load(msg["map"])
        elif cmd == "clear_annotations":
            canvas.clear_all()
        elif cmd == "snapshot":
            out_path = str(msg.get("path", "")).strip()
            target_win = str(msg.get("target", "hud"))
            if out_path:
                if target_win == "canvas":
                    canvas.repaint()
                    canvas.grab().save(out_path)
                else:
                    hud.grab_full_hud().save(out_path)

    bridge.received.connect(handle_cmd)

    def stdin_reader() -> None:
        for raw in sys.stdin:
            line = raw.strip()
            if not line:
                continue
            try:
                bridge.received.emit(json.loads(line))
            except Exception:
                pass
        rescue()  # when Lightsuit itself has ended without a goodbye
        with contextlib.suppress(RuntimeError):  # after a goodbye, the window is gone already
            bridge.received.emit({"cmd": "quit"})

    threading.Thread(target=stdin_reader, daemon=True).start()

    def look_around() -> None:
        quiet = in_full_screen(hud.drive.programs)
        if quiet != hud.quiet:
            hud.set_quiet(quiet)
            canvas.set_quiet(quiet)

    lookout = QTimer(app)
    lookout.timeout.connect(look_around)
    if app.platformName() != "offscreen":
        lookout.start(400)
    dpr = float(screen.devicePixelRatio()) if screen else 1.0
    _emit_event(
        {
            "event": "ready",
            "screen_w": geom.width(),
            "screen_h": geom.height(),
            "dpr": dpr,
        }
    )
    sys.exit(app.exec())


if __name__ == "__main__":
    _run_pyside_overlay()
