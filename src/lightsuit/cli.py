# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""CLI entrypoint for Lightsuit."""

from __future__ import annotations

import argparse
import asyncio
import sys
import threading
import time

from rich.console import Console
from rich.table import Table

from . import __version__
from .config import Settings

console = Console()


def _controllers(settings: Settings):
    """NVIDIA's own Windows controllers, for the parts of the voice assistant that use them."""
    from .controllers import NocaControllerManager
    from .creds import ensure_credentials

    creds = ensure_credentials(settings.creds_dir)
    return creds, NocaControllerManager(settings, creds)


async def _cmd_controllers(settings: Settings, action: str) -> int:
    _, mgr = _controllers(settings)
    if action == "stop":
        stopped = mgr.stop_managed(include_detached=True)
        console.print(
            f"[yellow]Stopped:[/yellow] {', '.join(stopped) if stopped else 'no managed controllers running'}"
        )
        return 0

    if action == "start":
        console.print(
            "[cyan]Starting official NVIDIA NOCA Windows controllers...[/cyan]"
        )
        statuses = await mgr.ensure_running(bind_job=False)
    else:
        statuses = await mgr.check_status()

    table = Table(title="NVIDIA NOCA Windows Controllers")
    table.add_column("Service")
    table.add_column("Port")
    table.add_column("Status")
    table.add_column("Detail")
    all_ok = True
    for st in statuses:
        ok = st.healthy and (st.ready is not False)
        if not ok:
            all_ok = False
        table.add_row(
            st.name,
            str(st.port),
            "[green]READY[/green]" if ok else "[red]DOWN[/red]",
            st.detail,
        )
    console.print(table)
    return 0 if all_ok else 1


async def _cmd_test_noca(settings: Settings) -> int:
    _, mgr = _controllers(settings)
    try:
        statuses = await mgr.ensure_running(bind_job=True)
        for st in statuses:
            console.print(
                st.name,
                "ready" if st.healthy and st.ready is not False else "unavailable",
            )
        return (
            0
            if statuses and all(st.healthy and st.ready is not False for st in statuses)
            else 1
        )
    finally:
        mgr.stop_managed()


async def _cmd_check(settings: Settings) -> int:
    from .about import setup

    print(setup(settings))  # nothing personal, so it can go into a report as it is
    print(f"\nSettings and logs are in {settings.data_dir}")
    return await _cmd_controllers(settings, "status") if settings.has_controllers else 0


async def _cmd_run(settings: Settings, stop_controllers_on_exit: bool) -> int:
    from .controllers import NocaClient
    from .live_agent import LiveAgent

    creds, mgr = _controllers(settings)
    bg_controllers = asyncio.create_task(
        mgr.ensure_running(bind_job=stop_controllers_on_exit)
        if settings.has_controllers
        else asyncio.sleep(0)
    )
    noca = NocaClient(settings, creds)
    try:
        agent = LiveAgent(settings=settings, noca=noca, console=console)
        await agent.run()
        return 0
    finally:
        if not bg_controllers.done():
            bg_controllers.cancel()
        await asyncio.gather(bg_controllers, return_exceptions=True)
        await noca.close()
        if stop_controllers_on_exit:
            mgr.stop_managed()


def _cmd_demo_hud(seconds: float) -> int:
    """Show the glass on the real desktop. Nothing is clicked, typed or sent."""
    from .overlay import ScreenOverlay

    stopped = threading.Event()

    def on_event(event: dict) -> None:
        if event.get("event") in {"close", "overlay_exited", "drive_stop"}:
            stopped.set()

    overlay = ScreenOverlay(enabled=True, on_event=on_event)
    overlay.start()
    w, h = overlay.screen_w * overlay.dpr, overlay.screen_h * overlay.dpr
    plan = ["Open Notepad", "Click “File”", "Type “Hello”", "Click “Save”"]
    spots = [(0.24, 0.55, 150, 44), (0.7, 0.32, 96, 40), (0.5, 0.68, 420, 52), (0.78, 0.6, 110, 44)]
    question = dict(question="Send this email to Marina?", detail="Outlook", id="demo")
    scenes = [(1.4, lambda: overlay.set_status("LISTENING"))]
    for i, (x, y, tw, th) in enumerate(spots):
        def act(i=i, x=x, y=y, size=(tw, th)):
            overlay.drive("Claude", "working", plan, i)
            overlay.act(x * w, y * h, size, press=True)

        scenes.append((0.95, act))
    scenes += [
        (2.6, lambda: overlay.drive("Claude", "review", plan, 3, **question)),
        (2.0, lambda: overlay.drive("Claude", "paused", plan, 3)),
        (1.5, lambda: overlay.drive("Claude", "done", plan, 4)),
        (3.4, lambda: overlay.draw([dict(shape="point", x=300, y=520, w=70, h=50,
                                         text="Answers appear beside the thing they are about.")])),
        (0.6, overlay.clear),
    ]  # fmt: skip
    try:
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline and not stopped.is_set():
            for pause, show in scenes:
                show()
                if stopped.wait(min(pause, max(0.0, deadline - time.monotonic()))):
                    break
    except KeyboardInterrupt:
        pass
    finally:
        overlay.stop()
    return 0


def _cmd_voices(settings: Settings) -> int:
    if not settings.gemini_api_key:
        console.print("[red]Set GEMINI_API_KEY in .env first.[/red]")
        return 1
    from google import genai

    client = genai.Client(
        api_key=settings.gemini_api_key, http_options={"api_version": "v1beta"}
    )
    voices = list(client.voices.list(type_=["prebuilt"]))
    console.print(
        f"[cyan]Found {len(voices)} prebuilt voices (showing first 30):[/cyan]"
    )
    for v in voices[:30]:
        console.print(f"  - {getattr(v, 'name', v)}")
    return 0


def main(argv: list[str] | None = None) -> None:
    given = sys.argv[1:] if argv is None else argv
    if given[:1] == ["mcp"]:
        from .mcp_server import main as serve_mcp  # nothing may print to stdout first

        return serve_mcp()
    if given[:1] == ["pairs"]:
        from .pairs import main as race

        return race(given[1:])
    if given[:1] == ["connect"]:
        from .connect import main as connect

        sys.exit(connect(given[1:]))
    if given[:1] in (["update"], ["remove"]):
        from .update import main as update

        sys.exit(update(given[1:] if given[0] == "update" else ["--remove"]))
    parser = argparse.ArgumentParser(
        prog="lightsuit",
        description="A body for any AI on your Windows desktop: it sees, points, clicks and types while you watch",
    )
    parser.add_argument("--version", action="version", version=f"Lightsuit {__version__}")
    sub = parser.add_subparsers(dest="command")

    run_p = sub.add_parser(
        "run", help="Open Lightsuit (default)"
    )
    run_p.add_argument(
        "--voice",
        action="store_true",
        help="Start with microphone and voice playback already ON",
    )
    run_p.add_argument(
        "--text-only",
        action="store_true",
        help="Disable mic/speaker completely (write + live video only)",
    )
    run_p.add_argument(
        "--no-overlay",
        action="store_true",
        help="Run without the glass bar and the drawings on screen",
    )
    run_p.add_argument(
        "--approval", choices=["smart", "all", "auto"], help="Override approval mode"
    )
    run_p.add_argument(
        "--fps",
        type=float,
        help="Override active screen streaming FPS (e.g. 1.0 or 2.0)",
    )
    run_p.add_argument(
        "--thinking",
        choices=["minimal", "low", "medium", "high"],
        help="Override Gemini 4 Live thinking level",
    )
    run_p.add_argument(
        "--keep-controllers",
        action="store_true",
        help="Keep NOCA controllers running after exit",
    )

    ctrl_p = sub.add_parser(
        "controllers", help="Manage official NOCA Windows controllers"
    )
    ctrl_p.add_argument("action", choices=["start", "status", "stop"])

    sub.add_parser("pairs", help="Race Lightsuit, another AI or yourself at matching words")
    sub.add_parser("connect", help="Show or change which AI apps can use this computer")
    sub.add_parser("update", help="Get the newest version, or only --check for it")
    sub.add_parser("remove", help="Take an installed Lightsuit off this computer")
    sub.add_parser("mcp", help="Let an AI app use this computer (the app starts this)")
    demo_p = sub.add_parser(
        "demo-hud", help="Preview the glass bar without an API key"
    )
    demo_p.add_argument(
        "--seconds", type=float, default=20.0, help="Preview duration in seconds"
    )

    sub.add_parser("check", help="Describe this computer for a report, without anything personal")
    sub.add_parser(
        "test-noca",
        help="Run a safe live read-only smoke test against NOCA controllers",
    )
    sub.add_parser("voices", help="List available Gemini 4 Live preset voices")

    args = parser.parse_args(argv)
    settings = Settings.load()

    cmd = args.command or "run"
    if cmd == "run":
        if getattr(args, "voice", False):
            settings.voice_start_active = True
        if getattr(args, "text_only", False):
            settings.text_only = True
            settings.voice_start_active = False
        if getattr(args, "no_overlay", False):
            settings.overlay_enabled = False
        if getattr(args, "approval", None):
            settings.approval_mode = args.approval
        if getattr(args, "fps", None):
            settings.active_fps = max(0.2, min(3.0, args.fps))
        if getattr(args, "thinking", None):
            settings.thinking_level = args.thinking
        code = asyncio.run(
            _cmd_run(
                settings,
                stop_controllers_on_exit=not getattr(args, "keep_controllers", False),
            )
        )
        sys.exit(code)
    elif cmd == "controllers":
        sys.exit(asyncio.run(_cmd_controllers(settings, args.action)))
    elif cmd == "check":
        sys.exit(asyncio.run(_cmd_check(settings)))
    elif cmd == "test-noca":
        sys.exit(asyncio.run(_cmd_test_noca(settings)))
    elif cmd == "demo-hud":
        sys.exit(_cmd_demo_hud(args.seconds))
    elif cmd == "voices":
        sys.exit(_cmd_voices(settings))
