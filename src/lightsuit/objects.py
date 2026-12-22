# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Small, explicit multi-object requests that can be resolved without cloud vision."""

from __future__ import annotations

import io
import re

import numpy as np
from PIL import Image

from .app_launcher import _norm

# Pillow HSV values use one byte per channel. Share hue ranges across EN and PT.
HUES = {
    "red": (0, 12),
    "orange": (20, 8),
    "yellow": (42, 12),
    "green": (85, 28),
    "cyan": (128, 13),
    "blue": (157, 15),
    "purple": (193, 18),
    "pink": (229, 15),
}
COLORS = {
    "vermelho": "red",
    "laranja": "orange",
    "amarelo": "yellow",
    "verde": "green",
    "azul": "blue",
    "roxo": "purple",
    "rosa": "pink",
    "ciano": "cyan",
}
SHAPES = {
    "buttons": "button",
    "botoes": "button",
    "squares": "square",
    "quadrados": "square",
    "circles": "circle",
    "circulos": "circle",
    "rectangles": "rectangle",
    "retangulos": "rectangle",
}


def object_request(text):
    request = _norm(text)
    m = re.fullmatch(
        r"(?:circle|mark|outline|show me|where are) (?:all )?(?:the )?([a-z]+) ([a-z]+)",
        request,
    )
    if m:
        color, kind = m.groups()
    else:
        m = re.fullmatch(
            r"(?:circule|marque|mostre|onde estao) (?:todos )?(?:os )?([a-z]+) ([a-z]+)",
            request,
        )
        if not m:
            return None
        kind, word = m.groups()
        color = COLORS.get("azul" if word == "azuis" else word.removesuffix("s"))
    if color in HUES and kind in SHAPES:
        return color, SHAPES[kind]
    return None


def regions(mask):
    """Join adjacent scanline runs. Keep separate islands even in the same row."""
    edges = np.diff(np.pad(mask.astype(np.int8), ((0, 0), (1, 1))), axis=1)
    ys, starts = np.where(edges == 1)
    _, ends = np.where(edges == -1)
    if len(starts) > 6000:
        return []
    roots = {}
    previous = []
    current = []
    last_y = -2
    for k, (y, x1, x2) in enumerate(zip(ys.tolist(), starts.tolist(), ends.tolist())):
        if y != last_y:
            previous = current if y == last_y + 1 else []
            last_y = y
            current = []
        hits = {run[2] for run in previous if x1 < run[1] and run[0] < x2}
        left, right, top, count = x1, x2, y, x2 - x1
        for key in hits:
            x_start, y_start, x_end, _, area = roots.pop(key)
            left, top, right, count = (
                min(left, x_start),
                min(top, y_start),
                max(right, x_end),
                count + area,
            )
        root = min(hits, default=k)
        roots[root] = (left, top, right, y + 1, count)
        if len(hits) > 1:
            for row in (previous, current):
                for run in row:
                    if run[2] in hits:
                        run[2] = root
        current.append([x1, x2, root])
    return list(roots.values())


def locate_objects(jpeg, request):
    color, kind = request
    with Image.open(io.BytesIO(jpeg)) as img:
        img.thumbnail((768, 512), Image.Resampling.BILINEAR)
        w, h = img.size
        hsv = np.asarray(img.convert("HSV"), dtype=np.int16)
    hue, limit = HUES[color]
    difference = np.abs(hsv[:, :, 0] - hue)
    mask = (
        (np.minimum(difference, 256 - difference) <= limit)
        & (hsv[:, :, 1] >= 98)
        & (hsv[:, :, 2] >= 100)
    )
    items = []
    for x, y, x2, y2, n in regions(mask):
        width, height = x2 - x, y2 - y
        ratio = width / height
        fraction = n / (width * height)
        if min(width, height) < 8 or width * height > w * h * 0.18:
            continue
        if kind == "button" and not (
            1.35 <= ratio <= 9 and 10 <= height <= h * 0.18 and fraction >= 0.62
        ):
            continue
        if kind == "rectangle" and not (fraction >= 0.86):
            continue
        if kind in {"square", "circle"} and not 0.85 <= ratio <= 1.17:
            continue
        if kind == "square" and fraction < 0.90:
            continue
        if kind == "circle" and not (0.68 <= fraction <= 0.85):
            continue
        items.append(
            {
                "shape": "circle",
                "x": 500 * (x + x2) / w,
                "y": 500 * (y + y2) / h,
                "w": min(1000, 1000 * (width + 10) / w),
                "h": min(1000, 1000 * (height + 9) / h),
            }
        )
    # Never silently cut off part of an "all" request.
    return sorted(items, key=lambda m: (m["y"], m["x"])) if len(items) <= 12 else []
