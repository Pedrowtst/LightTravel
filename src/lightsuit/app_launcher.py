# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Quiet native Windows app, game, shortcut, folder, and URL launcher.

Never spawns visible terminal or command windows for routine app/folder/URL launches.
"""

from __future__ import annotations

import os
import re
import subprocess
import unicodedata
import webbrowser
import winreg
from pathlib import Path
from typing import Any

TERMINAL = re.compile(
    r"\b(?:power\s*shell|pwsh|cmd|wt|windows\s*terminal|terminal|command prompt|prompt de comando|conhost|wsl|git bash|bash|cscript|wscript|mshta|rundll32)(?:\.exe)?\b",
    re.I,
)


def _gui_shortcut(path):
    """Read link metadata only. Exclude interpreters, console hosts and executable scripts."""
    if TERMINAL.search(path.stem):
        return False
    if path.suffix.lower() == ".url":
        import configparser

        ini = configparser.ConfigParser(interpolation=None)
        try:
            ini.read(path, encoding="utf-8-sig")
            url = ini.get("InternetShortcut", "URL", fallback="")
        except (UnicodeError, configparser.Error, OSError):
            return False
        return bool(
            re.match(r"^https?://|^steam://(?:rungameid|run)/\d+/?$", url, re.I)
        )
    import pythoncom
    from win32com.shell import shell

    pythoncom.CoInitialize()
    link=None
    try:
        link = pythoncom.CoCreateInstance(
            shell.CLSID_ShellLink,
            None,
            pythoncom.CLSCTX_INPROC_SERVER,
            shell.IID_IShellLink,
        )
        link.QueryInterface(pythoncom.IID_IPersistFile).Load(str(path))
        raw_target = link.GetPath(shell.SLGP_RAWPATH)[0]
        if not raw_target:
            return False
        target = Path(os.path.expandvars(raw_target))
        if (
            target.stem.lower() in {"python", "pythonw", "node"}
            or TERMINAL.search(target.stem)
            or TERMINAL.search(link.GetArguments())
        ):
            return False
        if target.is_dir():
            return True
        if target.suffix.lower() != ".exe":
            return False
        # Inspect the PE subsystem. Only allow native GUI executables.
        return _gui_binary(target)
    except (pythoncom.com_error, OSError, ValueError):
        return False
    finally:
        del link
        pythoncom.CoUninitialize()


def _gui_binary(path):
    with path.open("rb") as f:
        if f.read(2) != b"MZ":
            return False
        f.seek(60)
        header = int.from_bytes(f.read(4), "little")
        f.seek(header)
        if f.read(4) != b"PE\0\0":
            return False
        f.seek(header + 24 + 68)
        return int.from_bytes(f.read(2), "little") == 2


BUILTIN_APP_ALIASES: dict[str, tuple[str, ...]] = {
    "notepad": ("notepad.exe",),
    "bloco de notas": ("notepad.exe",),
    "calculator": ("calc.exe",),
    "calc": ("calc.exe",),
    "calculadora": ("calc.exe",),
    "explorer": ("explorer.exe",),
    "file explorer": ("explorer.exe",),
    "explorador": ("explorer.exe",),
    "arquivos": ("explorer.exe",),
    "files": ("explorer.exe",),
    "settings": ("ms-settings:",),
    "configuracoes": ("ms-settings:",),
    "paint": ("mspaint.exe",),
    "task manager": ("taskmgr.exe",),
    "gerenciador de tarefas": ("taskmgr.exe",),
    "chrome": (
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
        "chrome.exe",
    ),
    "google chrome": (
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
    ),
    "edge": (
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
    ),
    "vscode": ("code",),
    "vs code": ("code",),
    "visual studio code": ("code",),
    "spotify": ("spotify:",),
    "discord": ("discord:",),
    "steam": ("steam://open/main",),
}

COMMON_SITES: dict[str, str] = {
    "youtube": "https://www.youtube.com",
    "gmail": "https://mail.google.com",
    "google": "https://www.google.com",
    "github": "https://github.com",
    "chatgpt": "https://chatgpt.com",
    "whatsapp": "https://web.whatsapp.com",
    "twitch": "https://www.twitch.tv",
    "reddit": "https://www.reddit.com",
    "x": "https://x.com",
    "twitter": "https://x.com",
}

SHORT_ALIASES: dict[str, str] = {
    "cs": "counter-strike 2",
    "cs2": "counter-strike 2",
    "cs 2": "counter-strike 2",
    "csgo": "counter-strike 2",
    "counter strike": "counter-strike 2",
    "poe": "path of exile 2",
    "poe2": "path of exile 2",
    "poe 2": "path of exile 2",
    "opera": "opera gx browser",
    "opera gx": "opera gx browser",
    "navegador": "opera gx browser",
    "blender": "blender",
    "docker": "docker desktop",
    "obsidian": "obsidian",
    "roblox": "roblox player",
    "wemod": "wand",
}


def _norm(text: str) -> str:
    # Strip Portuguese/Unicode diacritics cleanly (e.g. "configurações" -> "configuracoes")
    decomposed = unicodedata.normalize("NFKD", text)
    ascii_str = "".join(ch for ch in decomposed if not unicodedata.combining(ch))
    s = ascii_str.lower().strip()
    s = re.sub(r"[^a-z0-9]+", " ", s)
    return re.sub(r"\s+", " ", s).strip()


def _known_user_folders() -> dict[str, Path]:
    home = Path.home()
    folders: dict[str, Path] = {
        "desktop": home / "Desktop",
        "area de trabalho": home / "Desktop",
        "downloads": home / "Downloads",
        "documents": home / "Documents",
        "documentos": home / "Documents",
        "pictures": home / "Pictures",
        "imagens": home / "Pictures",
        "videos": home / "Videos",
        "music": home / "Music",
        "musicas": home / "Music",
    }
    desktop = home / "Desktop"
    if desktop.is_dir():
        try:
            for d in desktop.iterdir():
                if d.is_dir() and not d.name.startswith("."):
                    key = _norm(d.name)
                    if key:
                        folders[key] = d
                    # Strip leading numeric desktop prefixes like "00_Projetos" -> "projetos"
                    stripped = re.sub(r"^\d+\s+", "", key).strip()
                    if stripped and stripped not in folders:
                        folders[stripped] = d
        except OSError:
            pass
    return folders


def _shortcut_dirs() -> list[tuple[Path, int]]:
    """Return (directory, priority_bonus) pairs for Desktop and Start Menu shortcuts."""
    dirs: list[tuple[Path, int]] = []
    home = Path.home()
    for p, prio in (
        (home / "Desktop", 20),
        (Path(os.environ.get("PUBLIC", r"C:\Users\Public")) / "Desktop", 18),
        (
            Path(os.environ.get("APPDATA", ""))
            / "Microsoft"
            / "Windows"
            / "Start Menu"
            / "Programs",
            10,
        ),
        (
            Path(os.environ.get("PROGRAMDATA", r"C:\ProgramData"))
            / "Microsoft"
            / "Windows"
            / "Start Menu"
            / "Programs",
            8,
        ),
    ):
        if p.is_dir():
            dirs.append((p, prio))
    return dirs


def scan_shortcuts() -> list[dict[str, Any]]:
    """Scan Desktop and Start Menu for launchable .lnk and .url shortcuts."""
    seen: set[str] = set()
    items: list[dict[str, Any]] = []
    for base, prio in _shortcut_dirs():
        is_desktop = prio >= 18
        iterator = base.iterdir() if is_desktop else base.rglob("*")
        try:
            for p in iterator:
                if not p.is_file():
                    continue
                ext = p.suffix.lower()
                if ext not in {".lnk", ".url"}:
                    continue
                stem = p.stem.strip()
                if (
                    not stem
                    or stem.lower().startswith("lightsuit")
                    or "uninstall" in stem.lower()
                ):
                    continue
                key = f"{_norm(stem)}|{ext}"
                if key in seen:
                    continue
                seen.add(key)
                items.append(
                    {
                        "name": stem,
                        "norm": _norm(stem),
                        "path": str(p),
                        "ext": ext,
                        "desktop": is_desktop,
                        "prio": prio,
                    }
                )
        except OSError:
            continue
    return items


# What makes each browser open a page in a window of its own.
_NEW_WINDOW = {
    **dict.fromkeys(("chrome", "msedge", "brave", "vivaldi", "chromium", "opera"), "--new-window"),
    "launcher": "--new-window",  # Opera
    **dict.fromkeys(("firefox", "librewolf", "waterfox"), "-new-window"),
}


def _default_browser() -> str:
    """The program that opens web pages for the person, or nothing."""
    choice = r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice"
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, choice) as key:
            kind, _ = winreg.QueryValueEx(key, "ProgId")
        with winreg.OpenKey(winreg.HKEY_CLASSES_ROOT, rf"{kind}\shell\open\command") as key:
            command, _ = winreg.QueryValueEx(key, "")
    except OSError:
        return ""
    found = re.match(r'\s*(?:"([^"]+\.exe)"|(\S+\.exe))', command, re.I)
    return (found[1] or found[2]) if found else ""


def open_page(url: str, own_window: bool = False) -> bool:
    """Open a web page. With own_window, not as a tab in the window the person is reading in."""
    program = _default_browser() if own_window else ""
    option = _NEW_WINDOW.get(Path(program).stem.lower())
    if option and Path(program).is_file():
        try:
            subprocess.Popen([program, option, url])
            return True
        except OSError:
            pass
    return webbrowser.open(url)


def open_app_or_url(query: str, own_window: bool = False) -> dict[str, Any]:
    """Quietly open an app, game, Desktop/Start Menu shortcut, folder, or website on Windows."""
    raw = query.strip()
    if TERMINAL.search(raw) or any(c in raw for c in "\r\n\0"):
        return {"ok": False, "denied": True}
    if not raw:
        return {"ok": False, "error": "Empty app/target name."}

    # 1) Direct URL or URI protocol
    low = raw.lower()
    if low.startswith(
        ("http://", "https://", "spotify:", "discord:", "ms-settings:")
    ) or re.fullmatch(r"steam://(?:rungameid|run)/\d+/?", low):
        if low.startswith(("http://", "https://")):
            return {"ok": open_page(raw, own_window), "method": "website"}
        else:
            os.startfile(raw)  # type: ignore[attr-defined]
        return {"ok": True, "opened": raw, "method": "uri"}

    # 2) Direct local path (folder or file)
    direct_path = Path(raw).expanduser()
    if direct_path.is_dir() or (
        direct_path.is_file()
        and direct_path.suffix.lower()
        in {
            ".pdf",
            ".txt",
            ".png",
            ".jpg",
            ".docx",
            ".xlsx",
            ".pptx",
            ".jpeg",
            ".mp3",
            ".mp4",
        }
    ):
        os.startfile(str(direct_path))  # type: ignore[attr-defined]
        return {"ok": True, "opened": str(direct_path), "method": "path"}

    q_norm = _norm(raw)
    if q_norm in SHORT_ALIASES:
        q_norm = _norm(SHORT_ALIASES[q_norm])

    # 3) Known user / Desktop folders (e.g. "Projetos", "Downloads", "Documents")
    folders = _known_user_folders()
    if q_norm in folders and folders[q_norm].is_dir():
        target_dir = folders[q_norm]
        os.startfile(str(target_dir))  # type: ignore[attr-defined]
        return {
            "ok": True,
            "opened": target_dir.name,
            "path": str(target_dir),
            "method": "folder",
        }

    # 4) Search Desktop & Start Menu shortcuts (best for Steam games, Opera GX, Blender, Obsidian, etc.)
    shortcuts = scan_shortcuts()
    exact = [item for item in shortcuts if item["norm"] == q_norm]
    partial = [
        item
        for item in shortcuts
        if len(q_norm) >= 4 and item["norm"].startswith(q_norm + " ")
    ]
    candidates = exact or (
        partial
        if q_norm not in BUILTIN_APP_ALIASES and q_norm not in COMMON_SITES
        else []
    )
    if len(candidates) == 1 and _gui_shortcut(Path(candidates[0]["path"])):
        best = candidates[0]
        os.startfile(best["path"])
        return {"ok": True, "opened": best["name"], "method": "shortcut"}

    # Built-in Windows apps and known GUI executables
    for alias, candidates in BUILTIN_APP_ALIASES.items():
        if q_norm == alias:
            flags = subprocess.CREATE_NO_WINDOW
            for cand in candidates:
                if cand.endswith(":") or "://" in cand:
                    try:
                        os.startfile(cand)  # type: ignore[attr-defined]
                        return {
                            "ok": True,
                            "opened": alias,
                            "target": cand,
                            "method": "protocol",
                        }
                    except OSError:
                        continue
                if cand == "code":
                    continue  # The CLI shim is a batch file. Use the Start Menu link.
                p = Path(cand)
                if p.is_file():
                    subprocess.Popen([str(p)], creationflags=flags)
                    return {
                        "ok": True,
                        "opened": alias,
                        "target": str(p),
                        "method": "exe",
                    }
                try:
                    os.startfile(cand)  # type: ignore[attr-defined]
                    return {
                        "ok": True,
                        "opened": alias,
                        "target": cand,
                        "method": "shell",
                    }
                except OSError:
                    continue

    # 6) Common website shortcut
    if q_norm in COMMON_SITES:
        url = COMMON_SITES[q_norm]
        return {"ok": open_page(url, own_window), "opened": url, "method": "website"}

    return {"ok": False, "error": f"No unique GUI app or shortcut matched {raw!r}."}
