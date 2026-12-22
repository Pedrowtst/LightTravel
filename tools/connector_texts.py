# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Writes the texts that AIs read from mcp_server.py into the connector in Rust.

They were found by measuring, so nobody copies them by hand. A test fails when the two differ:

    python tools/connector_texts.py
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
FILE = ROOT / "crates" / "connector" / "src" / "texts.rs"

sys.path.insert(0, str(ROOT / "src"))

from lightsuit import __version__, credit, mcp_server  # noqa: E402


def raw(text: str) -> str:
    """The same text in Rust, readable and without a change."""
    fence = "#" * (1 + max((len(run) for run in re.findall(r'"(#*)', text)), default=0))
    return f'r{fence}"{text}"{fence}'


def as_json(value: object) -> str:
    """What the Python connector sends for it."""
    return raw(json.dumps(value, ensure_ascii=False))


def texts() -> str:
    versions = ", ".join(map(raw, mcp_server.VERSIONS))
    names = "".join(f"    ({raw(name)}, {raw(known)}),\n" for name, known in mcp_server._NAMES.items())
    tools = "".join(f"    {as_json(tool)},\n" for tool in mcp_server.TOOLS)
    return (
        f"// {credit.LINE}\n"
        "//! Written by tools/connector_texts.py from src/lightsuit/mcp_server.py. Change it there and run that again.\n\n"
        f"pub const VERSION: &str = {raw(__version__)};\n"
        f"/// Of the protocol, the newest first.\n"
        f"pub const VERSIONS: &[&str] = &[{versions}];\n"
        "/// How people know an app, by what it calls itself.\n"
        f"pub const NAMES: &[(&str, &str)] = &[\n{names}];\n"
        "/// As JSON, like the tools.\n"
        f"pub const INSTRUCTIONS: &str = {as_json(mcp_server.INSTRUCTIONS)};\n"
        f"pub const TOOLS: &[&str] = &[\n{tools}];\n"
    )


if __name__ == "__main__":
    FILE.write_text(texts(), encoding="utf-8", newline="\n")
    print(f"{FILE.relative_to(ROOT)} is up to date.")
