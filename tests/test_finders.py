# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Finding a colour or a small picture: each thing gets one click, and the click lands on it."""

import time
import unittest
from types import SimpleNamespace

import numpy as np
from PIL import Image, ImageDraw, ImageFont

from lightsuit.explore import _news
from lightsuit.finders import (
    changed,
    color_finder,
    color_mask,
    image_finder,
    made_of,
    main_colors,
    nearest_color,
    patches,
)
from lightsuit.vision import Item

BLUE = (51, 153, 255)
SIDE, CELL = 16, 18


def grid(*lit: int) -> np.ndarray:
    """The grid test, small: squares with a line of one pixel between them."""
    px = np.full((SIDE * CELL, SIDE * CELL, 4), 20, np.uint8)
    for n in lit:
        y, x = (k * CELL for k in divmod(n, SIDE))
        px[y + 1 : y + CELL, x + 1 : x + CELL, :3] = BLUE[::-1]
    return px


def drawn(draw, size=(400, 300)) -> np.ndarray:
    image = Image.new("RGB", size, "#141414")
    draw(ImageDraw.Draw(image))
    return np.ascontiguousarray(np.array(image.convert("RGBA"))[:, :, [2, 1, 0, 3]])


def clicked_until_nothing_is_left(find, *pictures: np.ndarray) -> list[tuple[int, int]]:
    """What gets a click, when these pictures follow each other at once."""
    spots, done = [], []
    for px in pictures:
        while True:
            thing, done = find(px, done)
            if thing is None:
                break
            spots.append(thing.spot)
            thing.clicked = time.perf_counter()
            done.append(thing)
    return spots


class Colours(unittest.TestCase):
    def setUp(self):
        self.find = color_finder(BLUE)

    def test_the_next_square_is_hit_while_the_last_one_is_still_lit(self):
        rng = np.random.default_rng(7)
        pairs = [rng.choice(SIDE * SIDE, 2, replace=False) for _ in range(600)]
        beside = [(n, m) for n in (0, 17, 119) for m in (n + 1, n + SIDE, n + SIDE + 1)]
        for last, lit in [*pairs, *beside]:
            old, _ = self.find(grid(last), [])
            thing, still = self.find(grid(last, lit), [old])
            x, y = thing.spot
            self.assertEqual(y // CELL * SIDE + x // CELL, lit, (last, lit))
            self.assertEqual(still, [old])
            thing, still = self.find(grid(lit), [old])
            self.assertIsNotNone(thing)
            self.assertEqual(still, [], "the last one has gone")

    def test_a_square_that_is_half_gone_does_not_count_again(self):
        for half in (np.s_[:45], np.s_[45:], np.s_[:, :153], np.s_[:, 153:]):
            old, _ = self.find(grid(40), [])
            px = grid(40, 200)
            px[half][:, :, :3][grid(40)[half][:, :, 0] != 20] = 20
            thing, _ = self.find(px, [old])
            self.assertEqual(thing.spot[1] // CELL * SIDE + thing.spot[0] // CELL, 200)

    def test_a_square_that_is_drawn_in_two_halves_gets_one_click(self):
        for square, half in ((250, np.s_[: 15 * CELL + 8]), (108, np.s_[:, : 12 * CELL + 5])):
            part = grid()
            part[half] = grid(square)[half]
            spots = clicked_until_nothing_is_left(self.find, part, grid(square), grid(square, 7), grid(7))
            self.assertEqual([y // CELL * SIDE + x // CELL for x, y in spots], [square, 7])

    def test_a_thing_right_beside_the_old_one_gets_its_click_too(self):
        def lit(*columns):
            px = np.full((80, 200, 4), 20, np.uint8)
            for n in columns:
                px[20:60, 40 * n : 40 * n + 40, :3] = BLUE[::-1]
            return px

        spots = clicked_until_nothing_is_left(self.find, lit(1), lit(1, 2), lit(2), lit(2))
        self.assertEqual([x // 40 for x, _ in spots], [1, 2], "once the old one has gone")
        first, _ = self.find(lit(1), [])
        first.clicked = time.perf_counter() - 1
        second, _ = self.find(lit(1, 2), [first])
        self.assertEqual(second.spot[0] // 40, 2, "or once the old one must be complete")

    def test_what_lights_up_where_the_start_button_was_gets_its_click(self):
        """In the same picture in which the button goes. Nothing else would change after that."""
        font = ImageFont.truetype("segoeui.ttf", 16)

        def button(d, colour=BLUE, **how):
            d.rounded_rectangle((100, 100, 196, 148), 24, fill=colour, **how)
            d.text((130, 112), "Start", "#141414" if colour else BLUE, font)

        for x in range(60, 200, 12):
            for y in range(64, 148, 7):
                square = drawn(lambda d, x=x, y=y: d.rectangle((x, y, x + 37, y + 37), fill=BLUE))
                spots = clicked_until_nothing_is_left(self.find, drawn(button), square, square)
                self.assertEqual(len(spots), 2, (x, y))
                self.assertTrue(x <= spots[1][0] < x + 38 and y <= spots[1][1] < y + 38, (x, y, spots))

        def covered(d):
            button(d)
            d.rectangle((150, 90, 260, 160), fill="#141414")

        outline = drawn(lambda d: button(d, None, outline=BLUE, width=2))
        words = drawn(lambda d: d.text((130, 112), "Start", BLUE, font))
        for after in ([drawn(covered), drawn(button)], [outline], [words]):  # still the same button
            pictures = drawn(button), *after, after[-1]
            self.assertEqual(len(clicked_until_nothing_is_left(self.find, *pictures)), 1)

    def test_everything_in_sight_gets_one_click(self):
        lit = [3, 9, 70, 200, 255]
        spots = clicked_until_nothing_is_left(self.find, grid(*lit), grid(*lit))
        self.assertEqual([y // CELL * SIDE + x // CELL for x, y in spots], lit)

    def test_something_that_moves_gets_one_click(self):
        for speed in ((1, 0), (0, 3), (5, 5), (-7, 4), (9, -9)):
            path = [(200 + speed[0] * k, 150 + speed[1] * k) for k in range(12)]
            ball = [drawn(lambda d, x=x, y=y: d.ellipse((x, y, x + 34, y + 34), fill=BLUE)) for x, y in path]
            self.assertEqual(len(clicked_until_nothing_is_left(self.find, *ball)), 1, speed)

    def test_something_that_moves_is_not_forgotten_when_another_one_appears(self):
        def balls(*places):
            return drawn(lambda d: [d.ellipse((x, y, x + 34, y + 34), fill=BLUE) for x, y in places])

        path = [(100 + 9 * k, 250 - 9 * k) for k in range(6)]
        pictures = [balls(at, *[(300, 20)] * (k > 2)) for k, at in enumerate(path)]
        spots = clicked_until_nothing_is_left(self.find, *pictures)
        self.assertEqual([x > 290 for x, _ in spots], [False, True])

    def test_the_click_lands_on_the_thing_itself(self):
        font = ImageFont.truetype("segoeui.ttf", 22)

        def ring(d):
            d.ellipse((60, 60, 160, 160), outline=BLUE, width=8)

        def button(d):
            d.rounded_rectangle((60, 60, 220, 110), 12, fill=BLUE)
            d.text((90, 70), "Continue", "white", font)

        for shape in (ring, button):
            px = drawn(shape)
            (x, y), *more = clicked_until_nothing_is_left(self.find, px)
            self.assertLess(np.abs(px[y, x, :3].astype(int) - BLUE[::-1]).max(), 26)
            self.assertEqual(more, [])

    def test_what_belongs_together_is_one_thing(self):
        def bars(d):  # a pause sign: two clicks would pause and go on
            d.rectangle((60, 60, 66, 84), fill=BLUE)
            d.rectangle((74, 60, 80, 84), fill=BLUE)

        def balloons(d):
            d.ellipse((60, 60, 120, 120), fill=BLUE)
            d.ellipse((134, 60, 194, 120), fill=BLUE)

        def words(size):
            font = ImageFont.truetype("segoeui.ttf", size)
            return lambda d: d.text((40, 60), "Read a whole story", BLUE, font)

        texts = [(words(size), 1) for size in range(14, 34, 2)]
        for n, (shape, things) in enumerate([(bars, 1), (balloons, 2), *texts]):
            self.assertEqual(len(clicked_until_nothing_is_left(self.find, drawn(shape))), things, n)

    def test_specks_are_nothing(self):
        px = np.full((300, 400, 4), 20, np.uint8)
        px[::40, ::40, :3] = BLUE[::-1]
        self.assertEqual(self.find(px, []), (None, []))
        px[130:160, 210:240, :3] = BLUE[::-1]
        self.assertTrue(all(abs(a - b) < 4 for a, b in zip(self.find(px, [])[0].spot, (225, 145))))


class Pictures(unittest.TestCase):
    def test_each_copy_gets_one_click_even_when_one_moves(self):
        rng = np.random.default_rng(4)
        icon = rng.integers(0, 255, (24, 30, 4), np.uint8)
        find, room = image_finder(icon), rng.integers(0, 90, (240, 320, 4), np.uint8)
        self.assertEqual(find(room, []), (None, []))

        def at(*places):
            px = room.copy()
            for x, y in places:
                px[y : y + 24, x : x + 30] = icon
            return px

        spots = clicked_until_nothing_is_left(
            find, at((60, 150)), at((66, 146)), at((72, 142), (200, 40)), at((200, 40))
        )
        self.assertEqual(spots, [(75, 162), (215, 52)])

    def test_a_flat_picture_is_refused(self):
        with self.assertRaises(ValueError):
            image_finder(np.full((20, 20, 4), 90, np.uint8))

    def test_a_look_alike_in_another_colour_is_another_thing(self):
        """These two reds and blues are equally bright, so only their colour tells them apart."""

        def signs(draw):
            for x, back, sign in ((20, "#d02020", "white"), (120, "#205be0", "white"), (220, "white", "#d02020")):
                draw.rounded_rectangle((x, 20, x + 60, 60), 8, back)
                draw.polygon([(x + 22, 28), (x + 22, 52), (x + 42, 40)], sign)

        px = drawn(signs)
        for x in (20, 120, 220):
            spots = clicked_until_nothing_is_left(image_finder(px[15:65, x - 5 : x + 65].copy()), px)
            self.assertEqual(spots, [(x + 30, 40)])


class Everything(unittest.TestCase):
    """All patches of a colour at once, for the programs that an AI writes."""

    def test_the_same_patches_as_by_walking_from_pixel_to_pixel(self):
        rng = np.random.default_rng(5)
        for _ in range(150):
            height, width = rng.integers(1, 22, 2)
            mask = rng.random((height, width)) < rng.choice([0.05, 0.3, 0.5, 0.62, 0.9])
            found = [(p.left, p.top, p.right, p.bottom, p.size, round(p.x, 6), round(p.y, 6)) for p in patches(mask)]
            self.assertEqual(sorted(found), walked(mask))
            self.assertEqual([p[4] for p in found], sorted((p[4] for p in found), reverse=True))

    def test_things_of_one_colour(self):
        px = drawn(lambda draw: [
            draw.ellipse((20, 20, 60, 60), "#d02020"), draw.rectangle((100, 40, 119, 49), "#d32323"),
            draw.rectangle((200, 100, 260, 160), "#20d020"), draw.point((5, 5), "#d02020"),
        ])  # fmt: skip
        found = patches(color_mask((208, 32, 32), 26)(px, 1), least=20)
        self.assertEqual([(p.left, p.top, p.right, p.bottom) for p in found], [(20, 20, 61, 61), (100, 40, 120, 50)])
        self.assertEqual((found[1].x, found[1].y, found[1].size), (109.5, 44.5, 200))

    def test_the_colour_that_comes_closest(self):
        """An AI guesses a colour by eye, and then its program finds nothing."""
        px = np.full((60, 80, 4), 255, np.uint8)
        px[10:30, 10:30, :3] = (0xE0, 0x7A, 0x1F)  # blue, green, red
        px[40:42, 40:42, :3] = (0xF6, 0x82, 0x3B)  # four pixels of an edge
        self.assertEqual(nearest_color(px, (0x3B, 0x82, 0xF6)), (0x1F, 0x7A, 0xE0))
        self.assertIsNone(nearest_color(px, (0, 160, 0)), "that is another colour, and no wrong guess")
        self.assertIsNone(nearest_color(px[40:42, 40:42].copy(), (0x3B, 0x82, 0xF6)))

    def test_each_thing_has_its_own_colour(self):
        """The bowl of a game was nearly as dark as the title bar, and an AI was told of the title bar only."""
        px = np.full((120, 200, 4), 255, np.uint8)
        px[:20, :, :3] = (0x20, 0x20, 0x1F)  # blue, green, red
        px[100:110, 60:100, :3] = (0x2E, 0x20, 0x16)
        found = {"%02x%02x%02x" % rgb: [(p.x, p.y) for p in there] for rgb, there in made_of(px)}
        self.assertEqual(found, {"ffffff": found["ffffff"], "1f2020": [(99.5, 9.5)], "16202e": [(79.5, 104.5)]})

    def test_what_has_changed(self):
        pictures = []
        for x in (10, 30, 30, 50):
            px = np.full((60, 100, 4), 255, np.uint8)
            px[20:30, x : x + 10, :3] = 40
            px[40:50, 60:80, :3] = 40
            pictures.append(px)
        there = changed(pictures)
        self.assertEqual([bool(there[12, x // 2]) for x in (14, 34, 54, 74)], [True, True, True, False])
        self.assertFalse(there[20:25].any(), "that one has never moved")
        self.assertFalse(changed([np.zeros((9, 9, 4), np.uint8), pictures[0]]).any(), "the window got another size")

    def test_a_new_number_is_told_whatever_moves_above_it(self):
        """In a game, the ball flies at the top and the points stand at the bottom."""
        before = np.zeros((60, 80, 4), np.uint8)
        after = before.copy()
        after[20:40, 30:50] = 255  # another digit
        step = SimpleNamespace(changed=(before, after), corner=(26, 26))  # where that part begins, in full pixels
        score = Item("text", "Points: 7", 10, 18, 60, 24)
        ball = patches(np.ones((9, 9), bool))[0]  # up to 18, 18, so above it and left of it
        said = _news(step, [ball], lambda picture: [score] if picture.any() else [])
        self.assertEqual(said, "; it now says “Points: 7”")

    def test_the_main_colours_are_exact(self):
        px = drawn(lambda draw: [
            draw.rectangle((0, 0, 199, 299), "#1f7ae0"), draw.rectangle((300, 0, 349, 99), "#e0a11f"),
        ])  # fmt: skip
        found = main_colors(px)
        self.assertEqual([rgb for rgb, _ in found], [(0x1F, 0x7A, 0xE0), (0x14, 0x14, 0x14), (0xE0, 0xA1, 0x1F)])
        self.assertAlmostEqual(found[0][1], 0.5, delta=0.01)


def walked(mask: np.ndarray) -> list[tuple]:
    left, found = {(int(y), int(x)) for y, x in zip(*np.nonzero(mask))}, []
    while left:
        start = left.pop()
        todo, part = [start], [start]
        while todo:
            y, x = todo.pop()
            for near in [(y + dy, x + dx) for dy in (-1, 0, 1) for dx in (-1, 0, 1)]:
                if near in left:
                    left.remove(near)
                    todo.append(near)
                    part.append(near)
        ys, xs = zip(*part)
        middle = round(sum(xs) / len(xs), 6), round(sum(ys) / len(ys), 6)
        found.append((min(xs), min(ys), max(xs) + 1, max(ys) + 1, len(part), *middle))
    return sorted(found)


if __name__ == "__main__":
    unittest.main()
