# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Asks Python what the tests in Rust expect: PYTHONPATH=src python crates/app/tests/expected/make.py

toml.json: what tomllib makes of a text, with numbers and dates as they are written, and a ' before every string.
With two more words, how many texts by chance and a file, it makes more of them for a larger comparison.
connect.json: what connect.py makes of the settings of an app, when the program that the app has to start is called EXE.
"""

import json
import random
import re
import sys
import tempfile
import tomllib
import tomllib._parser as parser
from pathlib import Path

from lightsuit import connect

HERE = Path(__file__).parent
TEXTS = r'''
~a = 1
~# only a comment
~a = 1 # a comment
~a = 1 b = 2
~a = "x" # "y"
~a.b.c = 1
a.b.d = 2
~a.b = 1
a.b.c = 2
~a = 1
a = 2
~"a" = 1
a = 2
~a = {}
[a]
~a = {b = 1}
a.c = 2
~a = {b = 1, b = 2}
~a = {b.c = 1, b.d = 2}
~a = {b = {c = 1}, b.d = 2}
~a = {b = [1], b.d = 2}
~a = { b = 1, }
~a = { b = 1
}
~[a]
b = 1
[a]
c = 2
~[a.b]
[a]
c = 1
~[a]
b.c = 1
[a.b]
d = 2
~[a]
b.c = 1
[a.b.d]
e = 2
~[a]
b.c = 1
b.d = 2
~[a.b.c]
z = 1
[a]
b.c.t = 2
~[[a]]
b = 1
[[a]]
b = 2
[a.c]
d = 3
[[a]]
[a.c]
d = 4
~[[a.b]]
[a]
c = 1
[[a.b]]
~[a]
[[a]]
~[[a]]
[a]
~a = []
[[a]]
~a = [1]
[a.b]
~a = 1
[a.b]
~a = 1
[[a]]
~[[a]]
b = [1]
[[a]]
b = [2]
[a.b]
~[a]
[a.b]
[a]
~[ a . "b.c" . 'd' ]
e = 1
~[a]]
~[[a]
~[a
]
~[]
~[a.]
~[.a]
~a =
~= 1
~a 1
~a b = 1
~a = 1, 2
~a. b .c = 1
~a = "one\ttwo\\ \"three\" \u00e9\U0001F600"
~a = "\x41"
~a = "\u12"
~a = "\ud800"
~a = "\UFFFFFFFF"
~a = "not closed
~a = 'C:\Users\me'
~a = 'it''s'
~a = ''
~a = ""
~a = """"""
~a = """x""""
~a = """x"""""
~a = """x""""""
~a = """
one
two"""
~a = """one \
      two \

  three"""
~a = """one \   x"""
~a = """one \   
  two"""
~a = """no end
~a = """\"""
~a = \'\'\'
C:\one
it's\'\'\'
~a = \'\'\'x\'\'\'\'
~a = \'\'\'x\'\'\'\'\'
~a = \'\'\'x\'\'\'\'\'\'
~"" = 1
~"""a""" = 1
~\'\'\'a\'\'\' = 1
~a-b_c1 = 1
~é = 1
~"é" = 1
~1 = 2
~1.2 = 3
~a = [1, 2, 3]
~a = [1, 2, 3,]
~a = [,]
~a = [1,, 2]
~a = [1 2]
~a = [ # one
  1, # two
  "two", # three

  [3.5, {b = 'four'}] # four
]
~a = [1
~a = [[], [[]], {}]
~a = [{b = 1}, {b = 2}]
~a = true
~a = false
~a = True
~a = trueish
~a = tru
~a = inf
b = -inf
c = +inf
d = nan
e = +nan
f = -nan
~a = infinity
~a = Inf
~a = 0
b = +0
c = -0
~a = 01
~a = 1_000
b = 1__0
~a = _1
~a = 1_
~a = 1_000_000.000_001e1_0
~a = 1.
~a = .5
~a = 1.5
b = -1.5
c = +1.5e-7
d = 1E6
e = 1e+06
~a = 1e
~a = 1.e5
~a = 1.5.6
~a = 0xDEAD_beef
b = 0o755
c = 0b1101
~a = 0x
~a = 0xg
~a = -0x1
~a = 0b12
~a = 0o8
~a = --1
~a = + 1
~a = 1979-05-27T07:32:00Z
b = 1979-05-27T00:32:00-07:00
c = 1979-05-27T00:32:00.999999-07:00
d = 1979-05-27 07:32:00z
e = 1979-05-27t07:32:00
f = 1979-05-27
g = 07:32:00
h = 00:32:00.9999999999
~a = 1979-05-27 # a day
~a = 1979-02-29
~a = 1980-02-29
~a = 1900-02-29
~a = 2000-02-29
~a = 1979-13-01
~a = 1979-00-01
~a = 1979-01-00
~a = 1979-04-31
~a = 0000-01-01
~a = 0001-01-01
~a = 1979-5-27
~a = 1979-05-27T
~a = 1979-05-27T07:32
~a = 1979-05-27 07:32
~a = 1979-05-27T24:00:00
~a = 1979-05-27T07:60:00
~a = 1979-05-27T07:32:60
~a = 1979-05-27T07:32:00.
~a = 1979-05-27T07:32:00+7:00
~a = 1979-05-27T07:32:00+24:00
~a = 1979-05-27T07:32:00+23:59
~a = 1979-05-27T07:32:00+23:5
~a = 07:32
~a = 07:32:00Z
~a = 24:00:00
~a = "tab	inside"
~a = 'tab	inside'
~a = "\e"
~a = "\/"
~a = "\
b"
~a = nothing
~[mcp_servers.docs]   # keep me
command = 'C:\docs.exe'

[mcp_servers.docs.env]
KEY = "[not a header]"

[projects.'c:\work']
trust_level = "trusted"
~model = "gpt-x"
notify = ["python", 'C:\n.py']
[mcp_servers]
docs = { command = 'x', args = ["a", 'b'] }
[mcp_servers.other]
command = "y"
~[mcp_servers]
docs = { command = 'x' }
[mcp_servers.docs]
command = "y"
~[tui]
notifications = true
[tui.theme]
name = "dark" # my favourite
[[hooks]]
run = """
echo "one"
echo 'two'
"""
[[hooks]]
run = \'\'\'echo \'\'\'
[hooks.when]
at = 07:30:00
'''
WHOLE = [
    "", "\n", "\r\n", "a = 1\r\nb = 2\r\n", "a = 1\rb = 2", "\ufeffa = 1", "a = \"\"\"x\r\ny\"\"\"", "a = \"x\r\ny\"",
    "a = \"\x00\"", "# \x01", "# tab\tinside", "# \x7f", "a = '\x1f'", "a = '''\x0b'''", "a = \"\"\"\x7f\"\"\"", "\ta = 1\t",
    "\u00a0a = 1", "a = 1\u00a0", "a = 1 \x0c", "\x00", "a = \"\"\"\\ ", "a = \"\"\"\\\n", "a = \"\\", "a = \"\\u", "a", "a ", "a.",
    "'", "\"", "[", "[[", "[a", "[[a]", "a = {", "a = {b", "a = {b=1", "a = [", "a = [#", "a = [1,#x\n]", "a = 1979-05-27T07:32:00+",
]  # fmt: skip


class Word(str):
    """A number, a date, true or false, as it is written."""


def as_written(convert):
    def written(match, *rest):
        convert(match, *rest)  # which refuses what is none
        return Word(match.group())

    return written


def told(value):
    if isinstance(value, dict):
        return {name: told(part) for name, part in value.items()}
    if isinstance(value, list):
        return [told(part) for part in value]
    if isinstance(value, bool):
        return str(value).lower()
    return str(value) if isinstance(value, Word) else "'" + value


def ask(text: str):
    try:
        return told(tomllib.loads(text, parse_float=Word))
    except ValueError:
        return None


def by_chance(rng: random.Random, texts: list[str]) -> str:
    """One or two of them under names of their own, with a few changes of the kind that people make."""
    text = "\n".join(re.sub(r"\ba\b", rng.choice("abc"), t) for t in rng.sample(texts, rng.choice([1, 1, 2])))
    for _ in range(rng.choice([0, 1, 1, 2])):
        at = rng.randrange(len(text) + 1)
        end = min(len(text), at + rng.choice([0, 0, 1, 1, 2, 5]))
        new = rng.choice(["", "", *"\n\"'[]{}=.,#\\ _-+:019aeTZ\t", '"""', "'''", "[a]", "a = "])
        text = text[:at] + new + text[end:]
    return text


def toml(many: int, out: Path) -> None:
    for name in ("match_to_datetime", "match_to_localtime", "match_to_number"):
        setattr(parser, name, as_written(getattr(parser, name)))
    texts = [t.replace("\\'\\'\\'", "'''").removesuffix("\n") for t in TEXTS.strip("\n").split("~")[1:]] + WHOLE
    rng = random.Random(1)
    good = [text for text in texts if ask(text)]
    pairs = [(text, ask(text)) for text in [*texts, *(by_chance(rng, good) for _ in range(many))]]
    lines = ",\n".join(json.dumps(pair, ensure_ascii=False) for pair in pairs)
    out.write_text(f"[\n{lines}\n]\n", encoding="utf-8", newline="\n")
    print(f"{len(pairs)} texts, {sum(told is not None for _, told in pairs)} of them are TOML")


CODEX = """# my own notes
model = "gpt-x"

[mcp_servers.docs]   # keep me
command = 'C:\\docs.exe'

[mcp_servers.docs.env]
KEY = "[not a header]"

[projects.'c:\\work']
trust_level = "trusted"
"""
OLD = "[mcp_servers.lightsuit]\ncommand = 'old.exe'\n\n[mcp_servers.lightsuit.tools.act]\napproval_mode = \"approve\"\n\n"
OURS = '[mcp_servers.lightsuit]\ncommand = "EXE"\n'
SETTINGS = {
    ("chatgpt", "x.toml", "mcp_servers", False): [
        None, "", " \n\n", CODEX, CODEX.replace("\n", "\r\n"), CODEX.replace("[projects", OLD + "[projects"), CODEX + "\n" + OLD,
        OLD + CODEX, OLD, OURS, OURS + "\n# about docs\n[mcp_servers.docs]\ncommand = 'x'\n", "\ufeff" + CODEX, 'model = "x"',
        "mcp_servers = { docs = { command = 'x' } }\n", "mcp_servers = { lightsuit = { command = 'x' } }\n", "mcp_servers = 3\n",
        "[mcp_servers]\nlightsuit = { command = 'EXE' }\n", "[mcp_servers]\nlightsuit.command = 'x'\n", "[mcp_servers]\n",
        "[mcp_servers]\nlightsuit = 5\n", "[mcp_servers]\ndocs = { command = 'x' }\n", "[[mcp_servers]]\na = 1\n",
        ' [ mcp_servers . "lightsuit" ] # ours\n\tcommand = "x"\n  [other]\na = 1\n', "['mcp_servers'.lightsuit]\ncommand = 'x'\n",
        "[mcp_servers.'lightsuit'.env]\nA = '1'\n[mcp_servers.lightsuit2]\ncommand = 'y'\n", "[mcp_servers.\"light\\u0073uit\"]\ncommand = 'x'\n",
        'text = """\n[mcp_servers.lightsuit]\nnot a header\n"""\n', 'text = """\n[mcp_servers.lightsuit]\n"""\n[a]\nb = 1\n',
        "[mcp_servers.lightsuit]\nargs = [\n  'a',\n]\ncommand = 'x'\n[a]\n", "[mcp_servers.lightsuit]\nargs = [\n[1],\n]\n[a]\n",
        "[mcp_servers.lightsuit.a]\nb = 1\n[a]\nwhen = 1979-05-27\nmuch = 1_000.5e3\n", "not toml at all", "a = 1\na = 2\n",
        "é = 1\n", '"é" = "ü"\n', "[a]\nb = 1 # no line end",
    ],
    ("cursor", "x.json", "mcpServers", True): [
        None, "", " ", "{}", "[]", "null", "{", '{"mcpServers": null}', '{"mcpServers": []}', '{"mcpServers": {  // a comment\n}}',
        '{"mcpServers": {"lightsuit": {"command": "old"}, "b": {"command": "x"}}, "a": 1}', '{"mcpServers": {"lightsuit": 5}}',
        '{"mcpServers": {"lightsuit": {"command": "EXE", "more": [1, {}, [], [[]], {"a": null}]}}}', '\ufeff{"a": "\\u00e9\\n\\/ \\u0007"}',
        '{"a": true, "b": [1, 2.5, -3], "mcpServers": {"x": {"env": {"A": "é"}}}, "c": {"d": {}}}', '{"mcpServers": {}, "mcpServers": {"x": {}}}',
    ],
    ("vscode", "x.json", "servers", True): [None, '{\n\t"servers": {},\n\t"inputs": []\n}'],
    ("claude", "x.json", "mcpServers", False): [None, '{"preferences": {"b": [1, null]}, "mcpServers": {"other": {"command": "x"}}}'],
}  # fmt: skip


def settings(out: Path) -> None:
    connect.command = lambda: "EXE"
    told = []
    with tempfile.TemporaryDirectory() as folder:
        for (key, name, under, typed), texts in SETTINGS.items():
            file = Path(folder, name)
            for text in texts:
                app, found = connect.App(key, "The App", file, under, typed), []
                for change in (None, app.connect, app.connect, app.disconnect):
                    if change is None:
                        file.unlink(missing_ok=True) if text is None else file.write_bytes(text.encode())
                    why = ""
                    try:
                        change and change()
                    except connect.Trouble as trouble:
                        why = str(trouble)
                    found.append([app.connected, why, file.read_bytes().decode() if file.exists() else None])
                told.append([key, *found])
    lines = ",\n".join(json.dumps(case, ensure_ascii=False) for case in told)
    out.write_text(f"[\n{lines}\n]\n", encoding="utf-8", newline="\n")
    print(len(told), "settings,", sum(bool(case[2][1]) for case in told), "of them stay as they are")


if __name__ == "__main__":
    if len(sys.argv) > 1:
        toml(int(sys.argv[1]), Path(sys.argv[2]))
    else:
        settings(HERE / "connect.json")  # before toml(), which changes how Python reads
        toml(160, HERE / "toml.json")
