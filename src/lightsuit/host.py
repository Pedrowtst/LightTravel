# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""The one process that owns the desktop, the bar and the rules, for every AI app.

Apps never touch the desktop themselves. Each starts a small MCP server that talks to this
host over a named pipe. Both ends prove they know a key that only this user can read.

The host lives in the Lightsuit app. When an AI needs the desktop and the app is not open, a
small host starts on its own, and leaves again when it is idle or when the app opens.
"""

from __future__ import annotations

import asyncio
import contextlib
import ctypes
import json
import logging
import threading
import time
import webbrowser
from collections.abc import AsyncIterator, Callable
from multiprocessing import AuthenticationError
from multiprocessing.connection import Client, Connection, Listener

from . import __version__
from .about import feedback_page
from .audit import AuditLog
from .awake import rescue
from .config import Settings
from .connect import Connections
from .desk import Desk, Halt, Session
from .guard import limit_memory
from .judge import make_judge
from .link import PIPE, host_key
from .overlay import ScreenOverlay
from .place import DATA, HOME, INSTALLED
from .screen import shared_screen
from .update import PAGE, Updates
from .win_control import family_of

log = logging.getLogger(__name__)

IDLE_EXIT_S = 180.0
MAX_MESSAGE = 4_000_000
PAGES = {
    "update_page": lambda _: f"{PAGE}/releases/latest",
    "key_page": lambda _: "https://aistudio.google.com/apikey",
    "feedback_page": feedback_page,
}


class Host:
    def __init__(self, desk: Desk, loop: asyncio.AbstractEventLoop, stay=False) -> None:
        self.desk, self.loop, self.stay = desk, loop, stay
        self.done = asyncio.Event()
        self._leaving = False
        self._apps = 0
        self._idle: asyncio.TimerHandle | None = None
        self.busy: Callable[[], bool] = lambda: False  # with something the person waits for

    def open(self) -> None:
        """Start to serve. PermissionError when another host already does."""
        self._listener = Listener(PIPE, "AF_PIPE", backlog=4, authkey=host_key())
        rescue()  # nobody else moves windows now
        threading.Thread(target=self._accept, name="lightsuit-host", daemon=True).start()
        self._count(0)

    async def take_over(self) -> None:
        """Start to serve as soon as the small host has finished and left."""
        while True:
            try:
                return self.open()
            except PermissionError:
                await asyncio.to_thread(_ask_to_leave)
                await asyncio.sleep(0.3)

    async def _leave(self) -> None:
        if self._leaving or self.stay:
            return
        self._leaving = True
        while not self.done.is_set():
            with contextlib.suppress(Halt):
                async with self.desk.turn("Lightsuit"):  # after the work in progress
                    self.done.set()

    def _count(self, change: int) -> None:
        self._apps += change
        if self._idle:
            self._idle.cancel()
            self._idle = None
        if self._apps == 0 and not self.stay:
            self._idle = self.loop.call_later(IDLE_EXIT_S, self._rest)

    def _rest(self) -> None:
        self._count(0) if self.busy() else self.done.set()

    def _accept(self) -> None:
        while True:
            try:
                pipe = self._listener.accept()
            except Exception as exc:  # a stranger, or an app that quit while connecting
                log.warning("Refused a connection: %s", exc or type(exc).__name__)
                time.sleep(0.05)
                continue
            threading.Thread(target=self._talk, args=(pipe,), daemon=True).start()

    def _talk(self, pipe: Connection) -> None:
        session, sending, calls = None, threading.Lock(), {}

        def reply(message: dict) -> None:
            with sending:
                try:
                    pipe.send_bytes(json.dumps(message).encode())
                except OSError:
                    pass

        try:
            hello = json.loads(pipe.recv_bytes(MAX_MESSAGE))
            if hello.get("leave"):
                asyncio.run_coroutine_threadsafe(self._leave(), self.loop)
                return
            session = Session(str(hello.get("who") or "An AI app")[:40], home=_family(pipe))
            self.loop.call_soon_threadsafe(self._count, 1)
            while True:
                message = json.loads(pipe.recv_bytes(MAX_MESSAGE))
                if "cancel" in message:
                    if call := calls.pop(message["cancel"], None):
                        call.cancel()
                        self.loop.call_soon_threadsafe(self.desk.cancel, session)
                    continue
                key = message["id"]
                call = asyncio.run_coroutine_threadsafe(
                    self._run(session, message), self.loop
                )
                calls[key] = call

                def finished(done, key=key):
                    calls.pop(key, None)
                    if not done.cancelled():
                        reply({"id": key, **done.result()})

                call.add_done_callback(finished)
        except (EOFError, OSError, ValueError):
            pass
        finally:
            pipe.close()
            if session:
                self.loop.call_soon_threadsafe(self.desk.leave, session)
                self.loop.call_soon_threadsafe(self._count, -1)

    async def _run(self, session: Session, message: dict) -> dict:
        try:
            content = await self.desk.call(
                session, str(message.get("tool")), message.get("args") or {}
            )
            return {"content": content, "isError": False}
        except Halt as halt:
            text = str(halt)
        except Exception as exc:
            log.exception("A tool failed")
            text = f"Lightsuit hit a problem ({type(exc).__name__}). Look at the screen again before going on."
        return {"content": [{"type": "text", "text": text}], "isError": True}


def _family(pipe: Connection) -> frozenset[int]:
    """The app at the other end. Windows says so, not the app."""
    process = ctypes.c_ulong()
    handle = ctypes.c_void_p(pipe.fileno())
    ctypes.windll.kernel32.GetNamedPipeClientProcessId(handle, ctypes.byref(process))
    return family_of(process.value)


def _ask_to_leave() -> None:
    # One that belongs to another copy of Lightsuit does not listen, but leaves when it is idle.
    with contextlib.suppress(OSError, EOFError, AuthenticationError):
        with Client(PIPE, "AF_PIPE", authkey=host_key()) as pipe:
            pipe.send_bytes(json.dumps({"leave": True}).encode())


@contextlib.asynccontextmanager
async def desktop(
    overlay: ScreenOverlay, stay=False, has_voice: Callable[[], bool] | None = None
) -> AsyncIterator[tuple[Host, Connections]]:
    """All that AI apps need, behind a bar that is already on the screen."""
    loop = asyncio.get_running_loop()
    audit = AuditLog(DATA / "lightsuit_audit.sqlite3")
    settings = Settings.load()
    desk = Desk(overlay, audit, shared_screen(1), make_judge(settings))
    host, links = Host(desk, loop, stay), Connections(overlay, has_voice)
    updates = Updates(
        overlay, HOME, DATA, __version__, idle=lambda: not desk.at_work,
        installed=INSTALLED, look=settings.updates,
    )  # fmt: skip
    host.busy = lambda: updates.busy

    def on_event(event: dict) -> None:
        kind = event.get("event")
        if kind in PAGES:
            webbrowser.open(PAGES[kind](settings))
        elif kind in {"overlay_exited", "close"}:
            # Without the bar nobody can see or stop what happens, so nothing may happen.
            desk._interrupt("The person closed Lightsuit.")
            host.done.set()
        else:
            desk.on_event(event)
            links.on_event(event)
            updates.on_event(event)

    overlay.listen(on_event)
    waiting = loop.create_task(host.take_over()) if stay else host.open()
    try:
        yield host, links
    finally:
        if waiting:
            waiting.cancel()
        updates.close()
        desk.watch.stop()
        audit.end_session(desk._audit_id)


async def serve() -> None:
    overlay = ScreenOverlay(
        enabled=True, loop=asyncio.get_running_loop(), assistant=False
    )
    await asyncio.to_thread(overlay.start)
    try:
        async with desktop(overlay) as (host, _):
            await host.done.wait()
    finally:
        overlay.stop()


def main() -> None:
    logs = DATA / "logs"
    logs.mkdir(parents=True, exist_ok=True)
    logging.basicConfig(
        filename=logs / "host.log", level=logging.INFO,
        format="%(asctime)s %(levelname)s %(name)s: %(message)s",
    )  # fmt: skip
    limit_memory()
    try:
        asyncio.run(serve())
    except PermissionError:
        log.info("Another Lightsuit host is already running.")
    except Exception:
        log.exception("The host stopped")
        raise


if __name__ == "__main__":
    main()
