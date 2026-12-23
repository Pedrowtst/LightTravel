# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Installs, updates and removes Lightsuit. Standard library only: the installer runs this file
before anything else is there.

    lightsuit update [--check | --back]
    lightsuit remove

Every version has a folder of its own under "versions". A new one is made ready and tries itself
out beside the one in use. Only then does "current", which every shortcut and every AI app goes
through, lead to it. So an update never touches what is running, and when something goes wrong
the version that was there simply stays.

The download brings uv, a well-known tool that gets Python and the libraries. All of it stays in
Lightsuit's folder. An installed version runs this file of the new one with the Python it has.
"""

from __future__ import annotations

import _winapi
import argparse
import contextlib
import ctypes as C
import ctypes.wintypes as W
import hashlib
import json
import msvcrt
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.request
import winreg
import zipfile
from collections.abc import Callable, Iterator
from dataclasses import dataclass
from http.client import HTTPException
from pathlib import Path

PAGE = "https://github.com/Pedrowtst/lightsuit"
NEWEST = os.environ.get("LIGHTSUIT_NEWEST", f"{PAGE}/releases/latest/download/latest.json")
LISTED = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Lightsuit"
OURS = ("versions", "python", "cache", "data", "uv.exe", "update.lock")  # all that is ever deleted
LARGEST = 80_000_000
QUIETLY = subprocess.CREATE_NO_WINDOW

Tell = Callable[[str], None]


class Trouble(Exception):
    """Why nothing has changed, in words for the person."""


@dataclass(frozen=True)
class Release:
    version: str
    url: str
    sha256: str
    page: str = PAGE


def order(version: str) -> tuple[int, ...]:
    return tuple(int(n) for n in re.findall(r"\d+", version))


def version_in(folder: Path) -> str:
    """The version of the program in this folder."""
    try:
        text = (folder / "src" / "lightsuit" / "__init__.py").read_text(encoding="utf-8")
        return re.search(r'__version__ = "(\d+(?:\.\d+)+)"', text)[1]
    except (OSError, TypeError):
        raise Trouble(f"There is no Lightsuit in {folder}.") from None


# --- what is new ----------------------------------------------------------------------------


def _get(url: str, timeout: float):
    if not re.match(r"https://|http://127\.0\.0\.1:", url):
        raise Trouble("Lightsuit only downloads over a safe connection.")
    ask = urllib.request.Request(url, headers={"User-Agent": "lightsuit"})
    return urllib.request.urlopen(ask, timeout=timeout)


def newest(timeout: float = 15.0) -> Release:
    """The newest version there is. GitHub is asked for one small file and told nothing."""
    try:
        with _get(NEWEST, timeout) as answer:
            said = json.loads(answer.read(20_000))
        release = Release(said["version"], said["url"], said["sha256"].lower(), said.get("page", PAGE))
    except urllib.error.HTTPError as error:
        raise Trouble(f"GitHub did not have an answer ({error.code}). Try again later.") from None
    except (OSError, HTTPException, ValueError, KeyError, AttributeError, TypeError):
        raise Trouble("Lightsuit could not reach GitHub to look for a new version.") from None
    if not (re.fullmatch(r"\d+(\.\d+)+", release.version) and re.fullmatch("[0-9a-f]{64}", release.sha256)):
        raise Trouble("GitHub's answer about the newest version makes no sense.")
    return release


def fetch(release: Release, into: Path, tell: Tell = print) -> Path:
    """The unpacked new version. A download that is not what was promised is never opened."""
    tell(f"Downloading Lightsuit {release.version}")
    file, sum_, size = into / "lightsuit.zip", hashlib.sha256(), 0
    try:
        with _get(release.url, 60) as answer, file.open("wb") as out:
            while part := answer.read(1 << 16):
                size += len(part)
                if size > LARGEST:
                    raise Trouble("The download is far too large to be Lightsuit.")
                sum_.update(part)
                out.write(part)
    except (OSError, HTTPException):
        raise Trouble("The download broke off. Try again.") from None
    if sum_.hexdigest() != release.sha256:
        raise Trouble("The download arrived damaged, so it was thrown away. Try again.")
    try:
        with zipfile.ZipFile(file) as packed:
            packed.extractall(into / "new")
        (found,) = (into / "new").glob("*/pyproject.toml")
    except (zipfile.BadZipFile, ValueError):
        raise Trouble("The download is not a Lightsuit package.") from None
    return found.parent


# --- getting it ready -----------------------------------------------------------------------


@contextlib.contextmanager
def _alone(home: Path) -> Iterator[None]:
    """Two updates at once would get in each other's way. Ends by itself with this process."""
    home.mkdir(parents=True, exist_ok=True)
    with (home / "update.lock").open("a+b") as lock:
        try:
            msvcrt.locking(lock.fileno(), msvcrt.LK_NBLCK, 1)
        except OSError:
            raise Trouble("Another update of Lightsuit is already running.") from None
        yield


def _surroundings(home: Path) -> dict[str, str]:
    """Python and all libraries stay inside Lightsuit's folder and change nothing elsewhere."""
    own = {
        "UV_PYTHON_INSTALL_DIR": str(home / "python"),
        "UV_CACHE_DIR": str(home / "cache"),
        "UV_PYTHON_PREFERENCE": "only-managed",
        "UV_PYTHON_INSTALL_BIN": "0",
        "UV_PYTHON_INSTALL_REGISTRY": "0",
        "UV_NO_CONFIG": "1",
    }
    env = own | dict(os.environ)
    for name in ("VIRTUAL_ENV", "PYTHONHOME", "PYTHONPATH", "UV_PROJECT_ENVIRONMENT"):
        env.pop(name, None)
    return env


def _run(home: Path, *words: str | Path, wait: float) -> subprocess.CompletedProcess:
    try:
        return subprocess.run(
            [str(w) for w in words], env=_surroundings(home), cwd=home, timeout=wait,
            capture_output=True, text=True, encoding="utf-8", errors="replace",
            stdin=subprocess.DEVNULL, creationflags=QUIETLY,
        )  # fmt: skip
    except (OSError, subprocess.TimeoutExpired) as error:
        return subprocess.CompletedProcess(words, 1, "", str(error))


def prepare(folder: Path, home: Path, tell: Tell = print) -> None:
    """Give this version its Python and libraries, and see that all of it starts."""
    uv = os.environ.get("LIGHTSUIT_UV") or home / "uv.exe"
    if not Path(uv).is_file():
        raise Trouble(f"This copy cannot install itself. Download Lightsuit from {PAGE}/releases/latest")
    tell("Getting its Python and libraries ready. The first time takes a few minutes.")
    # The exact version: for a mere 3.14, uv 0.11 makes a pythonw.exe that opens a black window.
    exact = (folder / ".python-version").read_text(encoding="utf-8").strip()
    done = _run(
        home, uv, "sync", "--project", folder, "--python", exact, "--frozen", "--no-dev", "--compile-bytecode", wait=1800
    )  # fmt: skip
    if done.returncode:
        _note(home, done.stderr)
        raise Trouble(f"The new version could not be prepared. See {home / 'data' / 'logs' / 'update.log'}.")
    tell("Trying it out")
    python = folder / ".venv" / "Scripts" / "python.exe"
    done = _run(home, python, "-m", "lightsuit.update", "--try", wait=240)
    if done.returncode or done.stdout.strip() != version_in(folder):
        _note(home, done.stdout + done.stderr)
        raise Trouble(f"The new version does not start here. See {home / 'data' / 'logs' / 'update.log'}.")


def _note(home: Path, text: str) -> None:
    logs = home / "data" / "logs"
    logs.mkdir(parents=True, exist_ok=True)
    (logs / "update.log").write_text(text, encoding="utf-8")


def try_out() -> None:
    """Runs inside a new version before anybody uses it: does every part of it load?"""
    from . import __version__, gui_launcher, host, hud, live_agent, mcp_server, overlay  # noqa: F401
    from .link import host_key
    from .place import ASSETS

    if not (ASSETS / "helmet.png").is_file():
        raise SystemExit("The pictures are missing.")
    host_key()  # there before any AI app looks for it: some see only a private copy of what they add
    print(__version__)


def put(source: Path, home: Path, tell: Tell = print) -> str:
    """Make the version in this folder the one in use."""
    version = version_in(source)
    with _alone(home):
        (home / "data").mkdir(exist_ok=True)
        folder = home / "versions" / version
        if in_use(home) != version and folder.exists() and not _clear(folder):
            raise Trouble("That version still runs. Quit Lightsuit and the AI apps that use it, and try again.")
        folder.parent.mkdir(exist_ok=True)
        if (source / "uv.exe").is_file():  # every version brings the uv it was tested with
            shutil.copy2(source / "uv.exe", home / "uv.exe")
        leave = shutil.ignore_patterns("uv.exe", ".venv", ".git", "__pycache__", ".env", ".noca-*", "noca-*", "logs", "*.sqlite3*")
        shutil.copytree(source, folder, ignore=leave, dirs_exist_ok=True)  # also makes it whole again
        prepare(folder, home, tell)
        lead_to(home, version)
        _list(home, version)
        tidy(home)
    return version


def install(source: Path, tell: Tell = print) -> None:
    """What "Install Lightsuit" does."""
    if sys.getwindowsversion().build < 19041:
        raise Trouble("Lightsuit needs Windows 10 from May 2020 or newer.")
    usual = Path(os.environ["LOCALAPPDATA"]) / "Programs" / "Lightsuit"
    home = Path(os.environ.get("LIGHTSUIT_FOLDER") or usual).absolute()
    before = in_use(home)
    version = put(source, home, tell)
    if not os.environ.get("LIGHTSUIT_PORTABLE"):
        # The new version makes them, because it has what is needed to write shortcuts.
        python = home / "current" / ".venv" / "Scripts" / "python.exe"
        _run(home, python, "-m", "lightsuit.update", "--shortcuts", wait=60)
        start(home, updated=bool(before))
    tell(f"Lightsuit {version} is ready. You find it in the Start menu.")


def make_shortcuts(home: Path) -> None:
    from win32com.client import Dispatch

    shell = Dispatch("WScript.Shell")
    for file in _shortcuts():
        link = shell.CreateShortcut(str(file))
        link.TargetPath = str(home / "current" / ".venv" / "Scripts" / "lightsuit-gui.exe")
        link.WorkingDirectory = str(home)
        link.IconLocation = f"{home / 'current' / 'assets' / 'lightsuit.ico'},0"
        link.Description = "Any AI puts it on and works on your computer while you watch"
        link.Save()


def in_use(home: Path) -> str:
    """The version that "current" leads to."""
    try:
        return version_in(home / "current")
    except Trouble:
        return ""


def lead_to(home: Path, version: str) -> None:
    before, link = in_use(home), home / "current"
    try:
        with contextlib.suppress(FileNotFoundError):
            os.rmdir(link)  # takes away the pointer, never what it points to
        _winapi.CreateJunction(str(home / "versions" / version), str(link))
    except OSError:
        raise Trouble(f"Lightsuit cannot be set up in {home}. Choose a folder on this computer's own drive.") from None
    if before and before != version:
        (home / "data" / "before").write_text(before, encoding="utf-8")


def back(home: Path) -> str:
    """Return to the version from before the last update."""
    with contextlib.suppress(OSError):
        version = (home / "data" / "before").read_text(encoding="utf-8")
        if (home / "versions" / version / ".venv").is_dir():
            lead_to(home, version)
            _list(home, version)
            return version
    raise Trouble("There is no earlier version to go back to.")


def runs_in(folder: Path) -> bool:
    """Does any program from this folder still run? An AI app keeps its connector open all day."""
    kernel, inside = C.WinDLL("kernel32"), os.path.normcase(folder) + os.sep
    kernel.OpenProcess.restype = W.HANDLE
    ids, size = (W.DWORD * 16384)(), W.DWORD()
    C.WinDLL("psapi").EnumProcesses(ids, C.sizeof(ids), C.byref(size))
    for process in ids[: size.value // C.sizeof(W.DWORD)]:
        if handle := kernel.OpenProcess(0x1000, False, process):  # only to ask for its name
            name, length = C.create_unicode_buffer(1024), W.DWORD(1024)
            known = kernel.QueryFullProcessImageNameW(W.HANDLE(handle), 0, name, C.byref(length))
            kernel.CloseHandle(W.HANDLE(handle))
            if known and os.path.normcase(name.value).startswith(inside):
                return True
    return False


def _clear(folder: Path) -> bool:
    """Delete a version, unless something in it still runs."""
    if runs_in(folder):
        return False
    shutil.rmtree(folder, ignore_errors=True)
    return not folder.exists()


def tidy(home: Path) -> None:
    """Only the version in use and the one before it are worth their space."""
    keep = {in_use(home)}
    with contextlib.suppress(OSError):
        keep.add((home / "data" / "before").read_text(encoding="utf-8"))
    for folder in (home / "versions").iterdir():
        if folder.name not in keep:
            _clear(folder)


def update(home: Path, tell: Tell = print) -> str:
    """Get the newest version. It knows best how to install itself, so it does."""
    release = newest()
    if order(release.version) <= order(in_use(home)):
        return ""
    with tempfile.TemporaryDirectory(prefix="lightsuit-", ignore_cleanup_errors=True) as place:
        source = fetch(release, Path(place), tell)
        if version_in(source) != release.version:
            raise Trouble("The download is another version than promised, so it was not used.")
        tell("Getting it ready. You can go on working.")
        python = Path(sys._base_executable).with_name("python.exe")
        script = source / "src" / "lightsuit" / "update.py"
        done = _run(home, python, "-I", script, "--put", source, "--home", home, wait=2400)
    if done.returncode:
        said = done.stdout.strip().splitlines()
        raise Trouble(said[-1] if said else "The new version could not be installed.")
    return release.version


# --- Windows' own list of apps --------------------------------------------------------------


def _list(home: Path, version: str) -> None:
    """Show up under "Installed apps" in the Settings, where people look to remove something."""
    if os.environ.get("LIGHTSUIT_PORTABLE"):
        return
    scripts = home / "current" / ".venv" / "Scripts"
    values = {
        "DisplayName": "Lightsuit", "DisplayVersion": version, "Publisher": "Pedrowtst",
        "DisplayIcon": str(home / "current" / "assets" / "lightsuit.ico"),
        "InstallLocation": str(home), "URLInfoAbout": PAGE,
        "UninstallString": f'"{scripts / "lightsuit.exe"}" remove', "NoModify": 1, "NoRepair": 1,
    }  # fmt: skip
    with contextlib.suppress(OSError), winreg.CreateKey(winreg.HKEY_CURRENT_USER, LISTED) as key:
        for name, value in values.items():
            kind = winreg.REG_DWORD if isinstance(value, int) else winreg.REG_SZ
            winreg.SetValueEx(key, name, 0, kind, value)


def _shortcuts() -> list[Path]:
    names = {"Desktop": "Desktop", "Programs": r"AppData\Roaming\Microsoft\Windows\Start Menu\Programs"}
    found = []
    where = r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders"
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, where) as key:
        for name, usual in names.items():
            try:
                folder = os.path.expandvars(winreg.QueryValueEx(key, name)[0])
            except OSError:
                folder = str(Path.home() / usual)
            found.append(Path(folder) / "Lightsuit.lnk")
    return found


def remove(home: Path, tell: Tell = print) -> None:
    """Take Lightsuit off this computer, with its settings and its entries in the AI apps.

    Only what Lightsuit has made itself is deleted, and its folder only once that is empty.
    """
    from .connect import Trouble as Unchanged
    from .connect import apps

    for app in apps():
        if app.connected:
            try:
                app.disconnect()
                tell(f"Disconnected {app.name}")
            except Unchanged as why:
                tell(str(why))
    make_room("999")
    mark = str(home).lower()
    for file in _shortcuts():
        with contextlib.suppress(OSError):
            data = file.read_bytes()
            if any(mark in data.decode(kind, "ignore").lower() for kind in ("mbcs", "utf-16-le", "latin-1")):
                file.unlink()
    with contextlib.suppress(OSError):
        winreg.DeleteKey(winreg.HKEY_CURRENT_USER, LISTED)
    with contextlib.suppress(OSError):
        os.rmdir(home / "current")
    # This very program runs from that folder, so Windows deletes it as soon as we are gone.
    ours = ", ".join(f"'{name}'" for name in OURS)
    after = f"""
        $ErrorActionPreference = 'SilentlyContinue'
        Wait-Process -Id $env:LS_ME
        for ($i = 0; $i -lt 60; $i++) {{
            Start-Sleep 1
            $left = {ours} | ForEach-Object {{ Join-Path $env:LS_HOME $_ }} | Where-Object {{ Test-Path -LiteralPath $_ }}
            if (-not $left) {{ break }}
            $left | ForEach-Object {{ Remove-Item -LiteralPath $_ -Recurse -Force }}
        }}
        [IO.Directory]::Delete($env:LS_HOME)"""
    subprocess.Popen(
        ["powershell", "-NoProfile", "-NonInteractive", "-Command", after],
        env=os.environ | {"LS_ME": str(os.getpid()), "LS_HOME": str(home)}, cwd=tempfile.gettempdir(),
        creationflags=QUIETLY | subprocess.CREATE_NEW_PROCESS_GROUP,
    )  # fmt: skip
    tell("Lightsuit is gone. AI apps notice when they are opened again.")


# --- the one that is open -------------------------------------------------------------------

DOOR = ("127.0.0.1", int(os.environ.get("LIGHTSUIT_DOOR", "47891")))  # held by the one that is open


def make_room(version: str) -> bool:
    """Tell the open Lightsuit which version wants to start. An older one closes for it."""
    import socket

    try:
        with socket.create_connection(DOOR, timeout=0.6) as door:
            door.sendall(f"WAKE {version}\n".encode())
            return door.recv(16).startswith(b"ROOM")
    except OSError:
        return False


class Updates:
    """Looks once a day, offers a new version once, and installs it when the person says so."""

    FIRST_S, EVERY_S = 25.0, 24 * 3600.0

    def __init__(
        self, overlay, home: Path, data: Path, version: str,
        idle: Callable[[], bool] = lambda: True, installed: bool = True, look: bool = True,
    ) -> None:  # fmt: skip
        self.overlay, self.home, self.data = overlay, home, data
        self.version, self.idle, self.installed = version, idle, installed
        self._busy = threading.Lock()
        self._over = threading.Event()
        if look and installed:
            threading.Thread(target=self._watch, name="updates", daemon=True).start()

    def close(self) -> None:
        self._over.set()

    @property
    def busy(self) -> bool:
        return self._busy.locked()

    def on_event(self, event: dict) -> None:
        kind = event.get("event")
        if kind == "update_look":
            threading.Thread(target=self.look, args=(True,), daemon=True).start()
        elif kind == "update_now":
            threading.Thread(target=self.install, daemon=True).start()

    def _watch(self) -> None:
        looked = self.data / "update-looked"  # when, however often Lightsuit starts
        while True:
            ago = self.EVERY_S
            with contextlib.suppress(OSError):
                ago = max(0.0, time.time() - looked.stat().st_mtime)
            if self._over.wait(max(self.FIRST_S, self.EVERY_S - ago)):
                return
            with contextlib.suppress(OSError):
                looked.touch()
            self.look(asked=False)

    def look(self, asked: bool) -> None:
        """Asked for, there is always an answer. By itself, it speaks up once for each version."""
        if not self._busy.acquire(blocking=False):
            return
        try:
            release, seen = newest(), self.data / "update-seen"
            if order(release.version) <= order(self.version):
                if asked:
                    self.overlay.show_update("same", self.version)
                return
            if not asked:
                with contextlib.suppress(OSError):
                    if seen.read_text(encoding="utf-8") == release.version:
                        return
            self.overlay.show_update("new" if self.installed else "source", release.version)
            with contextlib.suppress(OSError):
                seen.write_text(release.version, encoding="utf-8")
        except Trouble as why:
            if asked:
                self.overlay.show_update("trouble", note=str(why))
        finally:
            self._busy.release()

    def install(self) -> None:
        if not self._busy.acquire(blocking=False):
            return
        try:
            version = update(self.home, lambda text: self.overlay.show_update("busy", note=text))
            if not version:
                self.overlay.show_update("same", self.version)
                return
            if not self.idle():
                self.overlay.show_update("wait", version)
            while not self.idle() and not self._over.wait(1):
                pass
            if not self._over.is_set():
                start(self.home, updated=True)  # and that one asks this one to make room
        except Trouble as why:
            self.overlay.show_update("trouble", note=str(why))
        finally:
            self._busy.release()


def start(home: Path, updated: bool) -> None:
    program = home / "current" / ".venv" / "Scripts" / "lightsuit-gui.exe"
    subprocess.Popen(
        [str(program), *(["--updated"] if updated else [])], cwd=home, close_fds=True,
        creationflags=subprocess.CREATE_NEW_PROCESS_GROUP,
    )  # fmt: skip


# --- from a command line --------------------------------------------------------------------


def main(words: list[str]) -> int:
    """lightsuit update [--check | --back], lightsuit remove"""
    ask = argparse.ArgumentParser(prog="lightsuit update", description="Bring Lightsuit up to date.")
    what = ask.add_mutually_exclusive_group()
    what.add_argument("--check", action="store_true", help="only say whether there is a newer version")
    what.add_argument("--back", action="store_true", help="return to the version from before the last update")
    what.add_argument("--install", action="store_true", help=argparse.SUPPRESS)
    what.add_argument("--put", type=Path, help=argparse.SUPPRESS)  # what an older version asks for
    what.add_argument("--shortcuts", action="store_true", help=argparse.SUPPRESS)
    what.add_argument("--try", action="store_true", dest="trial", help=argparse.SUPPRESS)
    what.add_argument("--remove", action="store_true", help=argparse.SUPPRESS)
    ask.add_argument("--home", type=Path, help=argparse.SUPPRESS)
    args = ask.parse_args(words)
    try:
        if args.trial:
            try_out()
            return 0
        if args.put:
            print(f"Lightsuit {put(args.put, args.home)} is ready.")
            return 0
        if args.install:
            install(Path(__file__).resolve().parents[2])
            return 0
        from . import __version__
        from .place import HOME, INSTALLED

        if args.shortcuts:
            make_shortcuts(HOME)
            return 0
        if args.check:
            release = newest()
            newer = order(release.version) > order(__version__)
            print(f"Lightsuit {release.version} is out, this is {__version__}. {release.page}" if newer
                  else f"Lightsuit {__version__} is the newest version.")  # fmt: skip
            return 0
        if not INSTALLED:
            print("This Lightsuit runs from its source code. Bring it up to date with: git pull, then uv sync.\n"
                  f"The finished app, which updates itself: {PAGE}/releases/latest")  # fmt: skip
            return 1
        if args.remove:
            print(f"This removes Lightsuit, its settings and its logs from {HOME}.")
            if input("Go on? (y/n) ").strip().lower() not in {"y", "yes"}:
                print("Nothing has changed.")
                return 1
            remove(HOME)
            return 0
        done = back(HOME) if args.back else update(HOME)
        print(f"Lightsuit {done} is ready. Open it again to use it. AI apps use it after their next start."
              if done else f"Lightsuit {__version__} is the newest version.")  # fmt: skip
        return 0
    except Trouble as why:
        print(why)
        return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
