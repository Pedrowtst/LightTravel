# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Which AI did what kind of step, when, and whether it worked. It stays on this computer.

Never what was typed, clicked or seen: only the names of the fields are kept.
"""

from __future__ import annotations

import json
import sqlite3
import threading
import time
import uuid
from pathlib import Path
from typing import Any


class AuditLog:
    def __init__(self, db_path: Path) -> None:
        self.db_path = db_path
        self._lock = threading.Lock()
        self._conn = sqlite3.connect(self.db_path, timeout=10, check_same_thread=False)
        self._conn.row_factory = sqlite3.Row
        self._init_db()

    def _init_db(self) -> None:
        with self._lock:
            self._conn.execute("PRAGMA journal_mode=WAL;")
            self._conn.execute("PRAGMA synchronous=NORMAL;")
            self._conn.executescript(
                """
                CREATE TABLE IF NOT EXISTS sessions (
                    session_id TEXT PRIMARY KEY,
                    started_at REAL NOT NULL,
                    ended_at REAL,
                    status TEXT NOT NULL,
                    live_model TEXT,
                    grounding_model TEXT
                );
                CREATE TABLE IF NOT EXISTS actions (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    session_id TEXT NOT NULL,
                    started_at REAL NOT NULL,
                    duration_ms REAL,
                    service TEXT NOT NULL,
                    tool_name TEXT NOT NULL,
                    arguments_json TEXT,
                    approved INTEGER NOT NULL DEFAULT 1,
                    status TEXT NOT NULL,
                    error TEXT,
                    FOREIGN KEY (session_id) REFERENCES sessions(session_id)
                );
                """
            )
            self._conn.commit()

    def close(self) -> None:
        with self._lock:
            try:
                self._conn.close()
            except Exception:
                pass

    def start_session(self, live_model: str, grounding_model: str) -> str:
        session_id = f"live-{uuid.uuid4().hex[:12]}"
        with self._lock:
            self._conn.execute(
                "INSERT INTO sessions (session_id, started_at, status, live_model, grounding_model) VALUES (?, ?, ?, ?, ?)",
                (session_id, time.time(), "running", live_model, grounding_model),
            )
            self._conn.commit()
        return session_id

    def end_session(self, session_id: str, status: str = "completed") -> None:
        with self._lock:
            self._conn.execute(
                "UPDATE sessions SET ended_at = ?, status = ? WHERE session_id = ?",
                (time.time(), status, session_id),
            )
            self._conn.commit()

    def log_action_start(
        self, session_id: str, service: str, tool_name: str, arguments: dict[str, Any]
    ) -> int:
        payload = json.dumps({"fields": sorted(arguments.keys())})
        with self._lock:
            cur = self._conn.execute(
                """
                INSERT INTO actions (session_id, started_at, service, tool_name, arguments_json, approved, status)
                VALUES (?, ?, ?, ?, ?, 1, 'running')
                """,
                (session_id, time.time(), service, tool_name, payload),
            )
            self._conn.commit()
            return int(cur.lastrowid)

    def log_action_finish(
        self,
        action_id: int,
        duration_ms: float,
        status: str,
        approved: bool = True,
        error: str | None = None,
    ) -> None:
        with self._lock:
            self._conn.execute(
                """
                UPDATE actions
                SET duration_ms = ?, approved = ?, status = ?, error = ?
                WHERE id = ?
                """,
                (duration_ms, 1 if approved else 0, status, error, action_id),
            )
            self._conn.commit()
