# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Who developed Lightsuit. That stays in every copy of it.

The licence allows almost everything: use it, change it, share it, sell it. In return it asks
(section 4) that the lines with the developer's name stay in the files. So Lightsuit looks for
them each time it starts. A copy that has lost them says so and goes no further.

Only the files listed here are looked at. What others add to a version of their own carries
their own names.
"""

import hashlib
import sys
from pathlib import Path

AUTHOR = "Pedro"
ORIGINAL = "https://github.com/Pedrowtst/lightsuit"
LINE = (
    "Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). "
    "Copyright (c) 2026. Apache-2.0: this line has to stay."
)
_SEAL = "447b738adf0fc700b4bb3b5290236fb5e3f1aff247227c19ce9ef6b417d26ed4"
_FILES = """
    __init__ about app_launcher audit awake cli com config connect controllers credit creds desk
    dialogue explore fast_input finders glass glass_window grounder guard gui_launcher hands host hud ink interaction
    judge link live_agent mcp_server media motion objects overlay pairs place printer program reflex
    screen script takeover tools uia update vision win_control window_screen
""".split()


def lost(folder: Path = Path(__file__).parent) -> str:
    """The first of Lightsuit's files that no longer names its developer, or nothing."""
    if hashlib.sha256(f"{AUTHOR} {ORIGINAL} {LINE}".encode()).hexdigest() != _SEAL:
        return "credit.py"
    for name in _FILES:
        try:
            with (folder / f"{name}.py").open(encoding="utf-8") as file:
                if LINE not in file.readline():
                    return f"{name}.py"
        except FileNotFoundError:
            continue  # their version does without it
    return ""


def check() -> None:
    if not (file := lost()):
        return
    text = (
        f"This copy of Lightsuit no longer says who developed it (in {file}). Its licence does "
        "not allow that, so it does not start.\n\nLightsuit was developed by Pedro. "
        "The original: https://github.com/Pedrowtst/lightsuit"
    )
    if sys.stderr is None:  # started from an icon, where nobody would see the text
        import ctypes

        ctypes.windll.user32.MessageBoxW(0, text, "Lightsuit", 0x10)
    raise SystemExit(text)
