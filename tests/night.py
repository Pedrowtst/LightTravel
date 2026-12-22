# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""A desktop picture of our own for the film: northern lights over quiet hills. Drawn, not taken."""

import numpy as np
from PySide6.QtGui import QImage


def _smooth(rng, n: int, width: float) -> np.ndarray:
    """A soft random line from 0 to 1."""
    line = rng.random(n + int(8 * width))
    reach = np.arange(-int(3 * width), int(3 * width) + 1)
    bell = np.exp(-((reach / width) ** 2))
    line = np.convolve(line, bell / bell.sum(), "same")[int(4 * width) : int(4 * width) + n]
    return (line - line.min()) / (np.ptp(line) + 1e-9)


def paint(width: int, height: int, seed: int = 11) -> QImage:
    rng = np.random.default_rng(seed)
    y, x = np.mgrid[0:height, 0:width].astype(np.float32)
    v = y / height
    low, high = np.array([0.16, 0.27, 0.44]), np.array([0.030, 0.055, 0.135])
    sky = high + (low - high) * (np.clip(v / 0.86, 0, 1) ** 1.7)[..., None]

    stars = rng.random((height, width)) > 0.99965
    glow = np.where(stars, rng.random((height, width)) ** 2, 0) * np.clip(1 - v / 0.6, 0, 1)
    glow = glow + 0.35 * sum(np.roll(glow, s, a) for s in (1, -1) for a in (0, 1))
    sky += glow[..., None] * np.array([0.85, 0.93, 1.0])

    foot = np.array([0.05, 0.95, 0.80])
    waist, crown = np.array([0.05, 0.62, 0.98]), np.array([0.36, 0.26, 0.92])
    for base, sway, tall, strength in ((0.60, 0.26, 0.36, 0.62), (0.47, 0.20, 0.30, 0.42), (0.70, 0.12, 0.22, 0.34)):
        line = base + sway * (_smooth(rng, width, 210) - 0.5) + 0.05 * (_smooth(rng, width, 60) - 0.5)
        rays = 0.45 + 0.55 * _smooth(rng, width, 7) * (0.5 + 0.5 * _smooth(rng, width, 34))
        reach = tall * (0.55 + 0.75 * _smooth(rng, width, 26))
        above = line[None, :] - v
        curtain = np.where(above > 0, np.exp(-np.clip(above, 0, 9) / reach[None, :] * 2.1), 0)
        edge = np.clip(above / 0.045, 0, 1)
        curtain = curtain * edge * edge * (3 - 2 * edge) * rays[None, :] * _smooth(rng, width, 300)[None, :]
        up = np.clip(above / tall, 0, 1)[..., None]
        colour = np.where(up < 0.45, foot + (waist - foot) * up / 0.45, waist + (crown - waist) * (up - 0.45) / 0.55)
        sky += strength * 1.5 * curtain[..., None] * colour

    for i, (level, rough) in enumerate(((0.80, 0.10), (0.86, 0.11), (0.93, 0.09))):
        ridge = level - rough * (_smooth(rng, width, 120 - 26 * i) - 0.5) - 0.018 * _smooth(rng, width, 15)
        hill = np.array([0.085, 0.165, 0.265]) * (0.92 - 0.33 * i)
        haze = hill + np.array([0.05, 0.12, 0.15]) * np.exp(-np.clip(v - ridge[None, :], 0, 1) * 16)[..., None] * (1 - 0.3 * i)
        inside = np.clip((v - ridge[None, :]) * height / 1.6, 0, 1)[..., None]
        sky = sky * (1 - inside) + haze * inside

    grain = (rng.random((height, width, 1)) - 0.5) / 255  # or the dark sky shows steps
    rgb = (np.clip(sky + grain, 0, 1) ** 0.94 * 255 + 0.5).astype(np.uint8)
    pixels = np.dstack([rgb[..., ::-1], np.full((height, width, 1), 255, np.uint8)])
    return QImage(pixels.tobytes(), width, height, 4 * width, QImage.Format_RGB32).copy()
