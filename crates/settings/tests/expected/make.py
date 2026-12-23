# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Writes down how the Python version reads files with settings, so that the Rust one can be compared with it.

    python crates/settings/tests/expected/make.py [how many files made by chance] [seed]

Half of these files are nonsense on purpose: people write into them by hand.
"""

import io
import json
import logging
import math
import random
import sys
import tempfile
from pathlib import Path
from unittest.mock import patch

from dotenv.main import DotEnv

from lightsuit.config import Settings

FILE = Path(__file__).with_name("settings.json")
OUTSIDE = {"A": "from outside", "EMPTY": ""}
PIECES = (
    "A", "B", "A", "B", "NAME", "=", "=", "=", " ", "  ", "\t", "#", " # why", "'", '"', "'one two'", '"one\\ntwo"', "\\", "\\n", "\\'", '\\"',
    "\n", "\n", "\n", "\r\n", "\r", "${A}", "${B}", "${B:-other}", "${EMPTY:-other}", "${", "}", ":-", "$", "export ", "export", "é", "\u00a0",
    "\x0b", "\x1c", "\u2028", "\ufeff", "value", "x=y",
)  # fmt: skip
NAMES = {  # in Rust: in Python
    "live_model": "live_model", "grounding_model": "grounding_model", "quick_model": "quick_model", "quick_url": "quick_url",
    "quick_key": "quick_key", "gemini_key": "gemini_api_key", "voice": "voice_name", "active_fps": "active_fps", "idle_fps": "idle_fps",
    "frame_diff": "frame_diff_threshold", "stream_width": "stream_max_width", "jpeg_quality": "stream_jpeg_quality",
    "media_resolution": "media_resolution", "proactive_video": "proactive_video", "thinking": "thinking_level",
    "echo_suppression": "echo_suppression", "standby_s": "standby_idle_seconds", "approval_mode": "approval_mode", "updates": "updates",
    "overlay": "overlay_enabled", "text_only": "text_only", "voice_start": "voice_start_active",
}  # fmt: skip
WORDS = (
    "LIVE_MODEL", "GROUNDING_MODEL", "QUICK_MODEL", "QUICK_URL", "QUICK_KEY", "VOICE", "MEDIA_RESOLUTION", "THINKING_LEVEL", "APPROVAL_MODE",
)  # fmt: skip
NUMBERS = "ACTIVE_FPS", "IDLE_FPS", "DIFF_THRESHOLD", "STANDBY_SECONDS"
SWITCHES = "PROACTIVE_VIDEO", "ECHO_SUPPRESSION", "UPDATES", "OVERLAY", "TEXT_ONLY", "VOICE_START"


def file(text: str) -> dict:
    with patch.dict("os.environ", OUTSIDE, clear=True):
        said = DotEnv(None, io.StringIO(text, newline=None), override=False).dict()
    return dict(text=text, says=list(said.items()))


def settings(text: str, outside: dict) -> dict:
    """What is not as it would be without any settings."""
    with tempfile.TemporaryDirectory() as folder, patch.dict("os.environ", outside, clear=True):
        path = Path(folder, ".env")
        path.write_bytes(text.encode())
        load, plain = Settings.load(path), Settings()
    are = {rust: getattr(load, name) for rust, name in NAMES.items() if getattr(load, name) != getattr(plain, name)}
    are |= {"frame_diff": {"nan": "NaN"}.get(str(f), str(f)) for f in [are.get("frame_diff", 0)] if not math.isfinite(f)}
    return dict(text=text, outside=outside, are=are)


def by_chance(some: random.Random) -> dict:
    def one() -> tuple[str, str]:
        kind = some.randrange(4)
        if kind == 0:
            return some.choice(WORDS), some.choice(["", " ", "One Two", " Straße ", "'quoted'", "high", "ALL"])
        if kind == 1:
            return some.choice(NUMBERS), some.choice(["0", "0.1", " 2.5 ", "1e3", "-4", ".7", "60", "nan", "inf", "+1."])
        if kind == 2:
            return some.choice(("MAX_WIDTH", "JPEG_QUALITY")), some.choice(["1", "80", " 95 ", "+50"])
        return some.choice(SWITCHES), some.choice(["", " ", "1", "0", "true", "True ", "YES", "on", "off", "no", "2", "ja"])

    def name(what: str) -> str:
        return some.choice(("LIGHTSUIT_", "LIGHTSUIT_", "NOCA_LIVE_", "NOCA_")) + what

    lines = [f"{name(what)}={value}" for what, value in (one() for _ in range(some.randrange(9)))]
    lines += [f"GEMINI_API_KEY={some.choice(['', ' a-key ', 'a-key # not mine'])}"] * some.randrange(2)
    return settings("\n".join(lines), {name(what): value for what, value in (one() for _ in range(some.randrange(4)))})


if __name__ == "__main__":
    count, seed = [int(n) for n in sys.argv[1:]] + [300, 1][len(sys.argv) - 1 :]
    some = random.Random(seed)
    logging.disable()
    root = Path(__file__).resolve().parents[4]
    files = [file("".join(some.choices(PIECES, k=some.randrange(1, 16)))) for _ in range(count)]
    many = [settings((root / ".env.example").read_text(encoding="utf-8"), {}), *(by_chance(some) for _ in range(count // 4))]
    lines = [json.dumps(one, ensure_ascii=False) for one in (*files, *many)]
    FILE.write_text("[\n" + ",\n".join(lines) + "\n]\n", encoding="utf-8", newline="\n")
    print(FILE.name, len(lines), "cases,", FILE.stat().st_size // 1000, "kB")
