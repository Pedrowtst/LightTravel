# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Decisions that belong to the desktop client, independent of model prose."""

from __future__ import annotations

import re

from .app_launcher import (
    BUILTIN_APP_ALIASES,
    COMMON_SITES,
    SHORT_ALIASES,
    TERMINAL,
    _norm,
)

SENSITIVE = re.compile(
    r"\b(send|submit|publish|post|share|invite|pay|order now|purchase|buy|transfer|checkout|"
    r"delete|remove permanently|empty (the )?(bin|trash)|erase|format drive|grant access|"
    r"enviar|mandar|publicar|compartilhar|convidar|pagar|comprar|transferir|finalizar pedido|"
    r"excluir|apagar|esvaziar|deletar|conceder acesso)\b",
    re.I,
)
GUIDANCE = {"draw_on_screen", "clear_screen", "set_caption_style"}
READS = {"browser_read_state", "list_open_windows", "inspect_ui_elements"}
STOP_WORDS = {
    "stop",
    "cancel",
    "never mind",
    "nevermind",
    "stop now",
    "cancel that",
    "pare",
    "parar",
    "para",
    "cancela",
    "cancelar",
    "deixa pra la",
}


def local_request(text: str):
    """Only match a whole, unambiguous command. Never guess a launch from a question."""
    if "?" in text or "\n" in text:
        return None
    request = _norm(text)
    request = re.sub(r"^(please|por favor) ", "", request)
    request = re.sub(r" (please|por favor)$", "", request)
    if request in {
        "show desktop",
        "show the desktop",
        "minimize all",
        "minimize all windows",
        "minimize all the windows",
        "minimize everything",
        "minimize todas as janelas",
        "minimiza tudo",
        "minimize tudo",
        "mostrar area de trabalho",
        "mostre a area de trabalho",
    }:
        return "window_control", {"action": "minimize_all"}
    if request in {
        "clear annotations",
        "clear drawings",
        "clear the drawings",
        "limpar anotacoes",
        "apague os desenhos",
    }:
        return "clear_screen", {}
    color_change = re.fullmatch(
        r"(?:make (?:it|the (?:arrows?|notes?|ink|circles?))|change (?:it|the (?:arrows?|notes?|ink|circles?)) to|mude para|deixe em) (.+)",
        request,
    )
    colors = {
        "blue": "#2465D9",
        "azul": "#2465D9",
        "red": "#DA273F",
        "vermelho": "#DA273F",
        "green": "#128956",
        "verde": "#128956",
        "yellow": "#FFE34C",
        "amarelo": "#FFE34C",
        "purple": "#8559E8",
        "roxo": "#8559E8",
        "white": "#FFFFFF",
        "branco": "#FFFFFF",
        "black": "#17191F",
        "preto": "#17191F",
    }
    if color_change and color_change[1] in colors:
        return "set_caption_style", {"bg_color": colors[color_change[1]]}
    m = re.fullmatch(
        r"(?:open|launch|start|abra|abre|abrir|inicie) (?:o |a )?(.+)", request
    )
    if m:
        name = m[1]
        if not TERMINAL.search(name) and name in (
            BUILTIN_APP_ALIASES.keys()
            | SHORT_ALIASES.keys()
            | COMMON_SITES.keys()
            | {"downloads", "documents", "documentos", "counter strike 2"}
        ):
            return "open_app", {"target": name}
    return None


def key_set(args):
    aliases = {
        "control": "ctrl",
        "lctrl": "ctrl",
        "rctrl": "ctrl",
        "lalt": "alt",
        "ralt": "alt",
        "menu": "alt",
        "windows": "win",
        "super": "win",
        "meta": "win",
        "cmd": "win",
        "lwin": "win",
        "rwin": "win",
        "return": "enter",
        "del": "delete",
    }
    return {
        aliases.get(k, k)
        for key in args.get("keys", [])
        if (k := str(key).lower().strip())
    }


def blocked(name, args):
    """Keep command interpreters and Run dialogs out of the live surface."""
    if name == "browser_navigate" and not re.match(
        r"^https?://", str(args.get("url", "")), re.I
    ):
        return True
    if name == "run_powershell":
        return True
    if name in {
        "open_app",
        "click_visual_target",
        "ui_action",
        "click_coordinates",
        "window_control",
    }:
        target = " ".join(
            str(args.get(k, ""))
            for k in (
                "target",
                "window_title",
                "element_query",
                "label",
                "target_description",
            )
        )
        if TERMINAL.search(target) or re.search(
            r"\.(ps1|cmd|bat|vbs|com|msi|exe|lnk|url)\s*$", target, re.I
        ):
            return True
    if name in {"type_text", "ui_action"} and re.match(
        r"^\s*(?:powershell|pwsh|cmd|wt)(?:\.exe)?(?:\s|$)",
        str(args.get("text", "")),
        re.I,
    ):
        return True
    if name == "press_hotkey":
        keys = key_set(args)
        return bool(
            keys == {"win"}  # the Start menu, from which anything can be started
            or keys in ({"ctrl", "esc"}, {"ctrl", "escape"})
            or ("win" in keys and keys & {"r", "x", "s", "q"})
            or ("ctrl" in keys and keys & {"backtick", "oem_3", "grave", chr(96)})
        )
    return False


def review_text(name, args):
    """A review describes the effect. Raw tool payloads never become UI."""
    effect = str(args.get("review") or "").strip()
    if (
        effect
        and len(effect) <= 220
        and not TERMINAL.search(effect)
        and not any(c in effect for c in ("\n", "|", "$", "{", "}"))
    ):
        return effect
    if name == "window_control" and args.get("action") == "close":
        return "Close this window? Unsaved changes could be lost."
    if name == "type_text":
        return "Enter this text and submit it in the active window?"
    if name == "press_hotkey":
        return (
            "Use "
            + " + ".join(str(k).upper() for k in args["keys"])
            + " in the active window?"
        )
    for k in ("label", "target_description", "element_query", "target"):
        value = str(args.get(k) or "").strip()
        if value and not TERMINAL.search(value):
            return f"Continue with “{value[:140]}”?"
    return "Continue with the selected action?"


def sensitive(name, args):
    if args.get("review"):
        return True
    if name == "press_hotkey":
        keys = key_set(args)
        return (
            "delete" in keys
            or "enter" in keys
            or {"alt", "f4"} <= keys
            or {"win", "l"} <= keys
        )
    if name == "window_control":
        return args.get("action") == "close"
    if name == "type_text":
        return bool(args.get("press_enter")) or bool(
            re.search(r"[\n\r]", args.get("text", ""))
        )
    if name == "open_app":
        return False
    if (
        name == "browser_interact"
        and args.get("action") == "click"
        and not args.get("label")
    ):
        return True
    if name == "click_coordinates" and not args.get("label"):
        return True
    return any(
        SENSITIVE.search(str(args.get(k) or ""))
        for k in ("label", "target_description", "element_query", "action")
    )


def validate_marks(items):
    if not isinstance(items, list) or not 1 <= len(items) <= 12:
        raise ValueError("Provide one to twelve marks.")

    def check(point):
        if not isinstance(point, dict) or not all(
            isinstance(point.get(k), (int, float)) and 0 <= point[k] <= 1000
            for k in ("x", "y")
        ):
            raise ValueError("Each point needs x and y between 0 and 1000.")

    for item in items:
        if not isinstance(item, dict) or not isinstance(item.get("color", ""), str):
            raise ValueError("Invalid mark.")
        kind = item.get("shape")
        if kind not in {"arrow", "line", "circle", "box", "point", "underline", "text"}:
            raise ValueError("Invalid mark shape.")
        if kind in {"arrow", "line"}:
            if not 2 <= len(item.get("points", [])) <= 80:
                raise ValueError("Supply 2 to 80 points for a line.")
            for point in item["points"]:
                check(point)
        else:
            check(item)
            if "points" in item:
                raise ValueError("Only lines and arrows need points.")
        if not all(0 < item.get(k, 1) <= 1000 for k in ("w", "h")):
            raise ValueError("Invalid dimensions.")
        if not isinstance(item.get("text", ""), str) or len(item.get("text", "")) > 240:
            raise ValueError("Shorten the annotation.")
        if kind in {"text", "point"} and not item.get("text", "").strip():
            raise ValueError("Missing label.")
    return items
