# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Connecting to AI apps must add one entry to their settings and change nothing else."""

import json
import os
import tempfile
import tomllib
import unittest
from pathlib import Path
from unittest import mock

from lightsuit import connect
from lightsuit.connect import App, Connections, Trouble, apps

EXE = r"C:\Lightsuit\.venv\Scripts\lightsuit-mcp.exe"
CODEX = """# my own notes
model = "gpt-x"

[mcp_servers.docs]   # keep me
command = 'C:\\docs.exe'

[mcp_servers.docs.env]
KEY = "[not a header]"

[projects.'c:\\work']
trust_level = "trusted"
"""


class ConnectTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.home = Path(folder.name)
        places = {n: str(self.home / n) for n in ("APPDATA", "LOCALAPPDATA")}
        for patch in (
            mock.patch.dict(os.environ, places | {"USERPROFILE": str(self.home)}),
            mock.patch.object(connect, "command", lambda: EXE),
            mock.patch.object(connect.shutil, "which", lambda name: None),
        ):
            patch.start()
            self.addCleanup(patch.stop)

    def put(self, path: str, text: str) -> Path:
        file = self.home / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_bytes(text.encode("utf-8"))
        return file

    def test_only_apps_on_this_computer_are_offered(self):
        self.assertEqual(apps(), [])
        self.put("LOCALAPPDATA/Claude-Data/claude_x/claude_desktop_config.json", "{}")
        self.put(".codex/config.toml", CODEX)
        (self.home / ".cursor").mkdir()
        self.assertEqual([a.key for a in apps()], ["claude", "chatgpt", "cursor"])

    def test_json_keeps_everything_else(self):
        before = {"mcpServers": {"other": {"command": "x", "env": {"A": "é"}}}, "preferences": {"b": [1, None]}}
        file = self.put("LOCALAPPDATA/Claude-Data/claude_x/claude_desktop_config.json", json.dumps(before))
        app = apps()[0]
        self.assertFalse(app.connected)
        app.connect()
        self.assertTrue(app.connected)
        now = json.loads(file.read_text(encoding="utf-8"))
        self.assertEqual(now["mcpServers"].pop("lightsuit"), {"command": EXE, "args": []})
        self.assertEqual(now, before)
        kept = file.with_name(file.name + ".before-lightsuit")
        self.assertEqual(json.loads(kept.read_text(encoding="utf-8")), before)
        app.connect()  # twice is the same as once
        app.disconnect()
        self.assertEqual(json.loads(file.read_text(encoding="utf-8")), before)
        self.assertFalse(app.connected)

    def test_an_app_without_a_list_gets_one(self):
        (self.home / "APPDATA/Code/User").mkdir(parents=True)
        app = apps()[0]
        app.connect()
        now = json.loads(app.file.read_text(encoding="utf-8"))
        self.assertEqual(now, {"servers": {"lightsuit": {"type": "stdio", "command": EXE, "args": []}}})
        self.assertEqual(list(app.file.parent.iterdir()), [app.file])

    def test_toml_keeps_every_other_character(self):
        for text in (CODEX, CODEX.replace("\n", "\r\n"), "", 'model = "x"'):
            with self.subTest(text=text[:20]):
                file = self.put(".codex/config.toml", text)
                app = apps()[0]
                app.connect()
                self.assertTrue(app.connected)
                new = file.read_bytes().decode()
                self.assertTrue(new.startswith(text.rstrip()))
                self.assertEqual(tomllib.loads(new)["mcp_servers"]["lightsuit"]["command"], EXE)
                app.disconnect()
                self.assertEqual(file.read_bytes().decode().rstrip(), text.rstrip())

    def test_toml_replaces_an_old_entry_and_what_the_app_added_to_it(self):
        old = "[mcp_servers.lightsuit]\ncommand = 'old.exe'\n\n[mcp_servers.lightsuit.tools.act]\napproval_mode = \"approve\"\n\n"
        file = self.put(".codex/config.toml", CODEX.replace("[projects", old + "[projects"))
        app = apps()[0]
        self.assertFalse(app.connected)  # it starts another copy
        app.disconnect()
        self.assertEqual(file.read_bytes().decode(), CODEX)

    def test_settings_it_cannot_read_stay_as_they_are(self):
        for path, text in (
            (".cursor/mcp.json", '{"mcpServers": {  // a comment\n}}'),
            (".cursor/mcp.json", '{"mcpServers": []}'),
            (".codex/config.toml", "mcp_servers = { docs = { command = 'x' } }\n"),
            (".codex/config.toml", "not toml at all"),
        ):
            with self.subTest(text=text):
                file = self.put(path, text)
                app = App("x", "X", file, "mcp_servers" if file.suffix == ".toml" else "mcpServers")
                self.assertRaises(Trouble, app.connect)
                self.assertFalse(app.connected)
                self.assertEqual(file.read_bytes().decode(), text)
                self.assertEqual([p.name for p in file.parent.iterdir()], [file.name])

    def test_the_bar_learns_what_happened(self):
        (self.home / ".cursor").mkdir()
        shown = []
        overlay = mock.Mock(show_apps=lambda items, note: shown.append((items[0]["on"], note)))
        links = Connections(overlay)
        links.do()
        links.do("app_connect", "cursor")
        links.do("app_disconnect", "cursor")
        self.assertEqual(
            shown,
            [(False, ""), (True, "Restart Cursor if it is open."), (False, "Cursor is disconnected.")],
        )


if __name__ == "__main__":
    unittest.main()
