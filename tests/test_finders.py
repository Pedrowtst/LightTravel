# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Finding a colour or a small picture: each thing gets one click, and the click lands on it."""

import time
import unittest

import numpy as np
from PIL import Image, ImageDraw, ImageFont

from lightsuit.finders import color_finder, image_finder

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


if __name__ == "__main__":
    unittest.main()
