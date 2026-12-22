# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Resolve visible labels on the same video frame using Windows' offline OCR."""

from __future__ import annotations

import asyncio
import re
import time
from dataclasses import dataclass, replace

from .app_launcher import _norm
from .screen import Shot

READING_S = 0.65  # after that the AI finds the place itself


@dataclass(frozen=True)
class Label:
    text: str
    x: float
    y: float
    w: float
    h: float


@dataclass(frozen=True, slots=True)
class Item:
    """Something on screen that can be named. The place is in desktop pixels."""

    kind: str
    text: str
    left: float
    top: float
    width: float
    height: float
    words: tuple[tuple[str, float, float], ...] = ()  # each with how far it is from the left, and its width

    @property
    def middle(self) -> tuple[int, int]:
        return round(self.left + self.width / 2), round(self.top + self.height / 2)

    def holds(self, x: float, y: float) -> bool:
        return (
            self.left <= x <= self.left + self.width
            and self.top <= y <= self.top + self.height
        )

    def parts(self, text: str) -> list[Item]:
        """Where a text stands in it. What is read as one phrase can be a number and the button beside it."""
        wanted, found, first = "".join(text.casefold().split()), [], 0

        def there(first: int, last: int) -> bool:
            return wanted in "".join(word[0].casefold() for word in self.words[first : last + 1])

        for last in range(len(self.words)):
            if not there(first, last):
                continue
            while first < last and there(first + 1, last):
                first += 1
            left, end = self.words[first][1], sum(self.words[last][1:])
            read = " ".join(word[0] for word in self.words[first : last + 1])
            found.append(replace(self, text=read, left=self.left + left, width=end - left, words=()))
            first = last + 1
        return found


def phrases(rows: list[list[Label]], shot: Shot) -> list[Item]:
    """Words that belong together. A wide gap separates two labels on one line."""
    items = []
    for row in rows:
        group: list[Label] = []
        for word in sorted(row, key=lambda k: k.x):
            if group:
                last = group[-1]
                gap = (word.x - word.w / 2 - last.x - last.w / 2) * shot.width
                if gap > 0.9 * max(word.h, last.h) * shot.height:
                    items.append(_phrase(group, shot))
                    group = []
            group.append(word)
        if group:
            items.append(_phrase(group, shot))
    return items


def _phrase(words: list[Label], shot: Shot) -> Item:
    left = min(k.x - k.w / 2 for k in words) * shot.width / 1000
    right = max(k.x + k.w / 2 for k in words) * shot.width / 1000
    top = min(k.y - k.h / 2 for k in words) * shot.height / 1000
    bottom = max(k.y + k.h / 2 for k in words) * shot.height / 1000
    text = " ".join(k.text for k in words)
    places = tuple(
        (k.text, (k.x - k.w / 2) * shot.width / 1000 - left, k.w * shot.width / 1000) for k in words
    )
    return Item("text", text, left, top, right - left, bottom - top, places)


async def read_labels(source: Shot | bytes) -> list[list[Label]]:
    """Words in a screen image or a JPEG. Full resolution finds several times more of them."""
    from winrt.windows.graphics.imaging import (
        BitmapAlphaMode,
        BitmapPixelFormat,
        SoftwareBitmap,
    )
    from winrt.windows.media.ocr import OcrEngine
    from winrt.windows.storage.streams import Buffer

    engine = OcrEngine.try_create_from_user_profile_languages()
    if engine is None:
        return []
    shot = source if isinstance(source, Shot) else Shot.from_jpeg(source)
    w, h, pixels = shot.width, shot.height, shot.pixels
    scale = OcrEngine.max_image_dimension / max(w, h)
    if scale < 1:
        im = shot.image(int(w * scale))
        (w, h), pixels = im.size, im.convert("RGBA").tobytes("raw", "BGRA")
    buf = Buffer(w * h * 4)
    buf.length = buf.capacity
    memoryview(buf)[:] = pixels
    bitmap = SoftwareBitmap(BitmapPixelFormat.BGRA8, w, h, BitmapAlphaMode.IGNORE)
    try:
        bitmap.copy_from_buffer(buf)
        result = await engine.recognize_async(bitmap)
        rows = []
        for line in result.lines:
            row = []
            for word in line.words:
                r = word.bounding_rect
                row.append(
                    Label(
                        word.text,
                        1000 * (r.x + r.width / 2) / w,
                        1000 * (r.y + r.height / 2) / h,
                        1000 * r.width / w,
                        1000 * r.height / h,
                    )
                )
            rows.append(row)
        return rows
    finally:
        bitmap.close()


def find(rows, target):
    words = _norm(target).split()
    matches = []
    if not words:
        return matches
    for row in rows:
        for i in range(len(row) - len(words) + 1):
            seq = row[i : i + len(words)]
            if [_norm(k.text) for k in seq] != words:
                continue
            left = min(k.x - k.w / 2 for k in seq)
            top = min(k.y - k.h / 2 for k in seq)
            right = max(k.x + k.w / 2 for k in seq)
            bottom = max(k.y + k.h / 2 for k in seq)
            matches.append(
                Label(
                    target,
                    (left + right) / 2,
                    (top + bottom) / 2,
                    right - left,
                    bottom - top,
                )
            )
    return matches


def named_marks(text):
    """Local path for explicit, short label lists. Complex requests go to Live."""
    note = re.fullmatch(
        r"""(?:write|put|escreva|coloque)\s+["“'](.{1,200})["”']\s+(?:on (?:the )?screen|na tela)[.!]?""",
        text.strip(),
        re.I,
    )
    if note:
        return [dict(shape="text", x=500, y=500, text=note[1])]
    m = re.fullmatch(
        r"(?:please |por favor )?(circle|underline|circule|sublinhe|where (?:is|are)|onde (?:fica|ficam|estas?|está|estão))\s+(?:both |os dois )?(.+?)(?:\s+(?:in red|em vermelho))?[.!?]?",
        text.strip(),
        re.I,
    )
    if not m:
        return []
    color = "#FF3941" if re.search("in red|em vermelho", text, re.I) else ""
    names = re.split(r",\s*(?:(?:and|e)\s+)?|\s+(?:and|e)\s+", m[2], flags=re.I)
    if not 1 <= len(names) <= 12 or any(len(n) > 48 or not n for n in names):
        return []
    shape = "underline" if m[1].lower() in {"underline", "sublinhe"} else "circle"
    items = []
    for n in names:
        name = re.sub(
            r"^(?:(?:the|o|a|os|as) )?(?:botão |botao )?(.+?)(?: button)?$",
            r"\1",
            n.strip(),
            flags=re.I,
        )
        items.append(dict(shape=shape, target=name.strip("'\" "), color=color))
    return items


class FrameLabels:
    """Only the last frame is kept. Recognition is shared across every target in a request."""

    def __init__(self):
        self.frame = None
        self.task = None

    def update(self, frame):
        self.frame = frame
        self.task = None

    @property
    def fresh(self):
        return self.frame is not None and time.monotonic() - self.frame.timestamp <= 5

    async def rows(self):
        if not self.fresh:
            return []
        if self.task is None:
            source = self.frame.shot or self.frame.jpeg_bytes
            self.task = asyncio.create_task(read_labels(source))
        try:
            return await asyncio.wait_for(asyncio.shield(self.task), READING_S)
        except (TimeoutError, ImportError, RuntimeError, OSError, ValueError):
            return []

    async def snap(self, items, require_all=False):
        frame = self.frame
        rows = await self.rows() if any(m.get("target") for m in items) else []
        output = []
        for source in items:
            m = dict(source)
            target = m.get("target", "")
            matches = find(rows, target)
            if len(matches) == 1:
                label = matches[0]
                pad = 1 if m["shape"] == "circle" else 0.38
                xpad = pad * label.h * frame.height / frame.width
                m.update(
                    x=label.x,
                    y=label.y,
                    w=min(1000, max(24, label.w + 2 * xpad)),
                    h=min(1000, label.h * (1 + pad * 1.35)),
                )
            elif (
                (require_all and target)
                or len(matches) > 1
                or "x" not in m
                or "y" not in m
            ):
                if m["shape"] not in ("line", "arrow"):
                    return []
            output.append(m)
        return output
