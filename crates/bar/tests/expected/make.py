# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Writes down what the Python version of the bar does, so that the Rust one can be compared with it.

    python crates/bar/tests/expected/make.py        on Windows, with "src" on PYTHONPATH

Each file has small stories and what comes out of them. The tests in ../as_in_python.rs play the same
stories. The sizes were taken on a screen with a scale of 125 %.
"""

import base64
import json
import math
from pathlib import Path

from PySide6.QtCore import QRect, QRectF
from PySide6.QtGui import QIcon
from PySide6.QtWidgets import QApplication

from lightsuit.hud import Bar, Drive, HudStage
from lightsuit.ink import ScreenInk, SpaceMap
from lightsuit.motion import Callout, Spring

HERE = Path(__file__).parent
K = 1.25


def write(name: str, data) -> None:
    text = json.dumps(data, ensure_ascii=False, separators=(",", ":"))
    text = text.replace('{"', '\n{"') + "\n"  # one step in a line, so that changes can be read
    (HERE / name).write_text(text, encoding="utf-8", newline="\n")
    print(name, len(text) // 1000, "kB")


def short(*values: float) -> list[float]:
    return [round(float(v), 4) for v in values]


# --- motion -----------------------------------------------------------------------------------


def springs() -> list[dict]:
    out = []
    for x, goal, v, response, damping, rest in (
        (0, 100, 0, 0.38, 0.80, 0.15), (50, -20, 900, 0.17, 0.92, 0.15), (0, 1, 15, 0.17, 0.5, 0.004),
        (1, 0, 0, 0.30, 1.0, 0.004), (10, 10.1, 0, 0.3, 0.9, 0.15),
    ):  # fmt: skip
        spring, seen = Spring(x, response, damping), []
        spring.goal, spring.v = goal, v
        for i in range(60):
            moving = spring.step((1 / 144, 1 / 60, 1 / 30)[i % 3], rest)
            seen.append([*short(spring.x, spring.v), moving])
        out.append(dict(x=x, goal=goal, v=v, response=response, damping=damping, rest=rest, seen=seen))
    return out


BAR = dict(x=960, y=45, w=400, h=60, radius=30, opacity=1)
STORIES = {
    "a click": [
        ["jump", BAR], ["act", "point", 500, 700, 150, 44, True, 0.12], ["step", 1 / 144, 60],
        ["act", "point", 1400, 300, 30, 30, True, 0.09], ["step", 1 / 60, 40], ["home"], ["step", 1 / 60, 60],
    ],
    "typing and scrolling": [
        ["jump", BAR], ["driving", True], ["act", "type", 820, 410, 0, 0, False, 0.12], ["step", 1 / 120, 40],
        ["act", "type", None, None, 0, 0, False, 0.12], ["step", 1 / 120, 10],
        ["act", "down", 300, 800, 0, 0, False, 0.12], ["step", 1 / 120, 50], ["act", "up", 300, 800, 0, 0, False, 0.1],
        ["step", 1 / 120, 20], ["driving", False], ["home"], ["step", 1 / 60, 90],
    ],
    "it goes home by itself": [
        ["jump", BAR], ["act", "point", 100, 100, 0, 0, False, 0.1], ["step", 1 / 60, 140],
    ],
    "the bar changes and works": [
        ["jump", BAR], ["to", 0.38, 0.80, dict(x=900, y=200, w=525, h=380)],
        ["to", 0.30, 0.95, dict(radius=32.5, frost=11, depth=27.5, tint=1.35)], ["busy", True], ["step", 1 / 144, 50],
        ["level", 0.8], ["step", 1 / 60, 20], ["busy", False], ["level", 0], ["tone", 0.9], ["step", 1 / 60, 90],
        ["tone", 0.55], ["step", 1 / 60, 10], ["tone", 0.4], ["step", 1 / 60, 40],
    ],
    "notes": [
        ["jump", BAR], ["tone", 0.9], ["step", 1 / 60, 60],
        ["note", 1, dict(x=300, y=600, w=180, h=50, radius=25, tint=0), dict(x=560, y=480, w=300, h=80)],
        ["note", 2, dict(x=1500, y=300, w=11, h=11, radius=5.6, tint=1), dict(x=1300, y=420, w=260, h=60)],
        ["note", 3, None, dict(x=900, y=900, w=400, h=120)], ["step", 1 / 144, 100],
        ["note", 3, None, dict(x=900, y=920, w=420, h=150)], ["leave", 1], ["step", 1 / 60, 60],
        ["leave", 2], ["leave", 3], ["step", 1 / 60, 50],
    ],
}  # fmt: skip


def play(story: list) -> list[dict]:
    stage, notes, seen, count = HudStage(K), {}, [], 0
    stage.picture = (b"", b"", round(30 * K))
    for do, *how in story:
        match do:
            case "jump":
                stage.bar.jump(**how[0])
            case "to":
                stage.bar.to(how[0], how[1], **how[2])
            case "act":
                stage.act(**dict(zip(("kind", "x", "y", "w", "h", "press", "glide"), how)))
            case "home":
                stage.cursor.go_home()
            case "busy":
                stage.busy = how[0]
            case "driving":
                stage.driving = how[0]
            case "level":
                stage.level.goal = how[0]
            case "tone":
                stage.tone([how[0]] * len(stage.surfaces()))
            case "note":
                if how[0] not in notes:
                    notes[how[0]] = Callout(K)
                    notes[how[0]].tone(stage.bar.light)
                    stage.notes.append(notes[how[0]])
                notes[how[0]].show(stage.spark(), *how[1:])
            case "leave":
                notes[how[0]].leave()
            case "step":
                for _ in range(how[1]):
                    moving, count = stage.step(how[0]), count + 1
                    if count % 5 == 0:
                        shapes = [
                            short(
                                s.x, s.y, s.w, s.h, s.radius, s.opacity, s.bright, s.depth, s.tint, s.frost, s.angle,
                                s.arrow, s.arrow_size, s.pointer, s.glow, *s.trail,
                            )
                            for s in stage.shapes()
                        ]  # fmt: skip
                        seen.append(dict(moving=moving, light=short(*stage.light), helmet=short(*stage.helmet), shapes=shapes))
    return seen


# --- sizes ------------------------------------------------------------------------------------

PLAN = ["Click “New mail”", "Type “Marina Alves”", "Press Tab", "Type “Hi Marina, here is the report for the third quarter”"]
ASK = "It can see your screen, click and type. Keep using your mouse and your other windows. Hold Esc to pause it."
APPS = ["Claude", "ChatGPT and Codex", "Cursor", "VS Code", "Antigravity", "Visual Studio Code Insiders", "Zed"]


def drive(who="Claude", state="working", **more) -> dict:
    return dict(cmd="drive", who=who, state=state, **more)


def apps(count: int, note: str = "") -> dict:
    shown = [dict(key=n.lower(), name=n, on=i < 2) for i, n in enumerate(APPS[:count])]
    return dict(cmd="apps", note=note, apps=[*shown, dict(key="voice", name="Talk to it yourself", on=False)])


VIEWS = [  # commands of the real bar, and "point" for a mouse over it and "type" for words in its field
    [], [dict(point=1)], [dict(type="Olá")], [dict(type="Open the calendar and tell me what is on for tomorrow morning")],
    [dict(type="word " * 40)], [dict(cmd="status", state="ACTING")], [dict(cmd="status", state="ACTING"), dict(type="stop")],
    [dict(cmd="mic_state", active=True)], [dict(cmd="mic_state", active=True), dict(cmd="status", state="ACTING")],
    [dict(cmd="status", state="ERROR", detail="")],
    [dict(cmd="status", state="ERROR", detail="No connection to Google. Lightsuit tries again in ten seconds, and once more after that.")],
    [drive()], [drive("ChatGPT and Codex")], [drive("")], [drive(hidden=True)], [drive("A name that nobody would give to an app")],
    [drive(steps=PLAN, at=1), dict(point=1)], [drive(steps=PLAN[:1], hidden=True), dict(point=1)], [drive("Ação", steps=["a"]), dict(point=1)],
    [drive(state="ask", question="Let Claude use this computer?", detail=ASK)],
    [drive(state="ask", question="Let Claude use this computer?")],
    [drive(state="review", question="Click “Send”?", detail="Mail")],
    [drive(state="review", question="Type “Prezada Marina, segue o relatório do terceiro trimestre, com os números da página 4”?", detail="Sem título - Bloco de notas")],
    [drive(state="review", question="Delete “C:\\Users\\marina\\Documents\\Reports\\2026\\Quarter3\\final-version-with-all-changes.docx”?", detail="It cannot be brought back. " * 9)],
    [drive(state="paused")], [drive(state="done")],
    [dict(cmd="approval_request", id="1", summary="Open Notepad?")],
    [dict(cmd="approval_request", id="1", summary="Send the message “I will be there at nine, and I bring the big thermos” to Ana?")],
    [apps(1)], [apps(5)], [apps(7, "Restart Cursor, so that it finds Lightsuit.")], [dict(cmd="apps", apps=[], note="")],
    [apps(2), dict(press=2)],
    *([dict(cmd="news", state=s, version="0.5.0", note=n)] for s, n in (
        ("new", ""), ("source", ""), ("busy", "Trying it out"), ("busy", ""), ("wait", ""), ("done", ""), ("same", ""),
        ("trouble", "The download broke off. Try again."),
    )),
]  # fmt: skip


def look(commands: list[dict]) -> dict:
    bar = Bar(QRect(0, 0, 1536, 864), QIcon(), lambda event: None)
    for one in commands:
        c = {k: v for k, v in one.items() if k != "cmd"}
        match one.get("cmd") or next(iter(one)):
            case "point":
                bar.hovered = True
                bar._sync()
            case "type":
                bar.input.setText(c["type"])
            case "press":
                bar._press_app(c["press"])
            case "status":
                bar.set_status(c["state"], c.get("detail", ""))
            case "mic_state":
                bar.set_mic_state(c["active"])
            case "drive":
                bar.set_drive(Drive(**c))
            case "approval_request":
                bar.show_approval(c["id"], "", c["summary"])
            case "apps":
                bar.show_apps(c["apps"], c["note"])
            case "news":
                bar.show_news(c["state"], c["version"], c["note"])
    controls = dict(
        field=bar.input, mic=bar.mic, close=bar.close_button, stop=bar.stop, allow=bar.allow, always=bar.always,
        deny=bar.deny, resume=bar.resume, reveal=bar.reveal,
    ) | {f"app {i}": b for i, b in enumerate(bar.app_buttons)}  # fmt: skip
    shown = {n: [*c.geometry().getRect(), c.text() if n != "field" else ""] for n, c in controls.items() if not c.isHidden()}
    return dict(commands=commands, view=bar.view, bar=list(bar.bar.getRect()), controls=shown)


# --- notes ------------------------------------------------------------------------------------


def page() -> bytes:
    """A screen with a column of text on the left, a picture on the right, and room between them."""
    cells = bytearray()
    for y in range(54):
        for x in range(96):
            text = 8 <= x < 40 and y % 3 and y > 6
            picture = 62 <= x < 90 and 10 <= y < 34
            cells.append(150 + (x * 7 + y * 13) % 60 if text else 90 + (x * y) % 90 if picture else 4)
    return bytes(cells)


NOTES = [
    [dict(shape="circle", x=250, y=300, text="Save")],
    [dict(shape="point", x=x, y=y, text="Use this control") for x in (100, 300, 500, 700, 900) for y in (250, 600)],
    [
        dict(shape="box", x=700, y=400, w=250, h=300, text="This starts a new mail. Your draft stays where it is, and nothing is sent."),
        dict(shape="underline", x=250, y=500, w=300, h=20, text="Comece por aqui, depois siga para a direita"),
        dict(shape="arrow", points=[dict(x=600, y=500), dict(x=650, y=350), dict(x=730, y=300)]),
        dict(shape="text", text="https://example.com/" + "a" * 60),
    ],
    [dict(shape="answer", text="The third quarter ended with 12 % more than the second one. Most of it comes from two customers.")],
]


def notes(items: list[dict], full: bytes | None, width: int = 1536, height: int = 864) -> dict:
    ink = ScreenInk(width, height)
    if full:
        ink.space.load(base64.b64encode(full))
    ink.hud = QRectF(QRect(608, 12, 320, 48).adjusted(-20, -12, 20, 18))
    ink.draw(items)
    marks = [
        dict(rect=short(*m.rect.getRect()), note=short(*m.note.getRect()) if m.note else None, lines=m.words.lineCount() if m.words else 0)
        for m in ink.marks
    ]
    return dict(items=items, full=bool(full), size=[width, height], marks=marks)


def places() -> list[dict]:
    """The search for room alone, with sizes that do not depend on any font."""
    out = []
    for full in (False, True):
        room = SpaceMap(1536, 864)
        if full:
            room.load(base64.b64encode(page()))
        for i in range(24):
            w, h = 80 + 37 * i % 300, 40 + 23 * i % 120
            avoid = [QRectF(588, 0, 360, 78), QRectF(60 * i, 30 * i, 200, 60)]
            thing = QRectF(60 * i, 30 * i, 200, 60) if i % 3 else None
            avoid += [QRectF(700 - 9 * i, 200 + 17 * i, 90 + i, 300)] * (i % 2)
            found = room.place(w, h, avoid, thing)
            out.append(dict(
                full=full, w=w, h=h, avoid=[short(*a.getRect()) for a in avoid],
                thing=short(*thing.getRect()) if thing else None, found=short(*found.getRect()), cost=round(room.cost(*found.getRect()), 4),
            ))  # fmt: skip
    return out


if __name__ == "__main__":
    app = QApplication([])
    assert math.isclose(app.primaryScreen().devicePixelRatio(), K), "the sizes of texts depend on the scale of the screen"
    write("motion.json", dict(springs=springs(), stories=[dict(name=n, story=s, seen=play(s)) for n, s in STORIES.items()]))
    write("sizes.json", [look(commands) for commands in VIEWS])
    full = page()
    write("notes.json", dict(
        page=base64.b64encode(full).decode(), places=places(),
        notes=[notes(items, some) for items in NOTES for some in (None, full)] + [notes(NOTES[1], None, 1280, 720)],
    ))  # fmt: skip
