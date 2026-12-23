# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Programs that an AI writes for one window: what they see, what they may do, and how they end."""

import subprocess
import sys
import threading
import time
import unittest
from itertools import cycle
from pathlib import Path
from unittest.mock import Mock, patch

import numpy as np

from lightsuit import program as P
from lightsuit import reflex as R
from lightsuit.hands import Late, Unreachable
from lightsuit.judge import Busy, Choice
from lightsuit.program import World, keys_in, powers
from lightsuit.script import Script
from lightsuit.screen import Shot
from lightsuit.vision import Item
from lightsuit.window_screen import Unseen

FRAME = 1000, 500, 1300, 700  # where the window is on the screen
RED, BLUE = (40, 40, 220), (220, 90, 30)  # as they are in a picture: blue, green, red


class Table:
    """A window with a small game: the keys move a red ball, and blue ones lie there."""

    window = 7

    def __init__(self) -> None:
        self.ball, self.blue, self.count, self.why = [50, 60], [(150, 60), (150, 160)], 1, ""

    def array(self) -> np.ndarray:
        px = np.full((200, 300, 4), 255, np.uint8)
        for (x, y), color in [*((b, BLUE) for b in self.blue), (self.ball, RED)]:
            px[y - 10 : y + 10, x - 10 : x + 10, :3] = color
        return px

    def move(self, key: str) -> None:
        dx, dy = {"left": (-10, 0), "right": (10, 0), "up": (0, -10), "down": (0, 10)}[key]
        self.ball = [self.ball[0] + dx, self.ball[1] + dy]
        self.blue = [b for b in self.blue if b != tuple(self.ball)]
        self.count += 1

    def grab(self) -> Shot:
        return Shot(self.array().tobytes(), 300, 200)

    def watch(self, area, seen):
        if self.why:
            raise Unseen(self.why)
        if seen == self.count:
            return None
        left, top, right, bottom = area
        return self.array()[top:bottom, left:right].tobytes(), time.perf_counter(), self.count


class Hands:
    """Writes down what it was told to do."""

    def __init__(self, table: Table) -> None:
        self.table, self.did, self.down = table, [], []

    def tap(self, window, keys):
        self.did.append(("press", *keys))
        if keys[0] in {"left", "right", "up", "down"}:
            self.table.move(keys[0])

    def hold(self, window, keys=()):
        if list(keys) != self.down:
            self.did.append(("hold", *keys))
        self.down = list(keys)

    def draw(self, window, way, seen):
        self.did.append(("draw", way[0][:2], way[-1][:2]))
        return "message"

    def __getattr__(self, name):
        return lambda window=0, *what: self.did.append((name, *what)) if name != "keep" else None


class Words:
    """In place of the reader that comes with Windows."""

    near = ""
    there: list[Item] = []

    def __enter__(self):
        return self

    def __exit__(self, *_):
        pass

    def read(self, image):
        return self.there

    def beside(self, image, x, y):
        return self.near


class Programs(unittest.TestCase):
    def setUp(self) -> None:
        self.table, self.stop, self.theirs, self.memory = Table(), threading.Event(), lambda: False, {}
        self.hands, self.judge, self.part = Hands(self.table), None, None
        self.words = type("SomeWords", (Words,), {})
        for where, name, value in (
            (R, "frame_of", lambda w: FRAME), (P, "Words", self.words), (P, "STALE_S", 0.3), (P, "AFTER_S", 0.2),
        ):  # fmt: skip
            patcher = patch.object(where, name, value)
            patcher.start()
            self.addCleanup(patcher.stop)

    def play(self, text: str, seconds=2.0, area=(0, 0, 300, 200), scale=1.0, origin=(0, 0)) -> World:
        script = Script(text)
        eye = R.Eye(self.table, area)
        eye.theirs = lambda: self.theirs()
        self.world = World(
            eye, self.hands, 7, self.table.array(), scale, origin, set(keys_in(script)), seconds, self.stop, self.judge,
            part=self.part,
        )  # fmt: skip
        self.run = self.world.play(script, self.memory)
        self.notes = [note.partition("] ")[2] for note in self.world.notes]
        return self.world


class Playing(Programs):
    def test_it_plays_a_game_to_the_end(self):
        self.play("""
# Eats all the blue ones
def step(a, b):
    return "right" if b.x > a.x + 4 else "left" if b.x < a.x - 4 else "down" if b.y > a.y + 4 else "up"
while look():
    food = things("#1e5adc")
    if not food:
        stop("all eaten")
    me = things("#dc2828")[0]
    press(step(me, min(food, key=lambda f: f.y)))
""")
        self.assertEqual(self.run.trouble, "all eaten")
        self.assertEqual((self.table.blue, self.run.keys), ([], 20))
        self.assertGreater(len(self.run.delays), 10)  # each picture was answered

    def test_it_tells_what_was_never_there(self):
        self.play("""
while look():
    red, green, food = things("#dc2828"), things("#12b456"), things("#1e5adc")
    if seconds() > 0.7:
        break
""")
        told = self.world.afterwards(Script("1"), {})
        self.assertEqual(told, " It never found #12b456. Nothing on the display changed while it ran.")
        self.play('while look(0.02):\n    things("#1e5a90"), things("#dc2828", inside=[0, 0, 9, 9]), things("#ffee11")', 0.3)
        self.assertRegex(
            self.world.afterwards(Script("1"), {}),
            r" It never found #1e5a90 \(the closest there was #1e5adc\), #dc2828 from 0,0 to 9,9 \(There was one of "
            r"20x20 at 50,60, so make that area larger, or leave it out\), #ffee11\.",
        )
        self.play('look()\nthings("#dc2828", least=5000)')
        self.assertIn("#dc2828 (There was one of 20x20 at 50,60, so use a smaller least)", self.world.afterwards(Script("1"), {}))
        self.play('while look():\n    press("right")\n    if things("#dc2828")[0].x > 200: break')
        self.assertEqual(self.world.afterwards(Script("1"), {"a": 1}), "\nIn the end: memory = {'a': 1}")

    def test_the_place_beside_the_area_is_the_one_that_was_meant(self):
        """A model cut off the bowl of a game by a few pixels, and was told of a title bar in the same colour."""
        there = self.table.array()
        there[0:14, :, :3] = there[180:190, 100:160, :3] = (46, 32, 22)  # blue, green, red
        self.table.array = lambda: there
        there[112:120, 40:60, :3] = (32, 32, 31)  # closer, but of another colour that is only like it
        self.play('look()\nthings("#16202e", inside=[0, 120, 300, 178])')
        self.assertIn("#16202e from 0,120 to 300,178 (There was one of 60x10 at 130,185, so make", self.world.afterwards(Script("1"), {}))

    def test_it_is_told_that_nothing_ever_rests_there(self):
        moves = threading.Event()

        def move():
            for key in cycle(["right", "left"]):
                if moves.wait(0.03):
                    break
                self.table.move(key)

        thread = threading.Thread(target=move)
        thread.start()
        self.addCleanup(thread.join)
        self.addCleanup(moves.set)
        self.play("while look(): settle()", 2.5)
        self.assertIn(
            " Of that time, settle() took 2 seconds, because something always moves here.",
            self.world.afterwards(Script("1"), {}),
        )
        self.play("while look():\n    wait(0.3)", 1.5)
        self.assertRegex(self.world.afterwards(Script("1"), {}), r"^ Of that time, wait\(\) took [12] seconds\.$")

    def test_it_keeps_some_moments_from_the_whole_run(self):
        world, clock = self.play("look()") or self.world, [0.0]
        with patch.object(P.World, "seconds", lambda _: clock[0]):
            world.film.clear()
            for tenth in range(400):
                clock[0] = tenth / 10
                world._keep()
        at = [when for when, _ in world.film]
        self.assertTrue(6 <= len(at) <= P.MOMENTS)
        gaps = [b - a for a, b in zip(at, at[1:])]
        self.assertLess(max(gaps), 1.5 * min(gaps), "evenly")
        world.run.seconds = 40.0
        moments = [when for when, _ in world.moments()]
        self.assertEqual(len(moments), 4)
        self.assertTrue(moments[0] < 12 and moments[-1] > 28 and moments == sorted(moments), moments)
        world.run.seconds = 1.0
        self.assertEqual(world.moments(), [], "the last picture says it all")

    def test_places_are_those_of_the_screenshot_that_the_ai_has(self):
        """It saw the whole screen at half its size, with the window at 40, 20."""
        self.play("""
look()
ball = things("#dc2828")[0]
note(ball.x, ball.y, ball.width, ball.height, ball.size, color(ball), is_color(ball.x, ball.y, "#dd2929"))
click(ball)
drag([ball, (90, 50)])
""", area=(20, 10, 280, 190), scale=2.0, origin=(40, 20))  # fmt: skip
        self.assertEqual(self.notes, ["45 40 10 10 100 #dc2828 True"])
        self.assertEqual(self.hands.did, [
            ("click", 1050, 560, "left", 1), ("draw", (1050, 560), (1140, 580)),
        ])  # fmt: skip

    def test_look_alikes_are_found_by_an_example_from_the_screenshot(self):
        self.play("""
look()
note([(t.x, t.y) for t in like([135, 45, 165, 75])])
press("down")
look()
note(len(things("#1e5adc", inside=[100, 100, 300, 200])), len(things("#1e5adc", least=500)))
""")
        self.assertEqual(sorted(eval(self.notes[0])), [(150, 60), (150, 160)])
        self.assertEqual(self.notes[1], "1 0")

    def test_it_reads(self):
        self.words.there = [Item("text", "Points: 12", 20, 20, 60, 14), Item("text", "Level 3", 20, 80, 50, 14)]
        self.play("""
look()
note(read([0, 0, 100, 50]), numbers(read([0, 0, 100, 50])), [(w.text, w.x) for w in words()])
""")
        self.assertEqual(self.notes, ["Points: 12 [12] [('Points: 12', 50), ('Level 3', 45)]"])

    def test_what_it_keeps_is_there_in_the_next_run(self):
        for _ in range(2):
            self.play("memory['tries'] = memory.get('tries', 0) + 1\nnote(memory)")
        self.assertEqual(self.notes, ["{'tries': 2}"])

    def test_a_text_is_a_place_too(self):
        """Every model writes click("Play again") at some time. The reader may join it with what stands beside it."""
        joined = ("Points:", 0, 40), ("3", 45, 8), ("Play", 90, 30), ("again", 124, 36)
        self.words.there = [
            Item("text", "Press Play again to go on", 10, 100, 160, 12, (("Press", 0, 40), ("Play", 44, 30), ("again", 78, 36))),
            Item("text", "Points: 3 Play again", 20, 10, 160, 12, joined), Item("text", "Level 3", 20, 40, 50, 12),
        ]
        self.play("""
note([(w.text, w.x, w.width) for w in words("play AGAIN")], len(words()), len(words([0, 0, 200, 60])))
note(click("Play again"), click("Stop"), click(words("points")[0]))
""")
        self.assertEqual(self.notes, ["[('Play again', 145, 70), ('Play again', 89, 70)] 3 2", "True False True"])
        self.assertEqual([(what, x - FRAME[0]) for what, x, *_ in self.hands.did], [("click", 145), ("click", 40)])
        self.assertIn(" It never found “Stop”.", self.world.afterwards(Script("1"), {}))

    def test_it_can_begin_with_what_is_there(self):
        self.play('note(len(things("#1e5adc")))')
        self.assertEqual((self.notes, self.run.trouble), (["2"], ""))

    def test_an_area_for_all_that_names_no_other(self):
        self.part = 0, 0, 100, 200
        self.play("""
look()
note(len(things("#1e5adc")), len(things("#1e5adc", inside=[100, 0, 300, 200])), len(things("#dc2828")))
""")
        self.assertEqual(self.notes, ["0 2 1"])

    def test_keys_can_stay_down(self):
        self.play("""
hold("left", "up"); hold("up"); press("a", seconds=0.05); hold()
""")
        self.assertEqual(self.hands.did, [
            ("hold", "left", "up"), ("hold", "up"), ("hold", "up", "a"), ("hold", "up"), ("hold",),
        ])  # fmt: skip

    def test_a_button_can_stay_down(self):
        self.play("click(5, 5, seconds=0.5)\nclick(5, 5)")
        self.assertEqual([what[0] for what in self.hands.did], ["hold_button", "click"])
        self.assertEqual((self.hands.did[0][-1], self.run.clicks), (0.5, 2))


class Unknown(Table):
    """A game that moves on by itself: a bowl on the ground, drops that fall, and a wall on the left."""

    def __init__(self) -> None:
        super().__init__()
        self.bowl, self.color, self.keys, self.mouse = 40, (46, 32, 22), {"left": -200, "right": 200}, False
        self.drops, self.down, self.since, self.at = True, [], time.perf_counter(), None
        self.step = 0  # how far it goes at once with each press, whatever the time

    def go_on(self) -> None:
        now = time.perf_counter()
        for key in self.down * (not self.step):
            self.bowl = min(max(self.bowl + self.keys.get(key, 0) * (now - self.since), 40), 260)
        self.since = now

    def array(self) -> np.ndarray:
        self.go_on()
        px = np.full((200, 300, 4), 255, np.uint8)
        px[:20, :, :3] = 60
        if self.drops:
            for i in range(4):
                y = int((time.perf_counter() * 120 + i * 57) % 228) - 14
                px[max(20 + y, 20) : max(34 + y, 20), 50 + 60 * i : 64 + 60 * i, :3] = BLUE
        x = round(self.at[0] * 0.8 + 30) if self.mouse and self.at else round(self.bowl)
        px[180:192, x - 30 : x + 30, :3] = self.color
        return px

    def watch(self, area, seen):
        time.sleep(0.004)
        self.count += 1
        return super().watch(area, seen)


class Exploring(Programs):
    """What each key moves, although other things move by themselves."""

    def explore(self, text="explore()", **game) -> list[str]:
        self.table = Unknown()
        for name, value in game.items():
            setattr(self.table, name, value)

        def hold(window, keys=()):
            game = self.table
            game.go_on()
            if game.step:
                pushed = [game.keys.get(key, 0) for key in keys if key not in game.down]
                game.bowl += game.step * sum((k > 0) - (k < 0) for k in pushed)
            game.down = list(keys)

        def tap(window, keys):
            hold(window, keys)
            time.sleep(0.04)
            hold(window)

        self.hands = Hands(self.table)
        self.hands.hold, self.hands.tap = hold, tap
        self.hands.move = lambda window, x, y: setattr(self.table, "at", (x - FRAME[0], y - FRAME[1]))
        self.play(text, seconds=20)
        self.assertEqual((self.run.trouble, self.table.down), ("", []))
        return self.notes

    def test_a_bowl_that_the_arrow_keys_move(self):
        usual, right, left, way, nothing = self.explore()
        drop = r"#1e5adc 14x\d+"  # one of them may be halfway out of the picture
        self.assertRegex(usual, rf"^By itself: {drop}(, {drop})*( and (\d more|{drop}))? (go|goes) down 1[0-3]\d a second\.$")
        self.assertRegex(right, r"^right: #16202e 60x12 went right by [4-6]\d to \d+,186\.$")
        self.assertRegex(left, r"^left: #16202e 60x12 went left by [4-6]\d to \d+,186\.$", "the wall was in the way before")
        self.assertRegex(way, r"^It moves as long as the key is down, about (1[89]|2[01])\d a second, and a short press ")
        self.assertRegex(nothing, "^Nothing moved with up, down, space, the mouse.$")
        self.assertGreater(self.world.looks, 9)
        self.assertEqual(self.run.delays, [])

    def test_a_figure_that_goes_one_step_with_each_press(self):
        """An AI that knew such games believed that it slides on, whatever it was shown."""
        self.assertEqual(self.explore(step=40, drops=False, bowl=150), [
            "Nothing moves by itself.", "left: #16202e 60x12 went left by 40 to 110,186.",
            "right: #16202e 60x12 went right by 40 to 150,186.",
            "Each press is one step of about 40, and then it stands still.",
            "Nothing moved with up, down, space, the mouse.",
        ])  # fmt: skip

    def test_a_bowl_that_follows_the_mouse(self):
        notes = self.explore(mouse=True, drops=False, keys={})
        self.assertEqual(notes[0], "Nothing moves by itself.")
        self.assertRegex(notes[1], r"^mouse to 75,100: #16202e 60x12 went right by 5\d to 9\d,186\.$")
        self.assertRegex(notes[2], r"^mouse to 225,100: #16202e 60x12 went right by 1[12]\d to 2\d\d,186\.$")
        self.assertEqual(notes[3:], ["Nothing moved with left, right, up, down, space."])

    def test_other_keys_when_the_arrows_do_nothing(self):
        notes = self.explore(keys={"a": -200, "d": 200}, bowl=150)
        self.assertRegex(notes[1], r"^a: #16202e 60x12 went left by [4-6]\d to \d+,186\.$")
        self.assertRegex(notes[2], r"^d: #16202e 60x12 went right by [4-6]\d to \d+,186\.$")
        self.assertIn("space", notes[4])

    def test_only_the_keys_that_were_named(self):
        notes = self.explore('explore("x", "enter")', drops=False, keys={"x": 200})
        self.assertRegex(notes[1], "^x: #16202e 60x12 went right")
        self.assertEqual(notes[3:], ["Nothing moved with enter."])

    def test_the_usual_ones_when_an_ai_has_guessed_wrong(self):
        notes = self.explore('explore("w", "enter")', drops=False)
        self.assertRegex(notes[1], "^right: #16202e 60x12 went right")
        self.assertRegex(notes[2], "^left: #16202e 60x12 went left")
        self.assertEqual(notes[4:], ["Nothing moved with w, enter, up, down, space, the mouse."])

    def test_nothing_does_anything(self):
        self.assertEqual(self.explore(drops=False, keys={}), [
            "Nothing moves by itself.",
            "Nothing moved with left, right, up, down, space, the mouse, w, a, s, d. Perhaps it has not begun yet, "
            'needs a click first, or other keys: explore("e", "enter") tries those.',
        ])  # fmt: skip

    def test_something_takes_another_colour(self):
        change = threading.Timer(0.85, lambda: setattr(self.table, "color", (148, 165, 18)))
        change.start()
        self.addCleanup(change.join)
        notes = self.explore('explore("x")', drops=False)
        self.assertEqual(notes[1], "x: #16202e 60x12 is gone; #12a594 60x12 is new at 40,186.")

    def test_the_card_says_so(self):
        script = Script("explore()")
        self.assertEqual(keys_in(script), ["left", "right", "up", "down", "space", "w", "a", "s", "d"])
        self.assertEqual(powers(script), "It can move its mouse and press Left, Right, Up, Down, Space, W, A, S, D.")


class Board(Table):
    """A figure that goes 40 at a time, a wall below, something to eat on the right, and perhaps rain."""

    def __init__(self) -> None:
        super().__init__()
        self.at, self.food, self.rain, self.began = [50, 60], True, False, time.perf_counter()

    def array(self) -> np.ndarray:
        px = np.full((200, 300, 4), 255, np.uint8)
        px[80:100, 20:280, :3] = 90
        if self.food:
            px[48:72, 118:142, :3] = BLUE
        if self.rain:
            y = 105 + int((time.perf_counter() - self.began) * 40) % 60
            px[y : y + 24, 250:274, :3] = (20, 160, 20)
        x, y = self.at
        px[y - 15 : y + 15, x - 15 : x + 15, :3] = RED
        return px

    def move(self, key: str) -> None:
        self.at[0] += {"left": -40, "right": 40}.get(key, 0)
        self.food = self.food and self.at[0] < 130
        self.count += 1

    def watch(self, area, seen):
        self.count += self.rain
        return super().watch(area, seen)


class Stepping(Programs):
    """What each of a few keys did, because an AI sees only how it ends."""

    def steps(self, text: str, **board) -> list[str]:
        self.table = Board()
        for name, value in board.items():
            setattr(self.table, name, value)
        self.hands = Hands(self.table)
        self.play(text)
        self.assertEqual(self.run.trouble, "")
        first, *lines = self.world.steps().splitlines() or [""]
        self.assertEqual(first, "What each of them did, one after the other:" if lines else "")
        return lines

    def test_a_row_of_keys(self):
        self.assertEqual(self.steps("""
for key in ["down", "down", "right", "right", "left"]:
    press(key)
    settle()
"""), [
            "down: no change, 2 times.",
            "right: #dc2828 30x30 went right by 40 to 91,61.",
            "right: #dc2828 30x30 went right by 40 to 131,61; #1e5adc 24x24 is gone.",
            "left: #dc2828 30x30 went left by 40 to 91,61.",
        ])  # fmt: skip

    def test_without_a_rest_they_belong_together(self):
        self.assertEqual(self.steps('press("right", 2)\npress("left")'), [
            "right 2 times, left: #dc2828 30x30 went right by 40 to 91,61; #1e5adc 24x24 is gone.",
        ], "nor did it wait for the last one, and is told all the same")  # fmt: skip

    def test_what_falls_by_itself_is_left_out(self):
        lines = self.steps('for key in ["right", "down", "left", "down"]:\n    press(key)\n    wait(0.2)', rain=True)
        self.assertEqual(lines, [
            "right: #dc2828 30x30 went right by 40 to 91,61.", "down: nothing moved.",
            "left: #dc2828 30x30 went left by 40 to 51,61.", "down: nothing moved.",
        ])  # fmt: skip

    def test_clicks_too(self):
        self.assertEqual(self.steps("click(130, 60)\nwait(0.1)\nclick(5, 190)"), [
            "click 130,60: no change.", "click 5,190: no change.",
        ])  # fmt: skip

    def test_what_is_written_newly(self):
        """In most games, that is where the points and the lives stand."""
        board = Board.array

        def array(table) -> np.ndarray:  # three marks at the top on the right, one less for each step
            px = board(table)
            for i in range(3 - (table.at[0] - 50) // 40):
                px[6:16, 200 + 14 * i : 210 + 14 * i, :3] = 90
            return px

        def read(words, image):
            marks = int((image[:, :, :3] == 90).all(-1)[:20].sum()) // 100
            name = Item("text", f"Lives {marks}", 100, 0, 150, 20) if self.reads else Item("text", "Lives", 100, 0, 60, 20)
            return [name, Item("text", "Start again", 276, 0, 24, 20)]

        self.words.read = read
        for self.reads, says in (False, "“Lives” looks different"), (True, "it now says “Lives {}”"):
            with patch.object(Board, "array", array):
                lines = self.steps('for key in ["down", "right", "right"]:\n    press(key)\n    settle()')
            self.assertEqual(lines, [
                "down: no change.",
                f"right: #dc2828 30x30 went right by 40 to 91,61; {says.format(2)}.",
                f"right: #dc2828 30x30 went right by 40 to 131,61; #1e5adc 24x24 is gone; {says.format(1)}.",
            ])  # fmt: skip

    def test_nobody_wants_to_read_all_of_a_reflex(self):
        for text in (
            "for i in range(41): press('up')", "for k in ['left', 'up', 'right', 'down']: press(k)", "note(1)",
        ):  # fmt: skip
            with self.subTest(text):
                self.assertEqual(self.steps(text), [])
        self.assertEqual(self.steps("explore()"), [], "that tells it by itself")


class Limits(Programs):
    def test_an_area_that_is_none(self):
        for text, says in (
            ("read('Play')", "an area is [left, top, right, bottom], and not 'Play'"),
            ("things('#fff', inside=[150, 60, 120, 90])", "bottom], and in [150, 60, 120, 90] nothing is in sight"),
        ):
            self.play(text)
            self.assertIn(says, self.run.trouble)

    def test_it_can_only_press_what_the_card_says(self):
        self.play('press("up")\nkey = "do" + "wn"\npress(key)')
        self.assertIn("Line 3: it cannot press “down”", self.run.trouble)
        self.assertEqual(self.hands.did, [("press", "up")])

    def test_no_key_stays_down_however_it_ends(self):
        for text, ends in (
            ('hold("left")\nx = 1 / 0', "Line 2"), ('hold("left")\nstop("enough")', "enough"),
            ('hold("left")\nwhile look(): pass', ""), ('hold("left")\nwait(9)', ""),
        ):  # fmt: skip
            with self.subTest(text):
                self.hands.did.clear()
                self.play(text, seconds=0.2)
                self.assertEqual(self.hands.did, [("hold", "left"), ("hold",)])
                self.assertIn(ends, self.run.trouble)

    def test_the_person_comes_first(self):
        """While they click or type in that window, it lets go and leaves everything alone."""
        began = time.perf_counter()
        self.theirs = lambda: 0.05 < time.perf_counter() - began < 0.4
        self.play("""
hold("left")
wait(0.1)
note(press("right"), click(5, 5))
look()
note(seconds() > 0.35, press("up"))
""")
        self.assertEqual(self.notes, ["False False", "True True"])
        self.assertEqual(self.hands.did, [("hold", "left"), ("hold",), ("press", "up")])

    def test_it_leaves_alone_what_needs_the_persons_ok(self):
        self.words.near = "Send invoice"
        self.play("look()\nclick(150, 60)")
        self.assertIn("“Send invoice” needs the person's OK", self.run.trouble)
        self.words.near = ""
        for text in ("powershell -c 1", "two\\nlines"):
            self.play(f"type('{text}')")
            self.assertTrue(self.run.trouble.startswith("Line 1"), self.run.trouble)
        self.assertEqual(self.hands.did, [])

    def test_time_is_up(self):
        self.play("while look(): pass\nnote('last words', press('up'))", seconds=0.2)
        self.assertEqual((self.notes, self.run.trouble), (["last words False"], ""))
        self.assertLess(self.run.seconds, 0.4)
        self.play("while True:\n    look()", seconds=0.2)  # one that does not listen
        self.assertLess(self.run.seconds, 0.8)
        self.assertEqual(self.hands.did, [])

    def test_an_area_in_the_order_of_another_maker(self):
        """Google's models learn boxes as [top, left, bottom, right], and mix both orders in one program."""
        there = self.table.array()
        there[180:190, 100:160, :3] = (46, 32, 22)
        self.table.array = lambda: there
        self.play('look()\nthings("#16202e", inside=[180, 100, 190, 160])')
        self.assertIn(
            "#16202e from 180,100 to 190,160 (There was one of 60x10 at 130,185. Your area seems to be [top, left, "
            "bottom, right], but it has to be [left, top, right, bottom]).",
            self.world.afterwards(Script("1"), {}),
        )

    def test_an_area_in_thousandths_of_the_picture(self):
        """The cheapest model from Google counted like that in each of eight runs, and missed by a tenth."""
        empty = self.table.array()  # the AI's picture of it is 1200 x 800
        counts = "You seem to count from 0 to 1000, and your picture was 1200 wide and 800 high."
        turns = "Your area seems to be [top, left, bottom, right], but it has to be [left, top, right, bottom]."
        for bowl, area, says in (
            (np.s_[80:90, 100:160], "[380, 400, 480, 450]", f"at 520,340. {counts}"),
            (np.s_[145:155, 70:80], "[730, 230, 770, 270]", f"at 300,604. {turns} {counts}"),
        ):
            there = empty.copy()
            there[(*bowl, np.s_[:3])] = (46, 32, 22)
            self.table.array = lambda there=there: there
            self.play(f'look()\nthings("#16202e", inside={area}, least=5)', scale=0.25)
            self.assertFalse(self.world.thousandths)
            self.assertIn(says, self.world.afterwards(Script("1"), {}))
            self.assertTrue(self.world.thousandths)
        self.play('look()\nthings("#16202e", inside=[200, 900, 400, 950])', scale=0.25)
        self.assertIn("nothing is in sight, because your picture is 1200 wide and 800 high", self.run.trouble)

    def test_the_example_in_the_documentation(self):
        page = Path(__file__).parents[1] / "docs" / "how-it-works.md"
        text = page.read_text(encoding="utf-8").split("```python\n")[1].split("```")[0]
        script = Script(text)
        script.check(World.KNOWN)
        self.assertEqual((script.title, keys_in(script)), ("Catch the yellow drops and keep away from the blue ones", ["left", "right"]))

    def test_the_person_stops_it(self):
        threading.Timer(0.1, self.stop.set).start()
        self.play("while True:\n    for i in range(9): x = i\n    look()", seconds=5)
        self.assertLess(self.run.seconds, 1)

    def test_the_window_goes(self):
        threading.Timer(0.1, lambda: setattr(self.table, "why", "The window was closed.")).start()
        self.play("while look(): pass", seconds=5)
        self.assertEqual(self.run.trouble, "The window was closed.")

    def test_it_is_told_that_its_picture_is_old(self):
        self.play("look()\nwhile seconds() < 5:\n    x = color(5, 5)")
        self.assertIn("Line 3: this still reads an old picture. Use look()", self.run.trouble)

    def test_places_outside(self):
        for text in ("click(400, 50)", "x = color(-5, 5)", "x = things('#ffffff', inside=[400, 0, 500, 50])",
                     "drag([[5, 5], [5, 400]])", "click(None)", "x = things('red')"):  # fmt: skip
            with self.subTest(text):
                self.play("look()\n" + text)
                self.assertTrue(self.run.trouble.startswith("Line 2: "), self.run.trouble)
        self.assertEqual(self.hands.did, [])

    def test_the_hands_may_have_to_give_up(self):
        self.hands.tap = Mock(side_effect=[Late("busy"), Unreachable("That window is gone.")])
        self.play('note(press("up"))\npress("up")\nnote("not here")')
        self.assertEqual((self.notes, self.run.trouble), (["False"], "Line 2: That window is gone."))

    def test_notes_stay_short(self):
        self.play("for i in range(300): note('n', i // 2)\nnote('x' * 999)")
        self.assertEqual(len(self.world.notes), P.NOTES)
        self.assertEqual(self.notes[0], "n 0")
        self.assertEqual(self.notes[-2:], ["n 149", "x" * P.LETTERS])


class Thinking(Programs):
    def test_the_quick_model_answers(self):
        self.judge = Mock(name="judge")
        self.judge.answer.return_value = Choice([("left",)], 0.9)
        self.judge.find.return_value = Choice([("B2",)], 0.9, box=(140, 50, 20, 20))
        self.play("""
look()
note(ask("Which way is free?", ["left", "right"]))
door = find("the blue door")
note(door.x, door.y)
click(door)
""")
        self.assertEqual((self.notes, self.run.trouble), (["left", "150 60"], ""))
        self.assertEqual(self.hands.did, [("click", 1150, 560, "left", 1)])
        question, options, view = self.judge.answer.call_args.args
        self.assertEqual((question, options, view.sheet.size), ("Which way is free?", ["left", "right"], (300, 200)))
        self.assertEqual(self.judge.find.call_args.args[0], "Click the blue door.")

    def test_the_same_question_about_the_same_picture(self):
        """It costs time and money, so it is asked once. What takes the model long does not make the picture old."""
        self.judge = Mock(name="judge")
        self.judge.answer.side_effect = lambda *_: time.sleep(0.05) or Choice([("left",)], 0.9)
        self.judge.find.side_effect = [Busy(0.05), Choice([("B2",)], 0.9, box=(140, 50, 20, 20))]
        with patch.object(P, "STALE_S", 0.1):
            self.play("""
look()
for i in range(4):
    ask("Which way?", ["left", "right"])
    ask("Which way is free?", ["left", "right"])
    ask("Which way?", ["left", "right"], inside=[0, 0, 100, 100])
note(find("the door").x)
""")
        self.assertEqual((self.notes, self.run.trouble), (["150"], ""), "and after a pause it is asked again")
        self.assertEqual(self.judge.answer.call_count, 3)

    def test_it_saw_something_but_not_where(self):
        self.judge = Mock(name="judge")
        self.judge.find.side_effect = [Choice([("B2",)], 0.4), Choice(sure=0.9)]
        self.play("look()\nnote(find('a stone'), find('a car'))")
        self.assertEqual(self.notes, ["None None"])
        told = self.world.afterwards(Script("1"), {})
        self.assertIn("It never found “a stone” (the quick model saw it, but was not sure where. If there are ", told)
        self.assertTrue(told.endswith(", with inside), “a car”."), told)

    def test_without_one_it_says_so(self):
        self.play("look()\nask('Which?', ['a', 'b'])")
        self.assertIn("Line 2: find() and ask() need the quick model", self.run.trouble)


class TheCard(unittest.TestCase):
    """What the person reads before they allow a program comes from the program itself."""

    def test_what_it_can_do(self):
        for text, says in (
            ("note(1)", "It only looks."), ("click(1, 2)", "It can click."),
            ("press('left')\nhold('ArrowUp', ' ')", "It can press Left, Up, Space."),
            ("way = 'left'\nif way == 'no key': type('a')\ndrag([[1, 2], [3, 4]])\npress(way)",
             "It can click and type and press Left, A."),
        ):  # fmt: skip
            with self.subTest(text):
                self.assertEqual(powers(Script(text)), says)

    def test_keys_that_no_program_gets(self):
        """Those that lead out of the window, and those that close it or lock the computer."""
        text = """
for k in ['win+r', 'win', 'win+q', 'ctrl+esc', 'alt+f4', 'win+l', 'ctrl+enter', 'ctrl+z', 'enter', 'delete', '']:
    press(k)
"""
        self.assertEqual(keys_in(Script(text)), ["ctrl+z", "enter", "delete"])
        self.assertEqual(keys_in(Script("x = 'left'")), [])

    def test_words_that_are_no_keys(self):
        """The card once said that a program can press ":", because it stood in a note."""
        text = """
def state(tag):
    line = tag + ": " + " ".join(words()) + f" - {tag}, "
    note(line + "x", "b" if tag else "c")
    return line.split(";")
for k in ["left", "up"]:
    press(k)
state("start")
"""
        self.assertEqual(keys_in(Script(text)), ["left", "up"])
        self.assertEqual(keys_in(Script('note("a" if press("up") else "b", "c" + str(hold("w")))')), ["up", "w"])

    def test_a_way_that_is_put_together(self):
        """Each of these letters is pressed in the end, so the card has to name it and the program may press it."""
        text = """
way = "" + "w"
way = way + "a"
way += "s"
way = f"{way}d"
for key in way + " ":
    press(key)
press(" ")
"""
        self.assertEqual(sorted(keys_in(Script(text))), [" ", "a", "d", "s", "w"])


class WhatWindowsWatchesOver(unittest.TestCase):
    """Each in a process of its own, which ends or gets no more memory."""

    def run_alone(self, code: str) -> tuple[int, str, float]:
        began = time.monotonic()
        done = subprocess.run(
            [sys.executable, "-X", "utf8", "-c", code], capture_output=True, text=True, encoding="utf-8", timeout=120,
            creationflags=subprocess.CREATE_NO_WINDOW,
        )  # fmt: skip
        return done.returncode, done.stdout.strip() + done.stderr.strip()[-300:], time.monotonic() - began

    def test_a_step_that_never_ends_ends_the_process(self):
        never = "print('begun', flush=True); round(15, -10 ** 10); print('over')"
        code, said, took = self.run_alone(f"from lightsuit.guard import Alarm\nwith Alarm(1.5): {never}")
        self.assertEqual(said, "begun")
        self.assertNotEqual(code, 0)
        self.assertLess(took, 60)

    def test_a_long_run_with_many_steps_is_fine(self):
        busy = "end = time.monotonic() + 2\n    while time.monotonic() < end: sum(range(1000))"
        self.assertEqual(self.run_alone(f"import time\nfrom lightsuit.guard import Alarm\nwith Alarm(1):\n    {busy}\nprint('over')")[:2], (0, "over"))

    def test_too_much_memory_is_an_error_and_not_the_end_of_the_computer(self):
        code, said, _ = self.run_alone("""
import subprocess, sys
from collections import deque
from lightsuit.guard import limit_memory
limit_memory(200_000_000)
try:
    deque([1]) * 10 ** 18
except (MemoryError, SystemError):
    print("refused", end=", ")
app = "print(len(bytearray(300_000_000)))"
print(subprocess.run([sys._base_executable, "-c", app], capture_output=True, text=True).stdout.strip())
""")
        self.assertEqual((code, said), (0, "refused, 300000000"), "and an app that Lightsuit opens may have more")


if __name__ == "__main__":
    unittest.main()
