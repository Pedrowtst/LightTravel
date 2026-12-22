# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Render the Lightsuit logo and write every file the product uses.

    python assets/logo/build.py            needs Blender 5 (or BLENDER=path to it)
"""

import os
import shutil
import subprocess
import tempfile
from pathlib import Path

import numpy as np
from PIL import Image

HERE = Path(__file__).resolve().parent
ASSETS = HERE.parent
# Small icons get their own drawing: whiter, with a smaller visor and a bigger light in it.
LARGE = dict(pixels=1400, samples=420)
SMALL = dict(
    ears=0, wide=0.84, tall=0.66, yaw=-12, pitch=-6, horizon=0.235,
    cursor=0.0042, cursor_x=-0.01, cursor_z=0, lamp=3, fill=160.0,
)  # fmt: skip


def blender() -> str:
    found = os.environ.get("BLENDER") or shutil.which("blender")
    for base in Path(os.environ.get("ProgramFiles", "")).glob("Blender Foundation/Blender */blender.exe"):
        found = found or str(base)
    if not found:
        raise SystemExit("Blender was not found. Set BLENDER to the path of blender.exe.")
    return found


def picture(folder: Path, name: str, **settings) -> np.ndarray:
    out = folder / f"{name}.png"
    given = [f"{k}={v}" for k, v in (settings | {"out": out}).items()]
    command = [blender(), "-b", "--factory-startup", "-P", str(HERE / "helmet.py"), "--", *given]
    subprocess.run(command, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    if not out.is_file():
        raise SystemExit(f"Blender did not draw {name}.")
    return np.asarray(Image.open(out).convert("RGBA"), float) / 255


def blur(light: np.ndarray, radius: float) -> np.ndarray:
    fx, fy = np.fft.rfftfreq(light.shape[1])[None], np.fft.fftfreq(light.shape[0])[:, None]
    pass_ = np.exp(-2 * (np.pi * radius) ** 2 * (fx**2 + fy**2))
    layers = [np.fft.irfft2(np.fft.rfft2(light[..., c]) * pass_, light.shape[:2]) for c in range(3)]
    return np.stack(layers, -1)


def helmet(folder: Path, name: str, **settings) -> Image.Image:
    """One finished helmet. The light is drawn twice so that it can bloom into the glass."""
    image = picture(folder, name, **settings)
    if settings.get("lit", 1):
        light = picture(folder, name + "-light", **settings | {"only_light": 1, "samples": 64})
        light, size = np.clip((light[..., :3] * light[..., 3:]) ** 2.2, 0, 1), len(light)
        bloom = sum(share * blur(light, size / r) for share, r in ((0.34, 90), (0.26, 32), (0.12, 12)))
        color = 1 - (1 - image[..., :3] ** 2.2) * (1 - np.clip(bloom, 0, 1))
        image = np.dstack([color ** (1 / 2.2), image[..., 3]])
    return Image.fromarray((image * 255 + 0.5).clip(0, 255).astype(np.uint8), "RGBA")


def framed(image: Image.Image, like: Image.Image, air: float = 0.0) -> Image.Image:
    """Cut to a square around `like`, so that two pictures of it line up exactly."""
    left, top, right, bottom = like.getchannel("A").point(lambda v: 255 * (v > 12)).getbbox()
    side = round(max(right - left, bottom - top) * (1 + 2 * air))
    x, y = (left + right - side) // 2, (top + bottom - side) // 2
    return image.crop((x, y, x + side, y + side))


def main() -> None:
    with tempfile.TemporaryDirectory() as temp:
        folder = Path(temp)
        large = helmet(folder, "large", **LARGE)
        small = helmet(folder, "small", **SMALL)
        empty = helmet(folder, "empty", **SMALL, lit=0)
    large, small, empty = framed(large, large, 0.01), framed(small, small), framed(empty, small)
    resize = lambda image, size: image.resize((size, size), Image.LANCZOS)
    resize(large, 1024).save(ASSETS / "lightsuit.png", optimize=True)
    resize(small, 192).save(ASSETS / "helmet.png", optimize=True)
    resize(empty, 192).save(ASSETS / "helmet-empty.png", optimize=True)
    sizes = [(s, resize(small if s < 40 else large, s)) for s in (16, 20, 24, 32, 40, 48, 64, 96, 128, 256)]
    biggest = sizes[-1][1]
    biggest.save(
        ASSETS / "lightsuit.ico", sizes=[(s, s) for s, _ in sizes],
        append_images=[image for _, image in sizes[:-1]],
    )  # fmt: skip
    print("Wrote", ", ".join(p.name for p in sorted(ASSETS.glob("*.*"))))


if __name__ == "__main__":
    main()
