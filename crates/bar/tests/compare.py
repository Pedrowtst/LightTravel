# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Draws every view of the bar twice, with the Python version and with the Rust one, and puts them side by side.

    cargo build -p lightsuit-bar --release --example pictures
    python crates/bar/tests/compare.py [part of a name]        with "src" and "tests" on PYTHONPATH

Left Python, in the middle Rust, on the right where they differ, eight times as strong. The pictures
go to "compare" in the main folder, which git leaves out.
"""

import json
import os
import subprocess
import sys
from pathlib import Path

import numpy as np
from night import paint
from PIL import Image, ImageDraw
from PySide6.QtCore import QPoint, QRect, QRectF, Qt
from PySide6.QtGui import QColor, QFont, QImage, QPainter, QRegion
from PySide6.QtWidgets import QWidget
from studio import Studio

from lightsuit.hud import Drive
from lightsuit.overlay import _load_pyside_widgets

ROOT = Path(__file__).resolve().parents[3]
OUT = ROOT / "compare"
W, H, K = 1920, 1080, 1.25
PLAN = [
    "Click “New mail”", "Type “Marina Alves”", "Click “Subject”", "Type “Quarterly report”", "Press Tab",
    "Type “Hi Marina, here is the report for the third quarter”", "Click “Attach”", "Click “Send”",
]  # fmt: skip
ASK = "It can see your screen, click and type. Keep using your mouse and your other windows. Hold Esc to pause it."
TOP = [330, 0, 880, 480]  # where the bar is, in units of the desktop


def drive(state="working", **more) -> dict:
    return dict(cmd="drive", who="Claude", state=state, **more)


def act(kind="point", x=0, y=0, w=0, h=0, press=False) -> dict:
    return dict(cmd="act", kind=kind, x=x, y=y, w=w, h=h, press=press, glide=0.12)


APPS = dict(cmd="apps", note="", apps=[
    dict(key=n, name=n, on=i < 2) for i, n in enumerate(("Claude", "ChatGPT and Codex", "Cursor", "VS Code", "Antigravity"))
])  # fmt: skip
NOTES = [
    dict(shape="circle", x=330, y=480, w=110, h=50, text="Your report goes in here."),
    dict(shape="box", x=620, y=300, w=160, h=90, text="People answer sooner when this says what you need."),
    dict(shape="point", x=250, y=800, text="Send"), dict(shape="underline", x=600, y=700, w=140, h=30, text="And this last"),
]  # fmt: skip
DRAWN = [
    dict(shape="circle", x=330, y=480, w=110, h=70, text="In red", color="#e02040"), dict(shape="box", x=620, y=300, w=160, h=90, color="orange"),
    dict(shape="arrow", points=[dict(x=300, y=800), dict(x=400, y=640), dict(x=520, y=700), dict(x=560, y=560)]),
    dict(shape="line", points=[dict(x=700, y=800), dict(x=850, y=780)], color="green"), dict(shape="text", x=800, y=600, text="Only words"),
]  # fmt: skip
ALL = [220, 60, 1100, 760]

SCENES = {  # name: (the part to show, for a bar one can talk to, what happens)
    "ready": (TOP, True, []),
    "ready-pointed-at": (TOP, True, [dict(point=[640, 36])]),
    "ready-typed": (TOP, True, [dict(type="Abra o calendário e diga o que há amanhã")]),
    "ready-long": (TOP, True, [dict(type="Open the calendar, tell me what is on for tomorrow morning, and then write to Ana that I am late")]),
    "ready-busy": (TOP, True, [dict(cmd="status", state="ACTING")]),
    "voice": (TOP, True, [dict(cmd="mic_state", active=True), dict(cmd="audio_level", level=0.5)]),
    "busy": (TOP, False, [drive()]),
    "busy-hidden": (TOP, False, [drive(hidden=True)]),
    "plan": (TOP, False, [drive(steps=PLAN, at=3), dict(point=[740, 14])]),
    "ask": (TOP, False, [drive("ask", question="Let Claude use this computer?", detail=ASK, id="1")]),
    "review": (TOP, False, [drive("review", question="Click “Send”?", detail="Mail", id="1")]),
    "review-long": (TOP, False, [drive("review", question="Type “Prezada Marina, segue o relatório do terceiro trimestre, com os números da página 4”?", detail="Sem título - Bloco de notas", id="1")]),
    "approval": (TOP, True, [dict(cmd="approval_request", id="1", summary="Open Notepad?")]),
    "apps": (TOP, False, [APPS]),
    "key": (TOP, False, [APPS, dict(press=0)]),
    "paused": (TOP, False, [drive("paused")]),
    "trouble": (TOP, True, [dict(cmd="status", state="ERROR", detail="Lightsuit lost its connection")]),
    "news": (TOP, False, [dict(cmd="news", state="new", version="0.6.0", note="")]),
    "news-busy": (TOP, False, [dict(cmd="news", state="busy", version="", note="Looking for the download")]),
    "done": (TOP, False, [drive("done")]),
    "light-around-a-button": (ALL, False, [drive(), dict(wait=1.2), act(x=900, y=600, w=180, h=46)]),
    "light-as-a-caret": (ALL, False, [drive(), dict(wait=1.2), act("type", x=900, y=600)]),
    "notes": (ALL, False, [dict(cmd="draw", items=NOTES, seconds=90, replace=True)]),
    "drawings": (ALL, False, [dict(cmd="draw", items=DRAWN, seconds=90, replace=True)]),
    "answer": (ALL, True, [dict(cmd="assistant_chunk", text="The third quarter ended with 12 % more than the second one. Most of it comes from two customers, and one of them is new.")]),
    "styled": (ALL, True, [dict(cmd="style", bg="#224488", fg="white"), dict(cmd="assistant_chunk", text="An answer in colours that somebody asked for.")]),
}  # fmt: skip


def day() -> QImage:
    """A bright window full of text."""
    image = QImage(W, H, QImage.Format_RGB32)
    image.fill(QColor("#fbfaf6"))
    p = QPainter(image)
    p.setRenderHints(QPainter.Antialiasing | QPainter.TextAntialiasing)
    p.fillRect(0, 0, W, 60, QColor("#e9edf5"))
    p.fillRect(QRectF(1300, 120, 420, 260), QColor("#3a4fd0"))
    p.fillRect(QRectF(150, 640, 500, 300), QColor("#dfe7d2"))
    p.setPen(QColor("#1d1f25"))
    font = QFont("Segoe UI")
    font.setPixelSize(26)
    p.setFont(font)
    for i in range(24):
        p.drawText(110, 40 + 42 * i, "The old ferry sails again from the first of March. Come along, and bring the big thermos. " * 2)
    p.end()
    return image


class Python:
    def __init__(self, assistant: bool) -> None:
        self.studio = Studio(W, H, K, assistant)
        self.bar = self.studio.bar
        self.canvas = _load_pyside_widgets()[1](QRect(0, 0, round(W / K), round(H / K)), self.studio)
        self.canvas.attach_hud(self.bar)
        self.canvas.setAttribute(Qt.WA_DontShowOnScreen)

    def do(self, one: dict) -> None:
        bar, c = self.bar, {k: v for k, v in one.items() if k != "cmd"}
        match one.get("cmd") or next(iter(one)):
            case "wait":
                self.studio.settle(c["wait"])
            case "point":
                bar.hovered = True
                bar._sync()
            case "type":
                bar.input.setText(c["type"])
            case "press":
                bar.open_card("key")
            case "status":
                bar.set_status(c["state"], c.get("detail", ""))
            case "mic_state":
                bar.set_mic_state(c["active"])
            case "audio_level":
                bar.set_audio_level(c["level"])
            case "drive":
                bar.set_drive(Drive(**c))
            case "approval_request":
                bar.show_approval(c["id"], "", c["summary"])
            case "apps":
                bar.show_apps(c["apps"], c["note"])
            case "news":
                bar.show_news(c["state"], c["version"], c["note"])
            case "act":
                self.studio.stage.act(**c)
            case "draw":
                self.canvas.annotate(c["items"], c["seconds"], c["replace"])
            case "assistant_chunk":
                self.canvas.append_answer(c["text"])
            case "style":
                self.canvas.ink.restyle(c["bg"], c["fg"])

    def picture(self, desk: QImage, name: str) -> None:
        self.studio.settle(2.5)
        self.studio.frame(desk)
        self.studio.settle(2.5)
        out = self.studio.frame(desk)
        if self.canvas.ink.marks:
            for m in self.canvas.ink.marks:
                m.started -= 5
            words = QImage(W, H, QImage.Format_ARGB32_Premultiplied)
            words.setDevicePixelRatio(K)
            words.fill(0)
            self.canvas.render(words, QPoint(), QRegion(), QWidget.RenderFlag.DrawChildren)
            words.setDevicePixelRatio(1)
            p = QPainter(out)
            p.drawImage(0, 0, words)
            p.end()
        out.save(str(OUT / f"{name}.python.png"))


def main() -> None:
    OUT.mkdir(exist_ok=True)
    parts = [a for a in sys.argv[1:] if a != "--keep"]
    wanted = {n: s for n, s in SCENES.items() if not parts or any(part in n for part in parts)}
    scenes, desks = [], {}
    for kind, desk in (("dark", paint(W, H, 5)), ("light", day())):
        desks[kind] = desk.convertToFormat(QImage.Format_RGB32)
        (OUT / f"{kind}.bgra").write_bytes(bytes(desks[kind].constBits()))
    for name, (part, assistant, commands) in wanted.items():
        for kind, desk in desks.items():
            one = Python(assistant)
            for command in commands:
                one.do(command)
            one.picture(desk, f"{name}-{kind}")
            rust = [c for c in commands if "press" not in c]
            if len(rust) < len(commands):  # the key card
                rust += [dict(cmd="apps", note="", apps=[dict(key="voice", name="v", on=False)]), dict(press=0)]
            scenes.append(dict(
                name=f"{name}-{kind}", desk=f"{kind}.bgra", assistant=assistant, seconds=1.0 if name == "done" else 5.0,
                commands=[dict(light=kind == "light"), *rust, dict(light=kind == "light")],
            ))  # fmt: skip
    (OUT / "scenes.json").write_text(json.dumps(dict(width=W, height=H, scale=K, scenes=scenes)), encoding="utf-8")
    target = Path(os.environ.get("CARGO_TARGET_DIR") or ROOT.parent / "target")
    subprocess.run([str(target / "release" / "examples" / "pictures.exe"), str(OUT)], check=True)
    for scene in scenes:
        x, y, w, h = (round(v * K) for v in wanted[scene["name"].rsplit("-", 1)[0]][0])
        old, new = (Image.open(OUT / f"{scene['name']}.{who}.png").convert("RGB").crop((x, y, x + w, y + h)) for who in ("python", "rust"))
        off = np.abs(np.asarray(old, np.int16) - np.asarray(new, np.int16)).max(axis=2)
        page = Image.new("RGB", (3 * w + 20, h + 26), "white")
        for i, picture in enumerate((old, new, Image.fromarray(np.minimum(off * 8, 255).astype("uint8")).convert("RGB"))):
            page.paste(picture, (i * (w + 10), 26))
        note = f"{scene['name']}:  Python, Rust, difference x 8.   more than 8 of 255 apart: {(off > 8).mean():.2%}, at most {off.max()}"
        ImageDraw.Draw(page).text((6, 6), note, "black")
        page.save(OUT / f"{scene['name']}.png")
        if "--keep" not in sys.argv:
            for who in ("python", "rust"):
                (OUT / f"{scene['name']}.{who}.png").unlink()
        print(note)


if __name__ == "__main__":
    main()
