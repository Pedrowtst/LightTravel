# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Offline regressions. No real desktop access, no microphone and no provider calls."""

import asyncio
import base64
import io
import tempfile
import time
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import AsyncMock, MagicMock, patch

import numpy as np
from live_probe import scene
from PySide6.QtCore import QRect, QRectF, Qt
from PySide6.QtGui import QColor, QIcon, QImage, QPainter
from PySide6.QtWidgets import QApplication
from rich.console import Console
from studio import Studio

from lightsuit.app_launcher import open_app_or_url
from lightsuit.audit import AuditLog
from lightsuit.config import Settings
from lightsuit.dialogue import Turn
from lightsuit.grounder import same_target
from lightsuit.hands import Unreachable
from lightsuit.hud import Bar, Drive, HudStage
from lightsuit.ink import ScreenInk, SpaceMap, lay_out
from lightsuit.interaction import (
    blocked,
    local_request,
    review_text,
    sensitive,
    validate_marks,
)
from lightsuit.live_agent import LiveAgent
from lightsuit.media import AdaptiveScreenStreamer, ScreenFrame
from lightsuit.motion import Callout
from lightsuit.overlay import ScreenOverlay, _load_pyside_widgets
from lightsuit.screen import Screen, Shot, same_spot, settled
from lightsuit.tools import NEED_CONTROLLERS, ToolDispatcher, build_tool_declarations
from lightsuit.vision import FrameLabels, Label, find, named_marks, phrases


class Policy(unittest.TestCase):
    def test_settings_from_before_the_name_still_work(self):
        with patch.dict("os.environ", {"NOCA_LIVE_VOICE": "Old", "NOCA_LIVE_MODEL": "old-live", "NOCA_QUICK_MODEL": "old-quick", "LIGHTSUIT_VOICE": "New"}):
            settings = Settings.load(Path("no-such-file"))
        self.assertEqual((settings.voice_name, settings.live_model, settings.quick_model), ("New", "old-live", "old-quick"))

    def test_local_en_pt(self):
        self.assertEqual(local_request("Open CS2."), ("open_app", {"target": "cs2"}))
        self.assertEqual(
            local_request("Abra a calculadora por favor"),
            ("open_app", {"target": "calculadora"}),
        )
        self.assertEqual(
            local_request("Minimize todas as janelas")[1]["action"], "minimize_all"
        )
        for request in [
            "Open what?",
            "abre a calculadora e envie o resultado",
            "I opened CS2",
            "launch a",
            "open powershell",
        ]:
            self.assertIsNone(local_request(request))

    def test_silent_actions(self):
        for req in ["Open CS2", "Minimize minhas janelas", "Mute this tab"]:
            turn = Turn(req, text="Done!")
            turn.result("open_app", {"ok": True})
            self.assertFalse(turn.should_publish())
        turn = Turn("Show Export", text="Here's where it is.")
        turn.result("draw_on_screen", {"ok": True})
        self.assertFalse(turn.should_publish())
        self.assertFalse(Turn(text="Hi!").should_publish())
        self.assertFalse(
            Turn("Open the game", text="I'll open it now").should_publish()
        )

    def test_needed_answer(self):
        self.assertTrue(
            Turn("Quanto é oito vezes sete?", text="Cinquenta e seis.").should_publish()
        )
        self.assertTrue(Turn("Open the game", text="Which game?").should_publish())
        self.assertTrue(Turn("Abra o jogo", text="Qual jogo?").should_publish())
        self.assertFalse(Turn("Open it", text="Run powershell.exe?").should_publish())
        self.assertFalse(Turn("Send it", text="Why not?", denied=True).should_publish())

    def test_no_shell_routes(self):
        for tool, args in [
            ("run_powershell", {}),
            ("open_app", {"target": "PowerShell"}),
            ("open_app", {"target": "setup.cmd"}),
            ("press_hotkey", {"keys": ["lwin", "r"]}),
            ("press_hotkey", {"keys": ["ctrl", chr(96)]}),
            ("window_control", {"window_title": "Windows Terminal"}),
            ("browser_navigate", {"url": "file:///test"}),
            ("type_text", {"text": "pwsh -file test.ps1"}),
        ]:
            self.assertTrue(blocked(tool, args))
        for name in ["cmd.exe", "Windows Terminal", "PowerShell"]:
            self.assertTrue(open_app_or_url(name)["denied"])
        declarations = build_tool_declarations()
        self.assertNotIn("run_powershell", {d.name for d in declarations})
        self.assertTrue(all(d.behavior.value == "BLOCKING" for d in declarations))
        names = {d.name for d in declarations}
        self.assertFalse(names & NEED_CONTROLLERS, "only offered to people who have NVIDIA's programs")
        every = {d.name for d in build_tool_declarations(controllers=True)}
        self.assertEqual(every, names | NEED_CONTROLLERS)

    def test_sensitive_only(self):
        for name, args in [
            ("open_app", {"target": "Steam"}),
            ("type_text", {"text": "a draft"}),
            ("press_hotkey", {"keys": ["ctrl", "t"]}),
            ("click_coordinates", {"label": "Search"}),
            ("window_control", {"action": "maximize"}),
        ]:
            self.assertFalse(sensitive(name, args))
        for name, args in [
            ("press_hotkey", {"keys": ["shift", "del"]}),
            ("click_coordinates", {"label": "Enviar"}),
            ("ui_action", {"element_query": "Grant access"}),
            ("type_text", {"text": "hi", "press_enter": True}),
            ("browser_interact", {"action": "click", "label": "Publish"}),
            ("window_control", {"action": "close"}),
        ]:
            self.assertTrue(sensitive(name, args))
        self.assertNotIn("pwsh", review_text("type_text", {"review": "pwsh a.ps1"}))

    def test_bounds(self):
        for items in [
            [],
            [{"shape": "line", "points": []}],
            [{"shape": "circle", "x": 0, "y": 1001}],
            [{"shape": "arrow", "points": [{"x": -1, "y": 2}] * 2}],
            [{"shape": "circle", "x": 0, "y": 0}] * 13,
        ]:
            self.assertRaises(ValueError, validate_marks, items)
        self.assertEqual(
            len(validate_marks([{"shape": "circle", "x": 0, "y": 0}] * 12)), 12
        )

    def test_standby_never_captures(self):
        streamer = AdaptiveScreenStreamer()
        streamer.standby = True
        fake = MagicMock()
        self.assertIsNone(streamer.capture_if_needed(fake, force=True))
        fake.grab.assert_not_called()


def window(width: int, frame_id: int, shade: int = 255) -> Shot:
    """A dark 192x108 desktop with a bright window this many pixels wide."""
    px = np.zeros((108, 192, 4), np.uint8)
    px[20:90, 10 : 10 + width] = shade
    return Shot(px.tobytes(), 192, 108, frame_id=frame_id)


class Capture(unittest.TestCase):
    def play(self, shots, look=0.05, start=100.0):
        """Look at a scripted screen every 50 ms. Return (time, shot) for each frame sent."""
        streamer, screen, sent = AdaptiveScreenStreamer(), MagicMock(), []
        with patch("lightsuit.media.time.monotonic") as clock:
            clock.return_value = start - 2
            screen.grab.return_value = window(0, 0)
            streamer.capture_if_needed(screen, force=True)
            screen.grab.reset_mock()
            for i, shot in enumerate(shots):
                clock.return_value = start + i * look
                screen.grab.return_value = shot
                if frame := streamer.capture_if_needed(screen):
                    sent.append((round(i * look, 2), frame.shot))
        return sent, screen

    def test_sends_the_settled_window_not_the_animation(self):
        opening = [window(w, i + 1) for i, w in enumerate((20, 60, 100, 140))]
        final = window(160, 9)
        sent, _ = self.play(opening + [final] * 15)
        self.assertEqual(sent, [(0.25, final)])

    def test_sends_a_screen_that_never_settles(self):
        video = [window(150, i + 1, shade=80 + 25 * (i % 7)) for i in range(12)]
        sent, _ = self.play(video)
        self.assertEqual(len(sent), 1)
        self.assertAlmostEqual(sent[0][0], 0.3, delta=0.051)

    def test_does_not_capture_before_a_frame_is_due(self):
        final = window(160, 9)
        sent, screen = self.play([final] * 2 + [final] * 18)
        self.assertEqual(len(sent), 1)
        self.assertEqual(screen.grab.call_count, 2)

    def test_target_that_moved_is_not_the_same(self):
        before, after = window(100, 1), window(160, 2)
        self.assertTrue(same_target(before, window(100, 3), 300, 500))
        self.assertTrue(same_target(before, after, 300, 500))
        self.assertFalse(same_target(before, after, 720, 500))

    def test_a_place_can_be_compared_across_pictures_of_different_sizes(self):
        """The whole screen, and later the window's own picture: the same place, other numbers."""
        screen = np.zeros((300, 400, 4), np.uint8)
        screen[120:160, 200:260] = 200
        whole = Shot(screen.tobytes(), 400, 300)
        own = screen[100:220, 150:350]
        window = Shot(own.tobytes(), 200, 120)
        self.assertTrue(same_spot(whole, (230, 140), window, (80, 40)))
        self.assertFalse(same_spot(whole, (230, 140), window, (20, 90)))

    def test_lost_duplication_falls_back_then_recovers(self):
        screen = Screen()
        pixels = window(10, 1).pixels
        dup = screen._dup = MagicMock(area=(0, 0, 192, 108))
        dup.pixels.return_value = pixels
        dup.refresh.return_value = True
        self.assertEqual((screen.grab().frame_id, screen.backend), (1, "dxgi"))
        dup.refresh.return_value = False
        self.assertEqual(screen.grab().frame_id, 1)

        dup.refresh.side_effect = [OSError("lost"), True]
        self.assertEqual((screen.grab().frame_id, screen.backend), (2, "dxgi"))

        dup.refresh.side_effect = OSError("lost")
        gdi = window(30, 99)
        with (
            patch.object(screen, "_grab_gdi", return_value=gdi),
            self.assertLogs("lightsuit.screen", "WARNING"),
        ):
            self.assertIs(screen.grab(), gdi)
            starts = dup.start.call_count
            self.assertIs(screen.grab(), gdi)
            self.assertEqual(dup.start.call_count, starts)
        dup.refresh.side_effect, dup.refresh.return_value = None, True
        screen._retry_at = 0.0
        self.assertEqual((screen.grab().frame_id, screen.backend), (3, "dxgi"))


class AfterAStep(unittest.TestCase):
    """Which picture an AI gets after it did something, and how long that takes. On a clock of its own."""

    def wait(self, done_s: float, busy: bool, before: int) -> tuple[bool, float]:
        """An app shows something new after done_s seconds. Until then it is busy, or it just takes a while."""
        start = 50.0
        clock = SimpleNamespace(now=start, monotonic=lambda: clock.now)
        clock.sleep = lambda s: setattr(clock, "now", clock.now + s)

        def picture(shade: int) -> Shot:
            return Shot(bytes([shade]) * (96 * 54 * 4), 96, 54, frame_id=1 + shade)

        def answers() -> bool:
            if busy:
                clock.now = max(clock.now, min(clock.now + 0.1, start + done_s))
            return not busy or clock.now >= start + done_s

        app = SimpleNamespace(grab=lambda: picture(200 if clock.now >= start + done_s else 0))
        with patch("lightsuit.screen.time", clock):
            shot = settled(app, picture(before), 1.6, answers)
        return shot.pixels[0] == 200, round(clock.now - start, 2)

    def test_an_app_that_saves_stands_still_as_well(self):
        for before in (0, 90):  # 90: until now it was another window, a dialog for example
            for done_s in (0.05, 0.2, 0.6, 3.0):
                with self.subTest(before=before, done_s=done_s):
                    new, took = self.wait(done_s, busy=True, before=before)
                    self.assertTrue(new)
                    self.assertLess(took, done_s + 0.25, "and no longer than it has to")

    def test_an_app_that_never_answers(self):
        new, took = self.wait(60.0, busy=True, before=90)
        self.assertFalse(new)
        self.assertAlmostEqual(took, 5.0, delta=0.2)

    def test_an_app_that_answers_but_shows_nothing_new(self):
        self.assertEqual(self.wait(60.0, busy=False, before=0), (False, 0.36))
        self.assertEqual(self.wait(60.0, busy=False, before=90), (False, 0.18))
        self.assertTrue(self.wait(0.3, busy=False, before=0)[0], "it had a moment to react")

    def test_something_always_moves(self):
        clock = SimpleNamespace(now=50.0, monotonic=lambda: clock.now)
        clock.sleep = lambda s: setattr(clock, "now", clock.now + s)
        number = iter(range(1, 999))

        def film() -> Shot:
            n = next(number)
            return Shot(bytes([n * 40 % 256]) * (96 * 54 * 4), 96, 54, frame_id=n)

        with patch("lightsuit.screen.time", clock):
            settled(SimpleNamespace(grab=film), film())
        self.assertAlmostEqual(clock.now - 50.0, 1.6, delta=0.05)


class UI(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.app = QApplication.instance() or QApplication([])

    def test_layout_avoids_content(self):
        space = SpaceMap(960, 540)
        space.load(base64.b64encode(bytes([0] * 36 + [255] * 60) * 54))
        quiet = space.place(180, 60, [])
        self.assertLessEqual(quiet.right(), 360)
        other = space.place(180, 60, [quiet])
        self.assertFalse(quiet.intersects(other))

    def test_dense_scene(self):
        ink = ScreenInk(1366, 768)
        ink.draw(
            [
                {"x": x, "y": y, "shape": "point", "text": "Use this control"}
                for x in (100, 300, 500, 700, 900)
                for y in (250, 600)
            ]
        )
        bounds = QRectF(0, 0, 1366, 768)
        for m in ink.marks:
            self.assertTrue(bounds.contains(m.note))
            self.assertFalse(m.note.intersects(ink.hud))
            for other in ink.marks:
                self.assertFalse(other.rect.intersects(m.note))
                if m is not other:
                    self.assertFalse(other.note.intersects(m.note))

    def test_words_stay_whole_and_lines_are_even(self):
        font = ScreenInk(1366, 768).font
        text = "This starts a new mail. Your draft stays where it is, and nothing is sent."
        words, width, height = lay_out(text, font, 300)
        lines = [words.lineAt(i) for i in range(words.lineCount())]
        pieces = [text[line.textStart():line.textStart() + line.textLength()].strip() for line in lines]
        self.assertEqual(" ".join(pieces), text)
        self.assertGreater(min(line.naturalTextWidth() for line in lines), width * 0.6)
        self.assertLessEqual(width, 300)
        long_word, width, _ = lay_out("https://example.com/" + "a" * 90, font, 300)
        self.assertGreater(long_word.lineCount(), 1)  # only a word wider than the card is cut
        self.assertLessEqual(width, 300)

    def test_a_note_is_light_first_and_then_a_card(self):
        note = Callout(1.0)
        note.show((500, 20), dict(x=200, y=400, w=120, h=40, radius=20, tint=0), dict(x=200, y=330, w=240, h=60))
        first = note.shapes()
        self.assertEqual([s.glow for s in first], [1.0] if first else [])
        seen = []
        for _ in range(240):
            note.step(1 / 144)
            seen.append(len(note.shapes()))
        self.assertEqual(sorted(set(seen)), [1, 2, 3])  # the light, its card, the thread between
        ring, thread, card = note.shapes()
        self.assertAlmostEqual(ring.w, 120, delta=1)
        self.assertAlmostEqual(note.card.arrived, 1, delta=0.01)
        self.assertAlmostEqual(thread.w, ring.y - card.y - card.h, delta=1)  # from edge to edge
        note.leave()
        for _ in range(240):
            note.step(1 / 144)
        self.assertTrue(note.gone)
        self.assertEqual(note.shapes(), [])

    def test_native_ink_and_review(self):
        _, Canvas, Bar = _load_pyside_widgets()
        events = []
        bar = Bar(QRect(0, 0, 1280, 720), QIcon(), events.append)
        canvas = Canvas(QRect(0, 0, 1280, 720))
        for widget in (bar, canvas):
            widget.setAttribute(Qt.WA_DontShowOnScreen)
        canvas.attach_hud(bar)
        canvas.annotate([dict(shape="circle", x=250, y=300, text="Save")])
        canvas.append_answer("The file ")
        canvas.append_answer("is here.")
        self.assertEqual(len(canvas.ink.marks), 2)
        self.assertEqual(canvas.ink.marks[-1].text, "The file is here.")
        canvas.clear_answer()
        self.assertEqual(len(canvas.ink.marks), 1)
        canvas.clear_all()
        self.assertEqual(canvas.ink.marks, [])
        bar.set_status("APPROVAL")
        bar.show_approval("id", "", "Send draft?")
        self.assertTrue(bar.input.isHidden())
        self.assertGreater(bar.bar.height(), 100)
        bar.clear_approval("stale")
        self.assertIsNotNone(bar.approval)
        bar._review(False)
        self.assertEqual(
            events, [dict(event="approval_response", approved=False, id="id")]
        )
        self.assertFalse(bar.input.isHidden())
        bar.set_mic_state(True)
        bar.set_status("ACTING")
        bar.stop_action()
        self.assertEqual(events[-1], {"event": "stop_action"})
        self.assertTrue(bar.mic_on)
        bar.stop_action()
        self.assertEqual(events[-1], {"event": "toggle_mic"})
        bar.set_mic_state(False)
        events.clear()
        plan = ["Open Notepad", "Type “hi”"]
        bar.set_drive(Drive("Claude", "working", plan, 1))
        self.assertEqual(bar.view, "busy")
        bar.enterEvent(None)
        self.assertEqual(bar.view, "plan")
        bar.set_drive(Drive("Claude", "review", plan, 1, "Send it?", id="7"))
        self.assertFalse(bar.allow.isHidden())
        with patch("lightsuit.hud.Bar._own_click", return_value=False):
            bar.allow.click()
        self.assertEqual(events, [], "a card that pops up under a click must not be answered")
        bar._changed_at -= 1
        with patch("lightsuit.hud.Bar._own_click", return_value=True):
            bar.allow.click()
        self.assertEqual(events, [], "an AI must not be able to press Allow")
        with patch("lightsuit.hud.Bar._own_click", return_value=False):
            bar.allow.click()
        self.assertEqual(
            events, [{"event": "drive_answer", "id": "7", "answer": "allow"}]
        )
        bar.leave_timer.stop()
        bar.hovered = False
        bar.set_drive(Drive("Claude", "working", plan, 1, hidden=True))
        self.assertFalse(bar.reveal.isHidden(), "they cannot see its window, so they can ask for it")
        bar._reveal()
        self.assertEqual(events[-1], {"event": "drive_show"})
        for quiet, views in ((True, ["hidden", "hidden", "review"]), (False, ["busy", "review", "review"])):
            bar.set_quiet(quiet)  # they play something in full screen
            seen = [bar.view]
            bar.set_drive(Drive("Claude", "review", plan, 1, "Send it?", id="8"))
            seen.append(bar.view)
            bar.show_approval("mine", "", "Open Notepad?")  # they have asked for this themselves
            seen.append(bar.view)
            self.assertEqual(seen, views)
            bar.clear_approval("mine")
            bar.set_drive(Drive("Claude", "working", plan, 1))
        bar.set_drive(Drive("Claude", "paused", plan, 1))
        bar._hand_back()
        self.assertEqual(events[-1], {"event": "drive_resume"})
        bar.stop_action()
        self.assertEqual(events[-1], {"event": "drive_stop"})
        self.assertEqual(bar.view, "ready")
        bar.deleteLater()
        canvas.deleteLater()

    @patch("lightsuit.hud.Bar._own_click", return_value=False)
    def test_apps_and_key_cards(self, _):
        events = []
        bar = Bar(QRect(0, 0, 1280, 720), QIcon(), events.append, assistant=False)
        bar.setAttribute(Qt.WA_DontShowOnScreen)
        self.assertEqual(bar.view, "hidden")
        apps = [dict(key="claude", name="Claude", on=True), dict(key="cursor", name="Cursor", on=False),
                dict(key="voice", name="Talk to it yourself", on=False)]  # fmt: skip
        bar.show_apps(apps)
        self.assertEqual(bar.view, "apps")
        self.assertEqual([b.text() for b in bar.app_buttons], ["Disconnect", "Connect", "Add a key"])
        height = bar.bar.height()
        bar.app_buttons[1].click()
        bar.app_buttons[1].click()  # impatient, but it is asked only once
        self.assertEqual(events, [{"event": "app_connect", "key": "cursor"}])
        apps[1]["on"] = True
        bar.show_apps(apps, "Restart Cursor.")
        self.assertEqual(bar.app_buttons[1].text(), "Disconnect")
        self.assertLessEqual(bar.bar.height(), height)
        bar.app_buttons[2].click()
        self.assertEqual((bar.view, bar.allow.text()), ("key", "Save"))
        self.assertEqual(bar.input.echoMode(), bar.input.EchoMode.Password)
        bar.input.setText("hello there")
        bar._submit()
        self.assertEqual((bar.view, bar.input.text(), len(events)), ("key", "", 1))
        bar.input.setText("k" * 39)
        bar._submit()
        self.assertEqual(events[-1], {"event": "key", "value": "k" * 39})
        self.assertEqual((bar.view, bar.input.text()), ("hidden", ""))
        self.assertEqual(bar.input.echoMode(), bar.input.EchoMode.Normal)
        bar.show_apps(apps)
        bar.set_drive(Drive("Claude", "ask", [], 0, "Let Claude use this computer?", id="1"))
        self.assertEqual((bar.view, bar.allow.text()), ("ask", "Allow"))  # a question goes first
        bar.set_drive(Drive())
        self.assertEqual(bar.view, "apps")
        bar._changed_at -= 1
        bar.allow.click()
        self.assertEqual((bar.view, len(events)), ("hidden", 2))
        bar.show_apps(apps[:1])  # the others have been removed from the computer
        self.assertEqual([b.isVisibleTo(bar) for b in bar.app_buttons], [True, False, False])
        bar.deleteLater()

    @patch("lightsuit.hud.Bar._own_click", return_value=False)
    def test_the_card_about_updates(self, _):
        events = []
        bar = Bar(QRect(0, 0, 1280, 720), QIcon(), events.append, assistant=False)
        bar.setAttribute(Qt.WA_DontShowOnScreen)
        bar.set_quiet(True)
        bar.show_news("new", "0.5.0")
        self.assertEqual(bar.view, "hidden")  # a new version is no reason to disturb a game
        bar.set_quiet(False)
        self.assertEqual((bar.view, bar._title()), ("news", "Lightsuit 0.5.0 is out"))
        self.assertEqual([b.text() for b in (bar.allow, bar.always, bar.deny)], ["Update", "What is new", "Not now"])
        bar.allow.click()
        self.assertEqual(events, [])  # it has only just appeared under the hand
        bar._changed_at -= 1
        bar.always.click()
        bar.allow.click()
        self.assertEqual(events, [{"event": "update_page"}, {"event": "update_now"}])
        self.assertEqual((bar._title(), bar.deny.text()), ("Updating Lightsuit", "Hide"))
        self.assertTrue(bar.deny.isVisibleTo(bar) and not bar.allow.isVisibleTo(bar))
        bar.show_news("busy", note="Trying it out")
        self.assertEqual(bar._detail(), "Trying it out")
        bar._changed_at -= 1
        bar.deny.click()
        bar.show_news("busy", note="Almost there")
        self.assertEqual(bar.view, "hidden")  # it was sent away
        bar.show_news("trouble", note="The download broke off. Try again.")
        self.assertEqual((bar.view, bar.allow.text()), ("news", "Done"))
        bar.set_drive(Drive("Claude", "ask", [], 0, "Let Claude use this computer?", id="1"))
        self.assertEqual((bar.view, bar.allow.text(), bar.deny.text()), ("ask", "Allow", "Not now"))
        bar.show_news("new", "0.6.0")  # while the AI waits: "Update" must never stand on a button that says yes to it
        self.assertEqual((bar.view, bar.allow.text(), bar.deny.text()), ("ask", "Allow", "Not now"))
        bar.set_drive(Drive())
        self.assertEqual((bar.view, bar.allow.text(), bar.deny.text()), ("news", "Update", "Not now"))
        bar.deleteLater()

    def test_words_stay_readable_where_a_card_lies_half_over_white(self):
        try:
            studio = Studio(800, 400, 1.0)
        except OSError:
            self.skipTest("there is no graphics device here")
        desk = QImage(800, 400, QImage.Format_RGB32)
        desk.fill(QColor("#101a33"))
        painter = QPainter(desk)
        painter.fillRect(400, 0, 400, 400, QColor("#fbfaf6"))
        painter.end()
        studio.bar.set_drive(Drive("Claude", "review", [], 0, "Click “Send”?", "Mail", id="1"))
        studio.settle()
        picture, card = studio.frame(desk), studio.bar.bar.translated(studio.bar.pos())
        self.assertFalse(studio.bar.light)
        for x in (card.left() + 30, card.right() - 30):
            color = picture.pixelColor(x, card.bottom() - 6)
            r, g, b = (c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4 for c in color.getRgbF()[:3])
            behind = 0.2126 * r + 0.7152 * g + 0.0722 * b
            self.assertGreater(1.05 / (behind + 0.05), 5.5, "white words on this glass")

    def test_glass_wraps_the_target_then_returns(self):
        stage = HudStage(1.0)
        stage.bar.jump(x=500, y=30, w=300, h=46, opacity=1)
        stage.act("point", 200, 400, 120, 40, press=True)
        for _ in range(90):
            stage.step(1 / 144)
        ring, arrow = stage.cursor.shapes()
        self.assertAlmostEqual(ring.x + ring.w / 2, 200, delta=2)
        self.assertGreater(ring.w, 118)
        self.assertAlmostEqual(arrow.arrow, 1, delta=0.05)
        self.assertTrue(ring.x < stage.cursor.body["x"] < ring.x + ring.w)
        stage.act("type")
        for _ in range(90):
            stage.step(1 / 144)
        self.assertLess(stage.cursor.shapes()[-1].arrow, 0.05, "it melts into a caret")
        for _ in range(500):
            stage.step(1 / 144)
        self.assertEqual(stage.cursor.shapes(), [])
        self.assertFalse(stage.step(1 / 144), "nothing may keep drawing at rest")


class Phrases(unittest.TestCase):
    """What stands close together is read as one, and may still be several things."""

    def read(self, *words: tuple[str, int, int]):
        """Words of a row in a picture of 1000 x 500, each with its left and its width."""
        return phrases([[Label(text, left + wide / 2, 100, wide, 40) for text, left, wide in words]], Shot(b"", 1000, 500))

    def test_a_wide_gap_separates_them(self):
        self.assertEqual([p.text for p in self.read(("Points:", 10, 70), ("3", 85, 10), ("Play", 300, 40))], ["Points: 3", "Play"])

    def test_a_text_in_a_phrase_has_a_place_of_its_own(self):
        [phrase] = self.read(("Points:", 10, 70), ("3", 85, 10), ("Play", 105, 40), ("again", 150, 50))
        self.assertEqual((phrase.text, phrase.left, phrase.width), ("Points: 3 Play again", 10, 190))
        for text, places in (
            ("play again", [("Play again", 105, 95)]), ("Points:3", [("Points: 3", 10, 85)]), ("in", [("Points:", 10, 70), ("again", 150, 50)]),
            ("again play", []),
        ):  # fmt: skip
            with self.subTest(text):
                self.assertEqual([(p.text, round(p.left), round(p.width)) for p in phrase.parts(text)], places)


class Recognition(unittest.IsolatedAsyncioTestCase):
    def test_explicit_labels(self):
        for text in (
            "Circle both Save and Export in red.",
            "Circule Save e Export em vermelho.",
            "Where are Save and Export?",
            "Onde estão Save e Export?",
        ):
            self.assertEqual(
                [i["target"] for i in named_marks(text)], ["Save", "Export"]
            )
        self.assertEqual(named_marks("Sublinhe Salvar")[0]["shape"], "underline")
        self.assertFalse(named_marks("do not click anything"))
        self.assertEqual(
            len(
                find(
                    [
                        [
                            Label("Opções", 80, 32, 40, 10),
                            Label("avançadas", 140, 32, 50, 10),
                        ]
                    ],
                    "opcoes avancadas",
                )
            ),
            1,
        )

    async def test_duplicates_and_staleness(self):
        labels = FrameLabels()
        labels.update(ScreenFrame(b"", 1280, 720, 0, time.monotonic()))
        with patch(
            "lightsuit.vision.read_labels",
            new=AsyncMock(return_value=[[Label("Save", 80, 50, 40, 20)] * 2]),
        ) as ocr:
            self.assertEqual(
                await labels.snap([dict(shape="circle", target="Save", x=250, y=500)]),
                [],
            )
            self.assertEqual(await labels.snap(named_marks("circle missing"), True), [])
            ocr.assert_awaited_once()
            labels.frame.timestamp -= 6
            self.assertEqual(await labels.rows(), [])

    async def test_real_windows_ocr(self):
        labels = FrameLabels()
        labels.update(ScreenFrame(scene(), 1280, 720, 0, time.monotonic()))
        marks = await labels.snap(
            named_marks("Circle Save and Export in red"), require_all=True
        )
        self.assertEqual(len(marks), 2)
        for mark, x in zip(marks, [200, 1080]):
            self.assertAlmostEqual(mark["x"] * 1.28, x, delta=8)
            self.assertAlmostEqual(mark["y"] * 0.72, 340, delta=8)


class Dispatch(unittest.IsolatedAsyncioTestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.audit = AuditLog(Path(self.temp.name) / "audit.db")
        self.addCleanup(self.audit.close)
        self.hud = MagicMock(enabled=True)
        self.hud.act.return_value = 0.0  # the cursor is there at once
        self.hands = MagicMock()
        self.d = ToolDispatcher(
            None, None, self.hud, self.audit, self.audit.start_session("test", "test"),
            hands=self.hands,
        )  # fmt: skip
        for name, value in {
            "tools.front_app": lambda: 1, "tools.window_at": lambda x, y: 1,
            "tools.is_terminal": lambda window, by_title=False: False,
            "vision.READING_S": 30,  # these tests are not about how fast the computer is
        }.items():  # fmt: skip
            patcher = patch(f"lightsuit.{name}", value)
            patcher.start()
            self.addCleanup(patcher.stop)

    async def test_cancel_during_review(self):
        pending = asyncio.Event()

        async def wait(*args):
            pending.set()
            await asyncio.Event().wait()

        self.d.approval_callback = wait
        self.d._dispatch = AsyncMock()
        action = asyncio.create_task(
            self.d.execute("click_coordinates", dict(label="Send"))
        )
        await asyncio.wait_for(pending.wait(), 1)
        action.cancel()
        with self.assertRaises(asyncio.CancelledError):
            await action
        self.d._dispatch.assert_not_called()
        self.assertEqual(
            self.audit._conn.execute("select status from actions").fetchone()[0],
            "cancelled",
        )

    async def test_review_and_privacy(self):
        self.d._dispatch = AsyncMock(return_value={"ok": True})
        for allow in [None, False, True]:
            if allow is not None:
                self.d.approval_callback = AsyncMock(return_value=allow)
            result = await self.d.execute(
                "ui_action",
                dict(element_query="Send", review="Send confidential draft?"),
            )
            self.assertEqual(result["ok"], bool(allow))
        self.d._dispatch.assert_awaited_once()
        history = str(
            self.audit._conn.execute("select arguments_json from actions").fetchall()
        )
        self.assertNotIn("confidential", history)
        self.assertNotIn("Send", history)

    async def test_lightsuits_own_buttons_are_out_of_reach(self):
        """NVIDIA's controllers can press any control by its name. Allow must never be one of them."""
        allow = {"node": {"name": {"value": "Allow"}, "actions": ["invoke"], "ref": "allow"}}
        bar, page = ({"root_id": t, "title": t, "capabilities": ["semantic_observe"]} for t in ("Lightsuit", "Lightsuit - GitHub"))
        self.d.noca = noca = MagicMock(
            list_windows=AsyncMock(return_value=[bar]), semantic_action=AsyncMock(return_value={}),
            semantic_snapshot=AsyncMock(return_value={"header": {"state_id": "1"}}),
            semantic_search=AsyncMock(return_value={"matches": [allow]}),
        )  # fmt: skip
        press = {"element_query": "Allow", "action": "invoke"}
        for tool, args in (("ui_action", press), ("inspect_ui_elements", {"query": "Allow"})):
            with patch("lightsuit.tools.is_ours", return_value=True):  # it is in front
                self.assertFalse((await self.d.execute(tool, args))["ok"])
            self.assertFalse((await self.d.execute(tool, args | {"window_title": "Lightsuit"}))["ok"])
        noca.semantic_action.assert_not_called()
        noca.list_windows.return_value = [bar, page]
        with patch("lightsuit.tools.is_ours", return_value=False):
            await self.d.execute("ui_action", press | {"window_title": "Lightsuit"})
        self.assertEqual(noca.semantic_snapshot.call_args.kwargs, {"root_id": "Lightsuit - GitHub"})

    async def test_foreground_change_invalidates_review(self):
        self.d._dispatch = AsyncMock()
        self.d.approval_callback = AsyncMock(return_value=True)
        with patch("lightsuit.tools.front_app", side_effect=[1, 2]):
            result = await self.d.execute("ui_action", {"element_query": "Send"})
        self.assertTrue(result["denied"])
        self.d._dispatch.assert_not_called()

    async def test_it_waits_for_the_person_and_then_looks_again(self):
        """They were busy in that window, and when they are done it looks different."""
        shots = [window(100, 1), window(100, 2), window(160, 3)]
        self.hands.wait_turn.side_effect = lambda w: shots.pop(0)
        place = dict(label="Next", x_norm=720, y_norm=500)
        with patch("lightsuit.tools.grab_screen", lambda: shots.pop(0)):
            result = await self.d.execute("click_coordinates", place)
        self.assertIn("moved", result["error"])
        self.hands.click.assert_not_called()

    async def test_everything_goes_through_the_hands(self):
        shot = window(100, 1)
        self.d.approval_callback = AsyncMock(return_value=True)  # Enter needs the person's OK
        with patch("lightsuit.tools.grab_screen", return_value=shot):
            place = dict(label="Next", x_norm=500, y_norm=500)
            self.assertTrue((await self.d.execute("click_coordinates", place))["ok"])
            self.hands.click.assert_called_once_with(1, 96, 54, "left", 1)
            self.assertTrue((await self.d.execute("type_text", dict(text="hi", press_enter=True)))["ok"])
            self.assertTrue((await self.d.execute("press_hotkey", dict(keys=["ctrl", "s"])))["ok"])
            self.assertTrue((await self.d.execute("scroll_screen", dict(direction="down", amount=3)))["ok"])
            self.hands.type.assert_called_once_with(1, "hi\n")
            self.hands.press.assert_called_once_with(1, ["ctrl", "s"])
            self.hands.click.side_effect = Unreachable("It is behind another window.")
            result = await self.d.execute("click_coordinates", place)
        self.assertEqual((result["ok"], result["error"]), (False, "It is behind another window."))

    async def test_it_draws_in_an_app(self):
        shot, frame = window(100, 1), (0, 0, 150, 108)
        house = [dict(x=100, y=900), dict(x=100, y=500), dict(x=300, y=200)]
        with patch("lightsuit.tools.grab_screen", return_value=shot), patch("lightsuit.tools.frame_of", lambda w: frame):
            self.assertTrue((await self.d.execute("drag_along", dict(points=house)))["ok"])
            _, way = self.hands.draw.call_args.args
            self.assertEqual((way[0][:2], way[-1][:2]), ((19, 96), (57, 21)))
            self.assertIn((19, 54), [place[:2] for place in way])
            for points, says in ([*house, dict(x=900, y=200)], "leaves the window"), (house[:1], "2 to 400"):
                self.assertIn(says, (await self.d.execute("drag_along", dict(points=points)))["error"])
        self.hands.draw.assert_called_once()

    async def test_shell_blocked_before_dispatch(self):
        self.d._dispatch = AsyncMock()
        with patch("lightsuit.tools.is_terminal", return_value=True):
            self.assertTrue(
                (await self.d.execute("type_text", {"text": "hello"}))["denied"]
            )
        self.d._dispatch.assert_not_called()

    async def test_delivery_uses_current_handler(self):
        original = []
        current = []
        overlay = ScreenOverlay(
            False, on_event=original.append, loop=asyncio.get_running_loop()
        )
        overlay._dispatch_event({"event": "toggle_mic"})
        overlay.set_event_handler(current.append, loop=asyncio.get_running_loop())
        await asyncio.sleep(0)
        self.assertEqual(original, [])
        self.assertEqual(len(current), 1)

    async def test_visual_target_uses_local_match(self):
        shot = Shot.from_jpeg(scene())
        with (
            patch("lightsuit.tools.grab_screen", return_value=shot),
        ):
            result = await self.d.execute(
                "click_visual_target", {"target_description": "Export"}
            )
        self.assertTrue(result["ok"])
        self.hands.click.assert_called_once()
        self.assertAlmostEqual(self.hands.click.call_args.args[1], 1080, delta=8)

    async def test_local_ink_end_to_end(self):
        asyncio.get_running_loop().slow_callback_duration = 1.0
        settings = Settings(
            gemini_api_key="mock", audit_db_path=Path(self.temp.name) / "session.db"
        )
        agent = LiveAgent(settings, None, Console(file=io.StringIO()), self.hud)
        self.addCleanup(agent.audit.close)
        self.addAsyncCleanup(agent.grounder.close)
        agent._text_queue = asyncio.Queue()
        agent.screen.single_frame = MagicMock(
            return_value=ScreenFrame(scene(), 1280, 720, 0, time.monotonic())
        )
        agent._handle_hud_event(
            {"event": "user_text", "text": "Circle Save and Export"}
        )
        await agent._local_job
        self.assertEqual(len(self.hud.draw.call_args.args[0]), 2)
        self.assertTrue(agent._text_queue.empty())
        self.assertTrue(agent.screen.standby)
        self.hud.append_assistant_chunk.assert_not_called()


if __name__ == "__main__":
    unittest.main()
