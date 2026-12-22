# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Reflexes: what they click, and above all what they do not click."""

import base64
import io
import json
import threading
import time
import unittest
from unittest.mock import Mock, patch

import httpx
import numpy as np
from PIL import Image

from lightsuit.finders import Thing
from lightsuit import reflex as R
from lightsuit.judge import Busy, ChatJudge, Choice, GeminiJudge, LocalJudge, Map, Photo, make_judge
from lightsuit.screen import Shot
from lightsuit.vision import Label
from lightsuit.window_screen import Unseen


def page(number: int) -> np.ndarray:
    return np.full((100, 300, 4), number, np.uint8)


class FakeWindow:
    """Shows numbered pages. Each page number stands for some words."""

    window = 7

    def __init__(self, number: int) -> None:
        self.number, self.count, self.why = number, 1, ""

    def turn(self, number: int) -> None:
        self.number, self.count = number, self.count + 1

    def grab(self) -> Shot:
        return Shot(page(self.number).tobytes(), 300, 100)

    def watch(self, area, seen):
        if self.why:
            raise Unseen(self.why)
        if seen == self.count:
            return None
        return page(self.number).tobytes(), time.perf_counter(), self.count


PAGES = {
    1: [["hot"], ["cold", "Paris", "Send"]],
    2: [["France"], ["cold", "Paris", "Send"]],
    3: [["hot"], ["Paris", "Send"]],
    4: [["hot", "Paris"], ["France", "cold"]],
    5: [["France", "cold"], ["Paris", "hot"]],
    101: [["hot"], ["cold", "Paris", "Send"]],  # the words of page 1 in another light
}


async def words(shot: Shot):
    rows = PAGES[shot.pixels[0]]
    return [
        [Label(w, 150 + 300 * c, 200 + 400 * r, 100, 120) for c, w in enumerate(row)]
        for r, row in enumerate(rows)
    ]


class Lit(FakeWindow):
    """Nine fields without words, of which one can be lit."""

    def __init__(self, lit: int) -> None:
        super().__init__(lit)

    @property
    def lit(self) -> int:
        return self.number

    def pixels(self) -> np.ndarray:
        view = np.zeros((300, 300, 4), np.uint8)
        if self.lit:
            y, x = divmod(self.lit - 1, 3)
            view[y * 100 : y * 100 + 100, x * 100 : x * 100 + 100] = 200
        return view

    def grab(self) -> Shot:
        return Shot(self.pixels().tobytes(), 300, 300)

    def watch(self, area, seen):
        if seen == self.count:
            return None
        return self.pixels().tobytes(), time.perf_counter(), self.count


class LitMap:
    """A map of those nine fields that knows which one is lit."""

    def __init__(self, pixels: np.ndarray) -> None:
        fields = pixels[50::100, 50::100, 0].flatten()
        self.lit = str(int(fields.argmax()) + 1) if fields.any() else ""

    def box(self, field: str) -> tuple[int, int, int, int]:
        y, x = divmod(int(field) - 1, 3)
        return x * 100, y * 100, 100, 100


class FakeJudge:
    name = "Test"

    def __init__(self) -> None:
        self.asked, self.before_answer, self.apart = [], lambda: None, []
        self.answers = {"hot": Choice([("cold",)], 0.99), "France": Choice([("Paris",)], 0.98)}

    def pick(self, rule, screen, options):
        self.asked.append(screen)
        self.before_answer()
        return self.answers[screen.split("\n")[0]]

    def match(self, rule, screen, options, apart):
        self.asked.append(screen)
        self.apart.append(apart)
        pairs = [("hot", "cold"), ("Paris", "France")]
        return Choice([p for p in pairs if frozenset(p) not in apart][:1] or [], sure=0.9)


class ByRule(unittest.TestCase):
    def setUp(self):
        self.frame = (0, 0, 300, 100)  # where the window is on the screen
        fast = {
            "read_labels": words, "UNSURE_S": 0.05, "SILENT_S": 0.1, "STAYS_S": 0.02,
            "frame_of": lambda window: self.frame,
        }  # fmt: skip
        for name, value in fast.items():
            patcher = patch.object(R, name, value)
            patcher.start()
            self.addCleanup(patcher.stop)
        self.judge, self.clicked = FakeJudge(), []

    def click(self, x, y, item) -> bool:
        self.clicked.append(item.text)
        return True

    def run_on(self, screen, pairs=False, act=None, times=1, seconds=0.4, guess=False, theirs=None):
        act = act or self.click
        eye = R.Eye(screen, (0, 0, 300, 100), theirs or (lambda: False))
        stop = threading.Event()
        return R.by_rule(eye, self.judge, "rule", pairs, act, stop, times, seconds, guess)

    def test_each_new_page_gets_its_own_decision(self):
        screen = FakeWindow(1)

        def act(x, y, item):
            screen.turn(2)
            return self.click(x, y, item)

        run = self.run_on(screen, act=act, times=2)
        self.assertEqual(self.clicked, ["cold", "Paris"])
        self.assertEqual((run.clicks, len(self.judge.asked)), (2, 2))

    def test_an_answer_about_an_old_page_is_thrown_away(self):
        screen = FakeWindow(1)

        def slow():
            if screen.number == 1:
                screen.turn(2)
                time.sleep(0.1)

        self.judge.before_answer = slow
        self.run_on(screen)
        self.assertEqual(self.clicked, ["Paris"], "never the answer to the page before")

    def test_a_change_during_the_last_reading_is_noticed(self):
        """The page changes twice in a row, and the answer comes while the first change is read."""
        screen, reads = FakeWindow(1), []

        async def slow(shot):
            reads.append(shot.pixels[0])
            if len(reads) == 2:  # only the light has changed, and now the words do, too
                screen.turn(2)
                time.sleep(0.05)
            return await words(shot)

        def first():
            if screen.number == 1:
                screen.turn(101)
                time.sleep(0.02)

        self.judge.before_answer = first
        with patch.object(R, "read_labels", slow):
            self.run_on(screen, seconds=2)
        self.assertEqual(self.clicked, ["Paris"])

    def test_hesitation_goes_back_to_the_ai_in_charge(self):
        self.judge.answers["hot"] = Choice([("cold",)], 0.41, "Paris")
        run = self.run_on(FakeWindow(1), seconds=2)
        self.assertEqual((run.clicks, len(self.judge.asked)), (0, 1))
        self.assertIn("best guess is “cold”, or perhaps “Paris”", run.trouble)
        self.assertLess(run.seconds, 0.4)

    def test_an_unclear_screen_may_become_clear(self):
        screen = FakeWindow(1)
        self.judge.answers["hot"] = Choice(sure=0.5)
        self.judge.before_answer = lambda: threading.Timer(0.02, screen.turn, [2]).start()
        run = self.run_on(screen, seconds=2)
        self.assertEqual((self.clicked, run.trouble), (["Paris"], ""))

    def test_in_a_game_it_may_guess(self):
        self.judge.answers["hot"] = Choice([("cold",)], 0.41, "Paris")
        self.assertEqual(self.run_on(FakeWindow(1), guess=True).clicks, 1)

    def test_when_nothing_fits_it_waits_quietly(self):
        self.judge.answers["hot"] = Choice()
        run = self.run_on(FakeWindow(3))
        self.assertEqual((run.clicks, run.trouble, len(self.judge.asked)), (0, "", 1))
        self.assertGreater(run.seconds, 0.39)

    def test_a_click_that_changes_nothing_is_reported(self):
        run = self.run_on(FakeWindow(1), times=5, seconds=2)
        self.assertEqual((self.clicked, len(self.judge.asked)), (["cold"], 1))
        self.assertEqual(run.trouble, "Nothing there has changed since the click on “cold”.")
        self.assertLess(run.seconds, 0.5)

    def test_too_many_words_need_a_smaller_area(self):
        with patch.object(R, "MOST", 3):
            run = self.run_on(FakeWindow(1), seconds=2)
        self.assertEqual((run.clicks, len(self.judge.asked)), (0, 0))
        self.assertIn("smaller", run.trouble)

    def test_the_same_words_in_another_light_need_no_new_answer(self):
        screen = FakeWindow(1)
        self.judge.before_answer = lambda: screen.turn(101)
        self.assertEqual(self.run_on(screen).clicks, 1)
        self.assertEqual(len(self.judge.asked), 1)

        turns = iter([1, 101, 1])
        same = R.Eye.same

        def flicker(eye, before, item):  # changes between the reading and the click
            if (page := next(turns, None)) is not None:
                screen.turn(page)
                eye.blink()
            return same(eye, before, item)

        with patch.object(R.Eye, "same", flicker):
            self.assertEqual(self.run_on(screen, seconds=2).clicks, 1)
        self.assertEqual(len(self.judge.asked), 2)

    def test_a_refusal_ends_the_run_and_says_why(self):
        def act(x, y, item):
            raise R.Refused("“Send” needs the person's OK.")

        run = self.run_on(FakeWindow(1), act=act, times=5)
        self.assertEqual((run.clicks, run.trouble), (0, "“Send” needs the person's OK."))

    def test_a_pair_that_stays_is_not_tried_again(self):
        run = self.run_on(FakeWindow(4), pairs=True, times=9)
        self.assertEqual(self.clicked, ["hot", "cold", "Paris", "France"])
        self.assertEqual([len(a) for a in self.judge.apart], [0, 1, 2])
        self.assertEqual(run.trouble, "", "nothing is left to match, so it waits")

    def test_a_matched_pair_may_come_back_on_the_next_board(self):
        screen = FakeWindow(4)

        def act(x, y, item):
            self.clicked.append(item.text)
            if self.clicked == ["hot", "cold"]:
                screen.turn(5)  # the same two words, dealt anew
            return True

        self.run_on(screen, pairs=True, act=act, times=4)
        self.assertEqual(self.clicked, ["hot", "cold"] * 2)
        self.assertEqual(self.judge.apart[:2], [frozenset(), frozenset()])

    def test_a_window_that_goes_away_ends_the_run_and_says_why(self):
        screen = FakeWindow(1)

        def close():  # while the model is thinking
            screen.why = "“Pairs” was closed."

        self.judge.before_answer = close
        run = self.run_on(screen, seconds=2)
        self.assertEqual((self.clicked, run.trouble), ([], "“Pairs” was closed."))
        self.assertLess(run.seconds, 0.4)

    def test_it_lets_the_person_finish_in_that_window_first(self):
        screen, begun = FakeWindow(1), time.perf_counter()

        def theirs():  # they click something in there, and that changes the page
            busy = time.perf_counter() - begun < 0.15
            if not busy and screen.number == 1:
                screen.turn(2)
            return busy

        run = self.run_on(screen, seconds=2, theirs=theirs)
        self.assertEqual((self.clicked, run.trouble), (["Paris"], ""))
        self.assertEqual([a.split("\n")[0] for a in self.judge.asked], ["France"], "nothing is read meanwhile")

    def test_it_does_not_click_while_the_person_does(self):
        busy = [False]
        self.judge.before_answer = lambda: (busy.__setitem__(0, True), threading.Timer(0.1, busy.__setitem__, (0, False)).start())
        began, at = time.perf_counter(), []

        def act(x, y, item):
            at.append((busy[0], time.perf_counter() - began))
            return self.click(x, y, item)

        self.run_on(FakeWindow(1), act=act, seconds=2, theirs=lambda: busy[0])
        self.assertEqual(self.clicked, ["cold"])
        self.assertFalse(at[0][0])
        self.assertGreater(at[0][1], 0.09)
        self.assertEqual(len(self.judge.asked), 1, "the same words need no second answer")

    def test_a_click_that_came_too_late_is_made_again(self):
        tries = []

        def act(x, y, item):  # the first time, the hands had to wait for the person
            tries.append(item.text)
            return len(tries) > 1 and self.click(x, y, item)

        run = self.run_on(FakeWindow(1), act=act, seconds=2)
        self.assertEqual((tries, self.clicked, run.clicks), (["cold", "cold"], ["cold"], 1))
        self.assertEqual(len(self.judge.asked), 1)

    def test_it_clicks_where_the_window_is_now(self):
        self.frame, spots = (1000, 500, 1300, 600), []

        def act(x, y, item):
            spots.append((x, y))
            return self.click(x, y, item)

        self.judge.before_answer = lambda: setattr(self, "frame", (40, 30, 340, 130))  # it is dragged away
        self.run_on(FakeWindow(1), act=act)
        x, y = spots[0]
        self.assertTrue(40 <= x < 340 and 30 <= y < 130, spots)

    def test_a_lost_reply_is_asked_for_again_only_once(self):
        def stall():
            if len(self.judge.asked) == 1:
                time.sleep(0.5)

        self.judge.before_answer = stall
        with patch.object(R, "PATIENCE_S", 0.05):
            started = time.perf_counter()
            run = self.run_on(FakeWindow(1), seconds=2)
        self.assertEqual((run.clicks, len(self.judge.asked)), (1, 2))
        self.assertLess(time.perf_counter() - started, 0.45)

    def test_a_pause_the_provider_asks_for_is_kept(self):
        def busy():
            if len(self.judge.asked) == 1:
                raise Busy(0.15)

        self.judge.before_answer = busy
        run = self.run_on(FakeWindow(1), seconds=2)
        self.assertEqual(run.clicks, 1)
        self.assertAlmostEqual(run.paused, 0.15, delta=0.05)


class ByLook(unittest.TestCase):
    """Nine fields of 100 pixels. A screen is a number: which of them is lit, or 0 for none."""

    def setUp(self):
        self.words = {}  # what is written where: {(x, y): text}, in pixels of the window

        async def read(shot):
            left, top = self.crop
            return [
                [Label(text, 1000 * (x - left) / shot.width, 1000 * (y - top) / shot.height, 90, 90)]
                for (x, y), text in self.words.items()
                if 0 <= x - left < shot.width and 0 <= y - top < shot.height
            ]

        fast = {
            "read_labels": read, "UNSURE_S": 0.05, "SILENT_S": 0.1, "STAYS_S": 0.03,
            "frame_of": lambda window: (10, 20, 310, 320), "Map": lambda pixels: LitMap(pixels),
        }  # fmt: skip
        for name, value in fast.items():
            patcher = patch.object(R, name, value)
            patcher.start()
            self.addCleanup(patcher.stop)
        self.crop, self.clicked, self.asked = (0, 0), [], 0
        self.sure, self.after = 0.99, lambda: None

    def find(self, rule, view):
        self.asked += 1
        self.after()
        return Choice([(view.lit,)] if view.lit else [], self.sure)

    def run_on(self, screen, act=None, times=3, seconds=0.5, guess=False, theirs=lambda: False):
        def click(x, y, item):
            self.clicked.append((x, y, item.text))
            return True

        eye = R.Eye(screen, (0, 0, 300, 300), theirs)
        judge = Mock(find=self.find)
        judge.name = "Test"
        return R.by_look(eye, judge, "r", act or click, threading.Event(), times, seconds, guess)

    def test_every_new_picture_gets_its_own_look(self):
        screen = Lit(5)

        def act(x, y, item):
            self.clicked.append((x, y))
            screen.turn({5: 1, 1: 9, 9: 5}[screen.lit])
            return True

        run = self.run_on(screen, act)
        self.assertEqual(self.clicked, [(160, 170), (60, 70), (260, 270)], "where the window is")
        self.assertEqual((run.clicks, self.asked, run.trouble), (3, 3, ""))

    def test_what_has_gone_meanwhile_is_not_clicked(self):
        screen = Lit(5)
        self.after = lambda: screen.turn(1) if self.asked == 1 else None
        run = self.run_on(screen, times=1)
        self.assertEqual((self.clicked, run.clicks, self.asked), ([(60, 70, "")], 1, 2))

    def test_one_click_for_what_stays(self):
        run = self.run_on(Lit(5))
        self.assertEqual((run.clicks, len(self.clicked)), (1, 1))
        self.assertIn("Nothing there has changed", run.trouble)

    def test_the_same_place_may_light_up_again(self):
        screen = Lit(5)

        def act(x, y, item):
            self.clicked.append((x, y))
            screen.turn(0)
            threading.Timer(0.02, screen.turn, [5]).start()
            return True

        self.assertEqual(self.run_on(screen, act).clicks, 3)

    def test_with_nothing_to_click_it_waits_quietly(self):
        run = self.run_on(Lit(0), seconds=0.2)
        self.assertEqual((run.clicks, self.asked, run.trouble), (0, 1, ""))

    def test_hesitation_goes_back_unless_it_may_guess(self):
        self.sure = 0.4
        run = self.run_on(Lit(5))
        self.assertEqual(run.clicks, 0)
        self.assertIn("was not sure", run.trouble)
        self.assertEqual(self.run_on(Lit(5), guess=True, times=1).clicks, 1)

    def test_the_words_beside_it_can_forbid_the_click(self):
        self.words, self.crop = {(150, 160): "Delete", (20, 200): "Far away"}, (0, 94)

        def act(x, y, item):
            self.clicked.append(item.text)
            raise R.Refused("“Delete” needs the person's OK.")

        run = self.run_on(Lit(5), act)
        self.assertEqual((self.clicked, run.clicks), (["Delete"], 0))
        self.assertIn("needs the person's OK", run.trouble)

    def test_it_does_not_click_while_the_person_does(self):
        busy = [False]
        self.after = lambda: busy.__setitem__(0, True)
        run = self.run_on(Lit(5), seconds=0.15, theirs=lambda: busy[0])
        self.assertEqual((run.clicks, self.clicked), (0, []))


class OnSight(unittest.TestCase):
    """A reflex to a colour: blue is page 9, anything else is not."""

    def setUp(self):
        patcher = patch.object(R, "frame_of", lambda window: (0, 0, 300, 100))
        patcher.start()
        self.addCleanup(patcher.stop)

    def run_on(self, screen, act, times=3, seconds=0.4, theirs=lambda: False):
        blue = Thing(10, 5, 20, 10, (20, 10))

        def find(px, done):
            there = [blue] if px[0, 0, 0] == 9 else []
            return (None if done or not there else blue), done if there else []

        eye = R.Eye(screen, (0, 0, 300, 100), theirs)
        return R.on_sight(eye, find, act, threading.Event(), times, seconds)

    def test_once_for_each_appearance(self):
        screen, clicks = FakeWindow(9), []

        def act(x, y):
            clicks.append((x, y))
            screen.turn(1)
            threading.Timer(0.03, screen.turn, [9]).start()
            return True

        self.assertEqual(self.run_on(screen, act).clicks, 3)
        self.assertEqual(clicks, [(20, 10)] * 3)
        clicks.clear()
        self.assertEqual(self.run_on(FakeWindow(9), lambda x, y: clicks.append(1) or True).clicks, 1, "it stays")

    def test_the_next_thing_does_not_wait_for_a_change(self):
        things, clicks = [Thing(x, 5, 20, 10, (x + 10, 10)) for x in (10, 60, 90)], []
        find = lambda px, done: (next((t for t in things if t not in done), None), done)
        run = R.on_sight(
            R.Eye(FakeWindow(9), (0, 0, 300, 100)), find, lambda x, y: clicks.append(x) or True,
            threading.Event(), 9, 0.4,
        )  # fmt: skip
        self.assertEqual((run.clicks, clicks), (3, [20, 70, 100]))

    def test_a_refusal_ends_it_and_says_why(self):
        def act(x, y):
            raise R.Refused("“App” is minimized.")

        run = self.run_on(FakeWindow(9), act)
        self.assertEqual((run.clicks, run.trouble), (0, "“App” is minimized."))

    def test_it_waits_for_the_person_and_tries_again_when_late(self):
        began, tries = time.perf_counter(), []

        def act(x, y):
            tries.append(time.perf_counter() - began)
            return len(tries) > 1

        run = self.run_on(FakeWindow(9), act, theirs=lambda: time.perf_counter() - began < 0.1)
        self.assertEqual((run.clicks, len(tries)), (1, 2))
        self.assertGreater(tries[0], 0.09)


class LayOut(unittest.TestCase):
    def test_equal_words_get_names_of_their_own(self):
        items = [R.Item("text", "Open", x, y, 40, 10) for y in (10, 40) for x in (0, 90)]
        names, text = R.lay_out(items)
        self.assertEqual(text, "Open (1) | Open (2)\nOpen (3) | Open (4)")
        self.assertIs(names["Open (3)"], items[2])

    def test_names_are_plain_and_short(self):
        long = R.Item("text", "2\u202f310,00\u00a0EUR " + "x" * 88 + " y", 0, 0, 40, 10)
        names, _ = R.lay_out([long])
        self.assertEqual(list(names), ["2 310,00 EUR " + "x" * 87])


class Judges(unittest.TestCase):
    def web(self, judge, reply):
        self.sent = []

        def answer(request):
            self.sent.append(json.loads(request.content))
            return reply(len(self.sent))

        base = judge._web.base_url
        judge._web = httpx.Client(base_url=base, transport=httpx.MockTransport(answer))
        return judge

    def test_gemini_is_asked_once_per_decision(self):
        answers = {
            "fits": {"noul": 0.97},
            "pick": {"choice": "cold", "probabilities": {"hot": 0.02, "cold": 0.9, "Paris": 0.08}},
        }
        judge = self.web(GeminiJudge("key"), lambda n: httpx.Response(200, json={"answers": answers}))
        choice = judge.pick("rule", "hot\ncold | Paris", ["hot", "cold", "Paris"])
        self.assertEqual(choice, Choice([("cold",)], 0.9, "Paris"))
        answers["fits"]["noul"] = 0.1
        self.assertEqual(judge.pick("rule", "hot\ncold", ["hot", "cold"]), Choice([], 0.9))
        self.assertEqual((len(self.sent), self.sent[0]["model"]), (2, "gemini-decision-2"))

    def test_gemini_matches_only_what_holds_both_ways(self):
        cards = ["hot", "cold", "France", "Paris"]
        likely = [
            {"cold": 0.9, "France": 0.1},
            {"hot": 0.8, "Paris": 0.2},
            {"hot": 0.6, "Paris": 0.4},  # wants something that does not want it back
            {"France": 0.9, "cold": 0.1},
        ]
        answers = {f"q{i}": {"probabilities": p} for i, p in enumerate(likely)}
        answers["fits"] = {"noul": 0.99}
        judge = self.web(GeminiJudge("key"), lambda n: httpx.Response(200, json={"answers": answers}))
        self.assertEqual(judge.match("r", "s", cards), Choice([("hot", "cold")]))
        judge.match("r", "s", cards, {frozenset(("hot", "cold"))})
        self.assertNotIn("cold", self.sent[1]["questions"]["q0"]["criteria"])
        self.assertEqual(judge.match("r", "s", cards[:2]), Choice([("hot", "cold")]))
        self.assertEqual(list(self.sent[2]["questions"]), ["fits"], "one option is no question")
        likely = [  # everyone wants someone else
            {"France": 0.6, "Paris": 0.4},
            {"France": 0.8, "Paris": 0.2},
            {"Paris": 0.6, "cold": 0.4},
            {"hot": 0.7, "France": 0.3},
        ]
        answers |= {f"q{i}": {"probabilities": p} for i, p in enumerate(likely)}
        doubt = judge.match("r", "s", cards)
        self.assertEqual(doubt.clicks, [("cold", "France")])
        self.assertAlmostEqual(doubt.sure, 0.32)

    def test_gemini_looks_at_a_picture_with_a_ruler(self):
        view = Map(np.zeros((300, 600, 4), np.uint8))
        self.assertEqual((view.columns[-1], view.rows[-1]), ("P", "8"), "as many as fit its shape")
        self.assertEqual(view.box("C2"), (75.0, 37.5, 37.5, 37.5))
        answers = {
            "fits": {"noul": 0.97},
            "column": {"probabilities": {"A": 0.02, "B": 0.4, "C": 0.55, "P": 0.03}},
            "row": {"probabilities": {"2": 0.9, "8": 0.1}},
        }
        judge = self.web(GeminiJudge("key"), lambda n: httpx.Response(200, json={"answers": answers}))
        choice = judge.find("Click it.", view)
        self.assertEqual(choice.clicks, [("C2",)])
        self.assertAlmostEqual(choice.sure, 0.9, msg="B and C together are sure enough")
        text, picture = self.sent[0]["input"]
        self.assertIn("Click it.", text["text"])
        with Image.open(io.BytesIO(base64.b64decode(picture["data"]))) as sheet:
            self.assertEqual(sheet.size, (256 + 36, 128 + 36))
        self.assertEqual(len(self.sent[0]["questions"]["row"]["criteria"]), 8)
        answers["fits"]["noul"] = 0.1
        self.assertEqual(judge.find("r", view), Choice([], 0.9))

    def test_a_question_about_all_of_a_picture(self):
        answers = {"pick": {"probabilities": {"left": 0.2, "right": 0.8}}}
        judge = self.web(GeminiJudge("key"), lambda n: httpx.Response(200, json={"answers": answers}))
        choice = judge.answer("Which way is free?", ["left", "right"], Photo(np.zeros((300, 600, 4), np.uint8)))
        self.assertEqual(choice, Choice([("right",)], 0.8, "left"))
        self.assertEqual(list(self.sent[0]["questions"]["pick"]["criteria"]), ["left", "right"])
        with Image.open(io.BytesIO(base64.b64decode(self.sent[0]["input"][1]["data"]))) as picture:
            self.assertEqual(picture.size, (512, 256), "without a ruler around it")

    def test_a_decision_model_on_this_computer(self):
        """It says by itself where a thing is, as far from the left and the top as the picture is wide and high."""
        place = {"left": 0.25, "right": 0.5, "top": 0.5, "bottom": 0.75}
        answers = {"where": {"found": 0.9, "box": place}}
        judge = self.web(
            LocalJudge("http://127.0.0.1:8080/v1/systemone"), lambda n: httpx.Response(200, json={"answers": answers})
        )
        view = Map(np.zeros((300, 600, 4), np.uint8))
        choice = judge.find("Click the red door.", view)
        self.assertEqual((choice.box, choice.sure), ((150, 150, 150, 75), 0.9))
        self.assertIn("Click the red door.", self.sent[0]["questions"]["where"]["instructions"])
        self.assertTrue(self.sent[0]["images"][0].startswith("data:image/jpeg;base64,"))
        answers["where"] = {"found": 0.1, "box": None}
        self.assertEqual(judge.find("r", view), Choice([], 0.9))

    def test_one_that_knows_no_places_gets_a_ruler(self):
        answers = {
            "fits": {"noul": 0.97}, "column": {"probabilities": {"C": 1.0}}, "row": {"probabilities": {"2": 1.0}},
        }  # fmt: skip

        def reply(_):
            asked = self.sent[-1]["questions"]
            return httpx.Response(400) if "where" in asked else httpx.Response(200, json={"answers": answers})

        judge = self.web(LocalJudge("http://127.0.0.1:8080/v1/systemone", "d3"), reply)
        view = Map(np.zeros((300, 600, 4), np.uint8))
        self.assertEqual([judge.find("r", view).clicks for _ in range(2)], [[("C2",)]] * 2)
        self.assertEqual(["where" in sent["questions"] for sent in self.sent], [True, False, False])
        self.assertEqual(self.sent[0]["model"], "d3")

    def test_the_address_says_which_kind_it_is(self):
        def made(url="", key=""):
            return type(make_judge(Mock(quick_url=url, quick_model="m", quick_key="", gemini_api_key=key)))

        self.assertIs(made("http://127.0.0.1:8080/v1/systemone", "key"), LocalJudge)
        self.assertIs(made("http://127.0.0.1:11434/v1", "key"), ChatJudge)
        self.assertIs(made(key="key"), GeminiJudge)
        self.assertIs(made(), type(None))

    def test_gemini_asks_for_a_pause(self):
        text = {"error": {"message": "Rate limit exceeded. Please retry in 7s or upgrade."}}
        judge = self.web(GeminiJudge("key"), lambda n: httpx.Response(429, json=text))
        with self.assertRaises(Busy) as caught:
            judge.pick("rule", "hot", ["hot"])
        self.assertEqual(caught.exception.seconds, 7)

    def test_any_chat_model_can_decide(self):
        def reply(n):
            if n == 1:  # a model that cannot skip its reasoning refuses the option
                return httpx.Response(400, json={"error": "reasoning_effort"})
            text = "hot = Cold\nnonsense" if n == 3 else "Cold."
            return httpx.Response(200, json={"choices": [{"message": {"content": text}}]})

        judge = self.web(ChatJudge("http://127.0.0.1:11434/v1", "qwen"), reply)
        self.assertEqual(judge.name, "qwen on this computer")
        self.assertEqual(judge.pick("rule", "hot\nCold", ["hot", "Cold"]), Choice([("Cold",)]))
        self.assertEqual(judge.match("r", "s", ["hot", "Cold"]), Choice([("hot", "Cold")]))
        self.assertEqual(self.sent[2]["max_completion_tokens"], 32, "what worked stays")

        def slow(n):  # thinks until its words run out, unless it gets more of them
            enough = self.sent[-1]["max_tokens"] > 1000
            answer = {"message": {"content": "Cold"}} if enough else {"message": {}, "finish_reason": "length"}
            return httpx.Response(200, json={"choices": [answer]})

        judge = self.web(ChatJudge("http://127.0.0.1:11434/v1", "qwen"), slow)
        self.assertEqual(judge.pick("r", "s", ["hot", "Cold"]), Choice([("Cold",)]))
        said = {"text": "None."}
        judge = self.web(
            ChatJudge("http://127.0.0.1:11434/v1", "qwen"),
            lambda n: httpx.Response(200, json={"choices": [{"message": {"content": said["text"]}}]}),
        )
        self.assertEqual(judge.pick("r", "s", ["hot"]), Choice())
        said["text"] = "I would click the blue one."
        self.assertEqual(judge.pick("r", "s", ["hot"]), Choice(sure=0.0), "not on the screen")
        view = Map(np.zeros((300, 600, 4), np.uint8))
        for text, choice in {
            "c7.": Choice([("C7",)]), "None": Choice(), "C9": Choice(sure=0.0), "The blue": Choice(sure=0.0),
        }.items():  # fmt: skip
            said["text"] = text
            self.assertEqual(judge.find("r", view), choice)
        self.assertIn("data:image/", json.dumps(self.sent[-1]))


if __name__ == "__main__":
    unittest.main()
