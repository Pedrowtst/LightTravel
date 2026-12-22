# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Configuration loader for Lightsuit."""

from __future__ import annotations

import os
from dataclasses import dataclass, field
from pathlib import Path

from dotenv import load_dotenv

from .place import DATA


def _env(name: str, default: str = "") -> str:
    """One setting. Files from before the product was called Lightsuit still work."""
    for key in (f"LIGHTSUIT_{name}", f"NOCA_LIVE_{name}", f"NOCA_{name}"):
        if (value := os.getenv(key)) is not None:
            return value
    return default


def _bool_env(name: str, default: bool) -> bool:
    raw = _env(name)
    return raw.strip().lower() in {"1", "true", "yes", "on"} if raw else default


def _detect_browser_executable() -> str | None:
    env_path = os.getenv("BROWSER_EXECUTABLE_PATH", "").strip()
    if env_path and Path(env_path).is_file():
        return env_path
    candidates = [
        Path(os.environ.get("ProgramFiles", r"C:\Program Files"))
        / "Google"
        / "Chrome"
        / "Application"
        / "chrome.exe",
        Path(os.environ.get("ProgramFiles(x86)", r"C:\Program Files (x86)"))
        / "Google"
        / "Chrome"
        / "Application"
        / "chrome.exe",
        Path(os.environ.get("LOCALAPPDATA", ""))
        / "Google"
        / "Chrome"
        / "Application"
        / "chrome.exe",
        Path(os.environ.get("ProgramFiles(x86)", r"C:\Program Files (x86)"))
        / "Microsoft"
        / "Edge"
        / "Application"
        / "msedge.exe",
        Path(os.environ.get("ProgramFiles", r"C:\Program Files"))
        / "Microsoft"
        / "Edge"
        / "Application"
        / "msedge.exe",
    ]
    for path in candidates:
        if path.is_file():
            return str(path)
    return None


@dataclass
class Settings:
    data_dir: Path = DATA
    controllers_dir: Path = field(
        default_factory=lambda: DATA / "noca-controllers" / "v0.0.1"
    )
    creds_dir: Path = field(default_factory=lambda: DATA / ".noca-creds")
    audit_db_path: Path = field(
        default_factory=lambda: DATA / "lightsuit_audit.sqlite3"
    )
    logs_dir: Path = field(default_factory=lambda: DATA / "logs")

    gemini_api_key: str = ""
    live_model: str = "gemini-4-live"
    grounding_model: str = "gemini-3.5-flash-lite"
    # Decides fast while a reflex runs. With an address, any OpenAI-style model works.
    quick_model: str = "gemini-decision-2"
    quick_url: str = ""
    quick_key: str = ""
    voice_name: str = "Aoede"

    # Adaptive live video streaming (MEDIUM resolution so Gemini can actually read desktop icons & text!)
    active_fps: float = 1.0
    idle_fps: float = 0.25
    frame_diff_threshold: float = 0.015
    stream_max_width: int = 1280
    stream_jpeg_quality: int = 76
    media_resolution: str = "MEDIUM"  # LOW, MEDIUM, HIGH
    proactive_video: bool = False
    thinking_level: str = "minimal"

    # Audio & Session lifecycle
    echo_suppression: bool = True
    standby_idle_seconds: float = 32.0

    # Safety & UX
    approval_mode: str = "smart"  # smart, all, auto
    updates: bool = True  # look once a day whether there is a newer version
    overlay_enabled: bool = True
    voice_start_active: bool = False
    text_only: bool = False
    monitor_index: int = 1

    # NOCA controller endpoints (localhost HTTPS)
    computer_url: str = "https://127.0.0.1:8000"
    browser_url: str = "https://127.0.0.1:8001"
    browser_executable: str | None = None

    @property
    def has_controllers(self) -> bool:
        """NVIDIA's own programs are not part of Lightsuit, but the voice assistant can use them."""
        folders = self.controllers_dir, self.controllers_dir / "dist"
        return any((f / "computer_controller.exe").is_file() for f in folders)

    @classmethod
    def load(cls, env_file: Path | None = None) -> "Settings":
        target_env = env_file or (DATA / ".env")
        if target_env.is_file():
            load_dotenv(target_env, override=False)

        controllers_env = os.getenv("NOCA_CONTROLLERS_DIR", "").strip()
        controllers_dir = (
            Path(controllers_env)
            if controllers_env
            else (DATA / "noca-controllers" / "v0.0.1")
        )

        creds_env = os.getenv("NOCA_CRED_DIR", "").strip()
        creds_dir = Path(creds_env) if creds_env else (DATA / ".noca-creds")

        return cls(
            data_dir=DATA,
            controllers_dir=controllers_dir,
            creds_dir=creds_dir,
            audit_db_path=DATA / "lightsuit_audit.sqlite3",
            logs_dir=DATA / "logs",
            gemini_api_key=os.getenv("GEMINI_API_KEY", "").strip(),
            live_model=_env("LIVE_MODEL").strip() or "gemini-4-live",
            grounding_model=_env("GROUNDING_MODEL").strip() or "gemini-3.5-flash-lite",
            quick_model=_env("QUICK_MODEL", "").strip() or "gemini-decision-2",
            quick_url=_env("QUICK_URL", "").strip(),
            quick_key=_env("QUICK_KEY", "").strip(),
            voice_name=_env("VOICE", "Aoede").strip() or "Aoede",
            active_fps=max(0.2, min(3.0, float(_env("ACTIVE_FPS", "1.0")))),
            idle_fps=max(0.05, min(1.0, float(_env("IDLE_FPS", "0.25")))),
            frame_diff_threshold=float(_env("DIFF_THRESHOLD", "0.015")),
            stream_max_width=int(_env("MAX_WIDTH", "1280")),
            stream_jpeg_quality=int(_env("JPEG_QUALITY", "76")),
            media_resolution=_env("MEDIA_RESOLUTION", "MEDIUM").strip().upper(),
            proactive_video=_bool_env("PROACTIVE_VIDEO", False),
            thinking_level=_env("THINKING_LEVEL", "minimal").strip().lower(),
            echo_suppression=_bool_env("ECHO_SUPPRESSION", True),
            standby_idle_seconds=max(
                30.0, min(110.0, float(_env("STANDBY_SECONDS", "32.0")))
            ),
            approval_mode=_env("APPROVAL_MODE", "smart").strip().lower(),
            updates=_bool_env("UPDATES", True),
            overlay_enabled=_bool_env("OVERLAY", True),
            text_only=_bool_env("TEXT_ONLY", False),
            voice_start_active=_bool_env("VOICE_START", False),
            browser_executable=_detect_browser_executable(),
        )
