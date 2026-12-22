# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Connects Lightsuit to the AI apps on this computer, and disconnects it again.

Each app keeps its own list of tools in a file. Lightsuit adds one entry called "lightsuit",
keeps a copy of the file as it was, and changes nothing else in it.
"""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import threading
import tomllib
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path
from typing import Any

from .place import program

NAME = "lightsuit"
_OURS = re.compile(
    r"^[ \t]*\[\s*mcp_servers\s*\.\s*[\"']?lightsuit[\"']?\s*(?:\.[^\n]*)?\][^\n]*\n?"
    r"(?:(?![ \t]*\[)[^\n]*(?:\n|\Z))*",
    re.M,
)


class Trouble(Exception):
    """Why nothing was changed, in words for the person."""


def command() -> str:
    """The program an app starts: small, and without a window of its own."""
    exe = program("lightsuit-mcp.exe")
    if not exe.is_file():
        raise Trouble("Lightsuit is not fully installed. Install it again to repair it.")
    return str(exe)


@dataclass(frozen=True)
class App:
    key: str
    name: str
    file: Path  # the list of tools this app reads
    under: str = "mcpServers"  # where in that file the list is
    typed: bool = False  # this app wants to be told that the tool is a program
    finish: str = ""  # what is left for the person to do

    @property
    def toml(self) -> bool:
        return self.file.suffix == ".toml"

    def _read(self) -> tuple[str, dict[str, Any]]:
        try:
            text = self.file.read_bytes().decode("utf-8-sig")
            data = tomllib.loads(text) if self.toml else json.loads(text or "{}")
        except FileNotFoundError:
            return "", {}
        except (OSError, ValueError):
            data = None
        if not isinstance(data, dict) or not isinstance(data.get(self.under, {}), dict):
            raise Trouble(f"Lightsuit cannot read {self.name}'s settings, so it changed nothing.")
        return text, data

    @property
    def connected(self) -> bool:
        """True when the app starts this copy of Lightsuit."""
        try:
            entry = self._read()[1].get(self.under, {}).get(NAME)
            return isinstance(entry, dict) and entry.get("command") == command()
        except Trouble:
            return False

    def connect(self) -> None:
        entry: dict[str, Any] = {"command": command()}
        if self.toml:
            entry |= {"startup_timeout_sec": 20, "tool_timeout_sec": 120}
        else:
            entry = ({"type": "stdio"} if self.typed else {}) | entry | {"args": []}
        self._change(entry)

    def disconnect(self) -> None:
        self._change(None)

    def _change(self, entry: dict[str, Any] | None) -> None:
        text, before = self._read()
        tools = {k: v for k, v in before.get(self.under, {}).items() if k != NAME}
        if entry:
            tools[NAME] = entry
        wanted = {**before, self.under: tools}
        if self.toml:
            new, end = _OURS.sub("", text), "\r\n" if "\r\n" in text else "\n"
            if entry:
                lines = [f"[{self.under}.{NAME}]"]
                lines += [f"{k} = {json.dumps(v, ensure_ascii=False)}" for k, v in entry.items()]
                new = (new.rstrip() + end * 2 if new.strip() else "") + end.join(lines) + end
            try:
                after = tomllib.loads(new)
            except ValueError:
                after = {}
            if after != wanted and after | {self.under: after.get(self.under, {})} != wanted:
                raise Trouble(f"{self.name}'s settings are written in an unusual way, so Lightsuit changed nothing.")
        else:
            new = json.dumps(wanted, indent=2, ensure_ascii=False) + "\n"
        self._write(new, keep=bool(text))

    def _write(self, text: str, keep: bool) -> None:
        file = self.file.resolve()
        part = file.with_name(file.name + ".lightsuit-new")
        try:
            file.parent.mkdir(parents=True, exist_ok=True)
            if keep:
                shutil.copy2(file, file.with_name(file.name + ".before-lightsuit"))
            part.write_bytes(text.encode("utf-8"))
            os.replace(part, file)
        except OSError:
            part.unlink(missing_ok=True)
            raise Trouble(f"{self.name} is using its settings right now. Close it and try again.") from None


class ClaudeCode(App):
    """Changes its own settings all the time, so it has to make this change itself."""

    def _change(self, entry: dict[str, Any] | None) -> None:
        if NAME in self._read()[1].get(self.under, {}):
            self._ask("remove", "--scope", "user", NAME)
        if entry:
            self._ask("add", "--scope", "user", NAME, "--", entry["command"])

    def _ask(self, *words: str) -> None:
        try:
            done = subprocess.run(
                [str(shutil.which("claude")), "mcp", *words], timeout=40, check=False,
                capture_output=True, stdin=subprocess.DEVNULL,
                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
            )  # fmt: skip
        except (OSError, subprocess.TimeoutExpired):
            done = None
        if done is None or done.returncode:
            raise Trouble("Claude Code did not accept the change.")


def apps() -> list[App]:
    """The AI apps on this computer that can use tools."""
    home = Path.home()
    roaming, local = (Path(os.environ.get(n) or home) for n in ("APPDATA", "LOCALAPPDATA"))
    found: list[App] = []

    name = "claude_desktop_config.json"
    folders = [
        *local.glob("Claude-Data/*/"), *local.glob("Packages/Claude_*/LocalCache/Roaming/Claude/"),
        roaming / "Claude",
    ]  # fmt: skip
    folders = [f for f in folders if f.is_dir()]
    if folders:
        folder = next((f for f in folders if (f / name).is_file()), folders[0])
        restart = "Close Claude completely, also beside the clock, and open it again."
        found.append(App("claude", "Claude", folder / name, finish=restart))
    if (home / ".codex").is_dir():
        file = home / ".codex" / "config.toml"
        restart = "Close ChatGPT completely and open it again."
        found.append(App("chatgpt", "ChatGPT and Codex", file, "mcp_servers", finish=restart))
    if (home / ".gemini" / "antigravity").is_dir():
        file = home / ".gemini" / "config" / "mcp_config.json"
        found.append(App("antigravity", "Antigravity", file, finish="Restart Antigravity if it is open."))
    if (home / ".cursor").is_dir():
        file = home / ".cursor" / "mcp.json"
        found.append(App("cursor", "Cursor", file, typed=True, finish="Restart Cursor if it is open."))
    if (roaming / "Code" / "User").is_dir():
        file = roaming / "Code" / "User" / "mcp.json"
        ask = "VS Code asks once whether you trust it."
        found.append(App("vscode", "VS Code", file, "servers", typed=True, finish=ask))
    if shutil.which("claude"):
        file = Path(os.environ.get("CLAUDE_CONFIG_DIR") or home) / ".claude.json"
        found.append(ClaudeCode("claude-code", "Claude Code", file, finish="New sessions have it."))
    return found


class Connections:
    """Does what the person presses on the bar's list of apps."""

    def __init__(self, overlay, has_voice: Callable[[], bool] | None = None) -> None:
        self.overlay, self._one = overlay, threading.Lock()
        self.has_voice = has_voice  # only the app itself can also be talked to

    def on_event(self, event: dict) -> None:
        kind, key = event.get("event"), event.get("key")
        if kind in {"apps_open", "app_connect", "app_disconnect"}:
            self.open(kind, key)

    def open(self, kind: str = "apps_open", key: str | None = None, note: str = "") -> None:
        threading.Thread(target=self.do, args=(kind, key, note), daemon=True).start()

    def do(self, kind: str = "apps_open", key: str | None = None, note: str = "") -> None:
        with self._one:
            app = next((a for a in apps() if a.key == key), None)
            if app:
                try:
                    app.connect() if kind == "app_connect" else app.disconnect()
                    note = app.finish if kind == "app_connect" else f"{app.name} is disconnected."
                except Trouble as trouble:
                    note = str(trouble)
            shown = [{"key": a.key, "name": a.name, "on": a.connected} for a in apps()]
            if self.has_voice:
                shown.append({"key": "voice", "name": "Talk to it yourself", "on": self.has_voice()})
            self.overlay.show_apps(shown, note)


def main(argv: list[str]) -> int:
    """lightsuit connect [app ...] [--remove]"""
    remove, keys = "--remove" in argv, [a.lower() for a in argv if not a.startswith("-")]
    here = apps()
    unknown = [k for k in keys if k not in {a.key for a in here}]
    if unknown:
        print(f"Not found here: {', '.join(unknown)}. Found: {', '.join(a.key for a in here)}.")
        return 2
    failed = 0
    for app in here:
        note = ""
        if app.key in keys:
            try:
                app.disconnect() if remove else app.connect()
                note = "" if remove else "  " + app.finish
            except Trouble as trouble:
                note, failed = "  " + str(trouble), 1
        print(f"{app.key:<12} {app.name:<18} {'connected' if app.connected else 'not connected'}{note}")
    if not keys:
        print("\nTo connect one:   lightsuit connect claude")
        print("To disconnect it: lightsuit connect claude --remove")
        print(f"Any other app that speaks MCP can start this program: {command()}")
    return failed
