# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Writes down what the Python version of the voice assistant does, so that the Rust one can be compared with it.

    python crates/voice/tests/expected/make.py        with "src" on PYTHONPATH, on Windows or not

The tests in crates/voice/src get the same input and have to come to the same answers.
"""

import asyncio
import ctypes
import io
import json
import random
import sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path
from unittest.mock import MagicMock

import numpy as np
from PIL import Image

if sys.platform != "win32":  # nothing here needs what these do, only that they are there
    ctypes.WinDLL = ctypes.OleDLL = lambda *_, **__: MagicMock()
    ctypes.WINFUNCTYPE = lambda *_, **__: lambda *_, **__: MagicMock()
    ctypes.windll, ctypes.HRESULT = MagicMock(), ctypes.c_long
    sys.modules |= {name: MagicMock() for name in ("winreg", "sounddevice")}

from lightsuit.app_launcher import TERMINAL, _norm
from lightsuit.dialogue import INSTRUCTIONS, WITH_CONTROLLERS, Turn
from lightsuit.interaction import STOP_WORDS, local_request
from lightsuit.objects import HUES, SHAPES, locate_objects, object_request
from lightsuit.vision import named_marks

from cases import all_cases, grounded, heard, setups
from play import play
from stories import SETTINGS, STORIES

HERE = Path(__file__).parent


def write(name: str, data) -> None:
    text = json.dumps(data, ensure_ascii=False, separators=(",", ":"))
    text = text.replace('],["', '],\n["') + "\n"  # one case in a line, so that changes can be read
    (HERE / name).write_text(text, encoding="utf-8", newline="\n")
    print(name, len(text) // 1000, "kB")


# --- words ------------------------------------------------------------------------------------

NAMES = [
    "Configurações", "ÀÉÎÕÜ ñ", "straße", "ﬁle", "ｆｕｌｌ", "Ⅳ ① 10²", "\u212a", "İstanbul", "日本語 text", "naïve  café", "Ω≈ç√", "1ª 2º", "…",
    "don't", "C++", "a_b", "e\u0301", "đ ł œ æ", "ǆ", "\u0344x", "a\u20d7b", "Ångström", "½", "ﷺ", "", " \t\n", "Counter-Strike 2", "한국어 ok",
]  # fmt: skip
SENTENCES = [
    "Open CS2.", "Abra a calculadora por favor", "Minimize todas as janelas", "Open what?", "abre a calculadora e envie o resultado",
    "I opened CS2", "launch a", "open powershell", "please open the notepad", "Open notepad please", "por favor abra o Discord", "start x",
    "abrir a a", "open Área de Trabalho", "make it blue", "Make the arrows red", "change the notes to white", "change it to", "mude para verde",
    "deixe em Amarelo.", "make the ink pink", "make them blue", "clear drawings", "Limpar anotações", "Circle both Save and Export in red.",
    "Circule Save e Export em vermelho.", "Where are Save and Export?", "Onde estão Save e Export?", "Sublinhe Salvar", "do not click anything",
    'Write "Try this" on screen', "escreva “Olá, você” na tela.", "put 'a \"b\" c' on the screen!", 'Write "" on screen', 'Write "x"on screen',
    'write "x" on  screen', "circle the Save button, the Open button, and Export", "please underline o botão Salvar em vermelho!",
    "por favor circule os dois A e B", "circle A,B , C and  D e E", "circle Save and", "circle and Save", "circle ,", "where is the button",
    "where is a button?", "onde fica o botão", "Onde estas as Opções avançadas", "circle in red", "circle x in red in red", "circle x!!",
    "circle " + ", ".join("abcdefghijkl"), "circle " + ", ".join("abcdefghijklm"), "circle " + "x" * 48, "circle " + "x" * 49,
    "circle all the blue buttons", "circule todos os botões azuis", "circle all red squares", "click a blue button", "mark green circles",
    "outline the pink rectangles", "show me all yellow buttons", "where are the cyan circles?", "marque os quadrados vermelhos",
    "mostre todos os círculos roxos", "onde estão os retângulos rosas", "circule botões laranjas", "circle all the squares",
    "circle the all red squares", "circle red squares now", "circle brown squares", "circle red dots", "Stop!", "Never mind.", "deixa pra lá",
    "PARE", "stop it", "Circle\nSave", "  circle Save  ",
]  # fmt: skip
PIECES = [
    "circle", "Underline", "circule", "where is", "onde está", "please", "por favor", "both", "os dois", "Save", "Export", "o botão", "the",
    "OK button", "and", "e", "E", ",", "in red", "em vermelho", ".", "!", "?", "write", "“hi”", '"', "'a b'", "on the screen", "na tela", "open",
    "abra", "a", "o", "calculadora", "cs2", "YouTube", "make it", "change the notes to", "blue", "azul", "all", "botões", "azuis", "buttons",
    "powershell", "documents",
]  # fmt: skip


def sentences() -> list[str]:
    by_chance = random.Random(7)
    made = [
        "".join(piece + by_chance.choice([" "] * 6 + ["", "  "]) for piece in by_chance.choices(PIECES, k=by_chance.randint(1, 7)))
        for _ in range(400)
    ]
    return SENTENCES + made


def asked() -> list:
    return [
        [text, local_request(text), named_marks(text), object_request(text), _norm(text) in STOP_WORDS, bool(TERMINAL.search(text))]
        for text in sentences()
    ]


REQUESTS = [
    "Open CS2", "Minimize minhas janelas", "Mute this tab", "Show Export", "", "Open the game", "Quanto é oito vezes sete?", "Abra o jogo",
    "Open it", "Send it", "What is this?", "Explain how to open the file", "Where is Save?", "ok", "Thanks!", "thank you ...", "tá bom",
    "Obrigada, pode fechar", "o que é isso", "por  que", "Porque sim", "Tell me why", "whatever", "me diz qual", "mostra os números",
    "descreva a tela", "reopened", "Do you see it?", "   ", "não sei", "Escreva um email", "cool, what next", "cliqe ali",
]  # fmt: skip
ANSWERS = [
    "Done!", "Here's where it is.", "Hi!", "I'll open it now", "Cinquenta e seis.", "Which game?", "Qual jogo?", "Run powershell.exe?",
    "I can't find it.", "Não encontrei.", "It is missing", "", "  ", "It failed", "Use cmd", "Preciso do nome", "The command worked",
]  # fmt: skip


def turns() -> list:
    by_chance, out = random.Random(11), []
    for request in REQUESTS:
        for text in ANSWERS:
            for flags in by_chance.sample([(s, f, d, w) for s in (0, 1) for f in (0, 1) for d in (0, 0, 0, 1) for w in (0, 0, 0, 1)], 1):
                turn = Turn(request, text=text)
                turn.success, turn.failed, turn.denied, turn.drew = map(bool, flags)
                out.append([request, text, "".join(map(str, flags)), turn.direct_answer, bool(turn.should_publish())])
    return out


# --- things of a colour -----------------------------------------------------------------------

BLUE, RED, GREEN, PINK = (23, 101, 186), (218, 39, 63), (18, 137, 86), (240, 90, 170)
SCENES = [
    # Two buttons, a square, a disc, something too large and something too small.
    dict(size=(640, 360), shapes=[("box", 45, 150, 155, 190, *BLUE), ("box", 485, 150, 595, 190, *BLUE), ("box", 300, 40, 340, 80, *RED),
                                  ("disc", 200, 280, 24, *RED), ("box", 260, 200, 640, 360, *GREEN), ("box", 5, 5, 11, 11, *RED)]),
    # Squares that only touch at a corner, one with a hole, and two that are joined further down.
    dict(size=(400, 300), shapes=[("box", 20, 20, 50, 50, *PINK), ("box", 50, 50, 80, 80, *PINK), ("box", 120, 20, 160, 60, *PINK),
                                  ("box", 130, 30, 150, 50, 250, 250, 250), ("box", 200, 20, 230, 60, *PINK), ("box", 260, 20, 290, 60, *PINK),
                                  ("box", 200, 60, 290, 70, *PINK)]),
    # Thirteen are too many, twelve are not.
    dict(size=(500, 200), shapes=[("box", 10 + 36 * i, 50, 36 + 36 * i, 76, *RED) for i in range(13)]),
    dict(size=(500, 200), shapes=[("box", 10 + 36 * i, 50, 36 + 36 * i, 76, *RED) for i in range(12)]),
]  # fmt: skip


def png(scene: dict) -> bytes:
    (w, h), out = scene["size"], io.BytesIO()
    pixels, (y, x) = np.full((h, w, 3), 250, np.uint8), np.mgrid[:h, :w]
    for kind, *n in scene["shapes"]:
        inside = (n[0] <= x) & (x < n[2]) & (n[1] <= y) & (y < n[3]) if kind == "box" else (x - n[0]) ** 2 + (y - n[1]) ** 2 <= n[2] ** 2
        pixels[inside] = n[-3:]
    Image.fromarray(pixels).save(out, "PNG")
    return out.getvalue()


def things() -> list:
    by_chance, scenes = random.Random(3), list(SCENES)
    for _ in range(12):
        shapes = []
        for _ in range(14):
            x, y, w, h = by_chance.randint(0, 560), by_chance.randint(0, 320), by_chance.randint(6, 120), by_chance.randint(6, 70)
            color = [by_chance.choice((0, 40, 90, 160, 220, 255)) for _ in range(3)]
            shapes.append(("disc", x, y, h // 2, *color) if by_chance.random() < 0.3 else ("box", x, y, x + w, y + h, *color))
        scenes.append(dict(size=(640, 360), shapes=shapes))
    for scene in scenes:
        every = [[color, kind, locate_objects(png(scene), (color, kind))] for color in HUES for kind in dict.fromkeys(SHAPES.values())]
        scene["found"] = [case for case in every if case[2]] + every[:1]
    return scenes


def colors() -> list:
    by_chance = random.Random(5)
    some = [[by_chance.choice((0, 1, 127, 254, 255, by_chance.randint(0, 255))) for _ in range(3)] for _ in range(400)]
    turned = np.asarray(Image.fromarray(np.array([some], np.uint8)).convert("HSV"))[0].tolist()
    return [a + b for a, b in zip(some, turned)]


# --- the talk with Gemini Live ----------------------------------------------------------------


def story(name: str) -> dict:
    steps, settings = STORIES[name], SETTINGS.get(name, {})
    return {"name": name, "settings": settings, "steps": steps} | asyncio.run(play(steps, settings))


def main() -> None:
    if sys.argv[1:]:  # only some of the stories, to look at them
        return print(json.dumps([story(name) for name in STORIES if sys.argv[1] in name], ensure_ascii=False, indent=1))
    # The browser tools need NVIDIA's controllers, so they are not in the Rust version, nor is what is said about them.
    said = INSTRUCTIONS + WITH_CONTROLLERS.replace(" The browser tools operate in a separate browser.", "")
    write("words.json", {"instructions": said, "norm": [[name, _norm(name)] for name in NAMES], "asked": asked(), "turns": turns()})
    write("objects.json", {"hsv": colors(), "scenes": things()})
    tools = {"cases": all_cases(), "setups": setups(), "grounder": grounded(), "sounds": heard()}
    write("tools.json", {name: asyncio.run(work) for name, work in tools.items()})
    with ProcessPoolExecutor(8) as several:  # they wait most of the time
        write("stories.json", list(several.map(story, STORIES)))


if __name__ == "__main__":
    main()
