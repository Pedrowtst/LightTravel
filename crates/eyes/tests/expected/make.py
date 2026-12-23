# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Writes down what the Python version answers, so that the Rust one can be compared with it.

    uv run python crates/eyes/tests/expected/make.py        on any system, with "src" on PYTHONPATH

It also makes src/letters.txt, with which norm() takes the accents off letters.
"""

import asyncio
import ctypes
import itertools
import json
import random
import re
import sys
from dataclasses import astuple
from pathlib import Path
from unittest.mock import MagicMock

import numpy as np
from PIL import Image

if sys.platform != "win32":  # nothing in here asks Windows, but the files want to find it
    for name in ("WinDLL", "OleDLL", "WINFUNCTYPE", "windll"):
        setattr(ctypes, name, MagicMock())
    ctypes.HRESULT, sys.modules["winreg"] = ctypes.c_long, MagicMock()

from lightsuit.app_launcher import _norm  # noqa: E402
from lightsuit.credit import LINE  # noqa: E402
from lightsuit.judge import Map  # noqa: E402
from lightsuit.screen import Shot  # noqa: E402
from lightsuit.uia import meant  # noqa: E402
from lightsuit.vision import FrameLabels, Label, find, named_marks, phrases  # noqa: E402

HERE = Path(__file__).parent


def write(path: Path, text: str) -> None:
    path.write_text(text, encoding="utf-8", newline="\n")
    print(path.name, len(text.encode()) // 1000, "kB")


def write_cases(name: str, data: dict) -> None:
    text = json.dumps(data, ensure_ascii=False, separators=(",", ":"))
    write(HERE / name, re.sub(r'(?<=[\[,])(?=\{")', "\n", text) + "\n")  # one case in a line, so that changes can be read


# --- letters ----------------------------------------------------------------------------------


def letters() -> str:
    """What norm() leaves of a character, a tab, and all characters of which it leaves that, as numbers.

    Accents leave nothing. Whatever is not in the table parts two words.
    """
    left: dict[str, list[list[int]]] = {}
    for code in itertools.chain(range(0x80, 0xD800), range(0xE000, 0x110000)):
        plain = _norm(f"a{chr(code)}b")[1:-1]
        ranges = left.setdefault(plain, [])
        if ranges and ranges[-1][1] == code - 1:
            ranges[-1][1] = code
        else:
            ranges.append([code, code])
    del left[" "]
    lines = [LINE]
    for plain, ranges in sorted(left.items()):
        lines.append(plain + "\t" + " ".join(f"{a:x}" if a == b else f"{a:x}-{b:x}" for a, b in ranges))
    return "\n".join(lines) + "\n"


# --- words ------------------------------------------------------------------------------------

NAMES = """Opções avançadas|Save as…|SAVE AS|save   as|  Speichern unter  |Straße|STRASSE|Ünïcödé|½ Tasse|℃|①②③|ﬁnd|𝐁𝐨𝐥𝐝|e\u0301te\u0301
été|İstanbul|ısı|ŉ|Ǆ|ΟΔΟΣ|οδος|Привет|こんにちは|ﾊﾝｶｸ|10 kg|10㎏|x²|№ 5|a\u00a0b|a\u200bb|a\x1cb|---|📎 Clip|Ａｂｃ１２３|ẞ|ß|µ|K|ſ""".replace("\n", "|").split("|")


def words_by_chance(pick: random.Random) -> str:
    """Words from all over the world, with something in between that is no word."""
    def one() -> str:
        kind = pick.randrange(8)
        if kind < 3:
            return pick.choice("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789")
        if kind < 5:
            return chr(pick.randrange(0xA1, 0x250))
        if kind == 5:
            return pick.choice(" .,-_…\u00a0\u2009\t")
        while (code := pick.choice([pick.randrange(0x250, 0x3400), pick.randrange(0xF900, 0x1F200)])) in range(0xD800, 0xE000):
            pass
        return chr(code)

    return "".join(one() for _ in range(pick.randrange(1, 14)))


def row_by_chance(pick: random.Random, texts: list[str]) -> list[Label]:
    x, row = pick.uniform(5, 200), []
    for _ in range(pick.randrange(1, 7)):
        w, h = pick.uniform(8, 90), pick.uniform(10, 30)
        row.append(Label(pick.choice(texts), x + w / 2, pick.uniform(100, 104), w, h))
        x += w + pick.choice([3, 8, 15, 40, 90])
    pick.shuffle(row)
    return row


def reading(pick: random.Random) -> list[dict]:
    """Which words belong together, where a text stands in them, and which labels a target means."""
    texts, out = ["Points:", "3", "Play", "again", "PLAY", "Straße", "Opções", "avançadas", "ıI", "a-b", "Save"], []
    for _ in range(40):
        rows = [row_by_chance(pick, texts) for _ in range(pick.randrange(1, 4))]
        wide, high = pick.choice([(1000, 500), (1920, 1080), (333, 777)])
        items = phrases(rows, Shot(b"", wide, high))
        asked = ["play again", "strasse", "Points:3", "in", "OPÇÕES  avançadas", "ii", "", "a"]
        out.append(dict(
            rows=[[astuple(k) for k in row] for row in rows], size=[wide, high], items=[astuple(i) for i in items],
            parts=[[text, [[astuple(p) for p in i.parts(text)] for i in items]] for text in pick.sample(asked, 3)],
            found=[[target, [astuple(k) for k in find(rows, target)]] for target in pick.sample([*asked, "opcoes avancadas", "Play", "save"], 4)],
        ))  # fmt: skip
    return out


def meanings(pick: random.Random) -> list[dict]:
    names, out = ["Mail – Inbox", "inbox", "Calendar", "Straße", "New Tab", "", "in", "ΟΔΟΣ"], []
    for title in (" Inbox ", "MAIL", "tab", "nothing", "", "  ", "straße", "STRASSE", "οδος", "\x1cin\x1c", "n"):
        some = pick.sample(names, 5)
        out.append(dict(title=title, names=some, means=meant(title, some)))
    return out


ASKED = """Circle both Save and Export in red.|Circule Save e Export em vermelho.|Where are Save and Export?|Onde estão Save e Export?
Sublinhe Salvar|do not click anything|circle|circle in red|circle the button|please UNDERLINE the Save button|por favor circule os dois botão Salvar, e o botão Fechar!
write "Hello" on the screen|put 'a' on screen!|escreva “Olá, mundo” na tela.|coloque "x" na  tela|write "a" on screen "b" on screen|write "" on screen
Write “it’s” on the screen?|where is the Start menu ?|onde esta a pasta|ONDE ESTÁ o botão OK|onde fica "Abrir"?|circle a, b,c , and d and  e e f|circle a and and b
circle a,,b|circle ,a|circle one, two, three, four, five, six, seven, eight, nine, ten, eleven, twelve|circle 1,2,3,4,5,6,7,8,9,10,11,12,13
circle a name that is so long that nobody would ever write it on a button at all|circle Save as in blue|circle Save em vermelho?|circle Save in redder|circle Save\nin red
circle Sa\nve|where is a|circle and and e|circle  Save  and  Export  in  red|underline 'Save' and "Export"|circle the the button|circle button button|circle the red button in red""".replace("\n", "|").split("|")


class Frame:
    """What snap() wants to know of a picture."""

    def __init__(self, width: int, height: int) -> None:
        self.width, self.height = width, height


class Read(FrameLabels):
    """Labels that somebody has read already."""

    def __init__(self, rows: list[list[Label]], width: int, height: int) -> None:
        super().__init__()
        self.frame, self._rows = Frame(width, height), rows

    async def rows(self) -> list[list[Label]]:
        return self._rows


def snaps() -> list[dict]:
    rows = [[Label("Save", 80, 50, 40, 20), Label("Export", 500.5, 50, 4, 3)], [Label("Save", 80, 90, 40, 20), Label("Help", 900, 90, 990, 700)]]
    marks = [
        dict(shape="circle", target="Export"), dict(shape="underline", target="help"), dict(shape="circle", target="Save", x=1, y=2),
        dict(shape="circle", target="Print", x=250, y=500.5, text="here"), dict(shape="circle", target="Print"), dict(shape="arrow", target="Print"),
        dict(shape="line", target="Save"), dict(shape="text", x=5, y=5, text="no target"), dict(shape="box", y=5),
    ]  # fmt: skip
    asked = [[m] for m in marks] + [marks[:2], marks[5:8], [marks[0], marks[4]], []]
    return [
        dict(rows=[[astuple(k) for k in row] for row in rows], size=[1280, 720], items=items, all=every,
             marks=asyncio.run(Read(rows, 1280, 720).snap(items, every)))
        for items in asked for every in (False, True)
    ]  # fmt: skip


def texts() -> dict:
    pick = random.Random(7)
    names = [*NAMES, *(words_by_chance(pick) for _ in range(200))]
    return dict(
        names=[dict(name=name, norm=_norm(name)) for name in names], meanings=meanings(pick), reading=reading(pick),
        asked=[dict(text=text, marks=named_marks(text)) for text in ASKED], snaps=snaps(),
    )  # fmt: skip


# --- pictures ---------------------------------------------------------------------------------


def noise(wide: int, high: int) -> np.ndarray:
    """The worst picture there is: every byte is another one. The test in Rust makes the same."""
    every = np.arange(wide * high * 4, dtype=np.uint64)
    return ((every * 2_654_435_761 % 2**32) >> 24).astype(np.uint8).reshape(high, wide, 4)


def digest(picture: Image.Image) -> list[int]:
    """Its size, and one number for all of its pixels."""
    pixels = np.asarray(picture.convert("RGB")).astype(np.uint64).flatten()
    return [*picture.size, int((pixels * np.arange(1, pixels.size + 1, dtype=np.uint64)).sum() % 2**61)]


def pictures() -> dict:
    pick, out = random.Random(3), []
    sizes = [(1920, 1040), (1281, 720), (400, 300), (300, 400), (97, 1500), (1500, 97), (31, 7), (1, 1), (640, 2)]
    sizes += [(pick.randrange(1, 900), pick.randrange(1, 900)) for _ in range(12)]
    for wide, high in sizes:
        pixels = noise(wide, high)
        shot = Shot(pixels.tobytes(), wide, high)
        to = [(pick.randrange(1, 700), pick.randrange(1, 700)) for _ in range(3)] + [(wide, max(high // 3, 1))]
        out.append(dict(
            size=[wide, high],
            small=[[most, digest(shot.image(most))] for most in (1280, 312, 50)],
            square=[[side, digest(shot.in_square(side))] for side in (1000, 200)],
            row=digest(Shot.side_by_side([pixels, pixels[:, ::-1], pixels], 120, 8)),
            soft=[digest(Image.fromarray(pixels[..., 2::-1]).resize(size, Image.Resampling.BILINEAR)) for size in to],
            average=[digest(Image.fromarray(pixels[..., 2::-1]).resize(size, Image.Resampling.BOX)) for size in to],
            reduced=[[longest, digest(Map(pixels).small(longest))] for longest in (256, 512, 100)],
        ))  # fmt: skip
    return dict(pictures=out)


if __name__ == "__main__":
    write(HERE.parents[1] / "src" / "letters.txt", letters())
    write_cases("words.json", texts())
    write_cases("pictures.json", pictures())
