# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Finding things in pictures: Rust sees what Python sees, and how much quicker it is.

    cargo build --release -p lightsuit-sight --example seen
    python tests/compare_sight.py [seeds]          the same questions about the same pictures to both
    python tests/compare_sight.py speed [times]    how long each takes for a picture of 1920 x 1080

A script makes the pictures: shapes, gradients, noise, text, windows, in many sizes. Nobody's screen is in them.

Both have to say the same, to the last digit, with two exceptions. How much a place looks like a sample may differ by a
millionth, because Python works it out by way of a Fourier transform, which rounds many times. And where two colours
fill exactly as many pixels, numpy leaves open which comes first, so numpy is told here to keep their order.
"""

from __future__ import annotations

import random
import struct
import subprocess
import sys
import tempfile
import time
import types
from pathlib import Path

import numpy as np
from locked_in import ROOT, built, lock_in
from PIL import Image, ImageDraw, ImageFont

sys.path.insert(0, str(ROOT / "src"))

from lightsuit import explore, finders, screen  # noqa: E402
from lightsuit.screen import Shot, edge_density, same_spot  # noqa: E402
from lightsuit.vision import Item  # noqa: E402

NEAR = 1e-6
BLUE, RED, GREEN = (51, 153, 255), (220, 40, 40), (60, 200, 90)

finders.np = types.SimpleNamespace(**{k: getattr(np, k) for k in dir(np)})
finders.np.argsort = lambda values, kind="stable": np.argsort(values, kind="stable")
clock = types.SimpleNamespace(perf_counter=lambda: clock.now, now=0.0)
finders.time = clock


# --- pictures ----------------------------------------------------------------------------------------------------


def as_pixels(image: Image.Image) -> np.ndarray:
    return np.ascontiguousarray(np.array(image.convert("RGBA"))[:, :, [2, 1, 0, 3]])


def fonts(size: int):
    return ImageFont.truetype("segoeui.ttf", size)


def some_color(pick: random.Random) -> tuple[int, int, int]:
    return pick.choice([BLUE, RED, GREEN, (250, 250, 250), (20, 20, 20), tuple(pick.randrange(256) for _ in range(3))])


def a_ground(pick: random.Random, size: tuple[int, int]) -> Image.Image:
    kind = pick.random()
    if kind < 0.5:
        return Image.new("RGB", size, some_color(pick))
    if kind < 0.8:  # a gradient
        a, b = np.array(some_color(pick)), np.array(some_color(pick))
        way = np.linspace(0, 1, size[pick.random() < 0.5])
        rows = a + (b - a) * way[:, None]
        px = np.broadcast_to(rows[None] if len(way) == size[0] else rows[:, None], (size[1], size[0], 3))
        return Image.fromarray(px.astype(np.uint8))
    noise = np.random.default_rng(pick.randrange(1 << 30)).integers(0, 256, (size[1], size[0], 3), np.uint8)
    return Image.fromarray(noise if kind > 0.92 else noise // 16 + 100)


def a_game(pick: random.Random, size: tuple[int, int], many: int = 40) -> Image.Image:
    """Shapes in a few colours, some of them moving on edges, and some words."""
    image = a_ground(pick, size)
    draw = ImageDraw.Draw(image)
    colors = [some_color(pick) for _ in range(4)]
    for _ in range(pick.randrange(many)):
        x, y = pick.randrange(size[0]), pick.randrange(size[1])
        w, h = pick.choice([(1, 1), (3, 2), (16, 16), (40, 40), (90, 24), (200, 6), (7, 120)])
        box, color = (x, y, x + w, y + h), pick.choice(colors)
        match pick.randrange(5):
            case 0: draw.rectangle(box, fill=color)
            case 1: draw.ellipse(box, fill=color)
            case 2: draw.rounded_rectangle(box, min(w, h) // 3, outline=color, width=2)
            case 3: draw.line(box, fill=color, width=3)
            case 4: draw.text((x, y), pick.choice(["Score: 1,200", "Start", "x", "Level 3"]), color, fonts(pick.choice([9, 14, 24])))
    return image


def a_window(pick: random.Random, size: tuple[int, int]) -> Image.Image:
    """Rows of text, buttons and small pictures, as in most programs."""
    image = Image.new("RGB", size, pick.choice(["#ffffff", "#202124", "#f3f3f3"]))
    draw, dark = ImageDraw.Draw(image), image.getpixel((0, 0))[0] < 128
    for y in range(8, size[1], 22):
        x = pick.randrange(8, 60)
        while x < size[0] and pick.random() < 0.9:
            word = "".join(pick.choice("abcdefghiklmnoprstuvw") for _ in range(pick.randrange(2, 11)))
            draw.text((x, y), word, "#e8eaed" if dark else "#1f1f1f", fonts(13))
            x += 8 * len(word) + 10
            if pick.random() < 0.05:
                draw.rounded_rectangle((x, y - 2, x + 90, y + 20), 5, fill=pick.choice([BLUE, GREEN, (90, 90, 90)]))
                x += 110
    return image


def unkind(pick: random.Random, size: tuple[int, int]) -> Image.Image:
    """Nearly every place in it looks a little like every other one, such as in a sky or in a pattern."""
    y, x = np.mgrid[0 : size[1], 0 : size[0]]
    light = pick.choice([
        lambda: x * 255 / size[0], lambda: (x + 2 * y) * 255 / (size[0] + 2 * size[1]), lambda: 127 + 120 * np.sin(x / 9) * np.cos(y / 7),
        lambda: np.hypot(x - size[0] / 3, y - size[1] / 2) * 255 / sum(size), lambda: (x // 8 + y // 8) % 2 * 200, lambda: x // 3 % 2 * 255,
    ])()  # fmt: skip
    # With a little grain, or two places look exactly alike and rounding decides in Python which one comes first.
    grain = np.random.default_rng(pick.randrange(99)).integers(0, 8, (size[1], size[0], 3))
    return Image.fromarray(np.clip(light[..., None] * [1, 0.9, 0.8] + grain, 0, 255).astype(np.uint8))


def moving(pick: random.Random, size: tuple[int, int], color, frames: int) -> list[Image.Image]:
    """The same things a little further on in each picture. Some come, some go."""
    ground = a_ground(pick, size)
    things = [[pick.randrange(size[0]), pick.randrange(size[1]), pick.choice([9, 18, 34, 60]), pick.randint(-9, 9), pick.randint(-9, 9),
               pick.randrange(4), pick.randrange(frames), pick.randrange(1, frames + 3)] for _ in range(pick.randint(1, 5))]  # fmt: skip
    pictures = []
    for frame in range(frames):
        draw = ImageDraw.Draw(image := ground.copy())
        for x, y, side, dx, dy, shape, start, lasts in things:
            if start <= frame < start + lasts:
                box = (x + dx * frame, y + dy * frame, x + dx * frame + side, y + dy * frame + side)
                match shape:
                    case 0: draw.rectangle(box, fill=color)
                    case 1: draw.ellipse(box, fill=color)
                    case 2: draw.ellipse(box, outline=color, width=4)
                    case 3: draw.text(box[:2], "Start", color, fonts(18))
        pictures.append(image)
    return pictures


def a_scene(pick: random.Random, size: tuple[int, int], frames: int) -> list[Image.Image]:
    """A game: figures that move by themselves or from one picture on, some that come or go, and a score."""
    ground = Image.new("RGB", size, pick.choice(["#101418", "#f0f0f0", "#204060"])) if pick.random() < 0.7 else a_ground(pick, size)
    figures = [
        (pick.randrange(size[0]), pick.randrange(size[1]), *pick.choice([(24, 24), (60, 14), (40, 70), (120, 40), (9, 9)]), some_color(pick),
         pick.choice([0, 0, 2, 9, -14, 40]), pick.choice([0, 0, 3, -8, 25]), pick.randrange(frames), pick.choice([0, 0, 0, 2]), pick.choice([99, 99, 99, 3]))
        for _ in range(pick.randint(2, 9))
    ]  # fmt: skip
    pictures = []
    for frame in range(frames):
        draw = ImageDraw.Draw(image := ground.copy())
        for x, y, w, h, color, dx, dy, begins, comes, goes in figures:
            if comes <= frame < goes:
                x, y = x + dx * max(frame - begins, 0), y + dy * max(frame - begins, 0)
                draw.rectangle((x, y, x + w, y + h), fill=color)
                draw.ellipse((x + 2, y + 2, x + 6, y + 6), fill="#ffffff")
        draw.text((8, 4), f"Score: {frame // 2 * 10}", "#ffcc00", fonts(16))
        pictures.append(image)
    return pictures


# --- the same questions to Python -----------------------------------------------------------------------------------


def digest(data: bytes) -> str:
    many = 0xCBF29CE484222325
    for byte in data:
        many = ((many ^ byte) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return f"{len(data)} {many:016x}"


def named(rgb) -> str:
    return "#%02x%02x%02x" % tuple(rgb)


def shown(patches) -> str:
    return "; ".join(f"{p.left} {p.top} {p.right} {p.bottom} {p.size} {p.x!r} {p.y!r}" for p in patches)


def thing(t: finders.Thing) -> str:
    return f"{int(t.left)} {int(t.top)} {int(t.width)} {int(t.height)} {int(t.spot[0])} {int(t.spot[1])}"


def shot(px: np.ndarray) -> Shot:
    return Shot(px.tobytes(), px.shape[1], px.shape[0])


def a_mask(q, all_) -> np.ndarray:
    px, rgb = all_[q.whole()], q.color()
    tolerance, step = q.whole(), q.whole()
    return finders.color_mask(rgb, tolerance)(px, step)


def change(moved, gone, new) -> str:
    went = ", ".join(f"{t.color} {t.size} {t.by} {shown([t.was])} -> {shown([t.now])}" for t in moved)
    others = (", ".join(f"{color} {shown([p])}" for color, p in there) for there in (gone, new))
    return "moved {}; gone {}; new {}".format(went, *others)


def there(x: float, y: float) -> tuple[float, float]:
    return 2 * x + 1, 2 * y + 1


def read(px: np.ndarray) -> list[Item]:
    high, wide = px.shape[:2]
    return [Item("text", "Score", 0, 0, wide / 4, high / 8), Item("text", str(int(px[..., 1].sum(dtype=np.int64)) % 7), wide / 2, high / 2, wide / 4, high / 8)]


def until_settled(q, all_) -> str:
    """How often it has looked until it had enough, with a clock and a screen of our own."""
    limit, first = q.number(), q.whole()
    looks = [(q.whole(), q.whole() == 1, q.number(), q.number(), q.number()) for _ in range(len(q.parts) // 5)]
    now = iter([0.0, *(time for look in looks for time in look[2:])])
    answers, pictures, seen = iter([look[1] for look in looks]), iter([look[0] for look in looks]), []
    a_shot = lambda n: Shot(all_[n].tobytes(), all_[n].shape[1], all_[n].shape[0], frame_id=n)  # noqa: E731
    grab = lambda: (seen.append(1), a_shot(next(pictures)))[1]  # noqa: E731
    usual, screen.time = screen.time, types.SimpleNamespace(monotonic=lambda: next(now), sleep=lambda s: None)
    try:
        screen.settled(types.SimpleNamespace(grab=grab), a_shot(first), limit, lambda: next(answers))
    except StopIteration:
        return "never"
    finally:
        screen.time = usual
    return str(len(seen))


def clicks(find, q, all_) -> str:
    out, done = [], []
    while q.parts:
        px, clock.now = all_[q.whole()], q.number()
        for _ in range(20):
            found, done = find(px, done)
            out.append(f"[{thing(found) if found else 'nothing'}: {', '.join(map(thing, done))}] ")
            if found is None:
                break
            found.clicked = clock.now
            done.append(found)
    return "".join(out)


class Question:
    def __init__(self, line: str) -> None:
        self.what, *self.parts = line.split()

    def number(self) -> float:
        return float(self.parts.pop(0))

    def whole(self) -> int:
        return int(self.number())

    def color(self) -> tuple[int, int, int]:
        return self.whole(), self.whole(), self.whole()

    def part(self, all_) -> np.ndarray:
        px, left, top, right, bottom = all_[self.whole()], *(self.whole() for _ in range(4))
        return px[top:bottom, left:right].copy()


def by_python(line: str, all_: list[np.ndarray]) -> str:
    q = Question(line)
    match q.what:
        case "mask":
            mask = a_mask(q, all_)
            return f"{mask.shape[1]} {mask.shape[0]} {digest(mask.tobytes())}"
        case "patches":
            mask = a_mask(q, all_)
            return shown(finders.patches(mask, q.number()))
        case "main":
            return " ".join(f"{named(rgb)} {share!r}" for rgb, share in finders.main_colors(all_[q.whole()], q.whole()))
        case "made":
            return " | ".join(f"{named(rgb)}: {shown(there)}" for rgb, there in finders.made_of(all_[q.whole()], q.whole(), q.number()))
        case "nearest":
            found = finders.nearest_color(all_[q.whole()], q.color(), q.whole())
            return named(found) if found else "none"
        case "changed":
            more = q.whole()
            mask = finders.changed([all_[q.whole()] for _ in q.parts.copy()], more)
            return f"{mask.shape[1]} {mask.shape[0]} {digest(mask.tobytes())}"
        case "thumbnail":
            return digest(shot(all_[q.whole()]).thumbnail().tobytes())
        case "density":
            return digest(edge_density(shot(all_[q.whole()]).image(q.whole())))
        case "color":
            px, x, y = all_[q.whole()], q.whole(), q.whole()
            return named(px[y, x, 2::-1].tolist())
        case "spot":
            before, spot = shot(all_[q.whole()]), (q.number(), q.number())
            return str(bool(same_spot(before, spot, shot(all_[q.whole()]), (q.number(), q.number())))).lower()
        case "like":
            sample, least, px = q.part(all_), q.number(), all_[q.whole()]
            try:
                score = finders.likeness(sample)(px)
            except ValueError:
                return "flat"
            if score is None:
                return ""
            colors, (rows, columns) = finders.same_colors(sample), np.nonzero(score >= least)
            same = lambda x, y: str(bool((x + y) % 8 == 0 and colors(px, x, y))).lower()  # noqa: E731 - there can be very many
            return "; ".join(f"{x} {y} {float(score[y, x])!r} {same(x, y)}" for y, x in zip(rows.tolist(), columns.tolist()))
        case "apart":
            watch, before, after = explore.Watcher(q.number()), all_[q.whole()][::2, ::2], all_[q.whole()][::2, ::2]
            found = watch.apart(before, after)
            return f"{change(*found)} = {explore.what_changed(watch, *found, there)}"
        case "effect":
            watch, quiet, during = explore.Watcher(q.number()), q.number(), q.number()
            a, b, c, d = (all_[q.whole()][::2, ::2] for _ in range(4))
            once, again = watch.effect([a, b, c], quiet, during), watch.effect([b, c, d], quiet, during)
            both, by_itself = explore.in_both(once[0], again[0]), watch.rest(c, d)
            told = explore.what_moved(both, most=2), explore.what_moved(by_itself, during, there)
            doubts = " ".join(str(watch.doubtful(moved)).lower() for moved in (once[0], both))
            return f"{change(*once)} | {change(*again)} | {doubts} | {' | '.join(told)}"
        case "steps":
            watch, steps = explore.Watcher(q.number()), explore.Steps((q.whole(), q.whole(), q.whole(), q.whole()))
            while q.parts:
                what, px = q.parts.pop(0), all_[q.whole()]
                steps.rest(px) if what == "rest" else steps.add(what, px)
            lines = steps.tell(watch, lambda watch, *found: explore.what_changed(watch, *found, there), read)
            return f"{str(not steps).lower()} {str(steps.waiting).lower()} {' / '.join(lines)}"
        case "settle":
            return until_settled(q, all_)
        case "find":
            return clicks(finders.color_finder(q.color(), q.whole()), q, all_)
        case "image":
            sample, threshold = q.part(all_), q.number()
            try:
                return clicks(finders.image_finder(sample, threshold), q, all_)
            except ValueError:
                return "flat"


def by_rust(lines: list[str], all_: list[np.ndarray], *times: int) -> list[str]:
    with tempfile.TemporaryDirectory() as folder:
        with open(file := Path(folder) / "pictures", "wb") as out:
            for px in all_:
                out.write(struct.pack("<II", px.shape[1], px.shape[0]) + px.tobytes())
        done = subprocess.run([built("lightsuit-sight", "examples/seen.exe"), file, *map(str, times)], input="\n".join(lines), capture_output=True, text=True)
    if done.returncode:
        raise SystemExit(f"It ended with {done.returncode}: {done.stderr[-1500:]}")
    return done.stdout.split("\n")[: len(lines)]


def alike(line: str, python: str, rust: str) -> bool:
    if line.startswith("settle"):  # Rust goes on answering after it had enough
        said = rust.split()
        return python == (str(said.index("true") + 1) if "true" in said else "never")
    if python == rust or not line.startswith("like") or "flat" in (python, rust):
        return python == rust
    least = Question(line).parts[5]
    a, b = ({tuple(p.split()[:2]): p.split()[2:] for p in said.split("; ") if p} for said in (python, rust))
    for place in a.keys() | b.keys():
        if place not in a or place not in b:  # right at the limit, one can be just above it and the other just below
            if abs(float((a.get(place) or b.get(place))[0]) - float(least)) > NEAR:
                return False
        elif abs(float(a[place][0]) - float(b[place][0])) > NEAR or a[place][1] != b[place][1]:
            return False
    return True


# --- questions ------------------------------------------------------------------------------------------------------

SIZES = [(1, 1), (2, 3), (7, 5), (33, 17), (96, 54), (97, 55), (200, 150), (481, 271), (640, 480), (1023, 577), (1366, 768), (1920, 1080)]


def part_with_something(pick: random.Random, px: np.ndarray, wide: int, high: int) -> str:
    """The sides of a part that is not all one colour, if there is one."""
    height, width = px.shape[:2]
    for _ in range(60):
        x, y = pick.randrange(width - wide + 1), pick.randrange(height - high + 1)
        if px[y : y + high, x : x + wide, 1].std() > 12:
            break
    return f"{x} {y} {x + wide} {y + high}"


def ask_about(seed: int) -> tuple[list[np.ndarray], list[str]]:
    pick, all_, lines = random.Random(seed), [], []

    def add(image: Image.Image) -> int:
        all_.append(as_pixels(image))
        return len(all_) - 1

    def color() -> str:
        return " ".join(map(str, some_color(pick)))

    for size in pick.sample(SIZES, 5):
        n = add(pick.choice([a_game, a_game, a_window])(pick, size))
        px, (w, h) = all_[n], size
        lines += [f"mask {n} {color()} {pick.choice([1, 26, 30, 80])} {step}" for step in (1, 2, 3)]
        lines += [f"patches {n} {color()} {pick.choice([26, 60])} {step} {pick.choice([1, 5, 20.5])}" for step in (1, 2)]
        near = " ".join(str(min(int(c) + pick.randrange(60), 255)) for c in px[pick.randrange(h), pick.randrange(w), 2::-1])
        lines += [f"main {n} 12", f"main {n} 3", f"made {n} 16 20", f"made {n} {pick.randrange(40)} 1", f"nearest {n} {color()} 12"]
        lines += [f"nearest {n} {near} 1", f"nearest {n} {near} 12"]
        lines += [f"thumbnail {n}", f"density {n} 1280", f"density {n} 300", f"color {n} {pick.randrange(w)} {pick.randrange(h)}"]
        other = px.copy()
        other[pick.randrange(h) :, pick.randrange(w) :, :3] ^= pick.choice([8, 24, 32, 255])
        all_.append(other)
        lines += [f"changed {pick.choice([0, 24, 60])} {n} {n + 1}", f"changed 24 {n} {n + 1} {n}", f"changed 24 0 {n}"]
        for _ in range(3):
            x, y = pick.uniform(0, w), pick.uniform(0, h)
            lines.append(f"spot {n} {x} {y} {n + pick.randrange(2)} {x + pick.choice([0, 0, 1, 7])} {y}")
        if min(size) > 8:
            for _ in range(2):
                part = part_with_something(pick, px, pick.randint(4, min(w, 90)), pick.randint(4, min(h, 90)))
                lines.append(f"like {n} {part} {pick.choice([0.5, 0.7, 0.9])} {n + pick.randrange(2)}")
    for size in pick.sample(SIZES[4:], 2):
        rgb, now = some_color(pick), 0.0
        first = [add(image) for image in moving(pick, size, rgb, 8)]
        grain = np.random.default_rng(seed).integers(0, 4, (size[1], size[0], 3), np.uint8)
        for n in first:  # or two places can look exactly alike, and rounding decides in Python which one comes first
            all_[n][..., :3] ^= grain
        times = [f"{n} {(now := now + pick.choice([0.01, 0.03, 0.2])):.2f}" for n in first]
        lines.append(f"find {' '.join(map(str, rgb))} 26 {' '.join(times)}")
        for n in first[:3]:
            part = part_with_something(pick, all_[n], pick.randint(8, 50), pick.randint(8, 50))
            lines.append(f"image {n} {part} {pick.choice([0.6, 0.8, 0.9])} {' '.join(times)}")
    for size in SIZES[6:8]:  # Python takes up to 20 seconds for larger ones
        n, (w, h) = add(unkind(pick, size)), size
        wide, high = pick.choice([(40, 30), (90, 90), (150, 70), (17, 120)])
        part = f"{(x := pick.randrange(w - wide))} {(y := pick.randrange(h - high))} {x + wide} {y + high}"
        lines += [f"like {n} {part} {least} {n}" for least in (pick.choice([0.5, 0.7]), 0.95)] + [f"image {n} {part} 0.9 {n} 0 {n} 1"]
        lines += [f"made {n} 16 20", f"patches {n} {color()} 60 1 5"]
    for size in pick.sample(SIZES[6:], 2):
        first = [add(image) for image in a_scene(pick, size, 6)]
        for _ in range(3):
            a, b = pick.sample(first, 2)
            lines.append(f"apart {pick.choice([0.5, 1, 1.25, 2])} {a} {b}")
        lines.append(f"effect {pick.choice([1, 1.5])} 0.25 {pick.choice([0.25, 0.35])} {' '.join(map(str, first[:4]))}")
        lines.append(f"effect 1 0.25 0.25 {' '.join(map(str, first[2:6]))}")
        area = pick.choice([(0, 0, 1 << 15, 1 << 15), (10, 7, size[0] - 30, size[1] - 1)])
        doing = [f"{pick.choice(['left', 'right', 'rest', 'rest', 'click'])} {n}" for n in sorted(pick.choices(first, k=9))]
        lines.append(f"steps {pick.choice([1, 1.5])} {' '.join(map(str, area))} left {first[0]} {' '.join(doing)} rest {first[-1]}")
        lines.append(f"steps 1 {' '.join(map(str, area))} " + " ".join(f"{key} {n} rest {n + 1}" for key, n in zip(("left", "right", "left", "up"), first)))
        now, looks = 0.0, []
        for _ in range(30):
            asked = now + 0.03
            known = asked + pick.choice([0.001, 0.001, 0.05])
            now = known + pick.choice([0.004, 0.02])
            looks.append(f"{pick.choice(first) if pick.random() < 0.3 else first[-1]} {int(pick.random() < 0.9)} {asked:.4f} {known:.4f} {now:.4f}")
        lines.append(f"settle {pick.choice([0.5, 1.6])} {first[0]} {' '.join(looks)}")
    return all_, lines


def compare(seeds: int) -> None:
    asked = different = 0
    for seed in range(seeds):
        all_, lines = ask_about(seed)
        for line, rust in zip(lines, by_rust(lines, all_), strict=True):
            asked += 1
            if not alike(line, python := by_python(line, all_), rust):
                different += 1
                if different <= 12:
                    size = "x".join(map(str, all_[-1].shape[1::-1]))
                    at = next((i for i, (a, b) in enumerate(zip(python, rust)) if a != b), min(len(python), len(rust)))
                    print(f"  seed {seed}, the last picture {size}: {line[:150]}\n    Python  {python[max(at - 60, 0) : at + 90]}\n    Rust    {rust[max(at - 60, 0) : at + 90]}")
        print(f"{asked} questions about the pictures of {seed + 1} seeds, {different} different answers", flush=True)
    sys.exit(bool(different))


# --- speed ----------------------------------------------------------------------------------------------------------------


def speed(times: int) -> None:
    pick, size = random.Random(5), (1920, 1080)
    game = a_game(pick, size, 90)
    ImageDraw.Draw(game).ellipse((900, 500, 960, 560), fill=BLUE)
    window = a_window(pick, size)
    all_ = [as_pixels(game), as_pixels(window), as_pixels(a_game(pick, size, 90)), *map(as_pixels, a_scene(pick, size, 5)[-2:])]
    blue, word = "51 153 255", part_with_something(pick, all_[1], 70, 20)
    lines = {
        "a colour, every pixel": f"mask 0 {blue} 26 1", "a colour, every third pixel": f"mask 0 {blue} 26 3", "the next thing of a colour": f"find {blue} 26 0 0",
        "patches of a colour, every second pixel": f"patches 0 {blue} 30 2 5", "patches in a page of text": "patches 1 31 31 31 60 2 5",
        "a small picture (60 x 60) in a game": "image 0 898 498 958 558 0.9 0 0", "a word (70 x 20) in a page of text": f"image 1 {word} 0.9 1 0",
        "all that is like it (0.5), in a game": "like 0 898 498 958 558 0.5 0", "all that is like it (0.5), in text": f"like 1 {word} 0.5 1",
        "main colours": "main 0 12", "main colours and their patches": "made 0 16 20", "the same in a page of text": "made 1 16 20",
        "the nearest colour": f"nearest 0 {blue} 12", "what changed between two pictures": "changed 24 0 2", "whether anything changed": "thumbnail 0",
        "where text and edges are": "density 0 1280", "what moved between two pictures": "apart 1 3 4",
    }  # fmt: skip
    print(f"{'1920 x 1080, median of ' + str(times):44}{'Python':>11}{'Rust':>12}{'':8}{'the quickest of them':>28}")
    for name, line in lines.items():
        slow = sorted(how_long(line, all_) for _ in range(max(times // 3, 3)))
        a, b = slow[len(slow) // 2], slow[0]
        c, d = map(float, by_rust([line], all_, times)[0].split())
        print(f"{name:44}{a * 1e3:8.2f} ms{c * 1e3:9.3f} ms{a / c:7.0f}x{b * 1e3:12.2f} ms{d * 1e3:9.3f} ms", flush=True)


_ready: dict = {}


def how_long(line: str, all_: list[np.ndarray]) -> float:
    """Without what is done only once for each finder, and without the making of texts."""
    q = Question(line)
    if line not in _ready:
        px = all_[0 if q.what in ("find", "changed") else int(line.split()[1])]
        match q.what:
            case "find":
                find = finders.color_finder(q.color(), q.whole())
                _ready[line] = lambda: find(all_[0], [])
            case "image":
                sample, threshold, now = q.part(all_), q.number(), all_[q.whole()]
                look = finders.image_finder(sample, threshold)
                _ready[line] = lambda: look(now, [])
            case "like":
                sample, least, now = q.part(all_), q.number(), all_[q.whole()]
                score = finders.likeness(sample)
                _ready[line] = lambda: np.nonzero(score(now) >= least)
            case "mask":
                mask, step = finders.color_mask((q.whole(), q.color())[1], q.whole()), q.whole()
                _ready[line] = lambda: mask(px, step)
            case "patches":
                mask, step, least = finders.color_mask((q.whole(), q.color())[1], q.whole()), q.whole(), q.number()
                _ready[line] = lambda: finders.patches(mask(px, step), least)
            case "main":
                _ready[line] = lambda: finders.main_colors(px)
            case "made":
                _ready[line] = lambda: finders.made_of(px)
            case "nearest":
                _ready[line] = lambda: finders.nearest_color(px, BLUE)
            case "changed":
                _ready[line] = lambda: finders.changed([all_[0], all_[2]])
            case "apart":
                before, after = all_[3][::2, ::2], all_[4][::2, ::2]
                _ready[line] = lambda: explore.Watcher(1).apart(before, after)
            case "thumbnail":
                one = shot(px)
                _ready[line] = lambda: one.thumbnail()
            case "density":
                other = shot(px)
                _ready[line] = lambda: edge_density(other.image(1280))
    began = time.perf_counter()
    _ready[line]()
    return time.perf_counter() - began


if __name__ == "__main__":
    lock_in()
    if sys.argv[1:2] == ["speed"]:
        speed(int([*sys.argv, 15][2]))
    else:
        compare(int([*sys.argv, 5][1]))
