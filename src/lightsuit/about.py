# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""What this computer is like, for reports about what works and what does not.

Lightsuit has been tried on very few computers, so every report helps. It says nothing about
who the person is: no names, no folders, no keys.
"""

from __future__ import annotations

import contextlib
import ctypes
import locale
import platform
import sys
import winreg
from ctypes import wintypes
from urllib.parse import urlencode

from . import __version__
from .config import Settings
from .connect import apps
from .fast_input import ensure_dpi_aware
from .place import INSTALLED
from .update import PAGE
from .win_control import screens

_CARDS = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}"


def _cards() -> list[str]:
    """The graphics cards, with their drivers."""
    found = []
    with contextlib.suppress(OSError), winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, _CARDS) as cards:
        for i in range(winreg.QueryInfoKey(cards)[0]):
            name = winreg.EnumKey(cards, i)
            with contextlib.suppress(OSError), winreg.OpenKey(cards, name) as card:
                facts = [winreg.QueryValueEx(card, v)[0] for v in ("DriverDesc", "DriverVersion")]
                found.append(" ".join(facts))
    return found


def _screens() -> list[str]:
    ensure_dpi_aware()
    find, density = ctypes.windll.user32.MonitorFromPoint, ctypes.windll.shcore.GetDpiForMonitor
    find.argtypes, find.restype = (wintypes.POINT, wintypes.DWORD), ctypes.c_void_p
    said = []
    for (left, top, right, bottom), _ in screens():
        x, y = ctypes.c_uint(96), ctypes.c_uint(96)
        density(ctypes.c_void_p(find(wintypes.POINT(left, top), 2)), 0, ctypes.byref(x), ctypes.byref(y))
        said.append(f"{right - left} x {bottom - top} at {x.value * 100 // 96} %")
    return said


def setup(settings: Settings) -> str:
    windows = sys.getwindowsversion()
    language = locale.windows_locale.get(ctypes.windll.kernel32.GetUserDefaultUILanguage(), "another language")
    if settings.quick_url:
        quick = f"{settings.quick_model}, at another address"
    else:
        quick = settings.quick_model if settings.gemini_api_key else "none yet"
    return "\n".join((
        f"Lightsuit {__version__}, {'installed' if INSTALLED else 'from source'}",
        f"Windows {platform.release()}, build {windows.build}, {platform.machine()}, {language}",
        f"Screens: {', '.join(_screens())}",
        f"Graphics: {', '.join(_cards()) or 'unknown'}",
        f"AI apps connected: {', '.join(a.name for a in apps() if a.connected) or 'none'}",
        f"Quick model: {quick}",
    ))


def feedback_page(settings: Settings) -> str:
    """A form on GitHub with these facts filled in. Nothing is posted before the person sends it."""
    return f"{PAGE}/issues/new?" + urlencode({"template": "tried-it.yml", "setup": setup(settings)})
