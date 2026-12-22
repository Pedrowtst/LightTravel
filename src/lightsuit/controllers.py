# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Lifecycle manager (with Windows Job Object tree cleanup) and resilient HTTPS client for NOCA controllers."""

from __future__ import annotations

import asyncio
import base64
import ctypes
import json
import os
import ssl
import subprocess
import time
import uuid
from ctypes import wintypes
from dataclasses import dataclass
from pathlib import Path
from typing import Any

import httpx

from .config import Settings
from .creds import NocaCredentials, ensure_credentials


@dataclass
class ControllerStatus:
    name: str
    port: int
    healthy: bool
    ready: bool | None = None
    detail: str = ""


class _WindowsJobObject:
    """Windows Job Object with KILL_ON_JOB_CLOSE so PyInstaller child trees never orphan on exit."""

    def __init__(self) -> None:
        self._handle: int | None = None
        if os.name != "nt":
            return
        try:
            kernel32 = ctypes.windll.kernel32
            job = kernel32.CreateJobObjectW(None, None)
            if not job:
                return

            class _IO_COUNTERS(ctypes.Structure):
                _fields_ = [
                    (f, ctypes.c_uint64)
                    for f in (
                        "ReadOperationCount",
                        "WriteOperationCount",
                        "OtherOperationCount",
                        "ReadTransferCount",
                        "WriteTransferCount",
                        "OtherTransferCount",
                    )
                ]

            class _JOBOBJECT_BASIC_LIMIT_INFORMATION(ctypes.Structure):
                _fields_ = [
                    ("PerProcessUserTimeLimit", ctypes.c_int64),
                    ("PerJobUserTimeLimit", ctypes.c_int64),
                    ("LimitFlags", wintypes.DWORD),
                    ("MinimumWorkingSetSize", ctypes.c_size_t),
                    ("MaximumWorkingSetSize", ctypes.c_size_t),
                    ("ActiveProcessLimit", wintypes.DWORD),
                    ("Affinity", ctypes.c_size_t),
                    ("PriorityClass", wintypes.DWORD),
                    ("SchedulingClass", wintypes.DWORD),
                ]

            class _JOBOBJECT_EXTENDED_LIMIT_INFORMATION(ctypes.Structure):
                _fields_ = [
                    ("BasicLimitInformation", _JOBOBJECT_BASIC_LIMIT_INFORMATION),
                    ("IoInfo", _IO_COUNTERS),
                    ("ProcessMemoryLimit", ctypes.c_size_t),
                    ("JobMemoryLimit", ctypes.c_size_t),
                    ("PeakProcessMemoryUsed", ctypes.c_size_t),
                    ("PeakJobMemoryUsed", ctypes.c_size_t),
                ]

            info = _JOBOBJECT_EXTENDED_LIMIT_INFORMATION()
            info.BasicLimitInformation.LimitFlags = (
                0x2000  # JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
            )
            ok = kernel32.SetInformationJobObject(
                wintypes.HANDLE(job),
                9,  # JobObjectExtendedLimitInformation
                ctypes.byref(info),
                ctypes.sizeof(info),
            )
            if ok:
                self._handle = int(job)
            else:
                kernel32.CloseHandle(wintypes.HANDLE(job))
        except Exception:
            self._handle = None

    def assign(self, proc: subprocess.Popen[Any]) -> None:
        if os.name != "nt" or not self._handle:
            return
        try:
            kernel32 = ctypes.windll.kernel32
            handle = getattr(proc, "_handle", None)
            if handle:
                kernel32.AssignProcessToJobObject(
                    wintypes.HANDLE(self._handle), wintypes.HANDLE(int(handle))
                )
        except Exception:
            pass

    def close(self) -> None:
        if os.name != "nt" or not self._handle:
            return
        try:
            ctypes.windll.kernel32.CloseHandle(wintypes.HANDLE(self._handle))
        except Exception:
            pass
        self._handle = None


def _process_matches_name(pid: int, expected_stem: str) -> bool:
    """Verify a PID still belongs to the expected NOCA controller binary before killing it."""
    if os.name != "nt" or pid <= 0:
        return False
    try:
        kernel32 = ctypes.windll.kernel32
        handle = kernel32.OpenProcess(
            0x1000, False, int(pid)
        )  # PROCESS_QUERY_LIMITED_INFORMATION
        if not handle:
            return False
        try:
            buf_len = wintypes.DWORD(512)
            buf = ctypes.create_unicode_buffer(buf_len.value)
            if kernel32.QueryFullProcessImageNameW(
                handle, 0, buf, ctypes.byref(buf_len)
            ):
                return Path(buf.value).stem.lower() == expected_stem.lower()
        finally:
            kernel32.CloseHandle(handle)
    except Exception:
        return False
    return False


class NocaControllerManager:
    """Starts, checks, and cleanly stops the official NOCA Windows controller binaries."""

    def __init__(
        self, settings: Settings, creds: NocaCredentials | None = None
    ) -> None:
        self.settings = settings
        self.creds = creds or ensure_credentials(settings.creds_dir)
        self._procs: dict[str, subprocess.Popen[bytes]] = {}
        self._pid_file = settings.logs_dir / "controller_pids.json"
        self._job: _WindowsJobObject | None = None

    def _exe_path(self, name: str) -> Path:
        direct = self.settings.controllers_dir / f"{name}.exe"
        if direct.is_file():
            return direct
        dist = self.settings.controllers_dir / "dist" / f"{name}.exe"
        if dist.is_file():
            return dist
        raise FileNotFoundError(
            f"Missing NOCA executable {name}.exe under {self.settings.controllers_dir}."
        )

    def _build_env(self) -> dict[str, str]:
        env = {
            k: v
            for k, v in os.environ.items()
            if k not in {"GEMINI_API_KEY", "GOOGLE_API_KEY"}
        }
        env.update(self.creds.env_dict())
        env["COMPUTER_INTERACTION_HOST"] = "127.0.0.1"
        env["COMPUTER_INTERACTION_PORT"] = "8000"
        env["COMPUTER_INTERACTION_HIDE_CONSOLE"] = "1"
        env["BROWSER_USE_HIDE_CONSOLE"] = "1"
        browser_root = self.settings.data_dir / ".noca-browser"
        profile_dir = browser_root / "profile" / "default"
        profile_dir.mkdir(parents=True, exist_ok=True)
        env["NOCA_BROWSER_ROOT"] = str(browser_root)
        env["BROWSER_USER_DATA_DIR"] = str(profile_dir)
        if self.settings.browser_executable:
            env["BROWSER_EXECUTABLE_PATH"] = self.settings.browser_executable
        return env

    def _ssl_context(self) -> ssl.SSLContext:
        return ssl.create_default_context(cafile=str(self.creds.ca_file))

    def _headers(self) -> dict[str, str]:
        return {"Authorization": f"Bearer {self.creds.token}"}

    async def check_status(self) -> list[ControllerStatus]:
        trust = self._ssl_context()
        headers = self._headers()
        specs = [
            (
                "computer_controller",
                8000,
                self.settings.computer_url,
                "/health/ready",
                True,
            ),
            ("browser_controller", 8001, self.settings.browser_url, "/health", False),
        ]
        results: list[ControllerStatus] = []
        async with httpx.AsyncClient(
            verify=trust, headers=headers, timeout=4.0
        ) as client:
            for name, port, base_url, path, is_ready_check in specs:
                try:
                    resp = await client.get(f"{base_url}{path}")
                    ok = resp.status_code == 200
                    detail = ""
                    ready = ok if is_ready_check else None
                    if ok:
                        body = resp.json()
                        if is_ready_check:
                            data = body.get("data", {})
                            ready = bool(body.get("ok")) and bool(
                                data.get("ready", True)
                            )
                            detail = "ready" if ready else json.dumps(data)[:160]
                        else:
                            detail = str(body.get("status", "ok"))
                    else:
                        detail = f"HTTP {resp.status_code}"
                    results.append(
                        ControllerStatus(
                            name=name, port=port, healthy=ok, ready=ready, detail=detail
                        )
                    )
                except Exception as exc:
                    results.append(
                        ControllerStatus(
                            name=name,
                            port=port,
                            healthy=False,
                            ready=False if is_ready_check else None,
                            detail=str(exc),
                        )
                    )
        return results

    async def ensure_running(
        self,
        services: tuple[str, ...] = ("computer_controller", "browser_controller"),
        wait_timeout_s: float = 35.0,
        bind_job: bool = True,
    ) -> list[ControllerStatus]:
        self.settings.logs_dir.mkdir(parents=True, exist_ok=True)
        existing = {s.name: s for s in await self.check_status()}
        env = self._build_env()
        creationflags = 0
        if os.name == "nt":
            creationflags = (
                subprocess.CREATE_NO_WINDOW | subprocess.CREATE_NEW_PROCESS_GROUP
            )
            if bind_job and self._job is None:
                self._job = _WindowsJobObject()

        started_any = False
        pid_map = self._load_pids()

        for svc in services:
            st = existing.get(svc)
            if st and st.healthy:
                continue
            exe = self._exe_path(svc)
            log_file = self.settings.logs_dir / f"{svc}.stdout.log"
            fh = open(log_file, "ab")
            try:
                proc = subprocess.Popen(
                    [str(exe)],
                    cwd=str(self.settings.controllers_dir),
                    env=env,
                    stdout=fh,
                    stderr=subprocess.STDOUT,
                    creationflags=creationflags,
                )
            finally:
                fh.close()
            if bind_job and self._job is not None:
                self._job.assign(proc)
            self._procs[svc] = proc
            pid_map[svc] = proc.pid
            started_any = True

        if started_any:
            self._save_pids(pid_map)

        deadline = time.monotonic() + wait_timeout_s
        while True:
            statuses = await self.check_status()
            by_name = {s.name: s for s in statuses}
            if all(by_name[svc].healthy for svc in services if svc in by_name):
                return statuses
            if time.monotonic() >= deadline:
                return statuses
            await asyncio.sleep(0.6)

    def stop_managed(self, include_detached=False) -> list[str]:
        stopped: list[str] = []
        no_win = subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0
        killed_pids: set[int] = set()

        # Kill entire PyInstaller process trees FIRST (while parent bootloader PID is still alive!)
        for name, proc in list(self._procs.items()):
            pid = proc.pid
            if proc.poll() is None:
                if os.name == "nt":
                    subprocess.run(
                        ["taskkill", "/PID", str(pid), "/T", "/F"],
                        check=False,
                        stdout=subprocess.DEVNULL,
                        stderr=subprocess.DEVNULL,
                        creationflags=no_win,
                    )
                else:
                    proc.terminate()
                try:
                    proc.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    proc.kill()
                killed_pids.add(pid)
                stopped.append(f"{name} (pid={pid})")
            self._procs.pop(name, None)

        pid_map = self._load_pids()
        for name, pid in list(pid_map.items()):
            if not include_detached or pid in killed_pids:
                continue
            if os.name == "nt" and _process_matches_name(pid, name):
                res = subprocess.run(
                    ["taskkill", "/PID", str(pid), "/T", "/F"],
                    check=False,
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                    creationflags=no_win,
                )
                if res.returncode == 0:
                    killed_pids.add(pid)
                    stopped.append(f"{name} (pid={pid})")

        if self._job is not None:
            self._job.close()
            self._job = None

        remaining = {
            name: pid for name, pid in pid_map.items() if pid not in killed_pids
        }
        if remaining:
            self._save_pids(remaining)
        elif self._pid_file.is_file():
            self._pid_file.unlink(missing_ok=True)
        return stopped

    def _load_pids(self) -> dict[str, int]:
        if not self._pid_file.is_file():
            return {}
        try:
            data = json.loads(self._pid_file.read_text(encoding="utf-8"))
            return {str(k): int(v) for k, v in data.items()}
        except Exception:
            return {}

    def _save_pids(self, pids: dict[str, int]) -> None:
        self._pid_file.write_text(json.dumps(pids, indent=2), encoding="utf-8")


@dataclass
class VisualCapture:
    state_id: str
    root_id: str
    image_bytes: bytes
    media_type: str
    image_width_px: int
    image_height_px: int
    capture_origin_x: int
    capture_origin_y: int
    display_scale: float
    raw_geometry: dict[str, Any]


class NocaClient:
    """Async verified HTTPS client for NVIDIA NOCA Computer and Browser controllers."""

    def __init__(self, settings: Settings, creds: NocaCredentials) -> None:
        self.settings = settings
        self.creds = creds
        trust = ssl.create_default_context(cafile=str(creds.ca_file))
        headers = {"Authorization": f"Bearer {creds.token}"}
        # Keep-alive MUST stay below Uvicorn's 5.0s default timeout to prevent stale socket drops!
        limits = httpx.Limits(max_keepalive_connections=4, keepalive_expiry=3.0)
        self._computer = httpx.AsyncClient(
            base_url=settings.computer_url,
            verify=trust,
            headers=headers,
            timeout=45.0,
            limits=limits,
        )
        self._browser = httpx.AsyncClient(
            base_url=settings.browser_url,
            verify=trust,
            headers=headers,
            timeout=60.0,
            limits=limits,
        )
        self._browser_session_id: str | None = None
        self._primary_display_id: str | None = None
        self._screen_bounds: tuple[int, int, int, int] | None = None  # x, y, w, h
        self._last_visual_state_id: str | None = None
        self._last_visual_state_at: float = 0.0

    async def close(self) -> None:
        if self._browser_session_id:
            try:
                await self._browser.post(
                    "/session/cleanup", json={"session_id": self._browser_session_id}
                )
            except Exception:
                pass
            self._browser_session_id = None
        await asyncio.gather(
            self._computer.aclose(),
            self._browser.aclose(),
            return_exceptions=True,
        )

    @staticmethod
    def _unwrap_computer(resp: httpx.Response) -> dict[str, Any]:
        body = resp.json()
        if not body.get("ok", False):
            err = body.get("error", {})
            raise RuntimeError(
                f"NOCA Computer error [{err.get('code', resp.status_code)}]: {err.get('message', body)}"
            )
        return body["data"]

    async def _request_with_retry(
        self,
        client: httpx.AsyncClient,
        method: str,
        path: str,
        **kwargs: Any,
    ) -> httpx.Response:
        last_exc: Exception | None = None
        for attempt in range(2):
            try:
                return await client.request(method, path, **kwargs)
            except (
                httpx.RemoteProtocolError,
                httpx.ReadError,
                httpx.ConnectError,
                httpx.PoolTimeout,
            ) as exc:
                last_exc = exc
                if attempt == 0 and method.upper() == "GET":
                    await asyncio.sleep(0.12)
                    continue
                raise
        raise last_exc or RuntimeError(f"NOCA request failed: {method} {path}")

    async def _computer_request(
        self, method: str, path: str, **kwargs: Any
    ) -> dict[str, Any]:
        resp = await self._request_with_retry(self._computer, method, path, **kwargs)
        return self._unwrap_computer(resp)

    # ---------------- Computer Controller (:8000) ----------------

    async def get_screen_geometry(self) -> dict[str, Any]:
        data = await self._computer_request("GET", "/screenshot/screen")
        displays = data.get("displays", [])
        if displays:
            primary = next(
                (d for d in displays if d.get("is_primary") or d.get("primary")),
                displays[0],
            )
            self._primary_display_id = primary.get("display_id") or primary.get("id")
            bounds = primary.get("bounds_desktop_px") or primary.get("bounds") or {}
            if bounds:
                self._screen_bounds = (
                    int(bounds.get("x", 0)),
                    int(bounds.get("y", 0)),
                    int(bounds.get("width", 1920)),
                    int(bounds.get("height", 1080)),
                )
        return data

    async def get_cached_screen_bounds(self) -> tuple[int, int, int, int]:
        if self._screen_bounds is None:
            await self.get_screen_geometry()
        return self._screen_bounds or (0, 0, 1920, 1080)

    async def list_windows(
        self, query: str | None = None, app: str | None = None, limit: int = 30
    ) -> list[dict[str, Any]]:
        params: dict[str, Any] = {"limit": limit}
        if query:
            params["query"] = query
        if app:
            params["app"] = app
        data = await self._computer_request(
            "GET", "/accessibility/windows", params=params
        )
        return data.get("roots", [])

    async def list_roots(
        self, kind: str | None = None, limit: int = 50
    ) -> list[dict[str, Any]]:
        params: dict[str, Any] = {"limit": limit}
        if kind:
            params["kind"] = kind
        data = await self._computer_request(
            "GET", "/accessibility/roots", params=params
        )
        return data.get("roots", [])

    async def capture_screenshot(
        self,
        root_id: str | None = None,
        display_id: str | None = None,
        fmt: str = "jpeg",
    ) -> VisualCapture:
        params: dict[str, Any] = {"format": fmt}
        if root_id:
            params["root_id"] = root_id
        else:
            if not display_id:
                if not self._primary_display_id:
                    await self.get_screen_geometry()
                display_id = self._primary_display_id
            if display_id:
                params["display_id"] = display_id
            else:
                roots = await self.list_roots(limit=50)
                vis = next(
                    (
                        r
                        for r in roots
                        if "visual_observe" in r.get("capabilities", [])
                        and r.get("kind") in {"display", "desktop"}
                    ),
                    None,
                )
                if not vis:
                    vis = next(
                        (
                            r
                            for r in roots
                            if "visual_observe" in r.get("capabilities", [])
                        ),
                        None,
                    )
                if not vis:
                    raise RuntimeError(
                        "No visual_observe root available on NOCA Computer Controller."
                    )
                params["root_id"] = vis["root_id"]

        data = await self._computer_request("GET", "/screenshot/", params=params)
        state = data["state"]
        header = state["header"]
        geom = state["geometry"]
        img_payload = state["image"]

        if img_payload["disposition"] == "inline":
            img_bytes = base64.b64decode(img_payload["base64"])
            media_type = img_payload["media_type"]
        else:
            artifact_id = img_payload["artifact_id"]
            art_resp = await self._request_with_retry(
                self._computer, "GET", f"/artifacts/{artifact_id}"
            )
            art_resp.raise_for_status()
            img_bytes = art_resp.content
            media_type = img_payload.get("media_type", "image/jpeg")

        origin = geom.get("capture_origin_desktop_px", {})
        ox = int(origin.get("x", 0))
        oy = int(origin.get("y", 0))
        iw = int(geom["image_width_px"])
        ih = int(geom["image_height_px"])
        if not root_id:
            self._screen_bounds = (ox, oy, iw, ih)
            self._last_visual_state_id = header["state_id"]
            self._last_visual_state_at = time.monotonic()

        return VisualCapture(
            state_id=header["state_id"],
            root_id=header["root_id"],
            image_bytes=img_bytes,
            media_type=media_type,
            image_width_px=iw,
            image_height_px=ih,
            capture_origin_x=ox,
            capture_origin_y=oy,
            display_scale=float(geom.get("display_scale", 1.0)),
            raw_geometry=geom,
        )

    async def get_display_visual_state_id(
        self, max_age_s: float = 12.0, force_refresh: bool = False
    ) -> str:
        """Fast display-level visual state for keyboard/hotkey/coord actions (avoids 3-6s window capture & HTTP 500s)."""
        now = time.monotonic()
        if (
            not force_refresh
            and self._last_visual_state_id
            and (now - self._last_visual_state_at) <= max_age_s
        ):
            return self._last_visual_state_id
        cap = await self.capture_screenshot(fmt="jpeg")
        return cap.state_id

    async def submit_actions(
        self,
        state_id: str,
        actions: list[dict[str, Any]],
        deadline_ms: int = 30_000,
        retry_on_stale: bool = False,
    ) -> dict[str, Any]:
        payload = {
            "state_id": state_id,
            "idempotency_key": f"live-{uuid.uuid4().hex}",
            "deadline_ms": deadline_ms,
            "actions": actions,
        }
        try:
            data = await self._computer_request("POST", "/actions", json=payload)
        except RuntimeError as exc:
            msg = str(exc).lower()
            if retry_on_stale and any(
                tok in msg
                for tok in (
                    "stale",
                    "state_not_found",
                    "expired",
                    "unknown_state",
                    "invalid_state",
                )
            ):
                fresh_id = await self.get_display_visual_state_id(force_refresh=True)
                payload["state_id"] = fresh_id
                payload["idempotency_key"] = f"live-{uuid.uuid4().hex}"
                data = await self._computer_request("POST", "/actions", json=payload)
            else:
                raise
        succ = data.get("final_successor_state_id")
        if succ:
            self._last_visual_state_id = succ
            self._last_visual_state_at = time.monotonic()
        return data

    async def click_capture_px(
        self,
        state_id: str,
        x_px: int,
        y_px: int,
        button: str = "left",
        count: int = 1,
        retry_on_stale: bool = False,
    ) -> dict[str, Any]:
        return await self.submit_actions(
            state_id=state_id,
            retry_on_stale=retry_on_stale,
            actions=[
                {
                    "action": "click",
                    "target": {
                        "point": {"space": "capture_px", "x": int(x_px), "y": int(y_px)}
                    },
                    "button": button,
                    "count": int(count),
                }
            ],
        )

    async def scroll_capture_px(
        self,
        state_id: str,
        x_px: int,
        y_px: int,
        direction: str,
        amount: int = 3,
        retry_on_stale: bool = False,
    ) -> dict[str, Any]:
        return await self.submit_actions(
            state_id=state_id,
            retry_on_stale=retry_on_stale,
            actions=[
                {
                    "action": "scroll",
                    "target": {
                        "point": {"space": "capture_px", "x": int(x_px), "y": int(y_px)}
                    },
                    "direction": direction,
                    "amount": int(amount),
                }
            ],
        )

    async def type_text(self, text: str, press_enter: bool = False) -> dict[str, Any]:
        state_id = await self.get_display_visual_state_id()
        actions: list[dict[str, Any]] = [
            {"action": "type_text", "target": {"focused": True}, "text": text}
        ]
        if press_enter:
            actions.append(
                {
                    "action": "key_press",
                    "target": {"focused": True},
                    "key": "enter",
                    "presses": 1,
                }
            )
        return await self.submit_actions(
            state_id=state_id, actions=actions, retry_on_stale=True
        )

    async def press_key(self, key: str, presses: int = 1) -> dict[str, Any]:
        state_id = await self.get_display_visual_state_id()
        return await self.submit_actions(
            state_id=state_id,
            retry_on_stale=True,
            actions=[
                {
                    "action": "key_press",
                    "target": {"focused": True},
                    "key": key,
                    "presses": int(presses),
                }
            ],
        )

    async def press_hotkey(self, keys: list[str]) -> dict[str, Any]:
        state_id = await self.get_display_visual_state_id()
        return await self.submit_actions(
            state_id=state_id,
            retry_on_stale=True,
            actions=[{"action": "hotkey", "target": {"focused": True}, "keys": keys}],
        )

    async def semantic_snapshot(
        self, root_id: str | None = None, max_nodes: int = 600, max_depth: int = 20
    ) -> dict[str, Any]:
        scope: dict[str, Any] = (
            {"type": "root", "root_id": root_id}
            if root_id
            else {"type": "active_window"}
        )
        data = await self._computer_request(
            "POST",
            "/accessibility/snapshot",
            json={
                "scope": scope,
                "view": "actionable",
                "retain": True,
                "max_nodes": max_nodes,
                "max_depth": max_depth,
            },
        )
        return data["state"]

    async def semantic_search(
        self, state_id: str, query: str, limit: int = 20
    ) -> dict[str, Any]:
        return await self._computer_request(
            "POST",
            "/accessibility/search",
            json={"state_id": state_id, "query": query, "limit": limit},
        )

    async def semantic_action(
        self, state_id: str, ref: str, action: str, text: str | None = None
    ) -> dict[str, Any]:
        act: dict[str, Any] = {"action": action, "target": {"ref": ref}}
        if action in {"set_text", "type_text"} and text is not None:
            act["text"] = text
        elif action == "set_value" and text is not None:
            act["value"] = text
        return await self.submit_actions(state_id=state_id, actions=[act])

    # ---------------- Browser Controller (:8001) ----------------

    async def ensure_browser_session(self) -> str:
        if self._browser_session_id:
            return self._browser_session_id
        resp = await self._request_with_retry(
            self._browser, "POST", "/session/initiate", json={}
        )
        resp.raise_for_status()
        self._browser_session_id = resp.json()["session_id"]
        return self._browser_session_id

    async def browser_navigate(self, url: str) -> dict[str, Any]:
        sid = await self.ensure_browser_session()
        resp = await self._request_with_retry(
            self._browser,
            "POST",
            "/navigation/go_to_url",
            json={"session_id": sid, "url": url},
        )
        resp.raise_for_status()
        return resp.json()

    async def browser_get_state(self) -> dict[str, Any]:
        sid = await self.ensure_browser_session()
        resp = await self._request_with_retry(
            self._browser, "POST", "/state/get_current_state", json={"session_id": sid}
        )
        resp.raise_for_status()
        return resp.json()

    async def browser_get_page_content(self) -> str:
        sid = await self.ensure_browser_session()
        resp = await self._request_with_retry(
            self._browser, "POST", "/state/get_page_content", json={"session_id": sid}
        )
        resp.raise_for_status()
        return str(resp.json().get("result", ""))

    async def browser_click(self, index: int) -> dict[str, Any]:
        sid = await self.ensure_browser_session()
        resp = await self._request_with_retry(
            self._browser,
            "POST",
            "/interaction/click_element",
            json={"session_id": sid, "index": int(index)},
        )
        resp.raise_for_status()
        return resp.json()

    async def browser_input_text(self, index: int, text: str) -> dict[str, Any]:
        sid = await self.ensure_browser_session()
        resp = await self._request_with_retry(
            self._browser,
            "POST",
            "/interaction/input_text",
            json={"session_id": sid, "index": int(index), "text": text},
        )
        resp.raise_for_status()
        return resp.json()

    async def browser_scroll(self, delta_y: int = 500) -> dict[str, Any]:
        sid = await self.ensure_browser_session()
        resp = await self._request_with_retry(
            self._browser,
            "POST",
            "/interaction/scroll",
            json={"session_id": sid, "x": 0, "y": int(delta_y)},
        )
        resp.raise_for_status()
        return resp.json()
