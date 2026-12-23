# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""The assistant the person talks to: Gemini Live hears, sees the screen, and works on it."""

from __future__ import annotations

import asyncio
import contextlib
import json
import random
import re
import sys
import time
import uuid
from typing import Any

from google import genai
from google.genai import errors, types
from rich.console import Console
from rich.panel import Panel

from .app_launcher import _norm
from .audit import AuditLog
from .config import Settings
from .controllers import NocaClient
from .dialogue import INSTRUCTIONS, WITH_CONTROLLERS, Turn
from .grounder import VisualGrounder
from .hands import Hands
from .interaction import STOP_WORDS, local_request, review_text
from .media import AdaptiveScreenStreamer, BidirectionalAudioIO, ScreenFrame
from .objects import locate_objects, object_request
from .overlay import ScreenOverlay
from .takeover import HumanWatch
from .tools import ToolDispatcher, build_tool_declarations
from .uia import Reader
from .vision import FrameLabels, named_marks

JUST_NOW_S = 10.0  # holding Escape pauses it this long after it did something
_NON_RETRYABLE_ERROR_TYPES = (
    NameError,
    TypeError,
    AttributeError,
    KeyError,
    SyntaxError,
    ImportError,
)


def _media_resolution_enum(value: str) -> types.MediaResolution:
    mapping = {
        "LOW": types.MediaResolution.MEDIA_RESOLUTION_LOW,
        "MEDIUM": types.MediaResolution.MEDIA_RESOLUTION_MEDIUM,
        "HIGH": types.MediaResolution.MEDIA_RESOLUTION_HIGH,
    }
    return mapping.get(value.upper(), types.MediaResolution.MEDIA_RESOLUTION_MEDIUM)


def _is_fatal_api_error(exc: Exception) -> str | None:
    if isinstance(exc, _NON_RETRYABLE_ERROR_TYPES):
        return "Lightsuit could not start the session. Check your configuration."
    msg = str(exc)
    low = msg.lower()
    if any(
        tok in low
        for tok in (
            "api_key_invalid",
            "invalid api key",
            "api key not valid",
            "401",
            "unauthenticated",
        )
    ):
        return "Invalid Gemini API key — update .env and relaunch."
    if "429" in low or "quota" in low or "resource_exhausted" in low:
        return "Gemini usage limit reached. Local commands still work."
    if "403" in low or "permission_denied" in low:
        return "Gemini API permission denied (403)."
    if "400" in low and "invalid_argument" in low:
        return "Gemini rejected the current session configuration."
    return None


def _is_resumption_reset_error(exc: Exception) -> bool:
    low = str(exc).lower()
    return any(
        tok in low
        for tok in (
            "1007",
            "1008",
            "policy",
            "invalid_argument",
            "resumption",
            "409",
            "inactivity",
        )
    )


def _take_errors(line) -> None:
    """Google's library trips over an error that comes as a message, so it is taken from the line before."""
    receive = line.recv

    async def recv(*args, **kwargs):
        message = await receive(*args, **kwargs)
        if '"error"' in str(message[:20]):
            error = json.loads(message).get("error")
            if isinstance(error, dict):
                raise errors.APIError(error.get("code"), error)
        return message

    line.recv = recv


def _parse_go_away_seconds(go_away: Any) -> float:
    raw = str(getattr(go_away, "time_left", "") or "")
    m = re.search(r"(\d+(?:\.\d+)?)", raw)
    return float(m.group(1)) if m else 15.0


class LiveAgent:
    """Connects Gemini 4 Live (v1beta WebSocket) with NOCA controllers, the live screen, the glass bar and voice."""

    def __init__(
        self,
        settings: Settings,
        noca: NocaClient,
        console: Console,
        overlay: ScreenOverlay | None = None,
    ) -> None:
        self.settings = settings
        self.noca = noca
        self.console = console
        self.audit = AuditLog(settings.audit_db_path)
        self.overlay = (
            overlay
            if overlay is not None
            else ScreenOverlay(enabled=settings.overlay_enabled)
        )
        self.grounder = VisualGrounder(
            api_key=settings.gemini_api_key, model=settings.grounding_model
        )
        self.screen = AdaptiveScreenStreamer(
            monitor_index=settings.monitor_index,
            max_width=settings.stream_max_width,
            jpeg_quality=settings.stream_jpeg_quality,
            active_fps=settings.active_fps,
            idle_fps=settings.idle_fps,
            diff_threshold=settings.frame_diff_threshold,
        )
        self._stop_event = asyncio.Event()
        self._wake_event = asyncio.Event()
        self._resumption_handle: str | None = None
        self._pending_approval: tuple[str, asyncio.Future[bool]] | None = None
        self._approval_lock = asyncio.Lock()
        self._inflight_tools: dict[str, asyncio.Task[Any]] = {}
        self._voice_active: bool = bool(
            settings.voice_start_active and not settings.text_only
        )
        self._audio: BidirectionalAudioIO | None = None
        self._dispatcher: ToolDispatcher | None = None
        self._text_queue: asyncio.Queue[str] | None = None
        self._audio_end_event: asyncio.Event | None = None
        self._last_activity_at: float = time.monotonic()
        self._model_speaking: bool = False
        self._in_standby = not self._voice_active
        self.screen.standby = self._in_standby
        self._local_job = None
        self._turn = Turn()
        self._connection = None
        self._reset = False
        self._early_events = []
        self._ink_until = 0.0
        self._voice_turn = False
        self.desk = None  # shared with the AI apps, when this process is their host
        self._watch: HumanWatch | None = None

    async def _use_tool(self, dispatcher, name: str, args: dict) -> dict:
        """One AI at a time, so that the person can follow what happens."""
        if self.desk is None:
            return await dispatcher.execute(name, args)
        from .desk import Halt

        try:
            async with self.desk.turn("Gemini"):
                return await dispatcher.execute(name, args)
        except Halt as halt:
            return {"ok": False, "error": str(halt)}

    def _own_hands(self, loop) -> Hands:
        """The same hands as the AI apps have, or its own when it runs without them."""
        if self.desk:
            self.desk.on_escape = self._escaped
            return self.desk.hands
        self._watch = HumanWatch(lambda: loop.call_soon_threadsafe(self._escaped))
        self._watch.start()
        return Hands(self._watch, Reader())

    def _escaped(self) -> None:
        """Escape was held: pause, if it has just done something."""
        acts = self._dispatcher
        if acts and not acts.paused and time.monotonic() - acts.acted_at < JUST_NOW_S:
            self._handle_hud_event({"event": "toggle_pause"})

    def _works(self, turn: Turn) -> bool:
        """Whether a tool of this turn still works. One of an older turn holds nothing up."""
        return any(task.turn is turn for task in self._inflight_tools.values())

    def _mark_activity(self) -> None:
        self._last_activity_at = time.monotonic()
        if self.screen.standby:
            self.screen.standby = False
            self.screen.request_immediate_frame()
        if self._in_standby:
            self._in_standby = False
            self._wake_event.set()

    def _build_live_config(self) -> types.LiveConnectConfig:
        controllers = self.settings.has_controllers
        policy = INSTRUCTIONS + WITH_CONTROLLERS * controllers
        kwargs: dict[str, Any] = {
            "response_modalities": [types.Modality.AUDIO],
            "system_instruction": types.Content(parts=[types.Part(text=policy)]),
            "tools": [
                types.Tool(
                    function_declarations=build_tool_declarations(
                        self.settings.thinking_level, controllers
                    )
                )
            ],
            "media_resolution": _media_resolution_enum(self.settings.media_resolution),
            "context_window_compression": types.ContextWindowCompressionConfig(
                trigger_tokens=28_000,
                sliding_window=types.SlidingWindow(target_tokens=12_000),
            ),
            "session_resumption": types.SessionResumptionConfig(
                handle=self._resumption_handle,
            ),
            "realtime_input_config": types.RealtimeInputConfig(
                automatic_activity_detection=types.AutomaticActivityDetection(
                    disabled=False,
                    start_of_speech_sensitivity=types.StartSensitivity.START_SENSITIVITY_LOW,
                    end_of_speech_sensitivity=types.EndSensitivity.END_SENSITIVITY_LOW,
                    prefix_padding_ms=140,
                    silence_duration_ms=320,
                ),
                activity_handling=types.ActivityHandling.START_OF_ACTIVITY_INTERRUPTS,
                turn_coverage=types.TurnCoverage.TURN_INCLUDES_AUDIO_ACTIVITY_AND_ALL_VIDEO,
            ),
            "input_audio_transcription": types.AudioTranscriptionConfig(),
            "output_audio_transcription": types.AudioTranscriptionConfig(),
        }
        if self.settings.proactive_video:
            kwargs["proactivity"] = types.ProactivityConfig(proactive_video=True)
        if self.settings.voice_name:
            kwargs["speech_config"] = types.SpeechConfig(
                voice_config=types.VoiceConfig(
                    prebuilt_voice_config=types.PrebuiltVoiceConfig(
                        voice_name=self.settings.voice_name
                    )
                )
            )
        if self.settings.thinking_level in {"minimal", "low", "medium", "high"}:
            kwargs["thinking_config"] = types.ThinkingConfig(
                thinking_level=self.settings.thinking_level
            )
        return types.LiveConnectConfig(**kwargs)

    def _toggle_voice(
        self, loop: asyncio.AbstractEventLoop, force_off: bool = False
    ) -> None:
        if self.settings.text_only:
            self.overlay.set_mic_state(False)
            self._notice("Voice is off for this session.")
            return
        want_on = (not self._voice_active) and (not force_off)
        if want_on:
            if self._audio is None:
                try:
                    self._audio = BidirectionalAudioIO(
                        loop, echo_suppression=self.settings.echo_suppression
                    )
                    self._audio.start()
                except Exception as exc:
                    self.console.print(
                        f"[yellow]Mic/speaker unavailable ({exc}).[/yellow]"
                    )
                    self._notice("Microphone unavailable. You can still type.")
                    self._audio = None
                    self._voice_active = False
                    self.overlay.set_mic_state(False)
                    return
            self._audio.drain_mic()
            self._audio.muted = False
            self._voice_active = True
            self._mark_activity()
            self.screen.request_immediate_frame()
            self.overlay.set_mic_state(True)
            self.overlay.set_status("LISTENING", "Listening")
            self.console.print(
                "[green]Mic ON (voice + written replies active).[/green]"
            )
        else:
            was_on = self._voice_active
            self._voice_active = False
            if self._audio is not None:
                self._audio.muted = True
                self._audio.drain_mic()
                self._audio.clear_playback()
            if not self._turn.request and not self._inflight_tools:
                self.screen.standby = True
                self.overlay.set_sharing(False)
            if was_on and self._audio_end_event is not None:
                self._audio_end_event.set()
            self._model_speaking = False
            self.overlay.set_audio_level(0.0)
            self.overlay.set_mic_state(False)
            self.overlay.set_status("LISTENING", "Ready")
            if was_on:
                self.console.print(
                    "[yellow]Mic OFF (silent on-screen write mode).[/yellow]"
                )

    def _notice(self, message):
        self.overlay.append_assistant_chunk(message)
        self.overlay.finish_assistant_message()
        if not self.overlay.enabled:
            self.console.print(message, markup=False)

    def _stop_work(self):
        for t in list(self._inflight_tools.values()):
            t.cancel()
        if self._local_job:
            self._local_job.cancel()
        if self._audio:
            self._audio.clear_playback()
            self._audio.drain_mic()
        self._turn = Turn()
        self._ink_until = 0.0
        self._voice_turn = self._model_speaking = False
        self._resumption_handle = None
        if self._text_queue:
            while not self._text_queue.empty():
                self._text_queue.get_nowait()
        if self._connection and not self._connection.done():
            self._reset = True
            self._connection.cancel()
        self._in_standby = not self._voice_active
        self.screen.standby = self._in_standby
        self.overlay.set_sharing(False)
        self.overlay.clear()
        self.overlay.set_status("LISTENING")

    async def _local_drawing(self, text, marks, objects=None):
        try:
            frame = await asyncio.to_thread(self.screen.single_frame)
            if objects:
                items = await asyncio.to_thread(
                    locate_objects, frame.jpeg_bytes, objects
                )
            else:
                labels = FrameLabels()
                labels.update(frame)
                items = await labels.snap(marks, require_all=True)
            if items:
                self.overlay.screen_density(frame.density)
                self.overlay.draw(items)
                self._ink_until = time.monotonic() + 14
                self.overlay.set_status("LISTENING")
                return
        except Exception as exc:
            self.console.print("Local drawing unavailable", type(exc).__name__)
        finally:
            if self._local_job is asyncio.current_task():
                self._local_job = None
        self._mark_activity()
        self._text_queue.put_nowait(text)

    async def _local_action(self, name, args):
        try:
            result = await self._use_tool(self._dispatcher, name, args)
            if result.get("ok") and name in {"clear_screen", "set_caption_style"}:
                self._ink_until = (
                    time.monotonic() + 16 if name == "set_caption_style" else 0.0
                )
            if not result.get("ok") and not result.get("denied"):
                self._notice("I couldn’t find that app or window.")
        finally:
            if self._local_job is asyncio.current_task():
                self._local_job = None
            if self._text_queue.empty() and self._local_job is None:
                self.overlay.set_status("LISTENING")

    def _handle_hud_event(self, event):
        kind = event.get("event")
        if kind in {"close", "overlay_exited"}:
            self._stop_event.set()
            self._stop_work()
            self._wake_event.set()
        elif kind == "user_text":
            text = str(event.get("text", "")).strip()
            if not text or self._text_queue is None:
                return
            if _norm(text) in STOP_WORDS:
                self._stop_work()
                return
            if (
                self._local_job
                or self._inflight_tools
                or self._turn.request
                or not self._text_queue.empty()
            ):
                self._stop_work()
            if self._audio:
                self._audio.clear_playback()
            request = local_request(text)
            if (
                request
                and request[0] == "set_caption_style"
                and self._ink_until < time.monotonic()
            ):
                request = None
            if not request or request[0] != "set_caption_style":
                self.overlay.clear_answer()
            self.overlay.set_status("ACTING")
            marks = named_marks(text)
            objects = object_request(text)
            if (marks or objects) and not self._voice_active:
                self._local_job = asyncio.create_task(
                    self._local_drawing(text, marks, objects)
                )
                return
            if request and not self._voice_active:
                self._local_job = asyncio.create_task(self._local_action(*request))
                return
            self._mark_activity()
            self._text_queue.put_nowait(text)
        elif kind == "toggle_mic":
            self._toggle_voice(asyncio.get_running_loop())
        elif kind == "stop_action":
            self._stop_work()
        elif kind == "toggle_pause" and self._dispatcher:
            self._dispatcher.paused = not self._dispatcher.paused
            if self._dispatcher.paused:
                self._stop_work()
            self.overlay.set_pause_state(self._dispatcher.paused)
            self.overlay.set_status(
                "PAUSED" if self._dispatcher.paused else "LISTENING"
            )
        elif kind == "approval_response" and self._pending_approval:
            pending_id, fut = self._pending_approval
            if pending_id == event.get("id") and not fut.done():
                fut.set_result(event.get("approved") is True)

    async def _request_approval(self, tool_name: str, args: dict[str, Any]) -> bool:
        async with self._approval_lock:
            req_id = uuid.uuid4().hex[:10]
            summary = review_text(tool_name, args)
            self.overlay.request_approval(req_id, "", summary)
            if not self.overlay.enabled:
                self.console.print(summary + " [y/N]", markup=False)
            loop = asyncio.get_running_loop()
            fut: asyncio.Future[bool] = loop.create_future()
            self._pending_approval = (req_id, fut)
            try:
                return await asyncio.wait_for(fut, timeout=120.0)
            except asyncio.TimeoutError:
                self.console.print("[red]Approval timed out — action denied.[/red]")
                return False
            finally:
                self._pending_approval = None
                self.overlay.clear_approval(req_id)

    async def _wait_stop_or(self, seconds: float) -> bool:
        try:
            await asyncio.wait_for(self._stop_event.wait(), timeout=seconds)
            return True
        except asyncio.TimeoutError:
            return self._stop_event.is_set()

    async def run(self) -> None:
        if not self.settings.gemini_api_key:
            raise RuntimeError(
                "GEMINI_API_KEY is missing. Get a free Google AI Studio key at https://aistudio.google.com/apikey "
                "and put it in .env."
            )

        loop = asyncio.get_running_loop()
        session_id = self.audit.start_session(
            self.settings.live_model, self.settings.grounding_model
        )
        dispatcher = ToolDispatcher(
            noca=self.noca,
            grounder=self.grounder,
            overlay=self.overlay,
            audit=self.audit,
            session_id=session_id,
            approval_mode=self.settings.approval_mode,
            approval_callback=self._request_approval,
            on_screen_mutated=self.screen.request_immediate_frame,
            hands=self._own_hands(loop),
        )
        self._dispatcher = dispatcher

        frame_queue: asyncio.Queue[ScreenFrame] = asyncio.Queue(maxsize=2)
        text_queue: asyncio.Queue[str] = asyncio.Queue(maxsize=32)
        self._text_queue = text_queue

        self.overlay.set_event_handler(self._handle_hud_event, loop=loop)
        self.overlay.start()
        self.overlay.set_status("READY")
        self.overlay.set_mic_state(self._voice_active)

        if self._voice_active:
            try:
                self._audio = BidirectionalAudioIO(
                    loop, echo_suppression=self.settings.echo_suppression
                )
                self._audio.start()
            except Exception as exc:
                self.console.print(
                    f"[yellow]Audio device warning ({exc}) — staying in on-screen write+video mode.[/yellow]"
                )
                self._audio = None
                self._voice_active = False
                self.overlay.set_mic_state(False)

        for event in self._early_events:
            self._handle_hud_event(event)
        self._early_events.clear()
        screen_task = asyncio.create_task(
            self.screen.stream_frames(frame_queue, self._stop_event)
        )
        has_tty_stdin = (
            sys.stdin is not None
            and hasattr(sys.stdin, "isatty")
            and sys.stdin.isatty()
        )
        stdin_task = (
            asyncio.create_task(self._stdin_loop(text_queue, dispatcher, loop))
            if has_tty_stdin
            else None
        )

        # IMPORTANT: Gemini Live API strictly requires v1beta
        client = genai.Client(
            api_key=self.settings.gemini_api_key,
            http_options={"api_version": "v1beta"},
        )

        self.console.print(
            Panel(
                f"[bold cyan]Lightsuit is running[/bold cyan]  (session: {session_id})\n"
                f"Live model: [bold]{self.settings.live_model}[/bold] (thinking={self.settings.thinking_level}, vision={self.settings.media_resolution})  |  "
                f"Grounder: [bold]{self.settings.grounding_model}[/bold]  |  "
                f"Approval: [bold]{dispatcher.approval_mode}[/bold]",
                border_style="cyan",
            )
        )

        status_end = "completed"
        backoff_s = 1.0
        consecutive_failures = 0
        failed = False  # the bar says why, until the person goes on

        try:
            while not self._stop_event.is_set():
                if self._in_standby:
                    self._wake_event.clear()
                    if self._voice_active or not text_queue.empty():
                        self._in_standby = False
                        self.screen.standby = False
                        continue
                    if not self._local_job and not failed:
                        self.overlay.set_status("LISTENING", "Ready")
                    failed = False
                    wait_stop = asyncio.create_task(self._stop_event.wait())
                    wait_wake = asyncio.create_task(self._wake_event.wait())
                    done, pending = await asyncio.wait(
                        {wait_stop, wait_wake}, return_when=asyncio.FIRST_COMPLETED
                    )
                    for p in pending:
                        p.cancel()
                    if self._stop_event.is_set():
                        break
                    if not self._voice_active and text_queue.empty():
                        self._in_standby = True
                        continue
                    self._in_standby = False
                    self.screen.standby = False
                    self.screen.request_immediate_frame()
                    self.overlay.set_status(
                        "ACTING" if not text_queue.empty() else "CONNECTING"
                    )

                conn_started = time.monotonic()
                try:
                    self._reset = False
                    self._connection = asyncio.create_task(
                        self._run_single_connection(
                            client=client,
                            dispatcher=dispatcher,
                            frame_queue=frame_queue,
                            text_queue=text_queue,
                        )
                    )
                    try:
                        outcome = await self._connection
                    except asyncio.CancelledError:
                        if self._reset:
                            continue
                        raise
                    finally:
                        self._connection = None
                        self.overlay.set_sharing(False)
                        dispatcher.labels.update(None)
                    uptime = time.monotonic() - conn_started
                    if uptime >= 12.0:
                        backoff_s = 1.0
                        consecutive_failures = 0

                    if outcome == "standby":
                        self._in_standby = True
                        self.screen.standby = True
                        self.console.print(
                            "[dim]Idle standby (session paused cleanly — will wake on input).[/dim]"
                        )
                        continue
                    if outcome == "go_away":
                        self.console.print(
                            "[yellow]Seamlessly refreshing Gemini 4 Live connection...[/yellow]"
                        )
                        continue
                    if outcome == "stopped":
                        break
                    if uptime < 5.0:
                        self._resumption_handle = None
                    if await self._wait_stop_or(1.0):
                        break
                except asyncio.CancelledError:
                    raise
                except Exception as exc:
                    if self._stop_event.is_set():
                        break
                    uptime = time.monotonic() - conn_started
                    if uptime >= 15.0:
                        backoff_s = 1.0
                        consecutive_failures = 0

                    self._turn = Turn()
                    self.overlay.finish_assistant_message()
                    fatal_msg = _is_fatal_api_error(exc)
                    if fatal_msg:
                        self.console.print(
                            f"[bold red]Fatal error:[/bold red] {fatal_msg}"
                        )
                        self.overlay.set_status("ERROR", fatal_msg)
                        status_end = "error"
                        if self._voice_active:
                            self._toggle_voice(loop, force_off=True)
                        self._stop_work()
                        self.overlay.set_status("ERROR", fatal_msg)
                        failed = True
                        continue

                    if uptime < 5.0 or _is_resumption_reset_error(exc):
                        self._resumption_handle = None

                    consecutive_failures += 1
                    delay = min(15.0, backoff_s) + random.uniform(0.0, 0.4)
                    backoff_s = min(15.0, backoff_s * 1.8)
                    self.console.print(
                        f"[yellow]Live connection dropped ({type(exc).__name__}). "
                        f"Reconnecting in {delay:.1f}s (attempt {consecutive_failures})...[/yellow]"
                    )
                    self.overlay.set_status(
                        "CONNECTING", f"Reconnecting ({delay:.0f}s)..."
                    )
                    if await self._wait_stop_or(delay):
                        break
        except KeyboardInterrupt:
            status_end = "interrupted"
        finally:
            self._stop_event.set()
            if self._watch:
                self._watch.stop()
            screen_task.cancel()
            if stdin_task is not None:
                stdin_task.cancel()
            for t in list(self._inflight_tools.values()):
                t.cancel()
            with contextlib.suppress(asyncio.CancelledError):
                await screen_task
            if stdin_task is not None:
                with contextlib.suppress(asyncio.CancelledError):
                    await stdin_task
            if self._audio is not None:
                self._audio.stop()
            if self._local_job:
                self._local_job.cancel()
                await asyncio.gather(self._local_job, return_exceptions=True)
            await self.grounder.close()
            await client.aio.aclose()
            client.close()
            self.overlay.stop()
            self.audit.end_session(session_id, status=status_end)
            self.audit.close()
            self.console.print(
                f"[dim]Session ended ({self.screen.frames_sent} frames sent, {self.screen.frames_skipped} idle frames skipped).[/dim]"
            )

    async def _run_single_connection(
        self,
        client: genai.Client,
        dispatcher: ToolDispatcher,
        frame_queue: asyncio.Queue[ScreenFrame],
        text_queue: asyncio.Queue[str],
    ) -> str:
        config = self._build_live_config()
        reconnect_event = asyncio.Event()
        audio_end_event = asyncio.Event()
        self._audio_end_event = audio_end_event

        send_lock = asyncio.Lock()
        turn_lock = asyncio.Lock()
        outcome = "eof"
        go_away_deadline: float | None = None
        last_frame = asyncio.Event()
        model_busy = False

        ctx_mgr = client.aio.live.connect(model=self.settings.live_model, config=config)
        session = await asyncio.wait_for(ctx_mgr.__aenter__(), timeout=20.0)
        if line := getattr(session, "_ws", None):
            _take_errors(line)
        try:
            self._last_activity_at = time.monotonic()
            self._model_speaking = False
            self.screen.request_immediate_frame()
            self.overlay.set_status("ACTING" if not text_queue.empty() else "LISTENING")
            self.console.print("Connected.")

            async def safe_send_realtime(**kwargs: Any) -> None:
                async with send_lock:
                    await session.send_realtime_input(**kwargs)

            async def safe_send_tool_response(
                responses: list[types.FunctionResponse],
            ) -> None:
                async with send_lock:
                    await session.send_tool_response(function_responses=responses)

            async def send_video_loop() -> None:
                while not self._stop_event.is_set() and not reconnect_event.is_set():
                    try:
                        frame = await asyncio.wait_for(frame_queue.get(), timeout=0.5)
                    except asyncio.TimeoutError:
                        continue
                    if self.screen.standby or time.monotonic() - frame.timestamp > 1:
                        continue
                    dispatcher.labels.update(frame)
                    if frame.density:
                        self.overlay.screen_density(frame.density)
                    self.overlay.set_sharing(True)
                    await safe_send_realtime(
                        video=types.Blob(data=frame.jpeg_bytes, mime_type="image/jpeg")
                    )
                    last_frame.set()

            async def send_audio_loop() -> None:
                last_lvl_sent = 0.0
                while not self._stop_event.is_set() and not reconnect_event.is_set():
                    if audio_end_event.is_set():
                        audio_end_event.clear()
                        with contextlib.suppress(Exception):
                            await safe_send_realtime(audio_stream_end=True)

                    audio = self._audio
                    if audio is None or not self._voice_active:
                        await asyncio.sleep(0.08)
                        continue
                    try:
                        chunk = await asyncio.wait_for(
                            audio.mic_queue.get(), timeout=0.15
                        )
                    except asyncio.TimeoutError:
                        continue
                    if self._voice_active:
                        self._last_activity_at = time.monotonic()
                        now_m = time.monotonic()
                        if now_m - last_lvl_sent >= 0.05:
                            self.overlay.set_audio_level(audio.latest_level)
                            last_lvl_sent = now_m
                        await safe_send_realtime(
                            audio=types.Blob(
                                data=chunk, mime_type="audio/pcm;rate=16000"
                            )
                        )

            async def send_text_loop() -> None:
                while not self._stop_event.is_set() and not reconnect_event.is_set():
                    try:
                        msg = await asyncio.wait_for(text_queue.get(), timeout=0.4)
                    except asyncio.TimeoutError:
                        continue
                    self._last_activity_at = time.monotonic()
                    self._turn = Turn(msg)
                    self._voice_turn = False
                    self.overlay.set_status("ACTING")
                    # Only the video loop consumes frames. Observe delivery instead of racing it.
                    previous = dispatcher.labels.frame
                    if not previous or time.monotonic() - previous.timestamp > 0.25:
                        last_frame.clear()
                        self.screen.request_immediate_frame()
                    try:
                        with contextlib.suppress(asyncio.TimeoutError):
                            await asyncio.wait_for(last_frame.wait(), 0.25)
                    except asyncio.CancelledError:
                        if not self._reset:  # the line has gone before it was sent
                            text_queue.put_nowait(msg)
                        raise
                    await safe_send_realtime(text=msg)

            async def watchdog_loop() -> None:
                nonlocal outcome
                while not self._stop_event.is_set() and not reconnect_event.is_set():
                    await asyncio.sleep(0.25)
                    if (
                        self._model_speaking
                        and self._audio
                        and not self._audio.playback_active
                        and not model_busy
                    ):
                        self._model_speaking = False
                        self.overlay.set_status("LISTENING")
                    now_m = time.monotonic()
                    if go_away_deadline is not None and now_m >= go_away_deadline:
                        outcome = "go_away"
                        reconnect_event.set()
                        return
                    if (
                        not self._voice_active
                        and not model_busy
                        and not self._inflight_tools
                        and not dispatcher.has_active_tools
                        and text_queue.empty()
                        and (now_m - self._last_activity_at)
                        >= self.settings.standby_idle_seconds
                    ):
                        outcome = "standby"
                        reconnect_event.set()
                        return

            async def execute_tool_async(call, key, turn):
                name, args = call.name, dict(call.args or {})
                try:
                    async with turn_lock:
                        if self._turn is not turn:
                            return
                        signature = (
                            name,
                            json.dumps(
                                {k: v for k, v in args.items() if k != "review"},
                                sort_keys=True,
                                ensure_ascii=False,
                            ),
                        )
                        if turn.denied or not turn.request.strip():
                            result = {
                                "ok": False,
                                "denied": True,
                                "error": "No authorized action. Stop.",
                            }
                        elif (
                            name
                            in {
                                "open_app",
                                "window_control",
                                "click_coordinates",
                                "drag_along",
                                "ui_action",
                                "type_text",
                                "browser_interact",
                            }
                            and signature in turn.seen
                        ):
                            result = {
                                "ok": True,
                                "duplicate": True,
                                "message": "Already dispatched once. Do not repeat.",
                            }
                        else:
                            if (
                                name == "draw_on_screen"
                                and (objects := object_request(turn.request))
                                and dispatcher.labels.fresh
                            ):
                                found = await asyncio.to_thread(
                                    locate_objects,
                                    dispatcher.labels.frame.jpeg_bytes,
                                    objects,
                                )
                                if found:
                                    args["items"] = found
                            elif name == "draw_on_screen" and (
                                marks := named_marks(turn.request)
                            ):
                                snapped = await dispatcher.labels.snap(
                                    marks, require_all=True
                                )
                                if snapped:
                                    args["items"] = snapped
                            result = await self._use_tool(dispatcher, name, args)
                            if result.get("ok"):
                                turn.seen.add(signature)
                                if name in {
                                    "draw_on_screen",
                                    "set_caption_style",
                                    "clear_screen",
                                }:
                                    self._ink_until = (
                                        0.0
                                        if name == "clear_screen"
                                        else time.monotonic()
                                        + min(
                                            90, float(args.get("duration_seconds", 16))
                                        )
                                    )
                        if self._turn is not turn:
                            return
                        turn.result(name, result)
                    if not reconnect_event.is_set() and not self._stop_event.is_set():
                        await safe_send_tool_response(
                            [
                                types.FunctionResponse(
                                    id=call.id, name=name, response=result
                                )
                            ]
                        )
                    self._last_activity_at = time.monotonic()
                except asyncio.CancelledError:
                    raise
                except Exception as exc:
                    self.console.print("Tool response interrupted", type(exc).__name__)
                    reconnect_event.set()
                finally:
                    if self._inflight_tools.get(key) is asyncio.current_task():
                        self._inflight_tools.pop(key, None)
                    if (
                        turn.finished
                        and self._turn is turn
                        and not self._works(turn)
                        and not reconnect_event.is_set()
                    ):
                        finish_turn(turn)

            def publish(turn):
                if not turn.should_publish():
                    return
                if turn.voice and self._voice_active and self._audio and turn.audio:
                    if not self._model_speaking:
                        self._model_speaking = True
                        self.overlay.set_status("SPEAKING")
                    for data in turn.audio:
                        self._audio.enqueue_audio(data)
                    turn.audio.clear()
                elif not turn.published:
                    self.overlay.append_assistant_chunk(turn.text)
                if not self.overlay.enabled and turn.finished:
                    self.console.print(turn.text, markup=False)
                turn.published = True

            def finish_turn(turn):
                nonlocal model_busy
                publish(turn)
                if (
                    turn.failed
                    and not turn.published
                    and not turn.denied
                    and not turn.drew
                ):
                    self._notice(
                        "I couldn't complete that step. Which item should I use?"
                    )
                if turn.published and not turn.voice:
                    self._ink_until = time.monotonic() + max(12, len(turn.text) * 0.07)
                self.overlay.finish_assistant_message()
                self._turn = Turn()
                self._voice_turn = model_busy = False
                if not self._voice_active and text_queue.empty():
                    self.screen.standby = True
                    self.overlay.set_sharing(False)
                if not self._model_speaking:
                    self.overlay.set_status(
                        "PAUSED" if dispatcher.paused else "LISTENING"
                    )

            async def receive_loop() -> None:
                nonlocal outcome, go_away_deadline, model_busy
                while not self._stop_event.is_set() and not reconnect_event.is_set():
                    received_any = False
                    async for msg in session.receive():
                        received_any = True
                        if self._stop_event.is_set():
                            outcome = "stopped"
                            return

                        if msg.session_resumption_update:
                            upd = msg.session_resumption_update
                            if upd.resumable and upd.new_handle:
                                self._resumption_handle = upd.new_handle
                            elif upd.resumable is False:
                                self._resumption_handle = None

                        if msg.go_away is not None:
                            secs = _parse_go_away_seconds(msg.go_away)
                            self.console.print(
                                f"[yellow]Server GoAway ({msg.go_away.time_left}) — finishing active turn before seamless resume...[/yellow]"
                            )
                            if (
                                not model_busy
                                and not self._inflight_tools
                                and not self._turn.request  # which still gets its answer
                            ):
                                outcome = "go_away"
                                reconnect_event.set()
                                return
                            go_away_deadline = time.monotonic() + max(
                                1.0, min(secs - 5.0, 8.0)
                            )

                        if (
                            msg.tool_call_cancellation
                            and msg.tool_call_cancellation.ids
                        ):
                            for cid in msg.tool_call_cancellation.ids:
                                task = self._inflight_tools.pop(cid, None)
                                if task and not task.done():
                                    task.cancel()

                        sc = msg.server_content
                        if sc and sc.interrupted:
                            if self._audio:
                                self._audio.clear_playback()
                            for task in list(self._inflight_tools.values()):
                                task.cancel()
                            self._turn = Turn()
                            self._model_speaking = model_busy = self._voice_turn = False
                            self.overlay.clear_answer()
                            self.overlay.set_status("LISTENING")
                        if (
                            sc
                            and sc.input_transcription
                            and sc.input_transcription.text
                        ):
                            if not self._voice_turn:
                                self._turn = Turn(voice=True)
                                self._voice_turn = True
                                self.overlay.clear_answer()
                            self._turn.request += sc.input_transcription.text
                            self._last_activity_at = time.monotonic()
                            if (
                                _norm(self._turn.request) in STOP_WORDS
                                and sc.input_transcription.finished
                            ):
                                self._stop_work()
                                return

                        turn = self._turn
                        if msg.tool_call and msg.tool_call.function_calls:
                            model_busy = True
                            self._last_activity_at = time.monotonic()
                            self.overlay.set_status("ACTING")
                            turn.text = ""
                            turn.audio.clear()
                            for call in msg.tool_call.function_calls:
                                key = call.id or uuid.uuid4().hex
                                if key not in self._inflight_tools:
                                    task = asyncio.create_task(
                                        execute_tool_async(call, key, turn)
                                    )
                                    task.turn = turn
                                    self._inflight_tools[key] = task
                        if not sc:
                            continue
                        status = getattr(sc, "interaction_status", None)
                        status = str(getattr(status, "value", status)).upper()
                        if (
                            sc.model_turn
                            or sc.output_transcription
                            or "IN_PROGRESS" in status
                        ):
                            self._last_activity_at = time.monotonic()
                            model_busy = True
                        chunk = (
                            sc.output_transcription.text
                            if sc.output_transcription
                            else ""
                        )
                        for part in sc.model_turn.parts or [] if sc.model_turn else []:
                            if part.thought:
                                continue
                            if (
                                part.inline_data
                                and part.inline_data.data
                                and turn.voice
                                and self._voice_active
                            ):
                                turn.audio.append(part.inline_data.data)
                            elif part.text and not sc.output_transcription:
                                chunk = (chunk or "") + part.text
                        if chunk:
                            turn.text += chunk
                            if (
                                turn.direct_answer
                                and not turn.voice
                                and not self._works(turn)
                                and turn.should_publish()
                            ):
                                self.overlay.append_assistant_chunk(chunk)
                                turn.published = True
                        if (
                            turn.direct_answer
                            and turn.voice
                            and turn.audio
                            and turn.should_publish()
                            and not self._works(turn)
                        ):
                            publish(turn)
                        background = self.settings.thinking_level != "minimal"
                        finished = "IDLE" in status or (
                            sc.turn_complete
                            and (not background or "IN_PROGRESS" not in status)
                        )
                        if finished:
                            turn.finished = True
                            if self._works(turn):
                                continue
                            finish_turn(turn)
                            if go_away_deadline is not None and not self._inflight_tools:
                                outcome = "go_away"
                                reconnect_event.set()
                                return

                    if not received_any:
                        outcome = "eof"
                        return

            tasks = [
                asyncio.create_task(send_video_loop()),
                asyncio.create_task(send_audio_loop()),
                asyncio.create_task(send_text_loop()),
                asyncio.create_task(watchdog_loop()),
                asyncio.create_task(receive_loop()),
                asyncio.create_task(reconnect_event.wait()),
                asyncio.create_task(self._stop_event.wait()),
            ]
            try:
                done, pending = await asyncio.wait(
                    tasks, return_when=asyncio.FIRST_COMPLETED
                )
                for d in done:
                    exc = d.exception()
                    if exc is not None and not isinstance(exc, asyncio.CancelledError):
                        raise exc
            finally:
                reconnect_event.set()
                for t in tasks:
                    t.cancel()
                await asyncio.gather(*tasks, return_exceptions=True)

                inflight = list(self._inflight_tools.values())
                self._inflight_tools.clear()
                for t in inflight:
                    if not t.done():
                        t.cancel()
                if inflight:
                    await asyncio.gather(*inflight, return_exceptions=True)
                self._audio_end_event = None
        finally:
            with contextlib.suppress(Exception):
                await ctx_mgr.__aexit__(None, None, None)

        return outcome

    async def _stdin_loop(
        self,
        text_queue: asyncio.Queue[str],
        dispatcher: ToolDispatcher,
        loop: asyncio.AbstractEventLoop,
    ) -> None:
        while not self._stop_event.is_set():
            try:
                line = await loop.run_in_executor(None, sys.stdin.readline)
            except Exception:
                return
            if not line:
                return
            cmd = line.strip()
            if not cmd:
                continue

            if self._pending_approval is not None:
                req_id, fut = self._pending_approval
                if not fut.done():
                    ans = cmd.lower() in {"y", "yes", "ok", "approve"}
                    fut.set_result(ans)
                    self.overlay.clear_approval(req_id)
                    continue

            lower = cmd.lower()
            if lower in {"/quit", "/exit", "/q"}:
                self._stop_event.set()
                self._wake_event.set()
                return
            if lower == "/pause":
                dispatcher.paused = not dispatcher.paused
                self.overlay.set_pause_state(dispatcher.paused)
                self.overlay.set_status(
                    "PAUSED" if dispatcher.paused else "LISTENING",
                    "Actions paused" if dispatcher.paused else "Ready",
                )
                self.console.print(
                    f"[yellow]Actions {'PAUSED' if dispatcher.paused else 'RESUMED'}.[/yellow]"
                )
                continue
            if lower == "/mute":
                self._toggle_voice(loop)
                continue
            if lower.startswith("/mode "):
                new_mode = lower.split(" ", 1)[1].strip()
                if new_mode in {"smart", "all", "auto"}:
                    dispatcher.approval_mode = new_mode
                    self.console.print(
                        f"[yellow]Approval mode set to: {new_mode}[/yellow]"
                    )
                else:
                    self.console.print("[red]Valid modes: smart, all, auto[/red]")
                continue
            if lower == "/clear":
                self.overlay.clear()
                self.console.print("[dim]Cleared screen highlights.[/dim]")
                continue

            self._handle_hud_event({"event": "user_text", "text": cmd})
