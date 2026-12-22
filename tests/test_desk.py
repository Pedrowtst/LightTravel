# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""The shared desktop and its MCP server. No real desktop access and no other app."""

import asyncio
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

from lightsuit import awake
from lightsuit import desk as D
from lightsuit import win_control as W
from lightsuit.audit import AuditLog
from lightsuit.hands import Late
from lightsuit.mcp_server import TOOLS, Server, app_name
from lightsuit.screen import Shot
from lightsuit.uia import Control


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
            "WindowScreen": WindowPicture, "settled": lambda source, since: source.grab(),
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
        self.assertLess(len(first["result"]["instructions"].split("For anything")[0]), 512)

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
