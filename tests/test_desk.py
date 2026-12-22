# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""The shared desktop and its MCP server. No real desktop access and no other app."""

import asyncio
import base64
import io
import json
import subprocess
import sys
import tempfile
import threading
import unittest
from pathlib import Path
from unittest.mock import AsyncMock, MagicMock, patch

import numpy as np
from fake_windows import Desktop, Window, WindowPicture
from PIL import Image

from lightsuit import awake
from lightsuit import desk as D
from lightsuit import win_control as W
from lightsuit.audit import AuditLog
from lightsuit.hands import Late
from lightsuit.mcp_server import TOOLS, Server, app_name
from lightsuit.screen import Shot
from lightsuit.uia import Control, meant


def blank(frame_id=1, shade=30) -> Shot:
    px = np.full((108, 192, 4), shade, np.uint8)
    return Shot(px.tobytes(), 192, 108, frame_id=frame_id)


CONTROLS = [
    Control("button", "Save", 10, 10, 50, 25),
    Control("button", "Send", 60, 10, 100, 25),
    Control("field", "Name", 10, 40, 90, 55),
]


class Names(unittest.TestCase):
    def test_match_prefers_exact_then_controls(self):
        items = [
            D.Item("text", "Save", 0, 0, 9, 9),
            D.Item("button", "Save", 0, 20, 9, 9),
            D.Item("button", "Save as…", 0, 40, 9, 9),
        ]
        self.assertEqual(D.match(items, "save"), [items[1]])
        self.assertEqual(D.match(items, "as"), [items[2]])
        self.assertEqual(D.match(items, "missing"), [])

    def test_text_already_named_by_a_control_is_not_listed_twice(self):
        text = [D.Item("text", "Save", 15, 12, 20, 9), D.Item("text", "Total", 9, 80, 30, 9)]
        names = [i.text for i in D.name_items(CONTROLS, text, blank())]
        self.assertEqual(names, ["Save", "Send", "Name", "Total"])

    def test_steps_are_described_from_what_they_do(self):
        self.assertEqual(D.describe({"do": "click", "target": "Send"}), "Click “Send”")
        self.assertEqual(D.describe({"do": "press", "keys": "ctrl+s"}), "Press Ctrl + S")
        self.assertEqual(D.describe({"do": "click", "target": "Fire", "seconds": 2}), "Press “Fire” and hold")


FORM = {"Save": (30, 18), "Send": (80, 18), "Name": (50, 48)}


class Shared(unittest.IsolatedAsyncioTestCase):
    """A desk on a made-up desktop: a form in front, and a chat behind it on the right."""

    async def asyncSetUp(self):
        folder = tempfile.TemporaryDirectory(ignore_cleanup_errors=True)
        self.addCleanup(folder.cleanup)
        audit = AuditLog(Path(folder.name) / "a.sqlite3")
        self.addCleanup(audit.close)
        self.form = Window(1, "Form", (100, 60, 400, 260), controls=dict(FORM), app="form")
        self.chat = Window(2, "Chat", (300, 40, 620, 300), 2, shade=60, controls={"Reply": (280, 200)}, app="chat")
        self.desktop = WindowPicture.desktop = Desktop(self, self.form, self.chat)
        self.overlay, screen = MagicMock(), MagicMock()
        self.overlay.act.return_value = 0.0
        screen.grab.side_effect = self.desktop.screen
        self.opens = {}  # what each app opens
        for name, value in {
            "HumanWatch": MagicMock(), "read_labels": AsyncMock(return_value=[]), "prepare": lambda: None,
            "WindowScreen": WindowPicture, "settled": lambda source, *_: source.grab(), "answers": lambda *_: True,
            "raise_window": self.desktop.raise_, "caret_of": lambda w: None, "SOON_S": 60,
            "open_app_or_url": self._open,
        }.items():  # fmt: skip
            patcher = patch.object(D, name, value)
            patcher.start()
            self.addCleanup(patcher.stop)
        self.notices = 5  # what Windows says about the person: they can be spoken to
        patcher = patch.object(W, "_notices", lambda: self.notices)
        patcher.start()
        self.addCleanup(patcher.stop)
        self.desk = D.Desk(self.overlay, audit, screen)
        self.desk.reader = MagicMock()
        self.desk.reader.controls.side_effect = self.desktop.controls
        self.hands, self.watch = MagicMock(), self.desk.watch
        self.desk.hands = self.hands
        self.hands.busy_elsewhere.return_value = self.hands.is_their_turn.return_value = False
        self.watch.last_used.return_value, self.watch.since_used.return_value = (0, 999.0), 999.0
        self.session = D.Session("Claude", allowed=True)
        self.answers = []
        self.overlay.drive.side_effect = self._person

    def _person(self, *_, id="", **__):
        """Answers the bar's questions the way a person would."""
        if id and self.answers:
            event = {"event": "drive_answer", "id": id, "answer": self.answers.pop(0)}
            asyncio.get_running_loop().call_soon(self.desk.on_event, event)

    def _open(self, target, _own_window):
        if self.hands.busy_elsewhere.return_value:
            self.watch.last_used.return_value = (2, 0.5)
        self.desktop.open(self.opens[target])
        return {"ok": True}

    async def act(self, *steps, **more) -> str:
        return (await self.desk.call(self.session, "act", {"steps": list(steps), **more}))[0]["text"]

    async def look(self, **args) -> str:
        return (await self.desk.call(self.session, "look", args))[0]["text"]

    def clicked(self):
        """The window and the place of every click, the place as seen from inside the window."""
        spots = []
        for call in self.hands.click.call_args_list:
            window, x, y = call.args[:3]
            left, top, _, _ = self.desktop[window].area
            spots.append((window, x - left, y - top))
        return spots


class Plans(Shared):
    async def test_nothing_happens_before_the_person_allows_it(self):
        self.session.allowed, self.answers = False, ["deny"]
        with self.assertRaisesRegex(D.Halt, "said no"):
            await self.act({"do": "click", "target": "Save"})
        self.hands.click.assert_not_called()

    async def test_plan_stops_at_the_first_failure(self):
        text = await self.act(
            {"do": "click", "target": "Save"}, {"do": "drag", "target": "Save"}, {"do": "press", "keys": "a"}
        )
        self.assertIn("1. Done", text)
        self.assertIn("2. Not done", text)
        self.assertIn("The 1 later step was not run", text)
        self.assertEqual(self.clicked(), [(1, 30, 18)])
        self.hands.press.assert_not_called()

    async def test_a_row_of_keys_tells_what_each_one_did(self):
        """An AI that only read "Done" made up the rules of a game, and went on guessing."""
        self.form.controls = {"Fox": (30, 100)}

        def press(window, keys):
            x, y = self.form.controls["Fox"]
            if keys == ["right"] and x < 100:
                self.form.controls["Fox"] = (x + 40, y)

        await self.look(window="form")
        self.hands.press.side_effect = press
        right, up = ({"do": "press", "keys": key} for key in ("right", "ArrowUp"))
        said = await self.act(right, {"do": "wait", "seconds": 0}, up, right, right)
        self.assertIn(
            "5. Done: Press Right\nWhat each key did, one after the other:\n"
            "right: #969696 28x12 went right by 40 to 70,100.\nup: no change.\n"
            "right: #969696 28x12 went right by 40 to 110,100.\nright: no change.\nScreenshot", said,
        )  # fmt: skip
        said = await self.act(right | {"times": 2})
        self.assertIn("What each key did, one after the other:\nright 2 times: no change.\nScreenshot", said)
        said = await self.act(*[up] * 6)
        self.assertIn("\nup: no change, 6 times.\nTo play a game, do not guess more keys. ", said)
        for others in ([{"do": "type", "text": "7"}], [{"do": "press", "keys": "ctrl+s"}]):
            said = await self.act(*others, *[right] * (others[0]["do"] == "type"))
            self.assertNotIn("What each key did", said, "in a form or a table, that would only take time")

    async def test_a_row_of_keys_into_a_window_that_changes_its_size(self):
        def press(window, keys):
            left, top, right, bottom = self.form.area
            self.form.area = left, top, right + 10, bottom

        await self.look(window="form")
        self.hands.press.side_effect = press
        said = await self.act(*[{"do": "press", "keys": "x"}] * 3)
        self.assertIn("3. Done: Press X", said)
        self.assertNotIn("What each key did", said)

    async def test_on_a_calculator_7_is_the_key_7(self):
        """And #7 is the seventh thing in the list, whatever is written on it."""
        self.form.controls = {"9": (30, 18), "C": (80, 18), "2": (30, 48)}
        self.assertIn("#3 button “2” ", await self.look(window="form"))
        text = await self.act(*({"do": "click", "target": t} for t in ("2", "#2", "3")))
        self.assertEqual(self.clicked(), [(1, 30, 48), (1, 80, 18), (1, 30, 48)])
        self.assertIn("2. Done: Click “C”", text, "so the AI can check what it clicked")

    async def test_numbers_are_not_carried_into_a_window_that_has_just_opened(self):
        await self.look(window="form")
        self.opens["calc"] = Window(5, "Calculator", (0, 0, 200, 200), 6, controls={"7": (30, 18), "1": (80, 18)})
        await self.act({"do": "open", "target": "calc"}, {"do": "click", "target": "1"})
        self.assertEqual(self.clicked(), [(5, 80, 18)])

    async def test_the_end_counts_wherever_a_model_writes_it(self):
        """A small model sent {"finished": true} as the last step of every plan."""
        click = {"do": "click", "target": "Save"}
        for steps, more in (([click, {"finished": True, "text": "Saved"}], {}), ([click | {"finished": True}], {}),
                            ([click], {"finished": True})):  # fmt: skip
            with self.subTest(steps), patch.object(self.desk, "_finish", wraps=self.desk._finish) as finish:
                said = await self.act(*steps, **more)
                self.assertIn("1. Done: Click “Save”", said)
                self.assertNotIn("Not done", said)
                finish.assert_called_once_with(done=True)
        self.assertIn("1. Done", await self.act(click, {"target": "Save", "finished": False}))
        self.assertEqual(await self.act({"finished": True}), "Finished.")
        self.assertIn('1. Not done: A step. It has no "do"', await self.act({"target": "Save"}))
        with self.assertRaisesRegex(D.Halt, "a list of steps such as"):
            await self.act("click Save")

    async def test_sending_asks_and_a_no_is_final(self):
        self.answers = ["deny"]
        self.assertIn("The person said no", await self.act({"do": "click", "target": "Send"}))
        self.hands.click.assert_not_called()
        self.answers = ["allow"]
        await self.act({"do": "click", "target": "Send"})
        self.assertEqual((self.clicked(), self.answers), ([(1, 80, 18)], []))

    async def test_escape_pauses_at_once_and_it_goes_on_when_told_to(self):
        plan = {"steps": [{"do": "wait", "seconds": 3}, {"do": "click", "target": "Save"}]}
        call = asyncio.create_task(self.desk.call(self.session, "act", plan))
        await asyncio.sleep(0.15)
        await asyncio.to_thread(self.desk._escaped)
        with self.assertRaisesRegex(D.Halt, "paused you"):
            await asyncio.wait_for(call, 0.5)
        self.hands.click.assert_not_called()
        self.assertTrue(self.session.paused)
        self.assertEqual(self.overlay.drive.call_args.args[1], "paused")
        again = asyncio.create_task(self.desk.call(self.session, "look", {}))
        await asyncio.sleep(0.05)
        self.assertFalse(again.done(), "the AI waits until it may go on")
        self.desk.on_event({"event": "drive_resume"})
        self.assertEqual((await asyncio.wait_for(again, 1))[1]["type"], "image")

    async def test_a_pause_answers_an_open_question(self):
        call = asyncio.create_task(self.act({"do": "click", "target": "Send"}))
        await asyncio.sleep(0.1)
        await asyncio.to_thread(self.desk._escaped)
        with self.assertRaisesRegex(D.Halt, "paused you"):
            await asyncio.wait_for(call, 0.5)
        self.hands.click.assert_not_called()

    async def test_stop_during_a_pause_does_not_ask_again(self):
        self.session.paused = True
        call = asyncio.create_task(self.look())
        await asyncio.sleep(0.05)
        self.desk.on_event({"event": "drive_stop"})
        with self.assertRaisesRegex(D.Halt, "stopped you"):
            await asyncio.wait_for(call, 0.5)
        self.assertFalse(any(c.kwargs.get("question") for c in self.overlay.drive.call_args_list))

    async def test_stop_ends_the_permission(self):
        call = asyncio.create_task(self.act({"do": "wait", "seconds": 3}))
        await asyncio.sleep(0.1)
        self.desk.on_event({"event": "drive_stop"})
        with self.assertRaisesRegex(D.Halt, "stopped you"):
            await asyncio.wait_for(call, 0.5)
        self.assertFalse(self.session.allowed)
        self.assertEqual(self.overlay.drive.call_args.args, (), "the bar folds away")

    async def test_another_app_cannot_cancel_this_one(self):
        self.desk._driver = self.session
        self.desk.cancel(D.Session("Other"))
        self.assertFalse(self.desk._stop.is_set())

    async def test_a_target_that_looks_the_same_is_not_searched_again(self):
        await self.act(*({"do": "click", "target": n} for n in ("Save", "Name", "Save", "Name")))
        self.assertEqual(self.hands.click.call_count, 4)
        self.assertLessEqual(self.desk.reader.controls.call_count, 3)

    async def test_a_moved_target_is_not_clicked(self):
        def flicker(window):
            self.form.shade = (self.form.shade + 40) % 240
            return shot(window)

        shot = WindowPicture.grab
        with patch.object(WindowPicture, "grab", flicker):
            text = await self.act({"do": "click", "target": "Save"})
        self.assertIn("kept changing", text)
        self.hands.click.assert_not_called()

    async def test_a_reflex_with_a_rule_needs_a_model(self):
        with self.assertRaisesRegex(D.Halt, "no quick model"):
            await self.desk.call(self.session, "react", {"rule": "Click the answer."})

    async def test_the_person_reads_the_rule_and_which_window_it_is_for(self):
        self.desk.judge = MagicMock()
        self.desk.judge.name = "Gemini"
        for area, where in (None, "in “Form”"), ([110, 70, 180, 90], "in that part of “Form”"):
            self.answers = ["deny"]
            with self.assertRaises(D.Halt):
                await self.desk.call(self.session, "react", {"rule": "Click the answer.", "area": area})
            asked = [c.kwargs["detail"] for c in self.overlay.drive.call_args_list if c.kwargs.get("question")]
            self.assertEqual(asked[-1], f"“Click the answer.” Gemini reads the words {where} and decides.")
        self.hands.click.assert_not_called()

    async def test_the_person_is_told_before_a_model_gets_pictures(self):
        self.desk.judge = judge = MagicMock()
        judge.name = "Gemini"
        self.answers = ["deny"]
        with self.assertRaises(D.Halt):
            await self.desk.call(self.session, "react", {"rule": "Click the red one.", "see": True})
        asked = [c.kwargs["detail"] for c in self.overlay.drive.call_args_list if c.kwargs.get("question")]
        self.assertEqual(asked[-1], "“Click the red one.” Gemini gets pictures of “Form” and decides.")
        judge.find.assert_not_called()  # and nothing goes out without a yes
        with self.assertRaisesRegex(D.Halt, "leave out see"):
            await self.desk.call(self.session, "react", {"rule": "Pair them.", "see": True, "pairs": True})


class Units(Shared):
    """Google's models and some others count every picture from 0 to 1000, whatever they are told."""

    async def asyncSetUp(self):
        await super().asyncSetUp()
        self.assertIn("Screenshot 300x200 of “Form”", await self.look(window="form"))

    async def test_a_busy_app_may_show_an_old_picture(self):
        await self.act({"do": "click", "target": "Save"})
        with patch.object(D, "answers", lambda window, *_: window != 1):
            self.assertIn("still busy, so this picture may be old", await self.look())
        self.assertNotIn("busy", await self.look())

    async def test_nobody_has_to_wait_for_a_busy_app(self):
        told = []

        def settled(source, since, limit_s, answers):
            told.append(answers())
            self.desk._stop.set()  # the person steps in
            told.append(answers())
            return source.grab()

        with patch.object(D, "answers", lambda *_: False), patch.object(D, "settled", settled):
            await self.act({"do": "click", "target": "Save"})
        self.assertEqual(told, [False, True])

    async def test_a_place_beyond_the_picture(self):
        told = await self.act({"do": "click", "x": 100, "y": 700})
        self.assertIn("which was 300 wide and 200 high. You seem to count from 0 to 1000", told)
        self.assertIn("Screenshot 1000x1000 of “Form”", told)
        self.hands.click.assert_not_called()
        self.assertIn("not in the window", await self.act({"do": "click", "x": 700, "y": 18}))
        self.assertIn("which is 1000 wide and 1000 high", await self.act({"do": "click", "x": 1700, "y": 18}))
        await self.act({"do": "click", "x": 30, "y": 18})
        self.assertEqual(self.clicked(), [(1, 30, 18)])

    async def test_only_a_little_beyond_it_proves_nothing(self):
        for step in {"x": 310, "y": 20}, {"x": 20, "y": 215}, {"x": 20, "y": 4000}, {"x": -5, "y": 700}:
            told = await self.act({"do": "click", **step})
            self.assertIn("which is 300 wide and 200 high", told)
            self.assertIn("Screenshot 300x200", told)
        self.hands.click.assert_not_called()

    async def test_an_area_beyond_the_picture(self):
        self.assertIn("closer look", await self.look(area=[0, 0, 1000, 1000]))  # that is all of it
        self.assertIn("closer look", await self.look(area=[100, 100, 310, 205]))
        told = await self.look(area=[100, 500, 300, 900])
        self.assertIn("You seem to count from 0 to 1000", told)
        self.assertIn("Screenshot 1000x1000 of “Form”", told)
        self.assertIn("closer look", await self.look(area=[10, 10, 60, 40]))

    async def test_a_line_beyond_the_picture(self):
        told = await self.act({"do": "drag", "path": [[20, 20], [900, 20]]})
        self.assertIn("You seem to count from 0 to 1000", told)
        self.hands.draw.assert_not_called()

    async def test_what_a_program_has_noticed(self):
        self.answers = ["always"]
        self.hands.hold.return_value = self.hands.keep.return_value = None
        for noticed, size in (False, "300x200"), (True, "1000x1000"), (False, "1000x1000"):
            with patch.object(D.World, "afterwards", lambda w, *_: setattr(w, "thousandths", noticed) or ""):
                told = (await self.desk.call(self.session, "react", {"program": "look()"}))[0]["text"]
            self.assertIn(f"Screenshot {size} of “Form”", told)

    def test_both_ways_to_count_give_the_same_place(self):
        for width, height in (1050, 1102), (1920, 1040), (600, 1800), (640, 480):
            pixels = np.full((height, width, 4), 255, np.uint8)
            spot = np.s_[height // 2 : height // 2 + 40, width * 3 // 4 : width * 3 // 4 + 40]
            pixels[spot] = 0
            view = D.View(Shot(pixels.tobytes(), width, height), [], "", True, 1, square=True)
            picture = np.asarray(view.image().convert("L"))
            self.assertEqual(picture.shape, (1000, 1000))
            y, x = (round(float(side.mean()) + 0.5) for side in np.where(picture < 60))
            self.assertAlmostEqual(x * view.scale, width * 3 // 4 + 20, delta=2)
            self.assertAlmostEqual(y * view.scale, height // 2 + 20, delta=2)


class Programs(Shared):
    """A reflex that the AI writes itself, for one window."""

    async def play(self, program: str, **more) -> str:
        self.hands.hold.return_value = self.hands.keep.return_value = None
        return (await self.desk.call(self.session, "react", {"program": program, **more}))[0]["text"]

    def asked(self) -> list[tuple[str, str]]:
        calls = [c.kwargs for c in self.overlay.drive.call_args_list if c.kwargs.get("question")]
        return [(c["question"], c["detail"]) for c in calls]

    async def test_the_person_reads_what_it_can_do(self):
        self.answers = ["deny"] * 3
        for program in ('# Moves the snake\nfor k in ["left", "up"]: press(k)', "click(30, 18)", "note(1)"):
            with self.assertRaisesRegex(D.Halt, "said no"):
                await self.play(program, seconds=20)
        self.assertEqual(self.asked(), [
            ("Let Claude act on its own for 20 seconds?", "“Moves the snake” It follows a small program that it "
             "wrote itself, only in “Form”. It can press Left, Up."),
            ("Let Claude act on its own for 20 seconds?", "It follows a small program that it wrote itself, only in "
             "“Form”. It can click."),
            ("Let Claude act on its own for 20 seconds?", "It follows a small program that it wrote itself, only in "
             "“Form”. It only looks."),
        ])  # fmt: skip
        self.assertEqual((self.hands.press.mock_calls, self.hands.click.mock_calls), ([], []))

    async def test_it_runs_in_that_window_and_tells_what_it_did(self):
        await self.look()  # the whole screen, with the form at 100, 60
        self.answers = ["always"]
        said = await self.play("""
# Presses what is brightest
look()
send = things("#9d9d9d", near=3)[0]
note(send.x, send.y, "found", memory.get("runs", 0))
memory["runs"] = memory.get("runs", 0) + 1
click(send)
press("left", 2)
""")
        self.assertIn("pressed 2 keys and clicked 1 times", said)
        self.assertRegex(said, r"Its notes, with the seconds since it began:\n\[0\.\d\] 180 78 found 0\n")
        self.assertEqual(self.clicked(), [(1, 80, 18)])
        said = await self.play("again")
        self.assertRegex(said, r"\[0\.\d\] \d+ \d+ found 1\n")
        self.assertEqual(len(self.asked()), 1, "they allowed programs for as long as this lasts")

    async def test_an_ai_can_find_its_mistake(self):
        """A model took the seconds beside the points for the points, seven times, and never knew."""
        self.answers = ["always"]
        said = await self.play("""
ENOUGH = 15
while look():
    seen = numbers("Points: 0 40 s")
    memory["points"] = seen[-1]
    blue = things("#1f7ae0")
    if memory["points"] >= ENOUGH:
        break
""")
        self.assertRegex(said, r"^The program ran for 0\.\d seconds and ended by itself, with the break in line 8\. It looked 1 times")
        self.assertIn("It never found #1f7ae0.", said)
        self.assertIn("\nIn the end: seen = [0, 40], blue = [], memory = {'points': 40}\n", said)
        self.assertNotIn("ENOUGH =", said, "it has written that itself")
        said = await self.play("look()\nx = 7 // 2\nstop('it is there.')")
        self.assertRegex(said, r"seconds and stopped itself: it is there\. It looked .*\nIn the end: x = 3, memory = ")
        said = await self.play("y = 2 + 3\nz = y / 0")
        self.assertRegex(said, r"clicked 0 times\. Line 2: .*\nIn the end: y = 5, memory = ")
        said = await self.play("while look(): pass", seconds=1)
        self.assertRegex(said, r"^The program ran for 1\.\d seconds, until its time was up\.")

    async def test_it_is_told_what_has_never_moved(self):
        """A model moved the mouse 9,000 times in a game that only knows keys, and took for granted that it works."""
        self.answers = ["always"]
        before = [np.full((120, 200, 4), 255, np.uint8) for _ in range(4)]
        for i, px in enumerate(before):
            px[100:110, 60:100, :3] = (0x2E, 0x20, 0x16)
            px[20 * i + 5 : 20 * i + 17, 150:162, :3] = (0xE0, 0x7A, 0x1F)
        said = self.desk._colors(before[-1], 1.0, film=before[:-1])
        self.assertIn("\n#16202e: 40x10 at 80,104\n", said)
        self.assertTrue(said.endswith(
            "\nSince the program began, only this has moved or changed: #1f7ae0. All the rest is where it was."
        ), said)  # fmt: skip
        before[-1][100:110, 10:20, :3] = (0x2E, 0x20, 0x16)
        said = self.desk._colors(before[-1], 1.0, film=before[:-1])
        self.assertIn("moved or changed: of #16202e 10x10 at 14,104; #1f7ae0. All", said)
        self.assertNotIn("Since", self.desk._colors(before[-1], 1.0))

    async def test_it_is_told_by_name_what_it_does_not_steer(self):
        """"All the rest is where it was" was not enough for a small model: it clicked 466 times at a bowl."""
        self.answers = ["always"]
        film = [np.full((300, 400, 4), 255, np.uint8) for _ in range(4)]
        for i, px in enumerate(film):
            px[:20, :, :3] = (0x20, 0x20, 0x1F)  # a title bar
            px[250:262, 100:160, :3] = (0x2E, 0x20, 0x16)  # what it wants to steer
            px[250:262, 200:210, :3] = (0x2E, 0x20, 0x16)  # no more than a letter
            px[40 * i + 40 : 40 * i + 60, 300:320, :3] = (0xE0, 0x7A, 0x1F)
        said = self.desk._colors(film[-1], 1.0, film=film[:-1], acted=True)
        self.assertIn("\nThese never moved, whatever the program did: #16202e 60x12 at 130,256. If", said)
        self.assertIn('send the program "explore()" next', said)
        self.assertNotIn("never moved", self.desk._colors(film[-1], 1.0, film=film[:-1]), "it did nothing")
        film[0][250:262, 100:160, :3] = 255
        self.assertNotIn("never moved", self.desk._colors(film[-1], 1.0, film=film[:-1], acted=True))

    async def test_it_sees_how_it_looked_meanwhile(self):
        """An AI is blind while its program runs, so it gets some pictures from that time."""
        self.answers = ["always"]
        self.hands.hold.return_value = self.hands.keep.return_value = None
        for i in range(1, 9):
            timer = threading.Timer(i * 0.25, setattr, (self.form, "shade", 90 + 15 * i))
            timer.start()
            self.addCleanup(timer.join)
        parts = await self.desk.call(self.session, "react", {"program": "while look(): pass", "seconds": 2.2})
        self.assertEqual([part["type"] for part in parts], ["text", "image", "text", "image"])
        self.assertRegex(parts[2]["text"], r"^A second picture \(\d+x\d+\): how it looked after 0\.\d, .*1\.\d seconds, from left")
        row = Image.open(io.BytesIO(base64.b64decode(parts[3]["data"]))).convert("L")
        shades = [row.getpixel((round((i + 0.5) * row.width / 4), 4)) for i in range(4)]
        self.assertEqual(shades, sorted(shades))
        self.assertGreater(shades[-1], shades[0] + 20)
        self.assertLess(sum(len(parts[i]["data"]) for i in (1, 3)), D.SHOT_BYTES * 4 / 3)
        parts = await self.desk.call(self.session, "react", {"program": "look()", "seconds": 1})
        self.assertEqual([part["type"] for part in parts], ["text", "image"], "there was nothing in between")

    async def test_blind_keys_are_no_way_to_learn(self):
        self.answers = ["always"]
        self.assertIn("It never read", await self.play('press("left", 9)'))
        self.assertNotIn("It never", await self.play('look()\npress("left", 9)'))

    async def test_who_reads_the_board_once_has_looked(self):
        """A model read the whole board, searched for the way and won. Then it was told that it had never looked."""
        self.answers = ["always"]
        said = await self.play('things("#969696")\nfor i in range(9):\n    press("left")\n    settle()')
        self.assertIn("It looked 9 times", said)
        self.assertNotIn("It never", said)
        said = await self.play('for i in range(9):\n    press("left")\n    settle()')
        self.assertIn("It looked 9 times", said)
        self.assertIn("It never read", said)

    async def test_a_function_that_nothing_calls(self):
        """A model wrote def run() three times. Told only that nothing had happened, it gave up on programs."""
        self.answers = ["always"]
        said = await self.play('def run():\n    press("left")')
        self.assertIn("pressed 1 keys", said)
        self.assertIn(" Nothing in it called run(), so Lightsuit did.", said)
        said = await self.play('look()\ndef run():\n    press("left")')
        self.assertIn("pressed 0 keys", said)
        self.assertIn(" Nothing in it calls run().", said)
        said = await self.play("def explore():\n    pass\ndef distance(a, b):\n    return 1\nexplore()\ndistance(1, 2)")
        self.assertIn(" It has its own explore(), so Lightsuit's was not used.", said)
        self.assertNotIn("Nothing in it", said)

    async def test_keys_that_can_send_or_delete_are_a_question_of_their_own(self):
        self.answers = ["always", "deny"]
        await self.play('press("left")')
        with self.assertRaisesRegex(D.Halt, "said no"):
            await self.play('press("enter")')
        self.assertTrue(self.asked()[1][1].endswith("It can press Enter."))

    async def test_one_that_cannot_run_bothers_nobody(self):
        for program, says in (
            ("x = 1\nimport os\nos", "That program cannot run. Line 2"), ("again", "no program yet"), ("(", "Line 1"),
            ("click(5, 5)\nx = see(1)", "Line 2: “see” is not known here. To see and to act there are: look settle things"),
        ):  # fmt: skip
            with self.assertRaisesRegex(D.Halt, says):
                await self.play(program)
        with self.assertRaisesRegex(D.Halt, "one of"):
            await self.play("note(1)", rule="Click the answer.")
        self.assertEqual(self.asked(), [])

    async def test_the_model_that_helps_is_named(self):
        self.desk.judge = MagicMock()
        self.desk.judge.name = "Gemini"
        self.answers = ["deny"]
        with self.assertRaises(D.Halt):
            await self.play('look()\nclick(find("the red door"))')
        self.assertTrue(self.asked()[0][1].endswith("It can click. Gemini gets pictures of it and helps to decide."))

    async def test_a_closer_look_tells_exact_colours(self):
        await self.look(window="form")
        said = await self.look(area=[60, 0, 110, 40])
        self.assertIn("\n#5a5a5a: ", said)
        self.assertRegex(said, r"\n#9d9d9d: 28x12 at 80,18(\n|$)")

    async def test_so_does_the_report_after_a_program(self):
        """An AI guesses colours and places by eye, and then its program finds nothing."""
        self.answers = ["always"]
        said = await self.play('look()\nx = things("#9999ff")')
        self.assertIn("\nThe colours in it, exactly, with the size and the place of what has them:\n", said)
        self.assertIn("\n#969696: 28x12 at 30,18, 28x12 at 80,18\n#a4a4a4: 28x12 at 50,48\n\nScreenshot", said)


class Drawing(Shared):
    async def draw(self, *path, **more) -> str:
        self.hands.draw.return_value = more.pop("how", "message")
        return await self.act({"do": "drag", "path": [list(p) for p in path], **more})

    async def test_a_way_through_all_places(self):
        await self.look()
        await self.draw((120, 80), (180, 80), (180, 120))
        window, way, _ = self.hands.draw.call_args.args
        self.assertEqual((window, way[0][:2], way[-1][:2]), (1, (120, 80), (180, 120)))
        self.assertIn((180, 80), {(x, y) for x, y, _ in way})
        self.assertEqual(self.hands.click.mock_calls, [])

    async def test_places_are_those_of_the_window_it_works_in(self):
        await self.look(window="form")
        self.form.area = (110, 70, 410, 270)  # the person has moved it since
        await self.draw((20, 20), (80, 20))
        _, way, _ = self.hands.draw.call_args.args
        self.assertEqual((way[0][:2], way[-1][:2]), ((130, 90), (190, 90)))

    async def test_what_went_wrong_is_told(self):
        await self.look(window="form")
        self.assertIn("mouse came in between", await self.draw((20, 20), (80, 20), how="crossed"))
        self.hands.draw.reset_mock()
        for path, says in ([(20, 20), (310, 20)], "outside of your picture"), ([(20, 20)], "between 2 and 400"):
            self.assertIn(says, await self.draw(*path))
        self.assertIn("path is a list", await self.act({"do": "drag", "path": [1, 2]}))
        self.hands.draw.assert_not_called()

    async def test_a_key_can_stay_down_for_a_while(self):
        await self.look(window="form")
        await self.act({"do": "press", "keys": "right", "seconds": 99})
        self.hands.hold_for.assert_called_once_with(1, ["right"], 10.0)
        self.hands.press.assert_not_called()

    async def test_so_can_the_button(self):
        await self.look(window="form")
        self.hands.hold_button.return_value = "message"
        await self.act({"do": "click", "target": "Save", "seconds": 1.5})
        self.hands.hold_button.assert_called_once_with(1, 130, 78, 1.5)
        self.hands.click.assert_not_called()
        self.overlay.drive.assert_any_call("Claude", "working", ["Press “Save” and hold"], 0, hidden=False, programs=[1])


class Tabs(Shared):
    """A page that is open in a tab behind another one."""

    async def asyncSetUp(self):
        await super().asyncSetUp()
        self.chat.app, self.chat.title = "chrome", "Mail"
        self.names = ["Mail", "My bank", "Fox and hens - Memory usage - 18 MB"]
        self.desk.reader.tabs.side_effect = lambda window: self.names if window == 2 else 1 / 0

        self.desk.reader.choose.side_effect = self._choose

    def _choose(self, window, title):
        self.chat.title = self.names[meant(title, self.names)]
        self._paint()
        return "turned"

    def _paint(self):
        self.chat.shade, self.chat.controls = 90, {"Reply": (200, 120), "Play": (120, 200)}

    async def test_it_turns_to_the_tab(self):
        said = await self.act({"do": "focus", "target": "fox and hens"})
        self.desk.reader.choose.assert_called_once_with(2, "fox and hens")
        self.assertIn("“Fox and hens", said)
        self.assertEqual(self.session.window, 2)

    async def test_it_waits_until_the_tab_is_painted(self):
        """The title says at once that the tab is there, while the window still shows the one before."""

        def choose(window, title):
            self.chat.title = self.names[2]
            threading.Timer(0.4, self._paint).start()
            return "turned"

        self.desk.reader.choose.side_effect = choose
        said = await self.act({"do": "focus", "target": "fox and hens"}, {"do": "wait_for", "text": "Reply"})
        self.assertIn("“Play”", said)
        self.assertIn("of “Fox and hens", said)

    async def test_a_tab_that_shows_already_is_not_waited_for(self):
        self.desk.reader.choose.side_effect = lambda *_: "there"
        with patch.object(D, "TAB_S", 30):
            self.assertIn("1. Done", await asyncio.wait_for(self.act({"do": "focus", "target": "my bank"}), 5))

    async def test_a_tab_that_does_not_react_is_said(self):
        self.desk.reader.choose.side_effect = lambda *_: ""
        self.assertIn("“fox” does not react to that. Click it", await self.act({"do": "focus", "target": "fox"}))

    def test_what_a_title_means(self):
        self.assertEqual(meant("mail", ["My mail", "Mail 2", "Mail"]), 2)
        self.assertEqual(meant(" MAIL", ["My mail", "Mail 2"]), 1)
        self.assertEqual(meant("mail", ["Fox", "My mail"]), 1)
        self.assertIsNone(meant("mail", ["Fox"]))
        self.assertIsNone(meant(" ", ["Fox"]))

    async def test_the_other_tabs_stay_private(self):
        said = await self.act({"do": "focus", "target": "chess"})
        self.assertIn("No window matches “chess”", said)
        self.assertIn("“Mail”", said, "that one can be seen")
        self.assertNotIn("bank", said)
        self.desk.reader.choose.assert_not_called()

    async def test_opening_something_that_is_open_turns_to_it(self):
        """As in "open my game", which is no app at all."""
        with patch.object(D, "open_app_or_url", lambda *_: {"ok": False}):
            said = await self.act({"do": "open", "target": "Fox and hens"})
        self.assertIn("1. Done: Open Fox and hens (it was open already)", said)
        self.assertEqual(self.session.window, 2)

    async def test_another_way_is_suggested(self):
        with patch.object(D, "open_app_or_url", lambda *_: {"ok": False}):
            said = await self.act({"do": "open", "target": "paintbrush"})
        self.assertIn("was not found on this computer. Another app may do the same, and so may a website", said)


class Beside(Shared):
    """The person goes on working while the AI does."""

    def cover(self):
        """The person puts a window of theirs over everything."""
        self.watch.last_used.return_value = (9, 0.0)
        self.desktop.open(Window(9, "Letter", (0, 0, 640, 360), 5, shade=200, controls={"Save": (130, 78)}))

    async def test_a_plan_made_before_the_person_covered_it_still_works(self):
        text = await self.look()
        self.assertIn("the whole screen", text)
        self.assertIn("“Chat” (chat)", text)
        self.cover()
        text = await self.act({"do": "click", "x": 130, "y": 78}, {"do": "click", "x": 150, "y": 108})
        self.assertEqual(self.clicked(), [(1, 30, 18), (1, 50, 48)], "never into the person's window")
        self.assertIn("“Form”, the window you work in", text)
        self.assertEqual(self.session.view.shot.width, 300, "and that is all it sees")
        self.overlay.act.assert_not_called()

    async def test_names_mean_the_window_it_works_in(self):
        await self.act({"do": "click", "target": "Name"})
        self.cover()
        await self.act({"do": "click", "target": "Save"})
        self.assertEqual(self.clicked(), [(1, 50, 48), (1, 30, 18)])

    async def test_a_number_from_the_whole_screen_means_the_window_it_was_in(self):
        await self.look()
        number = [i.text for i in self.session.view.items].index("Save") + 1
        self.cover()
        await self.act({"do": "click", "target": f"#{number}"})
        self.assertEqual(self.clicked(), [(1, 30, 18)])

    async def test_a_closer_look_keeps_the_numbers(self):
        await self.look(window="form")
        before = self.session.view
        self.form.controls = {"Delete": (30, 18), **FORM}
        answer = await self.desk.call(self.session, "look", {"area": [0, 0, 100, 60]})
        self.assertEqual([a["type"] for a in answer], ["text", "image"])
        self.assertIs(self.session.view, before)

    async def test_it_can_start_in_a_window_behind_others(self):
        self.cover()
        text = await self.look(window="chat")
        self.assertIn("“Chat”, the window you work in", text)
        self.assertNotIn("Letter", text)
        self.assertEqual(self.desktop.front, 9, "the person's window stays in front")
        self.assertIn("the whole screen", await self.look(window="screen"))

    async def test_a_window_with_exactly_that_name_wins(self):
        self.form.title = "Notes about my chat"
        self.assertIn("of “Chat”", await self.look(window="chat"))

    async def test_a_page_that_the_person_covers_goes_on(self):
        """A browser stops a page that nobody can see, so a line of it stays in sight."""
        self.form.kind, home = "Chrome_WidgetWin_1", self.form.area
        await self.look(window="form")
        self.assertFalse(self.overlay.drive.call_args.kwargs["hidden"])
        self.cover()
        self.assertIn("1. Done", await self.act({"do": "click", "target": "Save"}))
        self.assertEqual(self.form.area[2], awake.DOT, "in the left corner of the screen")
        left, top, _, _ = self.form.area
        self.assertEqual(self.hands.click.call_args.args[:3], (1, left + 30, top + 18))
        self.assertEqual(self.desktop.front, 9)
        self.assertTrue(self.overlay.drive.call_args.kwargs["hidden"], "so the bar offers to show it")

        self.desk.on_event({"event": "drive_show"})
        while self.desktop.front != 1:
            await asyncio.sleep(0.01)
        self.assertEqual(self.form.area, home)

        self.desktop.raise_(9)  # they go on with their letter
        await self.act({"do": "click", "target": "Save"}, finished=True)
        self.assertEqual(self.form.area, home, "it is back as soon as the AI has finished")
        self.assertEqual([w.id for w in self.desktop.windows][:2], [9, 1])

    async def test_nothing_happens_on_a_locked_computer(self):
        self.notices = 1
        with self.assertRaisesRegex(D.Halt, "is locked"):
            await self.act({"do": "click", "target": "Save"})
        self.hands.click.assert_not_called()

    async def test_a_question_waits_for_the_end_of_a_game(self):
        self.desktop.open(Window(7, "Game", (0, 0, 640, 360), 7))
        self.notices = 2
        with patch.object(D, "ANSWER_LIMIT_S", 0.05):
            with self.assertRaisesRegex(D.Halt, "keeps its question until they are done"):
                await self.desk._ask(self.session, "", "Let Claude use this computer?")

    async def test_a_window_it_does_not_find_names_the_others(self):
        with self.assertRaisesRegex(D.Halt, "“Form”, “Chat”"):
            await self.look(window="Excel")

    async def test_it_follows_into_its_own_dialog_and_back(self):
        def click(window, x, y, *_):
            if window == 1:
                self.form.enabled = False
                self.desktop.open(Window(3, "Sure?", (150, 100, 300, 180), owner=1, controls={"Yes": (40, 40)}))
            else:
                self.form.enabled = True
                self.desktop.close(3)

        self.hands.click.side_effect = click
        text = await self.act({"do": "click", "target": "Save"})
        self.assertIn("“Sure?”, the window you work in", text)
        text = await self.act({"do": "click", "target": "Yes"})
        self.assertIn("“Form”, the window you work in", text)

    async def test_a_window_that_the_person_opens_is_not_followed(self):
        await self.act({"do": "click", "target": "Name"})

        self.hands.click.side_effect = lambda *_: self.cover()
        self.assertIn("“Form”, the window", await self.act({"do": "click", "target": "Save"}))

    async def test_a_window_that_a_click_opens_is_followed(self):
        page = Window(8, "Page", (0, 0, 640, 340), 7, app="chrome")
        self.hands.click.side_effect = lambda *_: self.desktop.open(page)
        self.assertIn("“Page”, the window you work in", await self.act({"do": "click", "target": "Save"}))

    async def test_a_window_that_a_click_brings_forward_is_followed(self):
        """Such as a link that opens in a browser that was there already."""
        self.hands.click.side_effect = lambda *_: self.desktop.raise_(2)
        self.assertIn("“Chat”, the window you work in", await self.act({"do": "click", "target": "Save"}))

    async def test_a_window_that_only_comes_forward_as_another_one_goes_is_not_followed(self):
        """Windows brings the next one to the front when one closes or is minimized."""
        settings = Window(9, "Settings", (0, 0, 640, 340), 9)

        def closes(*_):
            self.desktop.close(9)
            self.desktop.raise_(2)

        def closes_behind(*_):  # late, when the form is in front already
            self.desktop.windows.remove(settings)
            self.desktop.raise_(2)

        def shrinks(*_):
            settings.minimized = True
            self.desktop.raise_(2)

        for happens, in_front in (closes, 9), (closes_behind, 1), (shrinks, 9):
            self.desktop.open(settings)
            await self.look(window="form")
            self.desktop.raise_(in_front)
            self.hands.click.side_effect = happens
            text = await self.act({"do": "click", "x": 30, "y": 18})
            self.assertIn("“Form”, the window you work in", text, happens.__name__)

    async def test_what_opens_is_not_mixed_up_with_what_comes_forward_as_another_one_goes(self):
        notes = Window(7, "Notes", (50, 50, 350, 250), 7)
        self.desktop.open(Window(9, "Settings", (0, 0, 640, 340), 9))
        await self.look(window="form")

        def opens(*_):
            self.desktop.close(9)
            self.desktop.raise_(2)
            threading.Timer(0.2, self.desktop.open, [notes]).start()
            return {"ok": True}

        with patch.object(D, "open_app_or_url", opens):
            self.assertIn("“Notes”, the window you work in", await self.act({"do": "open", "target": "notes"}))

    async def test_keys_never_go_where_the_person_has_been_since(self):
        await self.look(window="form")
        self.watch.since_used.return_value = 0.0
        text = await self.act({"do": "type", "text": "hello"})
        self.assertIn("The person has used that window", text)
        self.hands.type.assert_not_called()
        self.watch.since_used.return_value = 999.0
        await self.act({"do": "type", "text": "hello"}, {"do": "press", "keys": "tab", "times": 2})
        self.assertEqual(self.hands.type.call_args.args, (1, "hello"))
        self.assertEqual([c.args for c in self.hands.press.call_args_list], [(1, ["tab"])] * 2)

    async def test_no_key_goes_anywhere_before_something_was_seen(self):
        """It was once told that the person had used the window, looked again, and went around in circles."""
        for step in ({"do": "press", "keys": "tab"}, {"do": "type", "text": "hello"}):
            self.session.sure = 0.0  # the answer to a refused step shows it the window
            self.assertIn("You have not seen any window yet. Look first.", await self.act(step))
        with patch.object(D, "front_app", return_value=0):
            self.assertIn("There is no window that could get it. Use open", await self.act({"do": "press", "keys": "tab"}))
        self.hands.press.assert_not_called()
        self.hands.type.assert_not_called()

    async def test_the_start_menu_is_not_a_way_to_start_apps(self):
        with patch.object(D, "is_start_menu", return_value=True):  # opened with the mouse
            await self.look()
            for step in ({"do": "type", "text": "paint"}, {"do": "press", "keys": "down"}):
                self.assertIn("does not type into the Start menu. To start an app, use open", await self.act(step))
        await self.look(window="form")
        for keys in ("win", "win+s", "win+q", "ctrl+esc", "Ctrl + Escape", "windows"):
            with self.subTest(keys):
                text = await self.act({"do": "press", "keys": keys}, {"do": "type", "text": "paint"})
                self.assertIn("does not use that shortcut. To start an app, use open with its name.", text)
        self.hands.press.assert_not_called()
        self.hands.type.assert_not_called()

    async def test_keys_do_not_go_to_a_window_that_came_in_front_since(self):
        await self.look()
        self.cover()
        self.assertIn("Say which window", await self.act({"do": "press", "keys": "ctrl+s"}))
        self.hands.press.assert_not_called()

    async def test_the_ai_learns_when_a_box_was_ticked_without_a_click(self):
        self.hands.click.return_value = "changed"
        text = await self.act({"do": "click", "target": "Name"})
        self.assertIn("1. Done: Click “Name” (changed without a click", text)

    async def test_after_waiting_for_the_person_the_place_is_found_again(self):
        def click(window, x, y, *_):
            if self.hands.click.call_count == 1:
                self.form.controls["Save"] = (200, 150)  # meanwhile it has moved
                raise Late("busy")

        self.hands.click.side_effect = click
        self.assertIn("1. Done", await self.act({"do": "click", "target": "Save"}))
        self.assertEqual(self.clicked()[-1], (1, 200, 150))

    async def test_a_window_that_was_dragged_away_is_clicked_where_it_is_now(self):
        await self.look(window="form")
        self.form.area = (220, 100, 520, 300)
        await self.act({"do": "click", "x": 30, "y": 18})
        self.assertEqual(self.hands.click.call_args.args[:3], (1, 250, 118))

    async def test_what_was_done_is_told_even_when_the_window_is_gone(self):
        self.hands.click.side_effect = lambda *_: setattr(self.form, "minimized", True)
        with self.assertRaisesRegex(D.Halt, "1. Done: Click “Save”\n.* is minimized"):
            await self.act({"do": "click", "target": "Save"})

    async def test_a_window_that_went_away_is_explained(self):
        await self.look(window="form")
        self.form.minimized = True
        with self.assertRaisesRegex(D.Halt, "is minimized. Use focus"):
            await self.look()
        self.desktop.close(1)
        self.assertIn("That window was closed", await self.act({"do": "click", "x": 30, "y": 18}))

    async def test_terminals_are_off_limits(self):
        self.desktop.open(Window(6, "Shell", (0, 0, 300, 200), 6, kind="ConsoleWindowClass", controls={"Go": (40, 40)}))
        for step in {"do": "click", "x": 40, "y": 40}, {"do": "type", "text": "x"}, {"do": "press", "keys": "enter"}:
            await self.look(window="screen")
            self.assertIn("does not use terminals", await self.act(step))
        self.assertIn("does not use terminals", await self.act({"do": "focus", "target": "Shell"}))
        self.assertEqual(self.hands.method_calls, [c for c in self.hands.method_calls if "busy" in c[0]])

    async def test_what_it_opens_does_not_stay_in_front_of_busy_people(self):
        self.opens["notes"] = Window(7, "Notes", (50, 50, 350, 250), 7)
        self.desktop.raise_(2)
        self.hands.busy_elsewhere.return_value = True
        self.assertIn("“Notes”, the window you work in", await self.act({"do": "open", "target": "notes"}))
        self.assertEqual(self.desktop.front, 2)

    async def test_what_it_opens_is_shown_to_people_who_wait_for_it(self):
        self.opens["notes"] = Window(7, "Notes", (50, 50, 350, 250), 7)
        await self.act({"do": "open", "target": "notes"})
        self.assertEqual(self.desktop.front, 7)
        await self.act({"do": "focus", "target": "chat"})
        self.assertEqual((self.desktop.front, self.session.window), (2, 2))

    async def test_notes_are_only_drawn_on_what_can_be_seen(self):
        await self.look(window="form")
        await self.desk.call(self.session, "show", {"notes": [{"target": "Save", "say": "Here"}]})
        places = self.overlay.screen_density.call_args.args[0]
        self.assertEqual(len(places), 96 * 54, "the notes know where words are")
        mark = self.overlay.draw.call_args.args[0][0]
        self.assertAlmostEqual(mark["x"], 1000 * 130 / 640)
        self.assertAlmostEqual(mark["y"], 1000 * 78 / 360)
        self.cover()
        with self.assertRaisesRegex(D.Halt, "behind another window"):
            await self.desk.call(self.session, "show", {"notes": [{"target": "Save", "say": "Here"}]})


class Protocol(unittest.TestCase):
    def talk(self, *messages):
        out = io.BytesIO()
        Server([json.dumps(m).encode() for m in messages], out).run()
        return [json.loads(line) for line in out.getvalue().splitlines()]

    def test_handshake_and_tools(self):
        hello = {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2099-01-01", "clientInfo": {"name": "claude-ai"}}}
        note = {"jsonrpc": "2.0", "method": "notifications/initialized"}
        listing, odd = ({"jsonrpc": "2.0", "id": i, "method": m} for i, m in ((2, "tools/list"), (3, "prompts/list")))
        first, second, third = self.talk(hello, note, listing, odd)
        self.assertEqual(first["result"]["protocolVersion"], "2025-11-25")
        self.assertEqual([t["name"] for t in second["result"]["tools"]], ["look", "act", "react", "show"])
        self.assertEqual(third["error"]["code"], -32601)
        self.assertLess(len(first["result"]["instructions"]), 2000, "some apps cut off the rest")

    def test_every_tool_says_whether_it_changes_anything(self):
        for tool in TOOLS:
            self.assertIn("readOnlyHint", tool["annotations"])
            self.assertIn("destructiveHint", tool["annotations"])

    def test_names(self):
        self.assertEqual(app_name({"name": "claude-ai"}), "Claude")
        self.assertEqual(app_name({"name": "x", "title": "New App"}), "New App")

    def test_connector_loads_nothing_heavy(self):
        """Loading numpy while stdin is being read freezes on Windows."""
        code = "import sys, lightsuit.mcp_server as m; print([x for x in ('numpy','PIL','PySide6','mss') if x in sys.modules])"
        done = subprocess.run([sys.executable, "-c", code], capture_output=True, text=True, timeout=30)
        self.assertEqual(done.stdout.strip(), "[]", done.stderr)


if __name__ == "__main__":
    unittest.main()
