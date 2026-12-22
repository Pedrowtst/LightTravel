// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What the bar does when somebody presses, points and types. Without a window and with a clock of its own.

use std::rc::Rc;

use lightsuit_bar::area::Rect;
use lightsuit_bar::bar::{Bar, Control, Input, Pointer, View, Wish};
use lightsuit_bar::motion::Of;
use lightsuit_bar::talk::{Answer, App, Drive, Event, News, State};
use lightsuit_bar::text::Fonts;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

struct Person {
    bar: Bar,
}

impl Person {
    fn new(assistant: bool) -> Person {
        let mut bar = Bar::new(Rc::new(Fonts::new().unwrap()), Rect::new(0, 0, 1280, 720), 1.0, assistant);
        bar.now = 10.0;
        Person { bar }
    }

    /// What the bar has said since the last time.
    fn said(&mut self) -> Vec<Event> {
        let said = |wish| if let Wish::Say(event) = wish { Some(event) } else { None };
        std::mem::take(&mut self.bar.wishes).into_iter().filter_map(said).collect()
    }

    fn wait(&mut self, seconds: f64) {
        self.bar.now += seconds;
        self.bar.tick();
    }

    fn spot(&self, control: Control) -> (f64, f64) {
        let r = self.bar.rect_of(control).unwrap_or_else(|| panic!("{control:?} is not in {:?}", self.bar.view));
        self.bar_spot(r.x + r.w / 2, r.y + r.h / 2)
    }

    fn bar_spot(&self, x: i32, y: i32) -> (f64, f64) {
        ((self.bar.place.0 + x) as f64, (self.bar.place.1 + y) as f64)
    }

    fn click(&mut self, control: Control) {
        let at = self.spot(control);
        self.bar.input(Input::Press { at, again: 1, shift: false });
        self.bar.input(Input::Release(at));
    }

    fn write(&mut self, words: &str) {
        for c in words.chars() {
            self.bar.input(Input::Text(c.to_string()));
        }
    }

    fn key(&mut self, key: VIRTUAL_KEY) {
        self.bar.input(Input::Key { key, shift: false, ctrl: false });
        self.bar.input(Input::KeyUp(key));
    }

    fn ctrl(&mut self, key: VIRTUAL_KEY) {
        self.bar.input(Input::Key { key, shift: false, ctrl: true });
    }

    /// As Windows does it after a click into the field or a wish for the keyboard.
    fn gets_keyboard(&mut self) {
        self.bar.input(Input::Active(true));
    }
}

fn drive(state: State, question: &str) -> Drive {
    let steps = vec!["Open Notepad".to_owned(), "Type “hi”".to_owned()];
    Drive { who: "Claude".into(), state, steps, at: 1, question: question.into(), id: "7".into(), ..Default::default() }
}

#[test]
fn an_ai_works_and_asks() {
    let mut p = Person::new(true);
    p.bar.set_drive(drive(State::Working, ""));
    assert_eq!(p.bar.view, View::Busy);
    let over_the_name = p.bar_spot(p.bar.bar.x + 50, p.bar.bar.y + 20);
    p.bar.input(Input::Move(over_the_name));
    assert_eq!(p.bar.view, View::Plan);
    p.bar.input(Input::Leave);
    p.wait(0.1);
    assert_eq!(p.bar.view, View::Plan, "a hand that slips off for a moment does not close it");
    p.wait(0.2);
    assert_eq!(p.bar.view, View::Busy);

    p.bar.set_drive(drive(State::Review, "Send it?"));
    p.click(Control::Allow);
    assert_eq!(p.said(), [], "a card that pops up under a click must not be answered");
    p.wait(0.4);
    p.click(Control::Allow);
    assert_eq!(p.said(), [Event::DriveAnswer { id: "7".into(), answer: Answer::Allow }]);
    assert_eq!(p.bar.view, View::Plan, "the hand is still there");
    p.bar.input(Input::Leave);
    p.wait(0.3);

    p.bar.set_drive(Drive { hidden: true, ..drive(State::Working, "") });
    p.click(Control::Reveal);
    p.bar.set_drive(drive(State::Paused, ""));
    p.click(Control::Resume);
    p.click(Control::Stop);
    assert_eq!(p.said(), [Event::DriveShow, Event::DriveResume, Event::DriveStop]);
    assert_eq!(p.bar.view, View::Ready);
    p.bar.set_drive(drive(State::Done, ""));
    assert_eq!(p.bar.view, View::Done);
    p.wait(1.2);
    assert_eq!(p.bar.view, View::Ready);
}

#[test]
fn a_game_is_not_disturbed() {
    let mut p = Person::new(true);
    p.bar.set_drive(drive(State::Working, ""));
    for (quiet, views) in
        [(true, [View::Hidden, View::Hidden, View::Review]), (false, [View::Busy, View::Review, View::Review])]
    {
        p.bar.set_quiet(quiet);
        let mut seen = vec![p.bar.view];
        p.bar.set_drive(drive(State::Review, "Send it?"));
        seen.push(p.bar.view);
        p.bar.show_approval("mine".into(), "Open Notepad?".into()); // they have asked for this themselves
        seen.push(p.bar.view);
        assert_eq!(seen, views);
        p.bar.clear_approval("mine");
        p.bar.set_drive(drive(State::Working, ""));
    }
}

#[test]
fn the_assistant_asks_before_it_acts() {
    let mut p = Person::new(true);
    p.bar.set_status("APPROVAL", "");
    p.bar.show_approval("id".into(), "Send draft?".into());
    assert!(p.bar.rect_of(Control::Field).is_none() && p.bar.rect_of(Control::Always).is_none());
    p.bar.clear_approval("stale");
    assert_eq!(p.bar.view, View::Review);
    p.wait(1.0);
    p.click(Control::Deny);
    assert_eq!(p.said(), [Event::ApprovalResponse { id: "id".into(), approved: false }]);
    assert!(p.bar.rect_of(Control::Field).is_some());
    p.bar.set_mic(true);
    p.bar.set_status("ACTING", "");
    p.click(Control::Stop);
    assert_eq!(p.said(), [Event::StopAction]);
    assert_eq!(p.bar.view, View::Voice, "the microphone stays on");
    p.click(Control::Stop);
    assert_eq!(p.said(), [Event::ToggleMic]);
}

#[test]
fn the_list_of_apps_and_the_key() {
    let mut p = Person::new(false);
    assert_eq!(p.bar.view, View::Hidden);
    let app = |key: &str, name: &str, on| App { key: key.into(), name: name.into(), on };
    let mut apps =
        vec![app("claude", "Claude", true), app("cursor", "Cursor", false), app("voice", "Talk to it yourself", false)];
    p.bar.show_apps(apps.clone(), String::new());
    let labels = |p: &Person| (0..3).map(|i| p.bar.label(Control::App(i))).collect::<Vec<_>>();
    assert_eq!(labels(&p), ["Disconnect", "Connect", "Add a key"]);
    p.click(Control::App(1));
    p.click(Control::App(1)); // impatient, but it is asked only once
    assert_eq!(p.said(), [Event::AppConnect { key: "cursor".into() }]);
    assert_eq!(p.bar.label(Control::App(1)), "…");
    apps[1].on = true;
    p.bar.show_apps(apps.clone(), "Restart Cursor.".into());
    assert_eq!(p.bar.label(Control::App(1)), "Disconnect");

    p.click(Control::App(2));
    assert_eq!((p.bar.view, p.bar.label(Control::Allow).as_str()), (View::Key, "Save"));
    assert!(p.bar.wishes.contains(&Wish::Activate), "ready to paste");
    p.gets_keyboard();
    p.ctrl(VK_V);
    assert!(p.bar.wishes.contains(&Wish::Paste));
    p.bar.input(Input::Paste("hello there".into()));
    assert_eq!(p.bar.field.shown().0, "●".repeat(11));
    p.ctrl(VK_A);
    p.bar.wishes.clear();
    p.ctrl(VK_C);
    p.ctrl(VK_X);
    assert_eq!(
        (p.bar.wishes.len(), p.bar.field.text().as_str()),
        (0, "hello there"),
        "nobody copies a key out of there"
    );
    p.key(VK_RETURN);
    assert_eq!((p.bar.view, p.bar.field.is_empty(), p.said().len()), (View::Key, true, 0));
    let key = "k".repeat(39);
    p.bar.input(Input::Paste(format!(" {key}\r\n")));
    p.key(VK_RETURN);
    assert_eq!(p.said(), [Event::Key { value: key }]);
    assert_eq!((p.bar.view, p.bar.field.is_empty(), p.bar.field.secret), (View::Hidden, true, false));

    p.bar.show_apps(apps, String::new());
    p.bar.set_drive(drive(State::Ask, "Let Claude use this computer?"));
    assert_eq!(p.bar.label(Control::Allow), "Allow", "a question goes first");
    p.bar.set_drive(Drive::default());
    assert_eq!(p.bar.view, View::Apps);
    p.wait(1.0);
    p.click(Control::Allow);
    assert_eq!((p.bar.view, p.said().len()), (View::Hidden, 0));
}

#[test]
fn the_card_about_updates() {
    let mut p = Person::new(false);
    p.bar.set_quiet(true);
    p.bar.show_news(News::New, "0.5.0", "");
    assert_eq!(p.bar.view, View::Hidden, "a new version is no reason to disturb a game");
    p.bar.set_quiet(false);
    assert_eq!((p.bar.view, p.bar.title().as_str()), (View::News, "Lightsuit 0.5.0 is out"));
    p.click(Control::Allow);
    assert_eq!(p.said(), [], "it has only just appeared under the hand");
    p.wait(1.0);
    p.click(Control::Always);
    p.click(Control::Allow);
    assert_eq!(p.said(), [Event::UpdatePage, Event::UpdateNow]);
    assert_eq!((p.bar.title().as_str(), p.bar.label(Control::Deny).as_str()), ("Updating Lightsuit", "Hide"));
    assert_eq!(p.bar.shown.len(), 1);
    p.bar.show_news(News::Busy, "", "Trying it out");
    assert_eq!(p.bar.detail(), "Trying it out");
    p.wait(1.0);
    p.click(Control::Deny);
    p.bar.show_news(News::Busy, "", "Almost there");
    assert_eq!(p.bar.view, View::Hidden, "it was sent away");
    p.bar.show_news(News::Trouble, "", "The download broke off. Try again.");
    assert_eq!((p.bar.view, p.bar.label(Control::Allow).as_str()), (View::News, "Done"));
    p.bar.set_drive(drive(State::Ask, "Let Claude use this computer?"));
    p.bar.show_news(News::New, "0.5.1", "");
    assert_eq!(p.bar.label(Control::Allow), "Allow", "news never change the words under another question");
}

#[test]
fn somebody_writes_and_a_card_comes_in_between() {
    let mut p = Person::new(true);
    p.click(Control::Field);
    p.gets_keyboard();
    p.write("open the cal");
    p.bar.show_approval("1".into(), "Send draft?".into());
    p.wait(1.0);
    p.write("endar ");
    p.key(VK_SPACE);
    p.key(VK_RETURN);
    assert_eq!(p.said(), [], "what somebody is still typing answers no question");
    p.key(VK_TAB);
    p.key(VK_TAB);
    assert_eq!(p.bar.focus, Some(Control::Deny));
    p.key(VK_LEFT);
    p.key(VK_SPACE);
    assert_eq!(p.said(), [Event::ApprovalResponse { id: "1".into(), approved: true }]);
    assert_eq!(p.bar.field.text(), "open the cal");

    p.click(Control::Field);
    p.bar.show_approval("2".into(), "Send draft?".into());
    p.wait(1.0);
    p.bar.clear_approval("2");
    p.write("!");
    assert_eq!(p.bar.field.text().len(), 13, "they can go on where they were");
    p.bar.show_approval("3".into(), "Send draft?".into());
    p.wait(1.0);
    p.key(VK_ESCAPE);
    assert_eq!(p.said(), [Event::ApprovalResponse { id: "3".into(), approved: false }]);
}

#[test]
fn a_request_goes_out() {
    let mut p = Person::new(true);
    p.click(Control::Field);
    p.gets_keyboard();
    p.write("  Abra o calendário  ");
    p.key(VK_RETURN);
    assert!(p.bar.wishes.contains(&Wish::GiveBack), "the keyboard goes back to the window that had it");
    assert_eq!(p.said(), [Event::UserText { text: "Abra o calendário".into() }]);
    assert!(p.bar.field.is_empty() && p.bar.focus.is_none() && p.bar.busy);
    p.key(VK_RETURN);
    assert_eq!(p.said(), []);
}

#[test]
fn escape_ends_one_thing_after_the_other() {
    let mut p = Person::new(true);
    p.click(Control::Field);
    p.gets_keyboard();
    p.write("hello");
    p.bar.show_news(News::Same, "0.5.0", "");
    p.bar.set_status("ACTING", "");
    p.key(VK_ESCAPE);
    assert_eq!((p.bar.view, p.bar.field.text().as_str()), (View::Ready, "hello"));
    p.key(VK_ESCAPE);
    assert!(p.bar.field.is_empty());
    p.key(VK_ESCAPE);
    assert_eq!(p.said(), [Event::StopAction]);
    p.key(VK_ESCAPE);
    assert_eq!(p.said(), [Event::Close]);
    assert_eq!(p.bar.view, View::Hidden);
    p.key(VK_ESCAPE);
    assert_eq!(p.said(), [], "one goodbye is enough");
}

#[test]
fn it_can_be_moved_and_steps_aside() {
    let mut p = Person::new(true);
    let home = p.bar.place;
    let at = p.bar_spot(p.bar.bar.x + 20, p.bar.bar.y + 20);
    p.bar.input(Input::Press { at, again: 1, shift: false });
    p.bar.input(Input::Move((at.0 - 200.4, at.1 + 90.0)));
    assert_eq!(p.bar.place, (home.0 - 200, home.1 + 90));
    p.bar.input(Input::Move((at.0 - 5000.0, at.1 - 5000.0)));
    assert_eq!(p.bar.place, (-220, 0), "a part of it always stays on the screen");
    p.bar.input(Input::Release((0.0, 0.0)));
    p.bar.input(Input::Move((300.0, 300.0)));
    assert_eq!(p.bar.place, (-220, 0));

    p.bar.follow(Rect::new(0, 0, 1280, 720), 1.0);
    let bar = p.bar.bar.moved(p.bar.place);
    p.bar.avoid(Rect::new(bar.x + 30, bar.y + 30, 40, 30));
    assert_eq!(p.bar.place, (home.0, bar.y + 30 + 30 - 1 + 20 - 12));
    p.bar.avoid(Rect::new(bar.x + 40, bar.y + 30, 40, 30));
    assert_ne!(p.bar.place, home, "it does not come back while that place is needed");
    p.bar.avoid(Rect::new(10, 600, 40, 30));
    assert_eq!(p.bar.place, home);
}

#[test]
fn the_mouse_pointer_says_what_is_there() {
    let mut p = Person::new(true);
    p.bar.input(Input::Move(p.spot(Control::Field)));
    assert_eq!(p.bar.pointer(), Pointer::Text);
    p.bar.input(Input::Move(p.spot(Control::Close)));
    assert_eq!(p.bar.pointer(), Pointer::Hand);
    p.wait(1.0);
    assert_eq!(p.bar.tip(), None, "only for a bar that has the keyboard, as before");
    p.gets_keyboard();
    assert_eq!(p.bar.tip().unwrap(), "Close Lightsuit");
    let helmet = p.bar_spot(p.bar.bar.x + 20, p.bar.bar.y + 20);
    p.bar.input(Input::Move(helmet));
    assert_eq!((p.bar.pointer(), p.bar.tip()), (Pointer::Arrow, None));
    let typing = p.bar.typing_area().unwrap();
    assert!(typing.holds(p.spot(Control::Field)) && !typing.holds(p.spot(Control::Mic)));
}

#[test]
fn a_click_on_the_voice_opens_the_field() {
    let mut p = Person::new(true);
    p.bar.set_mic(true);
    assert_eq!(p.bar.view, View::Voice);
    p.bar.set_level(0.7);
    assert_eq!(p.bar.stage.level.goal, 0.7);
    let at = p.bar_spot(p.bar.bar.x + 60, p.bar.bar.y + 20);
    p.bar.input(Input::Press { at, again: 1, shift: false });
    p.bar.input(Input::Release((at.0 + 1.0, at.1)));
    assert_eq!((p.bar.view, p.bar.focus), (View::Ready, Some(Control::Field)));
    assert!(p.bar.wishes.contains(&Wish::Activate));
    p.gets_keyboard();
    p.bar.input(Input::Active(false));
    assert_eq!(p.bar.view, View::Voice);
}

#[test]
fn the_glass_folds_away_and_falls_back_in() {
    let mut p = Person::new(false);
    let settle = |p: &mut Person| (0..600).for_each(|_| _ = p.bar.stage.step(1.0 / 144.0));
    settle(&mut p);
    assert!(p.bar.stage.shapes().is_empty());
    p.bar.set_drive(drive(State::Working, ""));
    assert_eq!(p.bar.stage.bar[Of::Y], -22.0, "a drop falls from the top edge");
    settle(&mut p);
    assert_eq!(p.bar.stage.bar[Of::W], p.bar.bar.w as f64);
    p.bar.set_drive(Drive::default());
    settle(&mut p);
    assert!(p.bar.stage.shapes().is_empty() && !p.bar.stage.step(0.01), "nothing may keep drawing at rest");
}
