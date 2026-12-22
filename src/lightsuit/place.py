# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Where Lightsuit itself is, and where it keeps what belongs to the person.

A downloaded Lightsuit has a folder for every version, so everything that has to outlive an update
lies beside them, in "data": the settings with the key, the connection key and the logs. In a
checkout of the source, both are the same folder.
"""

import sys
from pathlib import Path

PROGRAM = Path(__file__).resolve().parents[2]
INSTALLED = PROGRAM.parent.name == "versions" and (PROGRAM.parents[1] / "data").is_dir()
HOME = PROGRAM.parents[1] if INSTALLED else PROGRAM
DATA = HOME / "data" if INSTALLED else PROGRAM
ASSETS = PROGRAM / "assets"


def program(name: str) -> Path:
    """One of Lightsuit's own programs, under an address that stays right after an update."""
    if INSTALLED:
        return HOME / "current" / ".venv" / "Scripts" / name
    return Path(sys.executable).with_name(name)
