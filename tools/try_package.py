# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Does with a package what people do with it: install it, update to it, use it, remove it.

    python tools/try_package.py dist [--before an-older-Lightsuit-Windows.zip]

This changes the computer it runs on. So it only runs on a test machine, where CI is set, or with
LIGHTSUIT_PORTABLE and LIGHTSUIT_FOLDER, which keep everything inside one folder.
"""

import argparse
import ctypes as C
import ctypes.wintypes as W
import hashlib
import json
import os
import re
import socket
import subprocess
import sys
import tempfile
import threading
import time
import winreg
import zipfile
from collections.abc import Callable, Iterator
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

PORTABLE = bool(os.environ.get("LIGHTSUIT_PORTABLE") and os.environ.get("LIGHTSUIT_FOLDER"))
HOME = Path(os.environ.get("LIGHTSUIT_FOLDER") or Path(os.environ["LOCALAPPDATA"]) / "Programs" / "Lightsuit")
PROGRAMS = HOME / "current" / ".venv" / "Scripts"
LISTED = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Lightsuit"
DOOR = ("127.0.0.1", 47891)  # held by the one that is open
QUIETLY = subprocess.CREATE_NO_WINDOW  # so every black window that opens is one of Lightsuit's
kernel, user = C.WinDLL("kernel32"), C.WinDLL("user32")
kernel.OpenProcess.restype = W.HANDLE


BLACK = 0  # windows that were there before


ASKED = []  # what the server was asked for


class Quiet(SimpleHTTPRequestHandler):
    def log_message(self, form: str, *what) -> None:
        ASKED.append(f"{time.strftime('%X')} {form % what}")


def complain(what: str) -> None:
    """About something that does no harm on a branch, but must not get into a release."""
    if os.environ.get("GITHUB_REF_TYPE") == "tag":
        raise SystemExit(what)
    print(f"  NOT YET RIGHT: {what}", flush=True)


def wait(what: str, true: Callable[[], bool], seconds: float = 60, step: float = 0.3) -> float:
    began = time.perf_counter()
    while not true():
        if time.perf_counter() - began > seconds:
            raise SystemExit(f"NOT WITHIN {seconds} SECONDS: {what}")
        time.sleep(step)
    return time.perf_counter() - began


def until(what: str, true: Callable[[], bool], seconds: float = 60) -> None:
    print(f"  {what} ({wait(what, true, seconds):.1f} s)", flush=True)


def run(*words: str | Path, say: str = "", code: int = 0, **env: str) -> str:
    done = subprocess.run(
        [str(w) for w in words], input=say, env=os.environ | env, cwd=tempfile.gettempdir(),
        capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=1500, creationflags=QUIETLY,
    )  # fmt: skip
    if done.returncode != code:
        log = HOME / "data" / "logs" / "update.log"
        why = log.read_text(encoding="utf-8", errors="replace")[-3000:] if log.is_file() else ""
        raise SystemExit(f"{words} ended with {done.returncode}:\n{done.stdout}\n{done.stderr}\n{why}")
    return done.stdout.strip()


# --- what is on this computer ---------------------------------------------------------------


def version_in(folder: Path) -> str:
    """Where every updater looks for it."""
    text = (folder / "src" / "lightsuit" / "__init__.py").read_text(encoding="utf-8")
    return re.search(r'__version__ = "(\d+(?:\.\d+)+)"', text)[1]


def is_open(words: bytes = b"") -> bool:
    """The Lightsuit that is open has a door, to which others can say something."""
    try:
        with socket.create_connection(DOOR, timeout=1) as door:
            if words:
                door.sendall(words)
                door.recv(16)  # or it would not be sure that somebody has asked
            return True
    except OSError:
        return False


def program_of(process: int) -> str:
    if not (handle := kernel.OpenProcess(0x1000, False, process)):  # only to ask for its name
        return ""
    name, length = C.create_unicode_buffer(1024), W.DWORD(1024)
    known = kernel.QueryFullProcessImageNameW(W.HANDLE(handle), 0, name, C.byref(length))
    kernel.CloseHandle(W.HANDLE(handle))
    return name.value if known else ""


def running(folder: Path) -> list[str]:
    """The programs from this folder that run, by the names of their files."""
    ids, size = (W.DWORD * 16384)(), W.DWORD()
    C.WinDLL("psapi").EnumProcesses(ids, C.sizeof(ids), C.byref(size))
    programs = map(program_of, ids[: size.value // C.sizeof(W.DWORD)])
    inside = os.path.normcase(folder) + os.sep
    return sorted(Path(p).name.lower() for p in programs if os.path.normcase(p).startswith(inside))


def windows() -> Iterator[tuple[str, str]]:
    """Every window on the screen: the program behind it, and what kind it is."""
    found = []

    @C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
    def look(window, _) -> bool:
        process, box, kind = W.DWORD(), W.RECT(), C.create_unicode_buffer(256)
        if user.IsWindowVisible(window) and user.GetWindowRect(window, C.byref(box)) and box.right > box.left:
            user.GetWindowThreadProcessId(window, C.byref(process))
            user.GetClassNameW(window, kind, 256)
            found.append((process.value, kind.value))
        return True

    user.EnumWindows(look, 0)
    return ((program_of(process), kind) for process, kind in found)


def can_be_seen() -> bool:
    inside = os.path.normcase(HOME) + os.sep
    return any(os.path.normcase(program).startswith(inside) for program, _ in windows())


def black_windows() -> int:
    return sum(kind in {"ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS"} for _, kind in windows())


def listed() -> str:
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, LISTED) as key:
            return winreg.QueryValueEx(key, "DisplayVersion")[0]
    except OSError:
        return ""


def shortcuts() -> Iterator[Path]:
    where = r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders"
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, where) as key:
        for name in ("Desktop", "Programs"):
            yield Path(os.path.expandvars(winreg.QueryValueEx(key, name)[0])) / "Lightsuit.lnk"


def size() -> str:
    """What it takes on the disk. A file with several names counts once."""
    files = {}
    for folder, _, names in os.walk(HOME):
        for name in names:
            about = os.stat(os.path.join(folder, name))
            files[about.st_dev, about.st_ino] = about.st_size
    return f"{sum(files.values()) / 1e6:.1f} MB"


def opens_a_console(program: Path) -> bool:
    data = program.read_bytes()
    return data[int.from_bytes(data[0x3C:0x40], "little") + 92] == 3


def in_a_console(*words: str) -> str:
    """What somebody reads who types this into a black window."""
    line = subprocess.list2cmdline([str(PROGRAMS / "lightsuit.exe"), *words])
    shell = subprocess.Popen(f"cmd /k {line}", creationflags=subprocess.CREATE_NEW_CONSOLE)
    text, read = C.create_unicode_buffer(4000), W.DWORD()
    kernel.CreateFileW.restype = W.HANDLE

    def has_said_something() -> bool:
        kernel.FreeConsole()
        if kernel.AttachConsole(shell.pid):
            screen = W.HANDLE(kernel.CreateFileW("CONOUT$", 0xC0000000, 3, None, 3, 0, None))
            kernel.ReadConsoleOutputCharacterW(screen, text, 3999, W._COORD(0, 0), C.byref(read))
            kernel.CloseHandle(screen)
            kernel.FreeConsole()
        return "Lightsuit " in text.value

    try:
        wait(f"a console shows the words of {line}", has_said_something, 30)
    finally:
        shell.kill()
    return " ".join(text.value.split())


def photo(name: str) -> None:
    """A picture of the screen, for whoever wants to see what it looked like."""
    if (folder := os.environ.get("LIGHTSUIT_PICTURES")) and not PORTABLE:
        Path(folder).mkdir(exist_ok=True)
        take = """
            Add-Type -AssemblyName System.Windows.Forms, System.Drawing
            $all = [Windows.Forms.SystemInformation]::VirtualScreen
            $picture = New-Object Drawing.Bitmap $all.Width, $all.Height
            [Drawing.Graphics]::FromImage($picture).CopyFromScreen($all.Location, [Drawing.Point]::Empty, $all.Size)
            $picture.Save($env:LS_TO)"""
        to = {"LS_TO": str(Path(folder, f"{name}.png").absolute())}
        words = ["powershell", "-NoProfile", "-Command", take]
        subprocess.run(words, env=os.environ | to, timeout=60, check=False, creationflags=QUIETLY)


def about(program: Path) -> str:
    """The name and the version that Windows shows for it."""
    ask = f"(Get-Item -LiteralPath '{program}').VersionInfo | ForEach-Object {{ $_.FileDescription + ' ' + $_.FileVersion }}"
    return run("powershell", "-NoProfile", "-Command", ask)


# --- what people and AI apps do ----------------------------------------------------------------


class Person(threading.Thread):
    """Sits at this computer and answers Lightsuit's bar with the real mouse. Nothing in Lightsuit knows that this is a trial."""

    YES = "Allow for this task", "Allow"  # the first of them that is there
    EYES = """
        $ErrorActionPreference = 'SilentlyContinue'
        Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
        $kind = [Windows.Automation.AutomationElement]::ControlTypeProperty
        $button = New-Object Windows.Automation.PropertyCondition $kind, ([Windows.Automation.ControlType]::Button)
        while ($true) {
            $all = [Windows.Automation.AutomationElement]::RootElement.FindAll('Children', [Windows.Automation.Condition]::TrueCondition)
            foreach ($window in $all) {
                if ((Get-Process -Id $window.Current.ProcessId).Path -notlike "$env:LS_HOME\\*") { continue }
                foreach ($found in $window.FindAll('Descendants', $button)) {
                    $place = $found.Current.BoundingRectangle
                    "$($found.Current.Name)|$([int]($place.X + $place.Width / 2))|$([int]($place.Y + $place.Height / 2))"
                }
            }
            "."
            Start-Sleep -Milliseconds 300
        }"""

    def __init__(self) -> None:
        super().__init__(name="the person", daemon=True)
        self.answers, self.diary = 0, [""]  # what there was to press, and since when
        self.eyes = subprocess.Popen(
            ["powershell", "-NoProfile", "-Command", self.EYES], env=os.environ | {"LS_HOME": str(HOME)},
            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, encoding="utf-8", errors="replace",
            creationflags=QUIETLY,
        )  # fmt: skip
        self.start()

    def run(self) -> None:
        since, there = 0.0, {}
        for line in self.eyes.stdout:
            if line.strip() != ".":  # which ends a look
                name, x, y = line.strip().rsplit("|", 2)
                there[name] = int(x), int(y)
                continue
            place = next((there[name] for name in self.YES if name in there), None)
            if self.diary[-1][9:] != (names := " | ".join(sorted(there))):
                self.diary.append(f"{time.strftime('%X')} {names}")
            there.clear()
            since = place and (since or time.monotonic())
            if since and time.monotonic() - since > 0.6:  # nobody reads faster, and the bar would not believe it
                user.SetCursorPos(*place)
                for what in (0x2, 0x4):  # down and up
                    user.mouse_event(what, 0, 0, 0, 0)
                self.answers, since = self.answers + 1, 0.0


class App:
    """An AI app with its connector, which it keeps open all day."""

    def __init__(self) -> None:
        self.many = 0
        self.connector = subprocess.Popen(
            [PROGRAMS / "lightsuit-mcp.exe"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, encoding="utf-8",
        )  # fmt: skip
        self.version = self.ask("initialize", clientInfo={"name": "try"})["serverInfo"]["version"]

    def ask(self, method: str, **params) -> dict:
        self.many += 1
        self.connector.stdin.write(json.dumps({"jsonrpc": "2.0", "id": self.many, "method": method, "params": params}) + "\n")
        self.connector.stdin.flush()
        while line := self.connector.stdout.readline():
            if (answer := json.loads(line)).get("id") == self.many:
                return answer["result"]
        raise SystemExit("The connector has ended.")

    def look(self) -> str:
        """At the whole desktop, through the host. In a few words, what came back."""
        began = time.monotonic()
        answer = self.ask("tools/call", name="look", arguments={})
        assert not answer.get("isError"), answer
        kinds = [part["type"] for part in answer["content"]]
        assert "text" in kinds and len(json.dumps(answer)) > 50, answer
        return f"{' and '.join(kinds)} in {time.monotonic() - began:.1f} s"

    def quit(self) -> None:
        self.connector.stdin.close()
        self.connector.wait(20)


def install(package: Path, place: Path) -> str:
    """As with a double click."""
    with zipfile.ZipFile(package) as packed:
        packed.extractall(place)
    version = version_in(place / "Lightsuit")
    print(f"Installing {version}, a download of {package.stat().st_size / 1e6:.1f} MB", flush=True)
    began = time.monotonic()
    said = run("cmd", "/c", place / "Lightsuit" / "Install Lightsuit.cmd")
    took = f"{time.monotonic() - began:.1f} s"
    print("  " + "\n  ".join(said.splitlines()) + f" ({took}, {size()})", flush=True)
    return version


def check(version: str) -> None:
    is_python = (PROGRAMS / "python.exe").exists()
    said = run(PROGRAMS / "lightsuit.exe", "--version")
    assert said == f"Lightsuit {version}", said
    app = App()
    if app.version != version:
        complain(f"The connector calls itself {app.version}, and not {version}. See crates/connector/src/texts.rs.")
    names = [tool["name"] for tool in app.ask("tools/list")["tools"]]
    assert names == ["look", "act", "react", "show"], names
    for name in ("lightsuit-gui.exe", "lightsuit-mcp.exe"):
        assert not opens_a_console(PROGRAMS / name), f"{name} opens a black window"
    if not PORTABLE:
        assert listed() == version, listed()
        assert all(file.is_file() for file in shortcuts()), "a shortcut is missing"
        until("it is open", is_open)
        photo(f"{version} is open")
        print(f"  an AI app looks: {app.look()}")
        photo(f"{version} after a look")
        if black := black_windows() - BLACK:
            assert is_python, f"{black} black windows have opened"
            print(f"  with {black} black windows")  # 0.5.0 did that
        assert f"Lightsuit {version}" in in_a_console("--version")
    app.quit()
    if not is_python:
        assert about(PROGRAMS / "lightsuit.exe") == f"Lightsuit {version}", about(PROGRAMS / "lightsuit.exe")
    print(f"  {version} works: version, connector, tools" + ("" if PORTABLE else ", shortcuts, list of apps"), flush=True)


def without_it() -> None:
    """An AI app needs the desktop, and Lightsuit is not open. A small host comes by itself, and leaves when it is opened."""
    is_open(b"WAKE 999\n")
    wait("it closes", lambda: "lightsuit-gui.exe" not in running(HOME))
    app = App()
    print(f"  while it is not open, an AI app looks: {app.look()}")
    assert not is_open() and "lightsuit.exe" in running(HOME), running(HOME)
    os.startfile(next(shortcuts()))  # as with a double click on the desktop
    until("opened by its shortcut, it takes over", lambda: is_open() and "lightsuit.exe" not in running(HOME))
    print(f"  and the AI app looks again: {app.look()}", flush=True)
    app.quit()


def ask_github(before: Path, place: Path) -> None:
    """Whether this version can get a newer one over the internet some day, which nobody could repair later. It asks the real
    address, and downloads the real newest release, which it then has to refuse, because it is told another number."""
    print(f"  the real address says: {run(PROGRAMS / 'lightsuit.exe', 'update', '--check')}")
    real = "https://github.com/Pedrowtst/lightsuit/releases/latest/download/Lightsuit-Windows.zip"
    told = {"version": "99.0", "url": real, "sha256": hashlib.sha256(before.read_bytes()).hexdigest()}
    (place / "real.json").write_text(json.dumps(told), encoding="utf-8")
    server, here = serve(place)
    said = run(PROGRAMS / "lightsuit.exe", "update", code=1, LIGHTSUIT_NEWEST=f"{here}/real.json").splitlines()[-1]
    server.shutdown()
    assert said in {
        "The download is not a Lightsuit package.",  # one in Python
        "The download is another version than promised, so it was not used.",
    }, said
    print(f"  the real download arrives whole, and it says: {said}", flush=True)


def back_and_forth(old: str, new: str) -> None:
    """To the version from before the update, and from there to this one again, each with what that version has for it."""
    for version in (old, new):
        run(PROGRAMS / "lightsuit.exe", "update", "--back")
        app, said = App(), run(PROGRAMS / "lightsuit.exe", "--version")
        assert said == f"Lightsuit {version}", said
        assert len(app.ask("tools/list")["tools"]) == 4
        app.quit()
    print(f"  back to {old} and to {new} again works", flush=True)


def measure() -> None:
    """How long it takes from opening it until its bar can be seen. The middle one of a few."""
    times = []
    for _ in range(5):
        is_open(b"WAKE 999\n")  # it closes for a newer one
        wait("it closes", lambda: not running(HOME))
        time.sleep(1)
        began = time.perf_counter()
        subprocess.Popen([PROGRAMS / "lightsuit-gui.exe"], cwd=HOME, close_fds=True, env=os.environ | {"LIGHTSUIT_TIMES": "1"})
        wait("its bar can be seen", can_be_seen, step=0.002)
        times.append(round((time.perf_counter() - began) * 1000))
        wait("it is open", is_open)
    print(f"  from opening it to the window of its bar: {sorted(times)[2]} ms, the middle one of {times}")
    # The bar in Rust also says itself when it has drawn its first picture.
    log = (HOME / "data" / "logs" / "lightsuit-gui.log").read_text(encoding="utf-8", errors="replace")
    if drawn := sorted(float(ms) for ms in re.findall(r"([\d.]+) ms .* first picture", log)):
        print(f"  from opening it to its first picture: {drawn[len(drawn) // 2]:.0f} ms, the middle one of {drawn}", flush=True)


def serve(place: Path) -> tuple[ThreadingHTTPServer, str]:
    """A server on this computer for what is in this folder, and its address."""
    server = ThreadingHTTPServer(("127.0.0.1", 0), partial(Quiet, directory=place))
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server, f"http://127.0.0.1:{server.server_port}"


def update(dist: Path, place: Path) -> str:
    """The one that is installed gets the new one, from a server on this computer."""
    old, new = version_in(HOME / "current"), json.loads((dist / "latest.json").read_text(encoding="utf-8"))
    print(f"Updating {old} to {new['version']}", flush=True)
    server, here = serve(place)
    (place / "l.zip").write_bytes((dist / "Lightsuit-Windows.zip").read_bytes())
    (place / "latest.json").write_text(json.dumps(new | {"url": f"{here}/l.zip"}), encoding="utf-8")
    app, there = App(), {"LIGHTSUIT_NEWEST": f"{here}/latest.json"}  # the app stays open through all of this
    if PORTABLE:
        said = run(PROGRAMS / "lightsuit.exe", "update", **there)
        print("  " + "\n  ".join(said.splitlines()), flush=True)
    else:
        print(f"  the AI app looks: {app.look()}", flush=True)
        is_open(b"WAKE 999\n")
        wait("it closes", lambda: "lightsuit-gui.exe" not in running(HOME / "versions" / old))
        for name in ("update-looked", "update-seen"):
            (HOME / "data" / name).unlink(missing_ok=True)
        # As on every computer: some time after it was opened it offers the new one, and the person presses "Update". For a
        # screen reader, 0.5.0 calls that button "Allow", and the one with "What is new" on it "Allow for this task".
        Person.YES = "Update", "Allow"
        subprocess.Popen([PROGRAMS / "lightsuit-gui.exe"], cwd=HOME, close_fds=True, env=os.environ | there)
        until("the person has pressed Update, and the new one is laid out", lambda: version_in(HOME / "current") != old, 120)
        until("the new one has opened itself", lambda: "lightsuit-gui.exe" in running(HOME / "versions" / new["version"]))
        until(f"{old} has made room for it", lambda: "lightsuit-gui.exe" not in running(HOME / "versions" / old) and is_open())
        time.sleep(2)
        photo(f"{new['version']} right after the update")
        print(f"  the AI app still has the connector of {old}, and looks: {app.look()}")
    server.shutdown()
    assert version_in(HOME / "current") == new["version"], version_in(HOME / "current")
    assert app.connector.poll() is None
    assert (HOME / "versions" / old).is_dir(), "one can still go back"
    app.quit()
    print(f"  with the version before: {size()}", flush=True)
    return new["version"]


def remove() -> None:
    print("Removing it", flush=True)
    said = run(PROGRAMS / "lightsuit.exe", "remove", say="y\n")
    print("  " + "\n  ".join(said.splitlines()), flush=True)
    until("its folder is gone", lambda: not HOME.exists(), 90)
    if not PORTABLE:
        assert not listed(), "it is still in the list of apps"
        assert not any(file.exists() for file in shortcuts()), "a shortcut is left"
        until("it is closed", lambda: not is_open())


def main() -> None:
    ask = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ask.add_argument("dist", type=Path, help="the folder with Lightsuit-Windows.zip and latest.json")
    ask.add_argument("--before", type=Path, help="the package of an older version, to update from")
    args = ask.parse_args()
    sys.stdout.reconfigure(line_buffering=True)
    if not (PORTABLE or os.environ.get("CI")):
        raise SystemExit("This installs and removes Lightsuit for real, so it only runs on a test machine.")
    if HOME.exists():
        raise SystemExit(f"{HOME} is already there.")
    global BLACK
    BLACK, person = black_windows(), None if PORTABLE else Person()
    # Whatever hangs, the end of this is not to wait for: a quarter of an hour is several times what all of it takes.
    limit = threading.Timer(900, lambda: (print("IT TAKES FAR TOO LONG", flush=True), person and person.eyes.kill(), os._exit(1)))
    limit.daemon = True
    limit.start()
    try:
        with tempfile.TemporaryDirectory(prefix="try lightsuit ", ignore_cleanup_errors=True) as place:
            for name in ("new", "old", "site"):
                (Path(place) / name).mkdir()
            check(install(args.dist / "Lightsuit-Windows.zip", Path(place) / "new"))
            if args.before:
                ask_github(args.before, Path(place) / "site")
            if not PORTABLE:
                without_it()
                measure()
            remove()
            if args.before:
                old = install(args.before, Path(place) / "old")
                check(old)
                if not PORTABLE:
                    measure()
                new = update(args.dist, Path(place) / "site")
                back_and_forth(old, new)
                check(new)
                remove()
        if person:
            print(f"The person has allowed something {person.answers} times.")
    except BaseException:
        photo("where it stopped")
        print("\nWhat the person could press:", *(person.diary[-20:] if person else []), sep="\n  ")
        print("What the server was asked for:", *ASKED[-10:], sep="\n  ")
        for log in (HOME / "data" / "logs").glob("*.log"):
            print(f"{log.name}:", *log.read_text(encoding="utf-8", errors="replace").splitlines()[-25:], sep="\n  ")
        raise
    finally:
        if person:
            person.eyes.kill()  # or whoever reads our output would wait for it
    print("Everything worked.")


if __name__ == "__main__":
    main()
