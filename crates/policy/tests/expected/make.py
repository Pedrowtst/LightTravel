# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Writes down what the Python version refuses and asks about, so that the Rust one can be compared with it.

    python crates/policy/tests/expected/make.py [how many calls made by chance] [seed]

It also writes the tables in ../../src/letters.rs. Beside a sign that is no letter, a word such as cmd stands by itself.
"""

import json
import random
import sys
import textwrap
import types
from collections.abc import Callable, Iterable, Iterator
from pathlib import Path

sys.modules.setdefault("winreg", types.ModuleType("winreg"))  # only Windows has it, and nothing here needs it

from lightsuit import credit  # noqa: E402
from lightsuit import interaction as policy  # noqa: E402
from lightsuit.app_launcher import BUILTIN_APP_ALIASES, COMMON_SITES, SHORT_ALIASES, _norm  # noqa: E402

HERE = Path(__file__).parent
WORDS = (  # those that count, and some that nearly do
    *("send", "submit", "publish", "post", "share", "invite", "pay", "order now", "order", "purchase", "buy", "transfer", "checkout"),
    *("delete", "remove permanently", "remove", "empty bin", "empty the trash", "empty the", "erase", "format drive", "grant access"),
    *("enviar", "mandar", "publicar", "compartilhar", "convidar", "pagar", "comprar", "transferir", "finalizar pedido", "excluir"),
    *("apagar", "esvaziar", "deletar", "conceder acesso", "conceder", "resend", "payment", "save", "close", "Enviar mensagem"),
    *("powershell", "power  shell", "power\nshell", "pwsh", "cmd", "wt", "windows terminal", "windowsterminal", "terminal"),
    *("command prompt", "command  prompt", "prompt de comando", "conhost", "wsl", "git bash", "bash", "cscript", "wscript", "mshta"),
    *("rundll32", "cmd.exe", "wt.exe", "pwsh.exe", "a.ps1", "a.cmd", "a.bat", ".vbs", "x.com", "x.msi", "x.exe", "x.lnk", "x.url", "x.txt"),
    *("https://a.b", "http://a.b", "file:///c", "ftp://a", "javascript:x", "click", "$5", "{a}", "a|b", "notes", "word " * 45),
)  # fmt: skip
BETWEEN = " ", " ", " ", "  ", "", "", "-", ".", "_", "1", "\n", "\t", "\u00a0", "\x1c", "'", '"', "/", "é", "を", "ß", "\u0345", "\u0903", "Ⓐ"
KEYS = (
    "ctrl", "Control", "lctrl", "shift", "alt", "menu", "ralt", "win", "Windows", "cmd", " super ", "rwin", "enter", "Return", "del", "delete",
    "esc", "escape", "r", "x", "s", "q", "l", "f4", "tab", "`", "grave", "oem_3", "backtick", "", " ", "a", "\u212a", "İ",
)  # fmt: skip
TOOLS = (
    "open_app", "click_visual_target", "ui_action", "click_coordinates", "window_control", "browser_navigate", "browser_interact",
    "type_text", "press_hotkey", "press_hotkey", "run_powershell", "scroll_screen",
)  # fmt: skip
FIELDS = "target", "window_title", "element_query", "label", "target_description", "text", "url", "action", "review", "press_enter"
STRANGE = (
    None, True, False, 0, 1, 2.5, [], {}, ["cmd"], ["a", "x.exe"], [None, "it's a wt"], {"send": 'a "b"'}, ["\n"], [["pay"]],
    ["\\ \t \x7f \xa0 \u200b \u3000 \U000e0001 e\u0301 \u0301 を ' \""], ["'"], ["\""],
)  # fmt: skip
ASKS = "open", "launch", "start", "abra", "abre", "abrir", "inicie", "open the", "abra o", "abra a", "close", "make", "change", "mude para"
COLORS = "blue", "azul", "red", "vermelho", "green", "verde", "yellow", "amarelo", "purple", "roxo", "white", "branco", "black", "preto", "pink"


def letter(sign: str) -> bool:
    return sign == "_" or sign.isalnum()  # \w


def table(name: str, holds: Callable[[str], bool]) -> str:
    """How many signs come one after the other, first those that are not in it, then those that are, and so on."""
    steps, inside, begun = [], False, 0
    for n in range(sys.maxunicode + 2):
        if (n <= sys.maxunicode and holds(chr(n))) != inside:
            steps.append(n - begun)
            inside, begun = not inside, n
    lines = "\n".join(textwrap.wrap(", ".join(map(str, steps)) + ",", 116, initial_indent="    ", subsequent_indent="    "))
    return f"#[rustfmt::skip]\npub static {name}: [u32; {len(steps)}] = places([\n{lines}\n]);\n"


def tables() -> str:
    return (
        f"// {credit.LINE}\n"
        "//! Written by tests/expected/make.py. Rust and Python do not know the same signs, and each version of Rust knows others.\n"
        "//! But what is refused must not depend on that. So this is what Python says of each.\n\n"
        "use crate::words::places;\n\n"
        f"/// \\w in Python.\n{table('LETTERS', letter)}\n/// What repr() shows as it is.\n{table('SEEN', str.isprintable)}"
    )


def text(some: random.Random) -> str:
    said = "".join(some.choice(WORDS) + some.choice(BETWEEN) for _ in range(some.choice((1, 1, 1, 2, 3))))
    said = some.choice(("", "", " ", "\n", "を", "a", "_")) + some.choice((str, str, str.upper, str.title, str.strip))(said)
    if some.random() < 0.1:
        said = said.translate({ord(a): b for a, b in zip("skiI", some.choice(("ſ\u212aıİ", "ßkíi")))})
    return said


def call(some: random.Random) -> list:
    tool = some.choice(TOOLS)
    args = {field: text(some) if some.random() < 0.93 else some.choice(STRANGE) for field in some.sample(FIELDS, some.choice((1, 1, 2, 3)))}
    if tool in ("window_control", "browser_interact") and some.random() < 0.7:
        args["action"] = some.choice(("close", "click", "maximize", "type"))
    if tool == "press_hotkey":
        args["keys"] = some.choices(KEYS, k=some.choice((1, 2, 2, 3))) if some.random() < 0.95 else some.choice(("win", 5, None, {"win": 1}))
    if some.random() < 0.8:
        args.pop("review", None)
    said = [tool, args]
    for ask in policy.blocked, policy.sensitive, policy.review_text:
        try:
            said.append(ask(tool, args))
        except TypeError:
            said.append(None)
    return said


def asked(some: random.Random) -> list:
    names = [*BUILTIN_APP_ALIASES, *SHORT_ALIASES, *COMMON_SITES, "downloads", "documentos", "a", "powershell", "what?", *COLORS]
    things = "", "it", "the arrows", "the note", "the ink", "it to", "the circles to", "arrows"
    words = [some.choice(("", "", "Please", "por favor,")), some.choice(ASKS), some.choice(things), some.choice(names), some.choice(("", ".", " por favor!"))]
    said = " ".join(word for word in words if word)
    if some.random() < 0.2:
        said = some.choice(("Mostrar área de trabalho", "minimize ALL the windows!", "Limpar anotações", "clear drawings", "show\ndesktop"))
    return [said, _norm(said), policy.local_request(said)]


def marks(some: random.Random) -> list:
    def number():
        return some.choice((0, 1, 500, 999.5, 1000, 1000.5, -1, True, None, "5"))

    def mark():
        kind = some.choice(("arrow", "line", "circle", "box", "point", "underline", "text", "star", None))
        one = {"shape": kind, "x": some.choice((5, 500, number())), "y": some.choice((5, number()))}
        if kind in ("arrow", "line") or some.random() < 0.1:
            one["points"] = [{"x": 1, "y": some.choice((1, 1, 1, number()))} for _ in range(some.choice((1, 2, 2, 3, 3, 3, 80, 81)))]
        for name in some.sample(("w", "h", "color", "text"), some.randrange(4)):
            one[name] = some.choice(("", " \n", "words", "w" * 240, "w" * 241, 7)) if name in ("color", "text") else some.choice((1, 65, 1000, 0, 1001))
        return one if some.random() < 0.97 else some.choice((None, [], "x"))

    items = [mark() for _ in range(some.choice((0, 1, 1, 1, 1, 2, 12, 13)))]
    try:
        policy.validate_marks(items)
        return [items, None]
    except ValueError as no:
        return [items, str(no)]


def lines(name: str, cases: Iterable) -> Iterator[str]:
    yield f'"{name}": [\n' + ",\n".join(json.dumps(one, ensure_ascii=False) for one in cases) + "\n]"


if __name__ == "__main__":
    count, seed = [int(n) for n in sys.argv[1:]] + [1200, 1][len(sys.argv) - 1 :]
    some, signs = random.Random(seed), range(sys.maxunicode + 1)
    (HERE.parents[1] / "src" / "letters.rs").write_text(tables(), encoding="utf-8", newline="\n")
    file = HERE / "policy.json"
    parts = [
        *(f'"{name}": {sum(n for n in signs if holds(chr(n)))}' for name, holds in (("letters", letter), ("seen", str.isprintable))),
        *lines("calls", (call(some) for _ in range(count))), *lines("requests", (asked(some) for _ in range(count // 20))),
        *lines("marks", (marks(some) for _ in range(count // 20))),
    ]  # fmt: skip
    file.write_text("{\n" + ",\n".join(parts) + "\n}\n", encoding="utf-8", newline="\n")
    print(file.name, file.stat().st_size // 1000, "kB")
