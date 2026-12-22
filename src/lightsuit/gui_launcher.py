# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Windowless Windows GUI launcher for Lightsuit (used by Desktop & Start Menu shortcuts)."""

from __future__ import annotations

import asyncio
import contextlib
import os
import re
import socket
import sys
import threading
import time
import traceback
from collections.abc import Callable
from pathlib import Path
from typing import TextIO

from rich.console import Console

from . import __version__
from .config import Settings
from .guard import limit_memory
from .overlay import ScreenOverlay, _set_windows_app_id
from .place import DATA, PROGRAM
from .update import DOOR, make_room, order

def _hold_door() -> socket.socket | None:
    """Only one Lightsuit is open at a time. Opening it again shows the one there is, unless this
    one is newer: then the older one closes and leaves its place."""
    end = time.monotonic() + 20
    while True:
        door = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        try:
            door.bind(DOOR)
            door.listen(4)
            return door
        except OSError:
            door.close()
        if not make_room(__version__) or time.monotonic() > end:
            return None
        time.sleep(0.3)


def _mind_door(door: socket.socket, on_wake: Callable[[], None], on_newer: Callable[[], None]) -> None:
    def mind() -> None:
        while True:
            try:
                caller, _ = door.accept()
            except OSError:
                return
            with caller, contextlib.suppress(OSError):
                caller.settimeout(1.0)
                said = caller.recv(64).decode("ascii", "ignore").split()
                if said[:1] != ["WAKE"]:
                    continue
                if len(said) > 1 and order(said[1]) > order(__version__):
                    caller.sendall(b"ROOM")
                    on_newer()
                else:
                    on_wake()

    threading.Thread(target=mind, name="lightsuit-door", daemon=True).start()


def _save_api_key_to_env(folder: Path, api_key: str) -> None:
    env_file, example_file = folder / ".env", PROGRAM / ".env.example"
    if not env_file.is_file() and example_file.is_file():
        env_file.write_text(example_file.read_text(encoding="utf-8"), encoding="utf-8")

    content = env_file.read_text(encoding="utf-8") if env_file.is_file() else ""
    if re.search(r"(?m)^GEMINI_API_KEY=", content):
        updated = re.sub(
            r"(?m)^GEMINI_API_KEY=.*$", f"GEMINI_API_KEY={api_key}", content
        )
    else:
        sep = "" if (not content or content.endswith("\n")) else "\n"
        updated = f"{content}{sep}GEMINI_API_KEY={api_key}\n"
    env_file.write_text(updated, encoding="utf-8")
    os.environ["GEMINI_API_KEY"] = api_key


def _show_notice_gui(title: str, message: str) -> None:
    if os.name == "nt":
        import ctypes

        ctypes.windll.user32.MessageBoxW(0, message, title, 0x00000010 | 0x00040000)


def _has_key() -> bool:
    return bool(Settings.load().gemini_api_key)


async def _wait_for_key(overlay: ScreenOverlay, links, ask: bool = True) -> bool:
    """Every AI app can use Lightsuit without a key. True when the person adds one anyway."""
    added: asyncio.Future[bool] = asyncio.get_running_loop().create_future()

    def on_event(event: dict) -> None:
        kind = event.get("event")
        if kind in {"key", "close", "overlay_exited"} and not added.done():
            added.set_result(kind == "key")

    overlay.listen(on_event)
    if ask:
        links.open()
    return await added


async def _run_gui_session(
    settings: Settings, log_stream: TextIO, door: socket.socket, updated: bool = False
) -> int:
    console = Console(file=log_stream, force_terminal=False, no_color=True)
    loop, running = asyncio.get_running_loop(), False
    events: list[dict] = []
    overlay = ScreenOverlay(
        enabled=True, loop=loop, on_event=events.append, assistant=bool(settings.gemini_api_key),
        calm=updated,
    )  # fmt: skip
    # The bar can be used before the model SDK and the media stack are imported.
    overlay.start()
    overlay.set_status("READY")
    from .host import desktop

    async with desktop(overlay, stay=True, has_voice=_has_key) as (host, links):
        def on_event(event: dict) -> None:
            if event.get("event") == "key":
                _save_api_key_to_env(settings.data_dir, event["value"])
                if running:
                    links.open(note="Saved. Quit Lightsuit and open it again to use the new key.")

        overlay.listen(on_event)
        # Opening Lightsuit again, or its keys, brings the bar that is already there.
        _mind_door(
            door, lambda: overlay.focus() if overlay.assistant else links.open(), overlay.close
        )
        try:
            if updated:
                overlay.show_update("done", __version__)
            if not settings.gemini_api_key:
                if not await _wait_for_key(overlay, links, ask=not updated):
                    return 0
                settings = Settings.load()
                overlay.become_assistant()
            running = True
            await _talk(settings, console, overlay, events, host.desk)
            return 0
        finally:
            overlay.stop()


async def _talk(settings: Settings, console: Console, overlay: ScreenOverlay, events, desk) -> None:
    """The assistant the person talks to, on the same desktop and bar as the AI apps."""
    from .controllers import NocaClient, NocaControllerManager
    from .creds import ensure_credentials
    from .live_agent import LiveAgent

    creds = ensure_credentials(settings.creds_dir)
    mgr = NocaControllerManager(settings, creds)

    # Keep controller startup off the input path.
    bg_controllers = asyncio.create_task(
        mgr.ensure_running(bind_job=True) if settings.has_controllers else asyncio.sleep(0)
    )
    noca = NocaClient(settings, creds)
    try:
        agent = LiveAgent(
            settings=settings, noca=noca, console=console, overlay=overlay
        )
        agent.desk = desk
        agent._early_events = events
        await agent.run()
    finally:
        if not bg_controllers.done():
            bg_controllers.cancel()
        await asyncio.gather(bg_controllers, return_exceptions=True)
        await noca.close()
        mgr.stop_managed()


def main() -> None:
    """Windowless GUI entrypoint invoked by Desktop / Start Menu shortcuts."""
    _set_windows_app_id()
    limit_memory()
    settings = Settings.load()
    settings.logs_dir.mkdir(parents=True, exist_ok=True)
    os.chdir(DATA)

    door = _hold_door()
    if door is None:
        sys.exit(0)

    log_path = settings.logs_dir / "lightsuit-gui.log"
    log_fh = open(log_path, "a", encoding="utf-8", buffering=1)
    if sys.stdout is None:
        sys.stdout = log_fh
    if sys.stderr is None:
        sys.stderr = log_fh

    try:
        code = asyncio.run(_run_gui_session(settings, log_fh, door, "--updated" in sys.argv))
        sys.exit(code)
    except Exception:
        why = traceback.format_exc()
        if settings.gemini_api_key:
            why = why.replace(settings.gemini_api_key, "(the key)")
        log_fh.write(f"\n{time.strftime('%Y-%m-%d %H:%M:%S')} Lightsuit {__version__} has stopped\n{why}")
        log_fh.flush()
        with contextlib.suppress(Exception):
            _show_notice_gui(
                "Lightsuit",
                "Lightsuit has stopped. Please open it again.\n\n"
                f"If that does not help, the end of this file says why:\n{log_path}",
            )
        sys.exit(1)
    finally:
        with contextlib.suppress(Exception):
            door.close()
        log_fh.close()


if __name__ == "__main__":
    main()
