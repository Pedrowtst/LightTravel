# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Adaptive continuous screen capture and playback-gated bidirectional 16kHz/24kHz PCM audio I/O."""

from __future__ import annotations

import asyncio
import io
import queue
import threading
import time
from dataclasses import dataclass

import numpy as np
import sounddevice as sd

from .screen import SETTLED_DIFF, Screen, Shot, edge_density, shared_screen

INPUT_SAMPLE_RATE = 16_000
OUTPUT_SAMPLE_RATE = 24_000
INPUT_CHUNK_SAMPLES = 640  # 40ms at 16 kHz (optimal for Gemini Live VAD & low latency)
OUTPUT_CHUNK_SAMPLES = 960  # 40ms at 24 kHz (crisp barge-in cutoff)

LOOK_S = 0.05  # time between looks at the screen once a frame may be sent
MAX_SETTLE_S = 0.3  # send anyway when it keeps moving, as in a video


@dataclass
class ScreenFrame:
    jpeg_bytes: bytes
    width: int
    height: int
    diff_score: float
    timestamp: float
    density: bytes = b""
    shot: Shot | None = None  # full-resolution source, for reading text locally


def _difference(a: np.ndarray, b: np.ndarray | None) -> float:
    return 1.0 if b is None else float(np.mean(np.abs(a - b)))


class AdaptiveScreenStreamer:
    """Streams live screen frames adaptively to save Free Tier quota while staying responsive."""

    def __init__(
        self,
        monitor_index: int = 1,
        max_width: int = 1280,
        jpeg_quality: int = 65,
        active_fps: float = 1.0,
        idle_fps: float = 0.25,
        diff_threshold: float = 0.015,
    ) -> None:
        self.monitor_index = monitor_index
        self.max_width = max_width
        self.jpeg_quality = jpeg_quality
        self.active_interval = 1.0 / max(0.1, active_fps)
        self.idle_interval = 1.0 / max(0.05, idle_fps)
        self.diff_threshold = diff_threshold
        self._sent_thumb: np.ndarray | None = None
        self._seen_thumb: np.ndarray | None = None
        self._seen_id: int | None = None
        self._moving_since: float | None = None
        self._last_sent_at: float = 0.0
        self._force_event = threading.Event()
        self.frames_sent: int = 0
        self.frames_skipped: int = 0
        self.paused: bool = False
        self.standby: bool = False

    def request_immediate_frame(self) -> None:
        """Force the capture thread to grab and emit a fresh screen frame immediately."""
        self._force_event.set()

    def capture_if_needed(
        self, screen: Screen, force: bool = False
    ) -> ScreenFrame | None:
        if self.paused or self.standby:
            return None
        now = time.monotonic()
        if not force and now < self._due_at():
            return None

        shot = screen.grab()
        previous = self._seen_thumb
        if shot.frame_id != self._seen_id or previous is None:
            self._seen_id, self._seen_thumb = shot.frame_id, shot.thumbnail()
        changed = _difference(self._seen_thumb, self._sent_thumb)
        step = _difference(self._seen_thumb, previous)
        if not (force or self._worth_sending(changed, step, now)):
            self.frames_skipped += 1
            return None

        frame = self._frame(shot, self.max_width, changed)
        self._sent_thumb = self._seen_thumb
        self._last_sent_at = now
        self._moving_since = None
        self.frames_sent += 1
        return frame

    def _due_at(self) -> float:
        return self._last_sent_at + min(self.active_interval, self.idle_interval)

    def _worth_sending(self, changed: float, step: float, now: float) -> bool:
        """Spend the frame budget on a settled screen, not on a half-open menu.

        changed: difference from the last frame sent. step: difference from the last look.
        """
        elapsed = now - self._last_sent_at
        if elapsed >= self.idle_interval:
            return True
        if changed < self.diff_threshold or elapsed < self.active_interval:
            self._moving_since = None
            return False
        if step < SETTLED_DIFF:
            return True
        if self._moving_since is None:
            self._moving_since = now
        return now - self._moving_since >= MAX_SETTLE_S

    def _frame(self, shot: Shot, max_width: int, diff: float) -> ScreenFrame:
        img = shot.image(max_width)
        buf = io.BytesIO()
        # Omit optimize=True for 2-3x lower CPU latency per frame
        img.save(buf, format="JPEG", quality=self.jpeg_quality)
        return ScreenFrame(
            jpeg_bytes=buf.getvalue(),
            width=img.width,
            height=img.height,
            diff_score=diff,
            timestamp=shot.at,
            density=edge_density(img),
            shot=shot,
        )

    def single_frame(self) -> ScreenFrame:
        """One local observation for a named drawing request, never queued for upload."""
        shot = shared_screen(self.monitor_index).grab()
        return self._frame(shot, max(2560, self.max_width), 1.0)

    async def stream_frames(
        self, out_queue: asyncio.Queue[ScreenFrame], stop_event: asyncio.Event
    ) -> None:
        """Watches the screen on a worker thread and pushes adaptive frames into out_queue."""
        loop = asyncio.get_running_loop()

        def worker() -> None:
            screen = shared_screen(self.monitor_index)
            first = True
            while not stop_event.is_set():
                forced = first or self._force_event.is_set()
                if forced:
                    self._force_event.clear()
                first = False
                if self.standby or self.paused:
                    self._force_event.wait(timeout=0.25)
                    continue
                try:
                    frame = self.capture_if_needed(screen, force=forced)
                except Exception:
                    frame = None
                if frame is not None:

                    def _put(f: ScreenFrame = frame) -> None:
                        if out_queue.full():
                            try:
                                out_queue.get_nowait()
                            except asyncio.QueueEmpty:
                                pass
                        try:
                            out_queue.put_nowait(f)
                        except asyncio.QueueFull:
                            pass

                    try:
                        loop.call_soon_threadsafe(_put)
                    except RuntimeError:
                        return
                # Rest until another frame may be sent, then look often.
                rest = max(LOOK_S, self._due_at() - time.monotonic())
                self._force_event.wait(timeout=min(0.22, rest))

        await asyncio.to_thread(worker)


class BidirectionalAudioIO:
    """Full-duplex 16kHz mic + 24kHz speaker I/O with smart playback-aware echo suppression."""

    def __init__(
        self, loop: asyncio.AbstractEventLoop, echo_suppression: bool = True
    ) -> None:
        self._loop = loop
        self.echo_suppression = echo_suppression
        self.mic_queue: asyncio.Queue[bytes] = asyncio.Queue(maxsize=64)
        self._play_queue: queue.Queue[bytes] = queue.Queue(maxsize=320)
        self._play_buffer = bytearray()
        self._play_lock = threading.Lock()
        self._in_stream: sd.RawInputStream | None = None
        self._out_stream: sd.RawOutputStream | None = None
        self.muted: bool = False
        self.active: bool = False
        self.latest_level: float = 0.0
        self._last_speaker_active_at: float = 0.0
        self._speaker_rms: float = 0.0
        self._barge_streak: int = 0
        self._silence_chunk = bytes(INPUT_CHUNK_SAMPLES * 2)

    @property
    def is_speaking(self) -> bool:
        return (time.monotonic() - self._last_speaker_active_at) < 0.30

    @property
    def playback_active(self):
        with self._play_lock:
            return (
                self.is_speaking
                or bool(self._play_buffer)
                or not self._play_queue.empty()
            )

    def drain_mic(self) -> None:
        """Drop any queued stale mic frames (called cleanly on mute/unmute)."""
        while True:
            try:
                self.mic_queue.get_nowait()
            except asyncio.QueueEmpty:
                break

    def start(self) -> None:
        if self.active:
            return

        def on_mic(indata: bytes, frames: int, time_info, status) -> None:
            if self.muted or not self.active:
                self.latest_level = 0.0
                self._barge_streak = 0
                return

            chunk = bytes(indata)
            samples = np.frombuffer(chunk, dtype=np.int16).astype(np.float32) / 32768.0
            rms = float(np.sqrt(np.mean(samples * samples))) if samples.size else 0.0

            # Smart laptop-speaker echo gate: while Gemini is speaking (+320ms room echo tail),
            # suppress acoustic speaker bleed unless clear near-field human speech barges in.
            send_chunk = chunk
            now = time.monotonic()
            if self.echo_suppression and (now - self._last_speaker_active_at) < 0.32:
                barge_threshold = max(0.11, self._speaker_rms * 1.85)
                if rms >= barge_threshold:
                    self._barge_streak += 1
                else:
                    self._barge_streak = 0
                if self._barge_streak < 2:
                    send_chunk = self._silence_chunk
                    rms = 0.0
            else:
                self._barge_streak = 0

            self.latest_level = min(1.0, rms * 5.2)

            def _push(data: bytes = send_chunk) -> None:
                if self.mic_queue.full():
                    try:
                        self.mic_queue.get_nowait()
                    except asyncio.QueueEmpty:
                        pass
                try:
                    self.mic_queue.put_nowait(data)
                except asyncio.QueueFull:
                    pass

            try:
                self._loop.call_soon_threadsafe(_push)
            except RuntimeError:
                pass

        def on_speaker(outdata: bytearray, frames: int, time_info, status) -> None:
            needed = frames * 2  # 16-bit mono = 2 bytes per sample
            with self._play_lock:
                while len(self._play_buffer) < needed:
                    try:
                        self._play_buffer.extend(self._play_queue.get_nowait())
                    except queue.Empty:
                        break
                if len(self._play_buffer) >= needed:
                    slice_bytes = bytes(self._play_buffer[:needed])
                    outdata[:] = slice_bytes
                    del self._play_buffer[:needed]
                    has_audio = True
                elif len(self._play_buffer) > 0:
                    avail = len(self._play_buffer)
                    slice_bytes = bytes(self._play_buffer)
                    outdata[:avail] = slice_bytes
                    outdata[avail:] = bytes(needed - avail)
                    self._play_buffer.clear()
                    has_audio = True
                else:
                    outdata[:] = bytes(needed)
                    slice_bytes = b""
                    has_audio = False

            if has_audio and slice_bytes:
                sp_samples = (
                    np.frombuffer(slice_bytes, dtype=np.int16).astype(np.float32)
                    / 32768.0
                )
                sp_rms = (
                    float(np.sqrt(np.mean(sp_samples * sp_samples)))
                    if sp_samples.size
                    else 0.0
                )
                if sp_rms > 0.004:
                    self._speaker_rms = sp_rms
                    self._last_speaker_active_at = time.monotonic()
            else:
                self._speaker_rms *= 0.8

        self._in_stream = sd.RawInputStream(
            samplerate=INPUT_SAMPLE_RATE,
            channels=1,
            dtype="int16",
            blocksize=INPUT_CHUNK_SAMPLES,
            callback=on_mic,
        )
        self._out_stream = sd.RawOutputStream(
            samplerate=OUTPUT_SAMPLE_RATE,
            channels=1,
            dtype="int16",
            blocksize=OUTPUT_CHUNK_SAMPLES,
            callback=on_speaker,
        )
        self._in_stream.start()
        self._out_stream.start()
        self.active = True

    def enqueue_audio(self, pcm_24k_bytes: bytes) -> None:
        if not self.active or not pcm_24k_bytes:
            return
        try:
            self._play_queue.put_nowait(pcm_24k_bytes)
        except queue.Full:
            pass

    def clear_playback(self) -> None:
        """Immediately halt queued speaker audio when the user interrupts (barge-in)."""
        with self._play_lock:
            self._play_buffer.clear()
            while True:
                try:
                    self._play_queue.get_nowait()
                except queue.Empty:
                    break
        self._speaker_rms = 0.0
        self._last_speaker_active_at = 0.0

    def stop(self) -> None:
        self.active = False
        self.clear_playback()
        for stream in (self._in_stream, self._out_stream):
            if stream is not None:
                try:
                    stream.stop()
                    stream.close()
                except Exception:
                    pass
        self._in_stream = None
        self._out_stream = None
