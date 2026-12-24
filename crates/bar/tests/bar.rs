// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What the bar does when somebody presses, points and types. Without a window and with a clock of its own.

use std::rc::Rc;

use lighttravel_bar::area::Rect;
use lighttravel_bar::bar::{Bar, Control, Input, Pointer, TOP, View, Wish};
use lighttravel_bar::motion::Of;
use lighttravel_bar::symbol::lively;
use lighttravel_bar::talk::{Answer, App, Drive, Event, News, State};
use lighttravel_bar::text::Fonts;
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

    fn symbol(&self) -> (f64, f64) {
        let (x, y) = self.bar.symbol().center();
        self.bar_spot(x, y)
    }

    fn says(&self, control: Control) -> &str {
        self.bar.button(control).map_or("", |button| &button.says)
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
fn it_says_what_it_thinks_about() {
    let mut p = Person::new(true);
    p.bar.set_status("ACTING", "Planning the outline of the cow");
    assert_eq!((p.bar.view, &*p.bar.field.placeholder), (View::Ready, "Planning the outline of the cow"));
    // Also between two steps, when the desk still says what all of it is about.
    p.bar.set_drive(Drive { title: "Draw a cow".into(), ..drive(State::Working, "") });
    assert_eq!(p.bar.name(), "Planning the outline of the cow");
    let wide = p.bar.label().w;
    p.bar.set_status("ACTING", "Draw a cow");
    assert_eq!(p.bar.name(), "Draw a cow");
    assert!(p.bar.label().w < wide, "and it is only as wide as that");
    p.bar.set_drive(Drive::default());
    p.bar.set_status("READY", "");
    assert_eq!((p.bar.view, &*p.bar.field.placeholder), (View::Ready, "Ask anything"));
    // What an AI app does has its own name.
    p.bar.set_drive(Drive { title: "Read the news".into(), ..drive(State::Working, "") });
    assert_eq!(p.bar.name(), "Read the news");
}

#[test]
fn it_shows_what_it_hears() {
    let mut p = Person::new(true);
    p.bar.set_mic(true);
    p.bar.set_status("LISTENING", "");
    assert_eq!((p.bar.view, p.bar.name()), (View::Voice, "Listening"));
    p.bar.set_status("LISTENING", "Good night");
    assert_eq!(p.bar.name(), "Good night");
    let wide = p.bar.label().w;
    p.bar.set_status("LISTENING", "Good night.");
    assert_eq!(p.bar.label().w, wide, "it does not tremble with every letter");
    // Of a long sentence, the newest words.
    p.bar.set_status("LISTENING", "Open the letter to Ana and write that I would love to come on Friday");
    assert_eq!(p.bar.name(), "…write that I would love to come on Friday");
    assert!(p.bar.label().w > wide && p.bar.label().w <= 400);
    p.bar.set_status("LISTENING", "");
    assert_eq!(p.bar.name(), "Listening");
}

#[test]
fn the_list_of_apps_and_the_key() {
    let mut p = Person::new(false);
    assert_eq!(p.bar.view, View::Hidden);
    let app = |key: &str, name: &str, on| App { key: key.into(), name: name.into(), on };
    let mut apps =
        vec![app("claude", "Claude", true), app("cursor", "Cursor", false), app("voice", "Talk to it yourself", false)];
    p.bar.show_apps(apps.clone(), String::new());
    let labels: Vec<_> = p.bar.shown.iter().map(|b| b.says.as_str()).collect();
    assert_eq!(labels, ["Done", "Disconnect", "Connect", "Add a key"]);
    p.click(Control::App(1));
    p.click(Control::App(1)); // impatient, but it is asked only once
    assert_eq!(p.said(), [Event::AppConnect { key: "cursor".into() }]);
    assert_eq!(p.says(Control::App(1)), "…");
    apps[1].on = true;
    p.bar.show_apps(apps.clone(), "Restart Cursor.".into());
    assert_eq!(p.says(Control::App(1)), "Disconnect");

    p.click(Control::App(2));
    assert_eq!((p.bar.view, p.says(Control::Allow)), (View::Key, "Save"));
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

    p.bar.show_apps(apps.clone(), String::new());
    p.bar.set_drive(drive(State::Ask, "Let Claude use this computer?"));
    assert_eq!(p.says(Control::Allow), "Allow", "a question goes first");
    p.bar.set_drive(Drive::default());
    assert_eq!(p.bar.view, View::Apps);
    p.wait(1.0);
    p.click(Control::Allow);
    assert_eq!((p.bar.view, p.said().len()), (View::Hidden, 0));
    p.bar.show_apps(apps[..1].to_vec(), String::new()); // the others have been removed from the computer
    assert_eq!(p.bar.shown.iter().map(|b| b.control).collect::<Vec<_>>(), [Control::Allow, Control::App(0)]);
}

#[test]
fn the_card_about_updates() {
    let mut p = Person::new(false);
    p.bar.set_quiet(true);
    p.bar.show_news(News::New, "0.5.0", "");
    assert_eq!(p.bar.view, View::Hidden, "a new version is no reason to disturb a game");
    p.bar.set_quiet(false);
    assert_eq!((p.bar.view, p.bar.title().as_str()), (View::News, "LightTravel 0.5.0 is out"));
    p.click(Control::Allow);
    assert_eq!(p.said(), [], "it has only just appeared under the hand");
    p.wait(1.0);
    p.click(Control::Always);
    p.click(Control::Allow);
    assert_eq!(p.said(), [Event::UpdatePage, Event::UpdateNow]);
    assert_eq!((p.bar.title().as_str(), p.says(Control::Deny)), ("Updating LightTravel", "Hide"));
    assert_eq!(p.bar.shown.len(), 1);
    p.bar.show_news(News::Busy, "", "Trying it out");
    assert_eq!(p.bar.detail(), "Trying it out");
    p.wait(1.0);
    p.click(Control::Deny);
    p.bar.show_news(News::Busy, "", "Almost there");
    assert_eq!(p.bar.view, View::Hidden, "it was sent away");
    p.bar.show_news(News::Trouble, "", "The download broke off. Try again.");
    assert_eq!((p.bar.view, p.says(Control::Allow)), (View::News, "Done"));
    p.bar.set_drive(drive(State::Ask, "Let Claude use this computer?"));
    assert_eq!((p.bar.view, p.says(Control::Allow), p.says(Control::Deny)), (View::Ask, "Allow", "Not now"));
    p.bar.show_news(News::New, "0.6.0", ""); // while the AI waits
    assert_eq!((p.bar.view, p.says(Control::Allow), p.says(Control::Deny)), (View::Ask, "Allow", "Not now"));
    p.bar.set_drive(Drive::default());
    assert_eq!((p.bar.view, p.says(Control::Allow), p.says(Control::Deny)), (View::News, "Update", "Not now"));
}

#[test]
fn every_button_does_what_it_says() {
    // Whatever happens around it, in any order: "Update" updates, and only "Allow" lets an AI do something.
    let steps: [fn(&mut Person); 8] = [
        |p| p.bar.show_news(News::New, "0.6.0", ""),
        |p| p.bar.show_news(News::Trouble, "", "No room on the disk."),
        |p| p.bar.set_drive(drive(State::Ask, "Let Claude use this computer?")),
        |p| p.bar.set_drive(drive(State::Review, "Click “Send”?")),
        |p| p.bar.show_approval("mine".into(), "Open Notepad?".into()),
        |p| p.bar.clear_approval("mine"),
        |p| p.bar.show_apps(vec![App { key: "claude".into(), name: "Claude".into(), on: true }], String::new()),
        |p| p.bar.set_drive(Drive::default()),
    ];
    for order in 0..8usize.pow(3) {
        let mut p = Person::new(false);
        for i in [order % 8, order / 8 % 8, order / 64] {
            steps[i](&mut p);
        }
        p.wait(1.0);
        for button in p.bar.shown.clone() {
            let mut q = Person::new(false);
            for i in [order % 8, order / 8 % 8, order / 64] {
                steps[i](&mut q);
            }
            q.wait(1.0);
            q.click(button.control);
            let yes = |e: &Event| {
                matches!(e, Event::ApprovalResponse { approved: true, .. })
                    || matches!(e, Event::DriveAnswer { answer: Answer::Allow | Answer::Always, .. })
            };
            let said = q.said();
            assert_eq!(said.iter().any(yes), button.says.starts_with("Allow"), "{button:?} in step {order}: {said:?}");
            assert_eq!(
                said.contains(&Event::UpdateNow),
                button.says == "Update",
                "{button:?} in step {order}: {said:?}"
            );
            assert_eq!(button.name.contains("llow"), button.says.starts_with("Allow") || button.name == "Do not allow");
        }
    }
}

#[test]
fn a_press_answers_only_the_question_it_began_on() {
    let mut p = Person::new(false);
    let ask = |id: &str, question: &str| Drive { id: id.into(), ..drive(State::Review, question) };
    p.bar.set_drive(ask("1", "Click “Next”?"));
    p.wait(1.0);
    let at = p.spot(Control::Allow);
    p.bar.input(Input::Press { at, again: 1, shift: false });
    p.bar.set_drive(ask("2", "Click “Send”?")); // before the finger is up again
    p.wait(1.0);
    p.bar.input(Input::Release(p.spot(Control::Allow)));
    assert_eq!(p.said(), []);
    p.bar.set_drive(ask("3", "Click “Pay”?"));
    p.click(Control::Allow);
    assert_eq!(p.said(), [], "another question in the same place is as new to a hand as another card");
    p.wait(0.4);
    p.click(Control::Allow);
    assert_eq!(p.said(), [Event::DriveAnswer { id: "3".into(), answer: Answer::Allow }]);
}

#[test]
fn everything_has_its_place() {
    let hidden = || Drive { hidden: true, title: "Write to Andrew".into(), ..drive(State::Working, "") };
    let views: [(View, &dyn Fn(&mut Bar)); 14] = [
        (View::Ready, &|_| {}),
        (View::Ready, &|bar| bar.set_talks(true)),
        (View::Ready, &|bar| bar.set_status("ACTING", "")),
        (View::Voice, &|bar| bar.set_mic(true)),
        (View::Busy, &|bar| bar.set_drive(hidden())),
        (View::Plan, &|bar| bar.set_drive(drive(State::Working, ""))),
        (View::Done, &|bar| bar.set_drive(drive(State::Done, ""))),
        (View::Paused, &|bar| bar.set_drive(drive(State::Paused, ""))),
        (View::Ask, &|bar| bar.set_drive(drive(State::Ask, "Let Claude use this computer?"))),
        (View::Review, &|bar| bar.set_drive(drive(State::Review, "Click “Send”?"))),
        (View::Trouble, &|bar| bar.set_status("ERROR", "There is no connection")),
        (View::News, &|bar| bar.show_news(News::New, "9.9", "")),
        (View::Apps, &|bar| {
            let app = |name: &str| App { key: name.into(), name: name.into(), on: true };
            bar.show_apps(["Claude", "Cursor", "VS Code"].map(app).to_vec(), String::new());
        }),
        (View::Key, &|bar| {
            bar.show_apps(vec![App { key: "voice".into(), name: "Talk".into(), on: false }], String::new());
            bar.click(Control::App(0));
        }),
    ];
    for (view, set) in views {
        let mut p = Person::new(true);
        if view != View::Busy {
            p.bar.input(Input::Move(p.symbol()));
        }
        set(&mut p.bar);
        let bar = &p.bar;
        assert_eq!(bar.view, view);
        let (glass, symbol) = (bar.bar, bar.symbol());
        assert!(glass.y > symbol.center().1 && glass.y < symbol.bottom(), "{view:?}: it sits on the edge");
        assert!(glass.x >= 0 && glass.right() <= 620, "{view:?}: {glass:?}");
        for (i, button) in bar.shown.iter().enumerate() {
            let a = button.area;
            let inside = a.x > glass.x && a.right() < glass.right() && a.y > glass.y && a.bottom() < glass.bottom();
            assert!(inside || bar.corner() == Some(a), "{view:?}: {button:?} is not in {glass:?}");
            assert!(
                bar.shown[..i].iter().all(|other| !other.area.meets(&a)),
                "{view:?}: something lies over {button:?}"
            );
        }
    }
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
fn an_ai_app_waits_for_what_they_say() {
    let mut p = Person::new(false);
    assert_eq!(p.bar.view, View::Hidden, "there is nobody to talk to");
    p.bar.set_listens("Claude".into());
    assert_eq!((p.bar.view, &*p.bar.field.placeholder), (View::Ready, "Tell Claude what to do"));
    assert!(p.bar.rect_of(Control::Mic).is_none(), "nobody could hear them");
    p.bar.take_keyboard();
    p.gets_keyboard();
    p.write("draw a house");
    p.bar.set_listens("Claude".into()); // it asks once more, while they write
    p.write(" and a tree");
    p.key(VK_RETURN);
    assert_eq!(p.said(), [Event::UserText { text: "draw a house and a tree".into() }]);
    assert!(!p.bar.busy, "the host shows what that AI does");
    p.bar.set_listens(String::new());
    assert_eq!(p.bar.view, View::Hidden);
    // They close it, and that AI is told. When it wants something from them, the bar is there again.
    p.bar.set_listens("Claude".into());
    p.bar.input(Input::Move(p.symbol()));
    p.click(Control::Close);
    assert_eq!((p.said(), p.bar.view), (vec![Event::Away], View::Hidden));
    p.bar.set_listens(String::new());
    p.bar.set_listens("Claude".into());
    assert_eq!(p.bar.view, View::Ready);
    // LightTravel's own assistant is still there when that app is not.
    let mut p = Person::new(true);
    p.bar.set_listens("ChatGPT".into());
    assert!(p.bar.rect_of(Control::Mic).is_some());
    p.bar.set_listens(String::new());
    assert_eq!((p.bar.view, &*p.bar.field.placeholder), (View::Ready, "Ask anything"));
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
    assert_eq!((p.said(), p.bar.view, p.bar.away), (vec![], View::Hidden, true), "it only goes back to the taskbar");
    p.bar.set_drive(drive(State::Working, ""));
    assert_eq!(p.bar.view, View::Busy, "and an AI app can still work with it");
    p.bar.set_drive(Drive::default());
    assert_eq!(p.bar.view, View::Hidden);
    p.bar.take_keyboard(); // somebody presses its icon
    assert_eq!((p.bar.view, p.bar.away), (View::Ready, false));
    p.bar.quit();
    p.bar.quit();
    assert_eq!((p.said(), p.bar.view), (vec![Event::Close], View::Hidden), "one goodbye is enough");
}

#[test]
fn no_button_runs_away_from_the_hand() {
    let mut p = Person::new(true);
    p.bar.set_drive(Drive { hidden: true, ..drive(State::Working, "") });
    let before: Vec<_> = p.bar.shown.iter().map(|button| (button.control, button.area)).collect();
    p.bar.input(Input::Move(p.spot(Control::Stop)));
    assert_eq!(p.bar.view, View::Plan);
    assert_eq!(p.bar.shown.iter().map(|button| (button.control, button.area)).collect::<Vec<_>>(), before);
    let mut p = Person::new(true);
    p.bar.set_mic(true);
    let stop = p.bar.rect_of(Control::Stop);
    p.bar.input(Input::Move(p.spot(Control::Stop)));
    assert_eq!((p.bar.rect_of(Control::Stop), p.bar.corner().is_some()), (stop, true));
}

#[test]
fn whoever_closes_it_is_not_heard_any_more() {
    let mut p = Person::new(true);
    p.bar.set_mic(true);
    p.bar.input(Input::Move(p.symbol()));
    p.click(Control::Close);
    assert_eq!((p.said(), p.bar.view), (vec![Event::ToggleMic], View::Hidden));
    p.bar.set_mic(false);
    assert_eq!(p.bar.view, View::Hidden);
    p.bar.set_mic(true); // from the menu beside the clock
    assert_eq!(p.bar.view, View::Voice);
}

#[test]
fn it_writes_or_talks() {
    let mut p = Person::new(true);
    p.bar.set_mic(true);
    assert_eq!(p.bar.button(Control::Mode).unwrap().name, "It writes. Let it talk");
    p.click(Control::Mode);
    assert_eq!(p.said(), [Event::ToggleTalk]);
    p.bar.set_talks(true);
    assert_eq!(p.bar.button(Control::Mode).unwrap().name, "It talks. Let it write");
    p.bar.set_status("SPEAKING", "");
    assert_eq!((p.bar.view, p.bar.name()), (View::Busy, "Talking"));
    p.bar.set_status("ACTING", "");
    assert_eq!(p.bar.name(), "Working");
    p.bar.set_drive(Drive { who: "LightTravel".into(), title: "Open Paint".into(), ..drive(State::Working, "") });
    assert_eq!(p.bar.name(), "Open Paint");
}

#[test]
fn it_can_be_moved_and_steps_aside() {
    let mut p = Person::new(true);
    let home = p.bar.place;
    let at = p.symbol();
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
    assert_eq!(p.bar.place, (home.0, Rect::new(bar.x + 30, bar.y + 30, 40, 30).bottom() + 20 - TOP));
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
    assert_eq!(p.bar.tip().unwrap(), "Close");
    p.bar.input(Input::Move(p.symbol()));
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
    assert_eq!(p.bar.stage.level, lively(0.7));
    let at = p.bar_spot(p.bar.bar.x + 40, p.bar.bar.y + 16);
    p.bar.input(Input::Press { at, again: 1, shift: false });
    p.bar.input(Input::Release((at.0 + 1.0, at.1)));
    assert_eq!((p.bar.view, p.bar.focus), (View::Ready, Some(Control::Field)));
    assert!(p.bar.wishes.contains(&Wish::Activate));
    p.gets_keyboard();
    p.bar.input(Input::Active(false));
    assert_eq!(p.bar.view, View::Voice);
}

#[test]
fn it_flies_in_from_the_taskbar_and_back_home() {
    let mut p = Person::new(false);
    let settle = |p: &mut Person| (0..900).for_each(|_| _ = p.bar.stage.step(1.0 / 144.0));
    settle(&mut p);
    assert!(p.bar.stage.is_empty());
    p.bar.stage.nest = (1000.0, 700.0);
    p.bar.set_drive(drive(State::Working, ""));
    assert_eq!(p.bar.stage.symbol.at(), (1000.0, 700.0));
    p.bar.stage.step(1.0 / 144.0);
    assert!(p.bar.stage.shapes().is_empty(), "the glass unfolds only where the symbol lands");
    settle(&mut p);
    assert_eq!(p.bar.stage.bar[Of::W], p.bar.bar.w as f64);
    let symbol = p.bar.symbol().moved(p.bar.place).area();
    assert_eq!(p.bar.stage.symbol.at(), (symbol.center().0 + 2.0, symbol.center().1));
    p.bar.stage.busy = false;
    p.bar.set_drive(Drive::default());
    settle(&mut p);
    assert_eq!(p.bar.stage.symbol.at(), (1000.0, 700.0));
    assert!(p.bar.stage.is_empty() && !p.bar.stage.step(0.01), "nothing may keep drawing at rest");
}

/// Screen readers press buttons for a person. Any other program can do the same, so that takes a hand.
#[test]
fn no_program_gives_an_ai_more_than_it_has() {
    let app = |key: &str| App { key: key.into(), name: key.into(), on: false };
    let review = |bar: &mut Bar| bar.set_drive(drive(State::Review, "Send?"));
    let list = |bar: &mut Bar| bar.show_apps(vec![app("claude"), app("voice")], String::new());
    let key = |bar: &mut Bar| {
        list(bar);
        bar.press_for_them(Control::App(1)); // which only opens the card for it
        bar.write("a-key-that-looks-like-one");
    };
    let risky: [(&dyn Fn(&mut Bar), Control); 9] = [
        (&|_| {}, Control::Mic),
        (&|bar| bar.set_talks(true), Control::Mode),
        (&review, Control::Allow),
        (&review, Control::Always),
        (&|bar| bar.set_drive(drive(State::Paused, "")), Control::Resume),
        (&|bar| bar.show_approval("1".into(), "Open?".into()), Control::Allow),
        (&list, Control::App(0)),
        (&key, Control::Allow),
        (&|bar| bar.show_news(News::New, "9.9", ""), Control::Allow),
    ];
    for (set, control) in risky {
        let mut p = Person::new(true);
        set(&mut p.bar);
        p.wait(1.0);
        let view = p.bar.view;
        p.bar.press_for_them(control);
        assert_eq!((p.said(), p.bar.view), (vec![], view), "{control:?} in {view:?}");
        p.bar.point_at(control);
        assert!(view == View::News || p.bar.focus != Some(control), "a space would press {control:?} in {view:?}");
        p.click(control);
        assert!(!p.said().is_empty(), "a hand can press {control:?} in {view:?}");
    }

    let mut p = Person::new(true);
    review(&mut p.bar);
    p.wait(1.0);
    p.bar.press_for_them(Control::Deny);
    assert_eq!(p.said(), [Event::DriveAnswer { id: "7".into(), answer: Answer::Deny }]);
    p.bar.set_drive(drive(State::Working, ""));
    p.bar.press_for_them(Control::Stop);
    assert_eq!(p.said(), [Event::DriveStop]);
}
