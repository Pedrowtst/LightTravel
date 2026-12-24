// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The shared desktop: what AIs may do in it, what they are told, and what they must never do.

use std::collections::HashSet;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use lighttravel_bar::talk::{Answer, Command, Event, State};
use lighttravel_eyes::{Control, Item, Shot};
use lighttravel_hands::{No, Opened, Way};
use lighttravel_reflex::Run;
use lighttravel_reflex::program::Played;
use lighttravel_script::{Args, End, Fault, Map, Script, Steps, Value as Of, World};
use lighttravel_sight::Image;
use lighttravel_windows::Window;
use serde_json::{Value, json};

use super::fake::{Desktop, Did, FORM, HEIGHT, Pane, Stage, WIDTH, area, norm, played};
use crate::acting::{describe, reason};
use crate::asked::No as Refusal;
use crate::desk::{LIMITS, Session, Ticket};
use crate::seeing::{View, colors, goes_on, matching, name_items};
use crate::{Halt, locked};

fn sleep(milliseconds: u64) {
    thread::sleep(Duration::from_millis(milliseconds));
}

fn soon(is: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(5);
    while !is() {
        assert!(Instant::now() < end, "that never happened");
        sleep(1);
    }
}

/// Time is not in a hurry here.
fn slowly() -> Stage {
    let stage = Stage::new();
    stage.fake.hurry.store(1, SeqCst);
    stage
}

const LONG: &str = r#"{"steps": [{"do": "wait", "seconds": 5}, {"do": "click", "target": "Save"}]}"#;

/// A plan whose first step takes long, and which is in the middle of that.
fn in_a_long_step(stage: &Stage) -> mpsc::Receiver<Result<Vec<Value>, Halt>> {
    let call = begin(stage, "act", serde_json::from_str(LONG).unwrap());
    shows(stage, State::Working);
    call
}

fn shows(stage: &Stage, state: State) {
    soon(|| stage.fake.drives().last().is_some_and(|drive| drive.state == state));
}

/// A call on a thread of its own, as from an app.
fn begin(stage: &Stage, tool: &'static str, args: Value) -> mpsc::Receiver<Result<Vec<Value>, Halt>> {
    let (desk, session, (tell, told)) = (stage.desk.clone(), stage.session.clone(), mpsc::channel());
    thread::spawn(move || tell.send(desk.call(&session, tool, &args)));
    told
}

/// At once, which also on a computer that stops for a moment is much less than the 5 seconds of a long step.
fn ends(call: &mpsc::Receiver<Result<Vec<Value>, Halt>>) -> String {
    match call.recv_timeout(Duration::from_secs(2)).expect("it did not end") {
        Ok(content) => content[0]["text"].as_str().unwrap().into(),
        Err(Halt(text)) => text,
    }
}

fn item(kind: &str, text: &str, left: f64, top: f64, width: f64, height: f64) -> Item {
    Item { kind: kind.into(), text: text.into(), left, top, width, height, words: vec![] }
}

macro_rules! has {
    ($text:expr, $part:expr) => {
        let text = $text;
        assert!(text.contains($part), "“{}” is not in:\n{text}", $part)
    };
}

macro_rules! lacks {
    ($text:expr, $part:expr) => {
        let text = $text;
        assert!(!text.contains($part), "“{}” is in:\n{text}", $part)
    };
}

// --- names ------------------------------------------------------------------------------------

#[test]
fn match_prefers_exact_then_controls() {
    let items = [
        item("text", "Save", 0., 0., 9., 9.),
        item("button", "Save", 0., 20., 9., 9.),
        item("button", "Save as…", 0., 40., 9., 9.),
    ];
    assert_eq!(matching(&items, "save", norm), [&items[1]]);
    assert_eq!(matching(&items, "as", norm), [&items[2]]);
    assert!(matching(&items, "missing", norm).is_empty());
    assert_eq!(
        matching(&[item("button", "+", 0., 0., 9., 9.), item("button", "-", 0., 0., 9., 9.)], "-", norm).len(),
        1
    );
}

fn blank() -> Shot {
    Shot { image: Arc::new(Image::new(vec![30; 192 * 108 * 4], 192, 108)), left: 0, top: 0, number: 1, at: 0.0 }
}

#[test]
fn text_already_named_by_a_control_is_not_listed_twice() {
    let control = |kind, name: &str, left, top, right, bottom| Control {
        kind,
        name: name.into(),
        area: area(left, top, right, bottom),
    };
    let controls = [
        control("button", "Save", 10, 10, 50, 25),
        control("button", "Send", 60, 10, 100, 25),
        control("field", "Name", 10, 40, 90, 55),
    ];
    let texts = vec![item("text", "Save", 15., 12., 20., 9.), item("text", "Total", 9., 80., 30., 9.)];
    let names: Vec<_> = name_items(&controls, texts, &blank(), norm).into_iter().map(|i| i.text).collect();
    assert_eq!(names, ["Save", "Send", "Name", "Total"]);
}

#[test]
fn a_crowded_window_keeps_its_controls() {
    let button = Control { kind: "button", name: "Go".into(), area: area(10, 90, 40, 100) };
    let texts: Vec<_> = (0..200).map(|n| item("text", &format!("word {n}"), 0., f64::from(n) / 2.0, 9., 9.)).collect();
    let found = name_items(&[button], texts, &blank(), norm);
    assert_eq!((found.len(), found.iter().filter(|i| i.kind == "button").count()), (140, 1));
    assert_eq!(found[0].text, "word 0", "what is left out comes last");
}

#[test]
fn steps_are_described_from_what_they_do() {
    for (step, words) in [
        (json!({"do": "click", "target": "Send"}), "Click “Send”"),
        (json!({"do": "press", "keys": "ctrl+s"}), "Press Ctrl + S"),
        (json!({"do": "click", "target": "Fire", "seconds": 2}), "Press “Fire” and hold"),
    ] {
        assert_eq!(describe(&step).unwrap(), words);
    }
}

// --- plans ------------------------------------------------------------------------------------

#[test]
fn nothing_happens_before_the_person_allows_it() {
    let mut stage = Stage::new();
    stage.session = Session::new("Claude", HashSet::new());
    stage.answer(&[Answer::Deny]);
    has!(stage.act(json!([{"do": "click", "target": "Save"}])), "said no");
    assert_eq!(stage.fake.did(), []);
    let (question, detail) = stage.fake.said().asked[0].clone();
    assert_eq!(question, "Let Claude use this computer?");
    assert!(
        detail.starts_with("It can see your screen, click and type.") && detail.ends_with("Hold Esc to pause it."),
        "{detail}"
    );
    stage.answer(&[Answer::Allow]);
    has!(stage.act(json!([{"do": "click", "target": "Save"}])), "1. Done");
    has!(stage.act(json!([{"do": "click", "target": "Save"}])), "1. Done");
    assert_eq!(stage.fake.said().asked.len(), 2, "one yes is enough");
}

#[test]
fn whoever_does_not_answer_has_not_said_yes() {
    let mut stage = Stage::with(false, |limits| limits.answer = 0.05);
    stage.session = Session::new("Claude", HashSet::new());
    let said = stage.act(json!([{"do": "click", "target": "Save"}]));
    assert_eq!(
        said,
        "The person has not answered the question at the top of their screen. Ask them to look there, then call this again."
    );
    assert_eq!(stage.fake.drives().last().unwrap().state, State::Nobody, "the card goes");
    // An answer that comes too late, or one to another question, is none.
    let id = stage.fake.drives().iter().find(|drive| !drive.id.is_empty()).unwrap().id.clone();
    stage.desk.on_event(&Event::DriveAnswer { id, answer: Answer::Allow });
    let call = begin(&stage, "look", json!({}));
    soon(|| stage.fake.said().asked.len() == 2);
    stage.desk.on_event(&Event::DriveAnswer { id: "another".into(), answer: Answer::Allow });
    has!(ends(&call), "has not answered");
    assert!(!stage.session.is_allowed());
}

#[test]
fn plan_stops_at_the_first_failure() {
    let stage = Stage::new();
    let text = stage.act(
        json!([{"do": "click", "target": "Save"}, {"do": "drag", "target": "Save"}, {"do": "press", "keys": "a"}]),
    );
    has!(&text, "1. Done");
    has!(&text, "2. Not done");
    has!(&text, "The 1 later step was not run");
    assert_eq!(stage.fake.clicked(), [(1, 30, 18)]);
    assert_eq!(stage.fake.did().len(), 1);
}

#[test]
fn a_row_of_keys_tells_what_each_one_did() {
    // An AI that only read "Done" made up the rules of a game, and went on guessing.
    let stage = Stage::new();
    stage.fake.windows().pane(1).controls = vec![("Fox".into(), (30, 100))];
    stage.say("look", json!({"window": "form"}));
    stage.when(|desktop, did| {
        let fox = &mut desktop.pane(1).controls[0].1;
        if *did == Did::Press(1, vec!["right".into()]) && fox.0 < 100 {
            fox.0 += 40;
        }
    });
    let (right, up) = (json!({"do": "press", "keys": "right"}), json!({"do": "press", "keys": "ArrowUp"}));
    let said = stage.act(json!([right, {"do": "wait", "seconds": 0}, up, right, right]));
    has!(
        said,
        "5. Done: Press Right\nWhat each key did, one after the other:\n\
         right: #969696 28x12 went right by 40 to 70,100.\nup: no change.\n\
         right: #969696 28x12 went right by 40 to 110,100.\nright: no change.\nScreenshot"
    );
    let said = stage.act(json!([{"do": "press", "keys": "right", "times": 2}]));
    has!(&said, "What each key did, one after the other:\nright 2 times: no change.\nScreenshot");
    let said = stage.act(json!([up, up, up, up, up, up]));
    has!(&said, "\nup: no change, 6 times.\nTo play a game, do not guess more keys. ");
    lacks!(stage.act(json!([{"do": "type", "text": "7"}, right])), "What each key did");
    lacks!(stage.act(json!([{"do": "press", "keys": "ctrl+s"}])), "What each key did");
    lacks!(stage.act(json!([{"do": "press", "keys": "x", "times": 1e18}])), "What each key did");
}

#[test]
fn a_row_of_keys_into_a_window_that_changes_its_size() {
    let stage = Stage::new();
    stage.say("look", json!({"window": "form"}));
    stage.when(|desktop, _| desktop.pane(1).area.right += 10);
    let x = json!({"do": "press", "keys": "x"});
    let said = stage.act(json!([x, x, x]));
    has!(&said, "3. Done: Press X");
    lacks!(&said, "What each key did");
}

#[test]
fn on_a_calculator_7_is_the_key_7() {
    // And #7 is the seventh thing in the list, whatever is written on it.
    let stage = Stage::new();
    stage.fake.windows().pane(1).controls =
        vec![("9".into(), (30, 18)), ("C".into(), (80, 18)), ("2".into(), (30, 48))];
    has!(stage.say("look", json!({"window": "form"})), "#3 button “2” ");
    let click = |target| json!({"do": "click", "target": target});
    let text = stage.act(json!([click("2"), click("#2"), click("3")]));
    assert_eq!(stage.fake.clicked(), [(1, 30, 48), (1, 80, 18), (1, 30, 48)]);
    has!(&text, "2. Done: Click “C”"); // so the AI can check what it clicked
}

#[test]
fn numbers_are_not_carried_into_a_window_that_has_just_opened() {
    let stage = Stage::new();
    stage.say("look", json!({"window": "form"}));
    opens(&stage, Pane::new(5, "Calculator", area(0, 0, 200, 200), 6).with(&[("7", 30, 18), ("1", 80, 18)]));
    stage.act(json!([{"do": "open", "target": "calc"}, {"do": "click", "target": "1"}]));
    assert_eq!(stage.fake.clicked(), [(5, 80, 18)]);
}

fn opens(stage: &Stage, pane: Pane) {
    let fake = stage.fake.clone();
    *locked(&stage.fake.opens) = Some(Box::new(move |desktop, _| {
        let mut said = fake.said();
        if said.busy_elsewhere {
            said.last_used = (2, 0.5);
        }
        desktop.open(pane.clone());
        Opened { ok: true, ..Opened::default() }
    }));
}

#[test]
fn the_end_counts_wherever_a_model_writes_it() {
    // A small model sent {"finished": true} as the last step of every plan.
    let stage = Stage::new();
    let done = || stage.fake.drives().iter().filter(|drive| drive.state == State::Done).count();
    for (n, args) in [
        json!({"steps": [{"do": "click", "target": "Save"}, {"finished": true, "text": "Saved"}]}),
        json!({"steps": [{"do": "click", "target": "Save", "finished": true}]}),
        json!({"steps": [{"do": "click", "target": "Save"}], "finished": true}),
    ]
    .into_iter()
    .enumerate()
    {
        let said = stage.say("act", args);
        has!(&said, "1. Done: Click “Save”");
        lacks!(&said, "Not done");
        assert_eq!(done(), n + 1);
        assert!(!stage.desk.is_at_work());
    }
    has!(stage.act(json!([{"do": "click", "target": "Save"}, {"target": "Save", "finished": false}])), "1. Done");
    assert_eq!(stage.act(json!([{"finished": true}])), "Finished.");
    has!(stage.act(json!([{"target": "Save"}])), "1. Not done: A step. It has no \"do\"");
    has!(stage.act(json!("click Save")), "a list of steps such as");
}

#[test]
fn sending_asks_and_a_no_is_final() {
    let stage = Stage::new();
    stage.answer(&[Answer::Deny]);
    has!(stage.act(json!([{"do": "click", "target": "Send"}])), "The person said no");
    assert_eq!(stage.fake.did(), []);
    stage.answer(&[Answer::Allow]);
    stage.act(json!([{"do": "click", "target": "Send"}]));
    assert_eq!(stage.fake.clicked(), [(1, 80, 18)]);
    assert_eq!(stage.fake.said().asked[0], ("Click “Send”?".into(), "Form".into()));
    stage.answer(&[Answer::Always]);
    let send = json!({"do": "click", "target": "Send"});
    stage.act(json!([send, send]));
    assert_eq!(
        (stage.fake.clicked().len(), stage.fake.said().asked.len()),
        (3, 3),
        "allowed for as long as this lasts"
    );
}

#[test]
fn a_yes_is_only_for_what_the_card_says() {
    let stage = Stage::new();
    stage.answer(&[Answer::Allow, Answer::Deny]);
    let fake = Arc::downgrade(&stage.fake);
    *locked(&stage.fake.blinks) = Some(Box::new(move |desktop| {
        if fake.upgrade().is_some_and(|fake| fake.said().asked.len() == 1) {
            desktop.pane(1).controls[1] = ("Send to all".into(), (82, 20)); // while the person was reading
        }
    }));
    has!(stage.act(json!([{"do": "click", "target": "Send"}])), "The person said no.");
    let asked: Vec<_> = stage.fake.said().asked.iter().map(|(question, _)| question.clone()).collect();
    assert_eq!(asked, ["Click “Send”?", "Click “Send to all”?"]);
    assert_eq!(stage.fake.did(), []);
}

#[test]
fn escape_pauses_at_once_and_it_goes_on_when_told_to() {
    let stage = slowly();
    let call = in_a_long_step(&stage);
    stage.desk.escaped();
    has!(ends(&call), "The person paused you. Stop, and ask them before you do anything else.");
    assert_eq!(stage.fake.did(), []);
    assert!(stage.session.is_paused());
    assert_eq!(stage.fake.drives().last().unwrap().state, State::Paused);
    let again = begin(&stage, "look", json!({}));
    sleep(50);
    assert!(again.try_recv().is_err(), "the AI waits until it may go on");
    stage.desk.on_event(&Event::DriveResume);
    let content = again.recv_timeout(Duration::from_secs(2)).unwrap().unwrap();
    assert_eq!(content[1]["type"], "image");
}

#[test]
fn a_pause_answers_an_open_question() {
    let stage = Stage::new();
    let call = begin(&stage, "act", json!({"steps": [{"do": "click", "target": "Send"}]}));
    soon(|| !stage.fake.said().asked.is_empty());
    stage.desk.escaped();
    has!(ends(&call), "paused you");
    assert_eq!(stage.fake.did(), []);
}

#[test]
fn stop_during_a_pause_does_not_ask_again() {
    let stage = Stage::new();
    stage.session.set_paused();
    let call = begin(&stage, "look", json!({}));
    shows(&stage, State::Paused);
    stage.desk.on_event(&Event::DriveStop);
    has!(ends(&call), "stopped you");
    assert!(stage.fake.said().asked.is_empty());
}

#[test]
fn stop_ends_the_permission() {
    let stage = slowly();
    let call = in_a_long_step(&stage);
    stage.desk.on_event(&Event::DriveStop);
    has!(ends(&call), "stopped you");
    assert!(!stage.session.is_allowed());
    assert_eq!(*stage.fake.drives().last().unwrap(), Default::default(), "the bar folds away");
}

#[test]
fn another_app_cannot_cancel_this_one() {
    let stage = Stage::new();
    stage.say("look", json!({}));
    stage.desk.cancel(&Session::new("Other", HashSet::new()), &Ticket::default());
    assert!(!stage.desk.is_stopped());
    stage.desk.cancel(&stage.session, &Ticket::default());
    assert!(stage.desk.is_stopped());
    has!(stage.say("look", json!({})), "Screenshot"); // that was for the call before
}

#[test]
fn a_page_that_tells_its_names_late_is_asked_again() {
    // Browsers do so, and nothing moves in the picture when the names come. An AI would never get them.
    let stage = Stage::new();
    let silent = |yes| stage.fake.windows().pane(1).silent = yes;
    let later = || thread::sleep(Duration::from_millis(20));
    stage.fake.hurry.store(100, SeqCst); // so that is two seconds
    silent(true);
    lacks!(stage.say("look", json!({"window": "form"})), "button “Save”");
    silent(false);
    later();
    has!(stage.say("look", json!({})), "button “Save”");
    silent(true); // it is busy, and has told them before
    later();
    has!(stage.say("look", json!({})), "button “Save”");
}

#[test]
fn a_target_that_looks_the_same_is_not_searched_again() {
    let stage = Stage::new();
    let click = |target| json!({"do": "click", "target": target});
    stage.act(json!([click("Save"), click("Name"), click("Save"), click("Name")]));
    assert_eq!(stage.fake.clicked().len(), 4);
    assert!(stage.fake.said().readings <= 3);
}

#[test]
fn a_moved_target_is_not_clicked() {
    let stage = Stage::new();
    *locked(&stage.fake.blinks) = Some(Box::new(|desktop| {
        let form = desktop.pane(1);
        form.shade = ((u32::from(form.shade) + 40) % 240) as u8;
    }));
    has!(stage.act(json!([{"do": "click", "target": "Save"}])), "kept changing");
    assert_eq!(stage.fake.did(), []);
}

// --- reflexes ---------------------------------------------------------------------------------

#[test]
fn a_reflex_with_a_rule_needs_a_model() {
    has!(Stage::new().say("react", json!({"rule": "Click the answer."})), "no quick model");
}

#[test]
fn the_person_reads_the_rule_and_which_window_it_is_for() {
    let stage = Stage::with(true, |_| ());
    for (area, place) in [(json!(null), "in “Form”"), (json!([110, 70, 180, 90]), "in that part of “Form”")] {
        stage.answer(&[Answer::Deny]);
        has!(stage.say("react", json!({"rule": "Click the answer.", "area": area})), "said no");
        let (question, detail) = stage.fake.said().asked.last().unwrap().clone();
        assert_eq!(question, "Let Claude click on its own for 15 seconds?");
        assert_eq!(detail, format!("“Click the answer.” Gemini reads the words {place} and decides."));
    }
    assert_eq!(stage.fake.did(), []);
}

#[test]
fn the_person_is_told_before_a_model_gets_pictures() {
    let stage = Stage::with(true, |_| ());
    stage.answer(&[Answer::Deny]);
    *locked(&stage.fake.reacts) = Some(Box::new(|_| panic!("nothing goes out without a yes")));
    stage.say("react", json!({"rule": "Click the red one.", "see": true}));
    let detail = stage.fake.said().asked[0].1.clone();
    assert_eq!(detail, "“Click the red one.” Gemini gets pictures of “Form” and decides.");
    has!(stage.say("react", json!({"rule": "Pair them.", "see": true, "pairs": true})), "leave out see");
}

#[test]
fn a_reflex_leaves_what_needs_the_person_to_them() {
    let stage = Stage::new();
    stage.answer(&[Answer::Always]);
    let texts = ["Next", "Send"];
    *locked(&stage.fake.reacts) = Some(Box::new(move |act| {
        let mut run = Run { seconds: 1.25, delays: vec![9.0, 30.0, 12.4], ..Run::default() };
        for text in texts {
            match act(130, 78, Some(&item("text", text, 0., 0., 9., 9.))) {
                Ok(done) => run.clicks += u32::from(done),
                Err(no) => {
                    run.trouble = no.0;
                    break;
                }
            }
        }
        run
    }));
    let said = stage.say("react", json!({"when": {"color": "red"}, "seconds": 3}));
    has!(
        said,
        "LightTravel made 1 clicks in 1.2 seconds. Typically 12 ms from a change on the display to the click. “Send” needs \
         the person's OK. Click it with act.\nScreenshot"
    );
    assert_eq!(stage.fake.clicked(), [(1, 30, 18)]);
    let asked = stage.fake.said().asked[0].clone();
    assert_eq!(asked.0, "Let Claude click on its own for 3 seconds?");
    assert_eq!(asked.1, "It clicks the moment something red appears in “Form”.");
    stage.say("react", json!({"when": {"color": "#fff"}}));
    has!(stage.say("react", json!({"when": {"color": "#fff"}})), "Give the colour as #rrggbb.");
    has!(stage.say("react", json!({"when": {"looks_like": [110, 170, 120, 180]}})), "one flat colour");
    has!(stage.say("react", json!({"when": {"text": "a"}})), "Say what to react to");
}

#[test]
fn a_stop_in_the_middle_of_a_reflex() {
    let stage = Stage::new();
    stage.answer(&[Answer::Always]);
    let (desk, begun) = (stage.desk.clone(), Arc::new(AtomicBool::new(false)));
    let began = begun.clone();
    *locked(&stage.fake.reacts) = Some(Box::new(move |act| {
        began.store(true, SeqCst);
        let mut run = Run::default();
        while !desk.is_stopped() {
            run.clicks += u32::from(act(130, 78, None).unwrap());
            sleep(1);
        }
        run
    }));
    let call = begin(&stage, "react", json!({"when": {"color": "red"}}));
    soon(|| begun.load(SeqCst));
    sleep(30);
    stage.desk.on_event(&Event::DriveStop);
    has!(ends(&call), "The person stopped you. Stop, and ask them before you do anything else.");
    let clicks = stage.fake.did().len();
    sleep(30);
    assert_eq!(stage.fake.did().len(), clicks, "nothing is clicked after that");
}

// --- units ------------------------------------------------------------------------------------

/// Google's models and some others count every picture from 0 to 1000, whatever they are told.
fn units() -> Stage {
    let stage = Stage::new();
    has!(stage.say("look", json!({"window": "form"})), "Screenshot 300x200 of “Form”");
    stage
}

#[test]
fn a_busy_app_may_show_an_old_picture() {
    let stage = units();
    stage.act(json!([{"do": "click", "target": "Save"}]));
    stage.fake.said().is_busy = true;
    has!(stage.say("look", json!({})), "still busy, so this picture may be old");
    stage.fake.said().is_busy = false;
    lacks!(stage.say("look", json!({})), "busy");
}

#[test]
fn nobody_has_to_wait_for_a_busy_app() {
    let stage = units();
    stage.fake.said().is_busy = true;
    stage.act(json!([{"do": "click", "target": "Save"}]));
    let waited = stage.fake.loose.load(SeqCst);
    assert!(waited > 0, "it was waited for");
    let desk = stage.desk.clone();
    stage.when(move |_, _| desk.on_event(&Event::DriveStop));
    has!(stage.act(json!([{"do": "click", "target": "Save"}])), "stopped you");
    assert_eq!(stage.fake.loose.load(SeqCst), waited, "and not after a stop");
}

#[test]
fn a_place_beyond_the_picture() {
    let stage = units();
    let told = stage.act(json!([{"do": "click", "x": 100, "y": 700}]));
    has!(&told, "which was 300 wide and 200 high. You seem to count from 0 to 1000");
    has!(&told, "Screenshot 1000x1000 of “Form”");
    has!(&told, "What is grey beside it is not part of it.");
    assert_eq!(stage.fake.did(), []);
    has!(stage.act(json!([{"do": "click", "x": 700, "y": 18}])), "not in the window");
    has!(stage.act(json!([{"do": "click", "x": 1700, "y": 18}])), "which is 1000 wide and 1000 high");
    stage.act(json!([{"do": "click", "x": 30, "y": 18}]));
    assert_eq!(stage.fake.clicked(), [(1, 30, 18)]);
}

#[test]
fn only_a_little_beyond_it_proves_nothing() {
    let stage = units();
    for (x, y) in [(310, 20), (20, 215), (20, 4000), (-5, 700)] {
        let told = stage.act(json!([{"do": "click", "x": x, "y": y}]));
        has!(&told, "which is 300 wide and 200 high");
        has!(&told, "Screenshot 300x200");
    }
    assert_eq!(stage.fake.did(), []);
}

#[test]
fn an_area_beyond_the_picture() {
    let stage = units();
    has!(stage.say("look", json!({"area": [0, 0, 1000, 1000]})), "closer look"); // that is all of it
    has!(stage.say("look", json!({"area": [100, 100, 310, 205]})), "closer look");
    let told = stage.say("look", json!({"area": [100, 500, 300, 900]}));
    has!(&told, "You seem to count from 0 to 1000");
    has!(&told, "Screenshot 1000x1000 of “Form”");
    has!(stage.say("look", json!({"area": [10, 10, 60, 40]})), "closer look");
}

#[test]
fn a_line_beyond_the_picture() {
    let stage = units();
    has!(stage.act(json!([{"do": "drag", "path": [[20, 20], [900, 20]]}])), "You seem to count from 0 to 1000");
    assert_eq!(stage.fake.did(), []);
}

#[test]
fn what_a_program_has_noticed() {
    let stage = units();
    stage.answer(&[Answer::Always]);
    for (noticed, size) in [(false, "300x200"), (true, "1000x1000"), (false, "1000x1000")] {
        *locked(&stage.fake.plays) = Some(Box::new(move |_, _, _| played(|played| played.thousandths = noticed)));
        has!(stage.say("react", json!({"program": "look()"})), format!("Screenshot {size} of “Form”").as_str());
    }
}

#[test]
fn both_ways_to_count_give_the_same_place() {
    for (width, height) in [(1050usize, 1102usize), (1920, 1040), (600, 1800), (640, 480)] {
        let image = Arc::new(Image::new(vec![255; width * height * 4], width, height));
        let shot = Shot { image, left: 0, top: 0, number: 1, at: 0.0 };
        let (window, title) = (Window(1), String::new());
        let view = View {
            shot,
            items: [].into(),
            title,
            complete: true,
            window,
            front: window,
            named: [].into(),
            asked: 0.0,
            windows: vec![],
            square: true,
        };
        assert_eq!(view.size(), (1000, 1000));
        let longest = width.max(height) as f64;
        assert!((longest / view.scale() - 1000.0).abs() < 1e-9 || longest < 1000.0 && view.scale() == 1.0);
        let plain = View { square: false, ..view };
        assert_eq!(plain.size().0, width.min(1280));
    }
}

// --- programs ---------------------------------------------------------------------------------

/// The few words that these tests need.
struct Small {
    run: Run,
    looks: u32,
    settled: u32,
    notes: Vec<String>,
    did: Arc<AtomicUsize>,
}

impl World for Small {
    fn over(&mut self) -> Result<bool, Fault> {
        Ok(false)
    }
    fn call(&mut self, word: usize, args: Args, steps: &mut Steps) -> Result<Of, Fault> {
        steps.rest();
        match word {
            0 => self.looks += 1,
            1 => self.settled += 1,
            2 => self.run.keys += args.get(1, "times").and_then(Of::as_whole).unwrap_or(1) as u32,
            3 => self.run.clicks += 1,
            5 => {}
            _ => self.notes.push(args.given.iter().map(lighttravel_script::in_words).collect::<Vec<_>>().join(" ")),
        }
        self.did.fetch_add(1, SeqCst);
        Ok(Of::Bool(self.looks < 5))
    }
}

fn play_in_small(script: &Script, memory: &mut Map, did: &Arc<AtomicUsize>) -> Played {
    let mut small = Small { run: Run::default(), looks: 0, settled: 0, notes: vec![], did: did.clone() };
    let mut words: Vec<(Rc<str>, Of)> = ["look", "settle", "press", "click", "note", "things"]
        .iter()
        .enumerate()
        .map(|(number, name)| (Rc::from(*name), Of::word(name, number)))
        .collect();
    let kept = Of::dict(std::mem::take(memory));
    words.push(("memory".into(), kept.clone()));
    let run = script.run(words, &mut small);
    if let Of::Dict(kept) = &kept {
        *memory = std::mem::take(&mut kept.map.borrow_mut());
    }
    let mut played = played(|played| {
        // It can tell what each key did when the program has looked after each.
        played.steps =
            if small.settled > 0 { "What each of them did, one after the other:\n".into() } else { String::new() };
        (played.looks, played.settled, played.notes) = (small.looks, small.settled, small.notes);
        played.run = small.run;
        if let End::Trouble(text) | End::Over(text) = run.end {
            played.run.trouble = text;
        }
    });
    played.broke = run.broke;
    played
}

fn programs() -> (Stage, Arc<AtomicUsize>) {
    let (stage, did) = (Stage::new(), Arc::new(AtomicUsize::new(0)));
    let count = did.clone();
    *locked(&stage.fake.plays) = Some(Box::new(move |script, memory, _| play_in_small(script, memory, &count)));
    stage.answer(&[Answer::Always]);
    (stage, did)
}

fn play(stage: &Stage, program: &str) -> String {
    stage.say("react", json!({"program": program}))
}

#[test]
fn the_person_reads_what_it_can_do() {
    let stage = Stage::new();
    stage.answer(&[Answer::Deny; 3]);
    for program in ["# Moves the snake\nfor k in [\"left\", \"up\"]: press(k)", "click(30, 18)", "note(1)"] {
        has!(stage.say("react", json!({"program": program, "seconds": 20})), "said no");
    }
    let question = "Let Claude act on its own for 20 seconds?";
    let small = "It follows a small program that it wrote itself, only in “Form”.";
    let details = [
        format!("“Moves the snake” {small} It can press Left, Up."),
        format!("{small} It can click."),
        format!("{small} It only looks."),
    ];
    assert_eq!(stage.fake.said().asked, details.map(|detail| (question.to_owned(), detail)));
    assert_eq!(stage.fake.did(), []);
}

#[test]
fn whoever_asks_lighttravel_itself_has_said_yes_with_that() {
    let (stage, _) = programs();
    let own = Session::of_the_person();
    own.wants("play this game for me");
    let does = |tool: &str, args: Value| assert!(stage.desk.call(&own, tool, &args).is_ok(), "{tool} {args}");
    does("act", json!({"steps": [{"do": "focus", "target": "Form"}]}));
    does("react", json!({"program": "press(\"left\")\npress(\"enter\")"}));
    does("react", json!({"when": {"color": "#3399ff"}, "press": "space", "seconds": 1}));
    assert_eq!(stage.fake.said().asked, []);
    // But some keys send what stands there, and nobody has asked for that.
    *locked(&stage.fake.known) = Some((vec!["ctrl+enter".into()], "It can press Ctrl + Enter.".into()));
    does("react", json!({"program": "press(\"ctrl+enter\")", "seconds": 5}));
    let asked: Vec<_> = stage.fake.said().asked.iter().map(|(question, _)| question.clone()).collect();
    assert_eq!(asked, ["Let LightTravel act on its own for 5 seconds?"]);
    own.wants("answer them in the form, and send it");
    does("act", json!({"steps": [{"do": "focus", "target": "Form"}]}));
    does("react", json!({"program": "press(\"ctrl+enter\")", "seconds": 5}));
    assert_eq!(stage.fake.said().asked.len(), 1, "now they have");
}

#[test]
fn it_runs_in_that_window_and_tells_what_it_did() {
    let (stage, _) = programs();
    stage.say("look", json!({})); // the whole screen, with the form at 100, 60
    let program = "
# Counts
look()
note(\"found\", memory.get(\"runs\", 0))
memory[\"runs\"] = memory.get(\"runs\", 0) + 1
click(80, 18)
press(\"left\", 2)
";
    let said = play(&stage, program);
    has!(
        &said,
        "The program ran for 0.0 seconds and ended by itself. It looked 1 times, pressed 2 keys and clicked 1 times."
    );
    has!(&said, "Its notes, with the seconds since it began:\nfound 0\n");
    has!(&said, "Screenshot 300x200 of “Form”, the window you work in.");
    has!(play(&stage, "again"), "found 1\n");
    has!(play(&stage, " AGAIN\n"), "found 2\n");
    has!(play(&stage, "note(memory)"), "{'runs': 3}\n"); // also for another program
    assert_eq!(stage.fake.said().asked.len(), 1, "they allowed programs for as long as this lasts");
}

#[test]
fn an_ai_can_find_its_mistake() {
    let (stage, _) = programs();
    has!(
        play(&stage, "while look():\n    if True:\n        break"),
        "and ended by itself, with the break in line 3. It looked 1 times"
    );
    has!(play(&stage, "y = 2 + 3\nz = y / 0"), "clicked 0 times. Line 2: ");
    let limits = [
        ("", 15.0, ", until its time was up. It looked 90 times, about 6 a second"),
        ("it is there.", 2.0, " and stopped itself: it is there. It looked 90"),
    ];
    for (why, seconds, says) in limits {
        *locked(&stage.fake.plays) = Some(Box::new(move |_, _, _| {
            played(|played| (played.looks, played.run.seconds, played.why) = (90, seconds, why.into()))
        }));
        has!(play(&stage, "while look(): pass"), says);
    }
}

fn picture(width: usize, height: usize, boxes: &[(usize, usize, usize, usize, [u8; 3])]) -> Image {
    let mut pixels = vec![255; width * height * 4];
    for (left, top, right, bottom, [r, g, b]) in boxes {
        for y in *top..*bottom {
            for x in *left..*right {
                pixels[(y * width + x) * 4..][..3].copy_from_slice(&[*b, *g, *r]);
            }
        }
    }
    Image::new(pixels, width, height)
}

fn told_of(film: &[Image], acted: bool) -> String {
    let views: Vec<_> = film.iter().map(Image::view).collect();
    let (last, film) = views.split_last().unwrap();
    colors(*last, 1.0, (0, 0), film, acted)
}

const BLUE: [u8; 3] = [0x1f, 0x7a, 0xe0];
const DARK: [u8; 3] = [0x16, 0x20, 0x2e];

#[test]
fn it_is_told_what_has_never_moved() {
    // A model moved the mouse 9,000 times in a game that only knows keys, and took for granted that it works.
    let still = (60, 100, 100, 110, DARK);
    let mut film: Vec<_> =
        (0..4).map(|i| picture(200, 120, &[still, (150, 20 * i + 5, 162, 20 * i + 17, BLUE)])).collect();
    let said = told_of(&film, false);
    has!(&said, "\n#16202e: 40x10 at 80,104\n");
    let end = "\nSince the program began, only this has moved or changed: #1f7ae0. All the rest is where it was.";
    assert!(said.ends_with(end), "{said}");
    film[3] = picture(200, 120, &[still, (150, 65, 162, 77, BLUE), (10, 100, 20, 110, DARK)]);
    has!(told_of(&film, false), "moved or changed: of #16202e 10x10 at 14,104; #1f7ae0. All");
    lacks!(told_of(&film[3..], false), "Since");
}

#[test]
fn it_is_told_what_goes_on_after_its_program() {
    // A model took a game for over that went on for five more seconds.
    let drop = |top: usize| picture(400, 300, &[(100, 250, 160, 262, DARK), (300, top, 340, top + 40, BLUE)]);
    let on = |top: usize| goes_on(drop(40).view(), drop(top).view(), 1.0, 0.1);
    assert_eq!((on(56).as_deref(), on(40)), (Some("#1f7ae0 40x40 goes down 160 a second"), None));

    let (stage, _) = programs();
    lacks!(play(&stage, "press(\"left\")"), "goes on by itself");
    *locked(&stage.fake.blinks) = Some(Box::new(|desktop| desktop.pane(1).controls[1].1.0 += 10)); // at each look
    has!(play(&stage, "press(\"left\")"), "\nThe program has ended, but this goes on by itself: #");
}

#[test]
fn it_is_told_by_name_what_it_does_not_steer() {
    // "All the rest is where it was" was not enough for a small model: it clicked 466 times at a bowl.
    let title_bar = (0, 0, 400, 20, [0x1f, 0x20, 0x20]);
    let (bowl, letter) = ((100, 250, 160, 262, DARK), (200, 250, 210, 262, DARK));
    let drop = |i: usize| (300, 40 * i + 40, 320, 40 * i + 60, BLUE);
    let mut film: Vec<_> = (0..4).map(|i| picture(400, 300, &[title_bar, bowl, letter, drop(i)])).collect();
    let said = told_of(&film, true);
    has!(&said, "\nThese never moved, whatever the program did: #16202e 60x12 at 130,256. If");
    has!(&said, "send the program \"explore()\" next");
    lacks!(told_of(&film, false), "never moved"); // it did nothing
    film[0] = picture(400, 300, &[title_bar, letter, drop(0)]);
    lacks!(told_of(&film, true), "never moved");
}

#[test]
fn it_sees_how_it_looked_meanwhile() {
    // An AI is blind while its program runs, so it gets some pictures from that time.
    let (stage, _) = programs();
    *locked(&stage.fake.plays) = Some(Box::new(|_, _, _| {
        played(|played| played.moments = [0.04, 0.55, 1.25].map(|at| (at, Arc::new(picture(300, 200, &[])))).into())
    }));
    let parts = stage.call("react", json!({"program": "while look(): pass"})).unwrap();
    let kinds: Vec<_> = parts.iter().map(|part| part["type"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["text", "image", "text", "image"]);
    let words = "A second picture (916x200): how it looked after 0.0, 0.6, 1.2 seconds, from left to right.";
    assert_eq!(parts[2]["text"], words);
    let (stage, _) = programs();
    assert_eq!(stage.call("react", json!({"program": "look()"})).unwrap().len(), 2, "there was nothing in between");
}

#[test]
fn blind_keys_are_no_way_to_learn() {
    let (stage, _) = programs();
    has!(play(&stage, "press(\"left\", 9)"), " It never looked. Use settle() after each");
    lacks!(play(&stage, "look()\npress(\"left\", 9)"), "It never");
}

/// A model read the whole board, searched for the way and won. Then it was told that it had never looked.
#[test]
fn who_reads_the_board_once_has_looked() {
    let (stage, _) = programs();
    let said = play(&stage, "things(\"#969696\")\nfor i in range(9):\n    press(\"left\")\n    settle()");
    has!(&said, "It looked 9 times");
    lacks!(said, "It never");
    let said = play(&stage, "for i in range(9):\n    press(\"left\")\n    settle()");
    has!(&said, "It looked 9 times");
    has!(said, "It never read");
}

#[test]
fn a_function_that_nothing_calls() {
    // A model wrote def run() three times. Told only that nothing had happened, it gave up on programs.
    let (stage, _) = programs();
    let said = play(&stage, "def run():\n    press(\"left\")");
    has!(&said, "pressed 1 keys");
    has!(&said, " Nothing in it called run(), so LightTravel did.");
    let said = play(&stage, "look()\ndef run():\n    press(\"left\")");
    has!(&said, "pressed 0 keys");
    has!(&said, " Nothing in it calls run().");
    let said = play(&stage, "def explore():\n    pass\ndef distance(a, b):\n    return 1\nexplore()\ndistance(1, 2)");
    has!(&said, " It has its own explore(), so LightTravel's was not used.");
    lacks!(&said, "Nothing in it");
}

#[test]
fn keys_that_can_send_or_delete_are_a_question_of_their_own() {
    let (stage, _) = programs();
    stage.answer(&[Answer::Deny]);
    play(&stage, "press(\"left\")");
    has!(play(&stage, "press(\"enter\")"), "said no");
    assert!(stage.fake.said().asked[1].1.ends_with("It can press Enter."));
}

#[test]
fn one_that_cannot_run_bothers_nobody() {
    let stage = Stage::new();
    for (program, says) in [
        ("x = 1\nimport os\nos", "That program cannot run. Line 2"),
        ("again", "no program yet"),
        ("(", "Line 1"),
        ("click(5, 5)\nx = see(1)", "Line 2: “see” is not known here. To see and to act there are: look settle things"),
    ] {
        has!(play(&stage, program), says);
    }
    has!(stage.say("react", json!({"program": "note(1)", "rule": "Click the answer."})), "Give one of these");
    assert!(stage.fake.said().asked.is_empty());
}

#[test]
fn the_model_that_helps_is_named() {
    let stage = Stage::with(true, |_| ());
    stage.answer(&[Answer::Deny]);
    play(&stage, "look()\nclick(find(\"the red door\"))");
    assert!(stage.fake.said().asked[0].1.ends_with("It can click. Gemini gets pictures of it and helps to decide."));
}

#[test]
fn a_closer_look_tells_exact_colours() {
    let stage = Stage::new();
    stage.say("look", json!({"window": "form"}));
    let said = stage.say("look", json!({"area": [60, 0, 110, 40]}));
    has!(&said, "\n#5a5a5a: ");
    has!(&said, "\n#9d9d9d: 28x12 at 80,18");
}

#[test]
fn so_does_the_report_after_a_program() {
    // An AI guesses colours and places by eye, and then its program finds nothing.
    let (stage, _) = programs();
    let said = play(&stage, "look()");
    has!(&said, "\nThe colours in it, exactly, with the size and the place of what has them:\n");
    has!(&said, "\n#969696: 28x12 at 30,18, 28x12 at 80,18\n#a4a4a4: 28x12 at 50,48\n\nScreenshot");
}

#[test]
fn a_program_that_breaks_lighttravel_breaks_only_itself() {
    let (stage, did) = programs();
    has!(play(&stage, "memory[\"a\"] = 1\nnote(memory)"), "{'a': 1}");
    *locked(&stage.fake.plays) = Some(Box::new(|_, _, _| panic!("a mistake in the language")));
    let said = play(&stage, "look()");
    assert_eq!(said, "LightTravel hit a problem (Panic). Look at the screen again before going on.");
    assert_eq!(stage.fake.did(), [Did::Press(1, vec![])], "whatever it held down is up again");
    let count = did.clone();
    *locked(&stage.fake.plays) = Some(Box::new(move |script, memory, _| play_in_small(script, memory, &count)));
    has!(play(&stage, "note(memory)"), "\n{}\n"); // what it had kept is gone, and nothing else
    has!(stage.act(json!([{"do": "click", "target": "Save"}])), "1. Done");
}

#[test]
fn so_does_any_other_mistake_in_here() {
    let stage = Stage::new();
    *locked(&stage.fake.blinks) = Some(Box::new(|_| panic!("a mistake in seeing")));
    let problem = "LightTravel hit a problem (Panic). Look at the screen again before going on.";
    assert_eq!(stage.say("look", json!({"window": "form"})), problem);
    *locked(&stage.fake.blinks) = None;
    has!(stage.say("look", json!({"window": "form"})), "Screenshot");
}

// --- drawing ----------------------------------------------------------------------------------

fn draw(stage: &Stage, path: Value) -> String {
    stage.act(json!([{"do": "drag", "path": path}]))
}

fn way(stage: &Stage) -> (isize, Vec<(i32, i32)>) {
    let last = stage.fake.did().pop();
    let Some(Did::Draw(window, way)) = last else { panic!("nothing was drawn: {last:?}") };
    (window, way)
}

#[test]
fn a_way_through_all_places() {
    let stage = Stage::new();
    stage.say("look", json!({}));
    draw(&stage, json!([[120, 80], [180, 80], [180, 120]]));
    let (window, way) = way(&stage);
    assert_eq!((window, way[0], *way.last().unwrap()), (1, (120, 80), (180, 120)));
    assert!(way.contains(&(180, 80)));
    assert_eq!(stage.fake.did().len(), 1);
}

#[test]
fn places_are_those_of_the_window_it_works_in() {
    let stage = Stage::new();
    stage.say("look", json!({"window": "form"}));
    stage.fake.windows().pane(1).area = area(110, 70, 410, 270); // the person has moved it since
    draw(&stage, json!([[20, 20], [80, 20]]));
    let (_, way) = way(&stage);
    assert_eq!((way[0], *way.last().unwrap()), ((130, 90), (190, 90)));
}

#[test]
fn what_went_wrong_is_told() {
    let stage = Stage::new();
    stage.say("look", json!({"window": "form"}));
    *locked(&stage.fake.happens) = Some(Box::new(|_, _| Ok(Way::Crossed)));
    has!(draw(&stage, json!([[20, 20], [80, 20]])), "mouse came in between");
    has!(draw(&stage, json!([[20, 20], [310, 20]])), "outside of your picture");
    has!(draw(&stage, json!([[20, 20]])), "between 2 and 400");
    has!(draw(&stage, json!([1, 2])), "path is a list");
    assert_eq!(stage.fake.did().len(), 1);
    *locked(&stage.fake.happens) = Some(Box::new(|_, _| Err(No::Late("busy".into()))));
    has!(draw(&stage, json!([[20, 20], [80, 20]])), "The person is using the mouse there. Try again later.");
    let drag = json!([{"do": "drag", "target": "Save", "to": "Name"}]);
    has!(stage.act(drag), "A drag needs the real mouse, and the person is using it. Try again later.");
    *locked(&stage.fake.happens) = Some(Box::new(|_, _| Err(No::Unreachable("That window is gone.".into()))));
    has!(draw(&stage, json!([[20, 20], [80, 20]])), "1. Not done: Draw a line. That window is gone.\n");
}

fn shapes(stage: &Stage, svg: &str) -> String {
    stage.act(json!([{"do": "draw", "svg": svg}]))
}

#[test]
fn shapes_become_lines_where_they_were_meant() {
    let stage = Stage::new();
    stage.say("look", json!({"window": "form"}));
    let told = shapes(&stage, "<path d='M20 40 L80 40 L80 90 Z'/><circle cx='200' cy='150' r='30'/>");
    has!(&told, "1. Done: Draw\n");
    let did = stage.fake.did();
    let [Did::Draw(1, first), Did::Draw(1, second)] = &did[..] else { panic!("each shape is one line: {did:?}") };
    let corner = stage.fake.windows().pane(1).area;
    let at = |x: i32, y: i32| (corner.left + x, corner.top + y);
    assert_eq!((first[0], *first.last().unwrap()), (at(20, 40), at(20, 40)), "it is closed");
    assert!(first.contains(&at(80, 40)) && first.contains(&at(80, 90)));
    assert_eq!((second[0], *second.last().unwrap()), (at(200, 120), at(200, 120)));
    let far = |(x, y): &(i32, i32)| f64::from(x - corner.left - 200).hypot(f64::from(y - corner.top - 150));
    assert!(second.iter().all(|spot| (far(spot) - 30.0).abs() < 1.2) && second.len() > 12);
    // A little too far is no reason to refuse it. At the very edge, the window would grow.
    has!(shapes(&stage, "<line x1='20' y1='100' x2='330' y2='100'/>"), "1. Done: Draw\n");
    let (_, line) = way(&stage);
    assert!(line.iter().all(|(x, _)| *x < corner.right - 4), "{line:?}");
}

#[test]
fn places_can_be_found_again_in_the_next_picture() {
    let stage = Stage::new();
    stage.session.wants("draw a cow");
    stage.say("look", json!({"window": "screen"}));
    let corner = stage.fake.windows().pane(1).area;
    // The first line has places of the whole screen, and the picture after it shows only the window.
    let told = shapes(&stage, "<line x1='130' y1='150' x2='190' y2='150'/>");
    let line = format!("is at x - {}, y - {} here.", corner.left, corner.top);
    has!(&told, line.as_str());
    let (_, first) = way(&stage);
    let (x, y) = (130 - corner.left, 150 - corner.top);
    let told = shapes(&stage, &format!("<line x1='{x}' y1='{y}' x2='{}' y2='{y}'/>", x + 60));
    assert!(!told.contains("Places count anew"), "{told}");
    assert_eq!(way(&stage).1[0], first[0], "both begin at the same place");
    // With the next request, it can go on in that window, and what it knows of its places is still right.
    stage.session.wants("make it larger");
    has!(stage.say("look", json!({"window": "last"})), "of “Form”, the window you work in.");
    // They move the window. An AI app that nobody talks to works as before.
    stage.fake.windows().pane(1).area = area(corner.left + 10, corner.top, corner.right + 10, corner.bottom);
    has!(stage.say("look", json!({})), "is at x - 10, y here.");
    stage.fake.windows().close(1);
    stage.session.wants("and now");
    has!(stage.say("look", json!({"window": "last"})), "That window is not open any more.");
    let stage = Stage::new();
    stage.say("look", json!({"window": "screen"}));
    assert!(!shapes(&stage, "<line x1='130' y1='150' x2='190' y2='150'/>").contains("Places count anew"));
}

#[test]
fn a_drawing_that_makes_no_sense_is_explained() {
    let stage = Stage::new();
    has!(shapes(&stage, "<circle cx='50' cy='50' r='9'/>"), "Look first.");
    stage.say("look", json!({"window": "form"}));
    has!(shapes(&stage, "a cow"), "1. Not done: Draw. svg breaks off, or makes no sense, at “");
    has!(shapes(&stage, "<text>Moo</text>"), "makes no letters");
    has!(stage.act(json!([{"do": "draw"}])), "There is no shape in svg");
    let long = "<ellipse cx='150' cy='120' rx='110' ry='60'/>".repeat(150);
    has!(shapes(&stage, &long), "Draw it in parts.");
    has!(shapes(&stage, "<circle cx='700' cy='700' r='90'/>"), "You seem to count from 0 to 1000");
    assert_eq!(stage.fake.did(), []);
}

#[test]
fn nobody_can_click_with_a_line() {
    let stage = Stage::new();
    stage.say("look", json!({"window": "form"}));
    let (_, x, y) = FORM[1]; // Send
    let dot = format!("<circle cx='{x}' cy='{y}' r='2'/>");
    has!(
        shapes(&stage, &format!("<line x1='20' y1='100' x2='90' y2='100'/>{dot}")),
        "would press “Send”. Use click for that."
    );
    has!(draw(&stage, json!([[x, y], [x + 2, y]])), "would press “Send”. Use click for that.");
    assert_eq!(stage.fake.did(), []);
    // From there to somewhere else, it presses nothing.
    has!(draw(&stage, json!([[x, y], [x, y + 60]])), "1. Done");
}

#[test]
fn a_link_in_a_browser_is_no_program() {
    for (app, is_link) in [("chrome", true), ("explorer", false)] {
        let stage = Stage::new();
        stage.fake.windows().pane(1).app = app.into();
        stage.fake.windows().pane(1).controls[0].0 = "youtube.com".into();
        stage.say("look", json!({"window": "form"}));
        let told = stage.act(json!([{"do": "click", "target": "youtube.com"}]));
        assert_eq!(told.contains("LightTravel does not open “youtube.com”."), !is_link, "{app}: {told}");
        assert_eq!(stage.fake.did().is_empty(), !is_link);
    }
}

#[test]
fn one_thing_that_is_there_twice_is_one_thing() {
    let items = [item("list item", "Black", 635.0, 50.0, 16.0, 16.0), item("button", "Black", 636.0, 51.0, 16.0, 16.0)];
    assert_eq!(matching(&items, "black", norm).len(), 1);
    let apart = [item("button", "Edit", 10.0, 10.0, 40.0, 16.0), item("button", "Edit", 10.0, 90.0, 40.0, 16.0)];
    assert_eq!(matching(&apart, "edit", norm).len(), 2);
}

#[test]
fn a_button_with_two_halves_is_one_button() {
    let upper = item("button", "Brushes", 400.0, 73.0, 56.0, 50.0);
    let lower = item("button", "Brushes", 400.0, 123.0, 56.0, 31.0);
    for halves in [[upper.clone(), lower.clone()], [lower, upper]] {
        let found = matching(&halves, "brushes", norm);
        assert_eq!((found.len(), found[0].top), (1, 73.0), "the larger one, which takes the brush");
    }
    let beside = [item("button", "Paste", 10.0, 10.0, 60.0, 30.0), item("button", "Paste", 70.0, 10.0, 16.0, 30.0)];
    assert_eq!(matching(&beside, "paste", norm)[0].width, 60.0);
    // Two rows of a table that touch each other.
    let rows = [item("button", "Open", 10.0, 10.0, 60.0, 30.0), item("button", "Open", 10.0, 40.0, 60.0, 30.0)];
    assert_eq!(matching(&rows, "open", norm).len(), 2);
}

#[test]
fn a_key_can_stay_down_for_a_while() {
    let stage = Stage::new();
    stage.say("look", json!({"window": "form"}));
    stage.act(json!([{"do": "press", "keys": "right", "seconds": 99}]));
    assert_eq!(stage.fake.did(), [Did::HoldFor(1, vec!["right".into()], 10.0)]);
}

#[test]
fn so_can_the_button() {
    let stage = Stage::new();
    stage.say("look", json!({"window": "form"}));
    stage.act(json!([{"do": "click", "target": "Save", "seconds": 1.5}]));
    assert_eq!(stage.fake.did(), [Did::HoldButton(1, (130, 78), 1.5)]);
    let drives = stage.fake.drives();
    let drive = drives.iter().find(|drive| drive.steps == ["Press “Save” and hold"]).unwrap();
    assert_eq!(
        (&*drive.who, drive.state, drive.at, drive.hidden, &*drive.programs),
        ("Claude", State::Working, 0, false, &[1][..])
    );
}

// --- tabs -------------------------------------------------------------------------------------

/// A page that is open in a tab behind another one.
fn tabs() -> Stage {
    let stage = Stage::new();
    {
        let mut desktop = stage.fake.windows();
        (desktop.pane(2).app, desktop.pane(2).title) = ("chrome".into(), "Mail".into());
    }
    let names = ["Mail", "My bank", "Fox and hens - Memory usage - 18 MB"].map(String::from);
    stage.fake.said().tabs = vec![(2, names.into())];
    *locked(&stage.fake.chooses) = Some(Box::new(|desktop, _| {
        paint(desktop);
        "turned"
    }));
    stage
}

fn paint(desktop: &mut Desktop) {
    let chat = desktop.pane(2);
    (chat.title, chat.shade) = ("Fox and hens - Memory usage - 18 MB".into(), 90);
    chat.controls = vec![("Reply".into(), (200, 120)), ("Play".into(), (120, 200))];
}

#[test]
fn it_turns_to_the_tab() {
    let stage = tabs();
    let said = stage.act(json!([{"do": "focus", "target": "fox and hens"}]));
    assert_eq!(stage.fake.did(), [Did::Choose(2, "fox and hens".into())]);
    has!(&said, "“Fox and hens");
    assert_eq!(stage.session.window(), Window(2));
}

#[test]
fn it_waits_until_the_tab_is_painted() {
    // The title says at once that the tab is there, while the window still shows the one before.
    let stage = tabs();
    let desktop = stage.fake.desktop.clone();
    *locked(&stage.fake.chooses) = Some(Box::new(move |now, _| {
        now.pane(2).title = "Fox and hens - Memory usage - 18 MB".into();
        let desktop = desktop.clone();
        thread::spawn(move || {
            sleep(60);
            paint(&mut locked(&desktop));
        });
        "turned"
    }));
    let said = stage.act(json!([{"do": "focus", "target": "fox and hens"}, {"do": "wait_for", "text": "Reply"}]));
    has!(&said, "“Play”");
    has!(&said, "of “Fox and hens");
}

#[test]
fn a_tab_that_shows_already_is_not_waited_for() {
    let stage = tabs();
    stage.fake.hurry.store(1, SeqCst);
    *locked(&stage.fake.chooses) = Some(Box::new(|_, _| "there"));
    has!(ends(&begin(&stage, "act", json!({"steps": [{"do": "focus", "target": "my bank"}]}))), "1. Done");
}

#[test]
fn a_tab_that_does_not_react_is_said() {
    let stage = tabs();
    *locked(&stage.fake.chooses) = Some(Box::new(|_, _| ""));
    has!(stage.act(json!([{"do": "focus", "target": "fox"}])), "“fox” does not react to that. Click it");
}

#[test]
fn the_other_tabs_stay_private() {
    let stage = tabs();
    let said = stage.act(json!([{"do": "focus", "target": "chess"}]));
    has!(&said, "No window matches “chess”");
    has!(&said, "“Mail”"); // that one can be seen
    lacks!(&said, "bank");
    assert_eq!(stage.fake.did(), []);
}

#[test]
fn opening_something_that_is_open_turns_to_it() {
    // As in "open my game", which is no app at all.
    let stage = tabs();
    let said = stage.act(json!([{"do": "open", "target": "Fox and hens"}]));
    has!(&said, "1. Done: Open Fox and hens (it was open already)");
    assert_eq!(stage.session.window(), Window(2));
}

#[test]
fn another_way_is_suggested() {
    let said = tabs().act(json!([{"do": "open", "target": "paintbrush"}]));
    has!(&said, "was not found on this computer. Another app may do the same, and so may a website");
}

// --- beside the person ------------------------------------------------------------------------

/// The person puts a window of theirs over everything.
fn cover(stage: &Stage) {
    stage.fake.said().last_used = (9, 0.0);
    stage.fake.windows().open(letter());
}

fn letter() -> Pane {
    Pane { shade: 200, ..Pane::new(9, "Letter", area(0, 0, WIDTH, HEIGHT), 5).with(&[("Save", 130, 78)]) }
}

#[test]
fn a_plan_made_before_the_person_covered_it_still_works() {
    let stage = Stage::new();
    let text = stage.say("look", json!({}));
    has!(&text, "the whole screen");
    has!(&text, "“Chat” (chat)");
    cover(&stage);
    stage.fake.said().commands.clear();
    let text = stage.act(json!([{"do": "click", "x": 130, "y": 78}, {"do": "click", "x": 150, "y": 108}]));
    assert_eq!(stage.fake.clicked(), [(1, 30, 18), (1, 50, 48)], "never into the person's window");
    has!(&text, "“Form”, the window you work in");
    assert_eq!(stage.session.own().view.as_ref().unwrap().shot.width(), 300, "and that is all it sees");
    assert!(!stage.fake.said().commands.iter().any(|command| matches!(command, Command::Act { .. })));
}

#[test]
fn names_mean_the_window_it_works_in() {
    let stage = Stage::new();
    stage.act(json!([{"do": "click", "target": "Name"}]));
    cover(&stage);
    stage.act(json!([{"do": "click", "target": "Save"}]));
    assert_eq!(stage.fake.clicked(), [(1, 50, 48), (1, 30, 18)]);
}

#[test]
fn a_number_from_the_whole_screen_means_the_window_it_was_in() {
    let stage = Stage::new();
    stage.say("look", json!({}));
    let view = stage.session.own().view.clone().unwrap();
    let number = view.items.iter().position(|i| i.text == "Save").unwrap() + 1;
    cover(&stage);
    stage.act(json!([{"do": "click", "target": format!("#{number}")}]));
    assert_eq!(stage.fake.clicked(), [(1, 30, 18)]);
}

#[test]
fn a_closer_look_keeps_the_numbers() {
    let stage = Stage::new();
    stage.say("look", json!({"window": "form"}));
    let before = stage.session.own().view.clone().unwrap();
    stage.fake.windows().pane(1).controls.insert(0, ("Delete".into(), (30, 18)));
    let answer = stage.call("look", json!({"area": [0, 0, 100, 60]})).unwrap();
    assert_eq!([&answer[0]["type"], &answer[1]["type"]], ["text", "image"]);
    assert!(Arc::ptr_eq(stage.session.own().view.as_ref().unwrap(), &before));
}

#[test]
fn it_can_start_in_a_window_behind_others() {
    let stage = Stage::new();
    cover(&stage);
    let text = stage.say("look", json!({"window": "chat"}));
    has!(&text, "“Chat”, the window you work in");
    lacks!(&text, "Letter");
    assert_eq!(stage.fake.windows().front, 9, "the person's window stays in front");
    has!(stage.say("look", json!({"window": "screen"})), "the whole screen");
}

#[test]
fn a_window_with_exactly_that_name_wins() {
    let stage = Stage::new();
    stage.fake.windows().pane(1).title = "Notes about my chat".into();
    has!(stage.say("look", json!({"window": "chat"})), "of “Chat”");
}

#[test]
fn a_page_that_the_person_covers_goes_on() {
    // A browser stops a page that nobody can see, so a line of it stays in sight.
    let stage = Stage::new();
    stage.fake.windows().pane(1).kind = "Chrome_WidgetWin_1".into();
    let home = stage.fake.windows().pane(1).area;
    stage.say("look", json!({"window": "form"}));
    assert!(!stage.fake.drives().last().unwrap().hidden);
    cover(&stage);
    has!(stage.act(json!([{"do": "click", "target": "Save"}])), "1. Done");
    let there = stage.fake.windows().pane(1).area;
    assert_eq!(there.right, 2, "in the left corner of the screen");
    assert_eq!(stage.fake.did(), [Did::Click(1, (there.left + 30, there.top + 18), "left".into(), 1)]);
    assert!(stage.fake.drives().last().unwrap().hidden, "so the bar offers to show it");

    stage.desk.on_event(&Event::DriveShow);
    soon(|| stage.fake.windows().front == 1);
    assert_eq!(stage.fake.windows().pane(1).area, home);

    stage.fake.windows().raise(9); // they go on with their letter
    stage.say("act", json!({"steps": [{"do": "click", "target": "Save"}], "finished": true}));
    assert_eq!(stage.fake.windows().pane(1).area, home, "it is back as soon as the AI has finished");
    let order: Vec<_> = stage.fake.windows().panes.iter().map(|pane| pane.id).collect();
    assert_eq!(order[..2], [9, 1]);
}

#[test]
fn nothing_happens_on_a_locked_computer() {
    let stage = Stage::new();
    stage.fake.windows().notices = 1;
    has!(stage.act(json!([{"do": "click", "target": "Save"}])), "is locked");
    assert_eq!(stage.fake.did(), []);
}

#[test]
fn a_question_waits_for_the_end_of_a_game() {
    let mut stage = Stage::with(false, |limits| limits.answer = 0.05);
    stage.session = Session::new("Claude", HashSet::new());
    stage.fake.windows().open(Pane::new(7, "Game", area(0, 0, WIDTH, HEIGHT), 7));
    stage.fake.windows().notices = 2;
    has!(stage.say("look", json!({})), "keeps its question until they are done");
    stage.session = Session::new("Game's own AI", [7].into());
    has!(stage.say("look", json!({})), "has not answered the question");
}

#[test]
fn a_window_it_does_not_find_names_the_others() {
    has!(Stage::new().say("look", json!({"window": "Excel"})), "“Form”, “Chat”");
}

#[test]
fn it_follows_into_its_own_dialog_and_back() {
    let stage = Stage::new();
    stage.when(|desktop, did| match did {
        Did::Click(1, ..) => {
            desktop.pane(1).enabled = false;
            desktop
                .open(Pane { owner: 1, ..Pane::new(3, "Sure?", area(150, 100, 300, 180), 1).with(&[("Yes", 40, 40)]) });
        }
        _ => {
            desktop.pane(1).enabled = true;
            desktop.close(3);
        }
    });
    has!(stage.act(json!([{"do": "click", "target": "Save"}])), "“Sure?”, the window you work in");
    has!(stage.act(json!([{"do": "click", "target": "Yes"}])), "“Form”, the window you work in");
}

#[test]
fn a_window_that_the_person_opens_is_not_followed() {
    let stage = Stage::new();
    stage.act(json!([{"do": "click", "target": "Name"}]));
    let fake = stage.fake.clone();
    stage.when(move |desktop, _| {
        fake.said().last_used = (9, 0.0);
        desktop.open(letter());
    });
    has!(stage.act(json!([{"do": "click", "target": "Save"}])), "“Form”, the window");
}

#[test]
fn a_window_that_a_click_opens_is_followed() {
    let stage = Stage::new();
    stage.when(|desktop, _| desktop.open(Pane::new(8, "Page", area(0, 0, 640, 340), 7)));
    has!(stage.act(json!([{"do": "click", "target": "Save"}])), "“Page”, the window you work in");
}

#[test]
fn a_window_that_a_click_brings_forward_is_followed() {
    // Such as a link that opens in a browser that was there already.
    let stage = Stage::new();
    stage.when(|desktop, _| desktop.raise(2));
    has!(stage.act(json!([{"do": "click", "target": "Save"}])), "“Chat”, the window you work in");
}

#[test]
fn a_window_that_only_comes_forward_as_another_one_goes_is_not_followed() {
    // Windows brings the next one to the front when one closes or is minimized.
    fn closes(desktop: &mut Desktop) {
        desktop.close(9);
        desktop.raise(2);
    }
    fn closes_behind(desktop: &mut Desktop) {
        desktop.panes.retain(|pane| pane.id != 9); // late, when the form is in front already
        desktop.raise(2);
    }
    fn shrinks(desktop: &mut Desktop) {
        desktop.pane(9).minimized = true;
        desktop.raise(2);
    }
    for (name, happens, in_front) in
        [("closes", closes as fn(&mut Desktop), 9), ("closes_behind", closes_behind, 1), ("shrinks", shrinks, 9)]
    {
        let stage = Stage::new();
        stage.fake.windows().open(Pane::new(9, "Settings", area(0, 0, 640, 340), 9));
        stage.say("look", json!({"window": "form"}));
        stage.fake.windows().raise(in_front);
        stage.when(move |desktop, _| happens(desktop));
        let text = stage.act(json!([{"do": "click", "x": 30, "y": 18}]));
        assert!(text.contains("“Form”, the window you work in"), "{name}: {text}");
    }
}

#[test]
fn what_opens_is_not_mixed_up_with_what_comes_forward_as_another_one_goes() {
    let stage = Stage::new();
    stage.fake.windows().open(Pane::new(9, "Settings", area(0, 0, 640, 340), 9));
    stage.say("look", json!({"window": "form"}));
    let desktop = stage.fake.desktop.clone();
    *locked(&stage.fake.opens) = Some(Box::new(move |now, _| {
        now.close(9);
        now.raise(2);
        let desktop = desktop.clone();
        thread::spawn(move || {
            sleep(40);
            locked(&desktop).open(Pane::new(7, "Notes", area(50, 50, 350, 250), 7));
        });
        Opened { ok: true, ..Opened::default() }
    }));
    has!(stage.act(json!([{"do": "open", "target": "notes"}])), "“Notes”, the window you work in");
}

#[test]
fn keys_never_go_where_the_person_has_been_since() {
    let stage = Stage::new();
    stage.say("look", json!({"window": "form"}));
    stage.fake.said().since_used = 0.0;
    has!(stage.act(json!([{"do": "type", "text": "hello"}])), "The person has used that window");
    assert_eq!(stage.fake.did(), []);
    stage.fake.said().since_used = 999.0;
    stage.act(json!([{"do": "type", "text": "hello"}, {"do": "press", "keys": "tab", "times": 2}]));
    let tab = Did::Press(1, vec!["tab".into()]);
    assert_eq!(stage.fake.did(), [Did::Write(1, "hello".into()), tab.clone(), tab]);
}

#[test]
fn keys_stop_when_the_person_comes_in_between() {
    let press = json!({"do": "press", "keys": "a"});
    let (hold, again) =
        (json!({"do": "press", "keys": "a", "seconds": 1}), json!({"do": "press", "keys": "a", "times": 3}));
    for (step, done) in [(json!({"do": "type", "text": "hello"}), 0), (press, 0), (hold, 0), (again, 1)] {
        let stage = Stage::new();
        stage.say("look", json!({"window": "form"}));
        let fake = Arc::downgrade(&stage.fake);
        let used = move || fake.upgrade().unwrap().said().since_used = 0.0;
        match done {
            0 => *locked(&stage.fake.blinks) = Some(Box::new(move |_| used())), // while it waits for them to finish
            _ => stage.when(move |_, _| used()),                                // or after the first one
        }
        has!(stage.act(json!([step])), "The person has used that window since you last saw it. Look again first.");
        assert_eq!(stage.fake.did().len(), done, "{step}");
    }
}

#[test]
fn no_key_goes_anywhere_before_something_was_seen() {
    // It was once told that the person had used the window, looked again, and went around in circles.
    let stage = Stage::new();
    for step in [json!({"do": "press", "keys": "tab"}), json!({"do": "type", "text": "hello"})] {
        stage.session.own().sure = 0.0; // the answer to a refused step shows it the window
        has!(stage.act(json!([step])), "You have not seen any window yet. Look first.");
    }
    stage.fake.windows().panes.clear();
    stage.fake.windows().front = 0;
    has!(stage.act(json!([{"do": "press", "keys": "tab"}])), "There is no window that could get it. Use open");
    assert_eq!(stage.fake.did(), []);
}

#[test]
fn the_start_menu_is_not_a_way_to_start_apps() {
    let stage = Stage::new();
    stage.fake.windows().pane(1).kind = "Windows.UI.Core.CoreWindow".into(); // opened with the mouse
    stage.say("look", json!({}));
    for step in [json!({"do": "type", "text": "paint"}), json!({"do": "press", "keys": "down"})] {
        has!(stage.act(json!([step])), "does not type into the Start menu. To start an app, use open");
    }
    assert_eq!(stage.fake.did(), []);
    let front = std::mem::replace(&mut stage.fake.windows().front, 1);
    has!(stage.act(json!([{"do": "press", "keys": "esc"}])), "1. Done");
    assert_eq!(stage.fake.did(), [Did::Press(1, vec!["escape".into()])], "but it can close it");
    stage.fake.windows().front = front;
    stage.fake.said().did.clear();
    stage.fake.windows().pane(1).kind = "App".into();
    stage.say("look", json!({"window": "form"}));
    for keys in ["win", "win+s", "win+q", "ctrl+esc", "Ctrl + Escape", "windows"] {
        let text = stage.act(json!([{"do": "press", "keys": keys}, {"do": "type", "text": "paint"}]));
        has!(&text, "does not use that shortcut. To start an app, use open with its name.");
    }
    assert_eq!(stage.fake.did(), []);
}

#[test]
fn keys_do_not_go_to_a_window_that_came_in_front_since() {
    let stage = Stage::new();
    stage.say("look", json!({}));
    cover(&stage);
    has!(stage.act(json!([{"do": "press", "keys": "ctrl+s"}])), "Say which window");
    assert_eq!(stage.fake.did(), []);
}

#[test]
fn the_ai_learns_when_a_box_was_ticked_without_a_click() {
    let stage = Stage::new();
    *locked(&stage.fake.happens) = Some(Box::new(|_, _| Ok(Way::Changed)));
    has!(stage.act(json!([{"do": "click", "target": "Name"}])), "1. Done: Click “Name” (changed without a click");
}

#[test]
fn after_waiting_for_the_person_the_place_is_found_again() {
    let (stage, mut late) = (Stage::new(), true);
    *locked(&stage.fake.happens) = Some(Box::new(move |desktop, _| {
        if std::mem::take(&mut late) {
            desktop.pane(1).controls[0].1 = (200, 150); // meanwhile it has moved
            return Err(No::Late("busy".into()));
        }
        Ok(Way::Message)
    }));
    has!(stage.act(json!([{"do": "click", "target": "Save"}])), "1. Done");
    assert_eq!(stage.fake.clicked().last(), Some(&(1, 200, 150)));
}

#[test]
fn a_window_that_was_dragged_away_is_clicked_where_it_is_now() {
    let stage = Stage::new();
    stage.say("look", json!({"window": "form"}));
    stage.fake.windows().pane(1).area = area(220, 100, 520, 300);
    stage.act(json!([{"do": "click", "x": 30, "y": 18}]));
    assert_eq!(stage.fake.did(), [Did::Click(1, (250, 118), "left".into(), 1)]);
}

#[test]
fn what_was_done_is_told_even_when_the_window_is_gone() {
    let stage = Stage::new();
    stage.when(|desktop, _| desktop.pane(1).minimized = true);
    let said = stage.act(json!([{"do": "click", "target": "Save"}]));
    has!(&said, "1. Done: Click “Save”\n");
    has!(&said, "is minimized. Use focus");
}

#[test]
fn a_window_that_went_away_is_explained() {
    let stage = Stage::new();
    stage.say("look", json!({"window": "form"}));
    stage.fake.windows().pane(1).minimized = true;
    has!(stage.say("look", json!({})), "is minimized. Use focus");
    stage.fake.windows().close(1);
    has!(stage.act(json!([{"do": "click", "x": 30, "y": 18}])), "That window was closed");
}

#[test]
fn terminals_are_off_limits() {
    let stage = Stage::new();
    let shell = Pane::new(6, "Shell", area(0, 0, 300, 200), 6).with(&[("Go", 40, 40)]);
    stage.fake.windows().open(Pane { kind: "ConsoleWindowClass".into(), ..shell });
    for step in [
        json!({"do": "click", "x": 40, "y": 40}),
        json!({"do": "type", "text": "x"}),
        json!({"do": "press", "keys": "enter"}),
    ] {
        stage.say("look", json!({"window": "screen"}));
        has!(stage.act(json!([step])), "does not use terminals");
    }
    has!(stage.act(json!([{"do": "focus", "target": "Shell"}])), "does not use terminals");
    assert_eq!(stage.fake.did(), []);
}

#[test]
fn what_it_opens_does_not_stay_in_front_of_busy_people() {
    let stage = Stage::new();
    opens(&stage, Pane::new(7, "Notes", area(50, 50, 350, 250), 7));
    stage.fake.windows().raise(2);
    stage.fake.said().busy_elsewhere = true;
    has!(stage.act(json!([{"do": "open", "target": "notes"}])), "“Notes”, the window you work in");
    assert_eq!(stage.fake.windows().front, 2);
}

#[test]
fn what_it_opens_is_shown_to_people_who_wait_for_it() {
    let stage = Stage::new();
    opens(&stage, Pane::new(7, "Notes", area(50, 50, 350, 250), 7));
    stage.act(json!([{"do": "open", "target": "notes"}]));
    assert_eq!(stage.fake.windows().front, 7);
    stage.act(json!([{"do": "focus", "target": "chat"}]));
    assert_eq!((stage.fake.windows().front, stage.session.window()), (2, Window(2)));
}

#[test]
fn notes_are_only_drawn_on_what_can_be_seen() {
    let stage = Stage::new();
    stage.say("look", json!({"window": "form"}));
    let notes = json!({"notes": [{"target": "Save", "say": "Here"}]});
    assert_eq!(stage.say("show", notes.clone()), "The person can see your notes now.");
    let map = format!("{} bytes", 96 * 54);
    assert!(stage.fake.said().commands.contains(&Command::Density { map }), "the notes know where words are");
    let mark = &stage.drawn()[0];
    assert!(
        (mark.x - 1000.0 * 130.0 / 640.0).abs() < 1e-9 && (mark.y - 1000.0 * 78.0 / 360.0).abs() < 1e-9,
        "{mark:?}"
    );
    assert_eq!((&*mark.shape, &*mark.text, mark.w), ("circle", "Here", 1000.0 * 50.0 / 640.0));
    cover(&stage);
    has!(stage.say("show", notes), "behind another window");
    assert_eq!(stage.say("show", json!({})), "Cleared.");
}

// --- who has a turn ---------------------------------------------------------------------------

#[test]
fn one_ai_at_a_time() {
    let stage = Stage::with(false, |limits| limits.turn = 0.1);
    stage.fake.hurry.store(1, SeqCst);
    let call = begin(&stage, "act", json!({"steps": [{"do": "wait", "seconds": 1.5}]}));
    shows(&stage, State::Working);
    let other = Session::new("Cursor", HashSet::new());
    other.allow();
    let Err(Halt(said)) = stage.desk.call(&other, "look", &json!({})) else { panic!("it did not wait") };
    assert_eq!(said, "Claude is using the computer. Try again when it is done.");
    has!(ends(&call), "1. Done");
    assert!(stage.desk.call(&other, "look", &json!({})).is_ok());
    let turn = stage.desk.turn("Gemini").unwrap();
    has!(stage.say("look", json!({})), "Gemini is using the computer.");
    drop(turn);
    has!(stage.say("look", json!({})), "Screenshot");
    has!(stage.say("dance", json!({})), "LightTravel has no tool called dance.");
}

#[test]
fn turns_come_in_the_order_in_which_they_were_asked_for() {
    let stage = Stage::with(false, |limits| limits.turn = 5.0);
    let turn = stage.desk.turn("LightTravel").unwrap();
    let (tell, told) = mpsc::channel();
    for n in 0..5 {
        let (desk, tell) = (stage.desk.clone(), tell.clone());
        thread::spawn(move || {
            let _turn = desk.turn("an AI").unwrap();
            tell.send(n).unwrap();
        });
        soon(|| stage.desk.waiting() == n + 1);
    }
    drop(turn);
    let order: Vec<_> = (0..5).map(|_| told.recv_timeout(Duration::from_secs(5)).unwrap()).collect();
    assert_eq!(order, [0, 1, 2, 3, 4]);
}

#[test]
fn a_call_that_is_taken_back_does_nothing_more() {
    let stage = slowly();
    let (desk, session, ticket) = (stage.desk.clone(), stage.session.clone(), Arc::new(Ticket::default()));
    let (steps, (tell, told)) = (serde_json::from_str(LONG).unwrap(), mpsc::channel());
    let its = ticket.clone();
    thread::spawn(move || tell.send(desk.call_with(&session, "act", &steps, &its)));
    shows(&stage, State::Working);
    stage.desk.cancel(&stage.session, &ticket);
    has!(ends(&told), "The app cancelled this.");
    assert_eq!(stage.fake.did(), []);
    // That also holds when it is taken back before it has begun.
    let ticket = Ticket::default();
    stage.desk.cancel(&stage.session, &ticket);
    let done =
        stage.desk.call_with(&stage.session, "act", &json!({"steps": [{"do": "click", "target": "Save"}]}), &ticket);
    has!(done.unwrap_err().0, "The app cancelled this.");
    assert_eq!(stage.fake.did(), []);
    // One that still waits for its turn never gets it.
    let turn = stage.desk.turn("Gemini").unwrap();
    let (desk, session, ticket, (tell, told)) =
        (stage.desk.clone(), stage.session.clone(), Arc::new(Ticket::default()), mpsc::channel());
    let its = ticket.clone();
    let click = json!({"steps": [{"do": "click", "target": "Save"}]});
    thread::spawn(move || tell.send(desk.call_with(&session, "act", &click, &its)));
    soon(|| stage.desk.waiting() == 1);
    stage.desk.cancel(&stage.session, &ticket);
    assert!(told.recv_timeout(Duration::from_secs(2)).unwrap().is_err());
    drop(turn);
    sleep(30);
    assert_eq!(stage.fake.did(), []);
}

#[test]
fn an_app_that_leaves_takes_its_ai_with_it() {
    let stage = slowly();
    let call = in_a_long_step(&stage);
    stage.desk.leave(&stage.session);
    has!(ends(&call), "The app disconnected.");
    assert_eq!((stage.fake.did(), stage.desk.is_at_work()), (vec![], false));
    has!(stage.act(json!([{"do": "click", "target": "Save"}])), "The app disconnected."); // also when it comes late
    assert_eq!(stage.fake.did(), []);
    let other = Session::new("Cursor", HashSet::new());
    other.allow();
    assert!(stage.desk.call(&other, "look", &json!({})).is_ok(), "nobody else has to care");
}

#[test]
fn a_paused_app_that_leaves_blocks_nobody() {
    let stage = Stage::new();
    stage.session.set_paused();
    let call = begin(&stage, "look", json!({}));
    shows(&stage, State::Paused);
    stage.desk.leave(&stage.session);
    has!(ends(&call), "The app disconnected.");
}

#[test]
fn without_a_bar_nothing_happens() {
    let stage = slowly();
    let call = in_a_long_step(&stage);
    stage.fake.lose_the_bar(); // without a word
    has!(ends(&call), "The person closed LightTravel. Stop, and ask them before you do anything else.");
    has!(stage.act(json!([{"do": "click", "target": "Save"}])), "The person closed LightTravel.");
    has!(stage.say("look", json!({})), "The person closed LightTravel.");
    assert_eq!(stage.fake.did(), []);
}

#[test]
fn whatever_ends_a_call_does_so_within_milliseconds() {
    let stage = slowly();
    let ways: [(&str, fn(&Stage)); 4] = [
        ("Escape", |stage| stage.desk.escaped()),
        ("Stop", |stage| stage.desk.on_event(&Event::DriveStop)),
        ("the app", |stage| stage.desk.cancel(&stage.session, &Ticket::default())),
        ("no bar", |stage| stage.fake.lose_the_bar()),
    ];
    for (name, way) in ways {
        let took = |_| {
            stage.fake.gone.store(false, SeqCst);
            stage.desk.on_event(&Event::DriveResume);
            stage.session.allow();
            let call = in_a_long_step(&stage);
            sleep(3);
            let begun = Instant::now();
            way(&stage);
            ends(&call);
            begun.elapsed()
        };
        let best = (0..5).map(took).min().unwrap(); // the others may be the fault of a busy computer
        println!("{name}: {best:?}");
        assert!(best < Duration::from_millis(50), "{name}: {best:?}");
    }
}

#[test]
fn what_cannot_be_written_down_is_not_done() {
    let (stage, did) = programs();
    stage.answer(&[Answer::Always; 2]);
    stage.say("look", json!({"window": "form"}));
    stage.desk.audit.lose();
    for (tool, args) in [
        ("act", json!({"steps": [{"do": "click", "target": "Save"}]})),
        ("react", json!({"when": {"color": "#969696"}})),
        ("react", json!({"program": "press('a')"})),
    ] {
        has!(stage.say(tool, args), "LightTravel hit a problem (OperationalError).");
    }
    assert_eq!((stage.fake.did().len(), did.load(SeqCst)), (0, 0));
}

#[test]
fn a_pause_is_not_painted_over_by_the_work_that_it_ends() {
    let stage = Stage::new();
    let desk = stage.desk.clone();
    stage.when(move |_, _| {
        let its = desk.clone();
        thread::spawn(move || its.escaped()); // while the hands are busy
        soon(|| desk.is_stopped());
    });
    let click = json!({"do": "click", "target": "Save"});
    has!(stage.act(json!([click, click])), "paused you");
    assert_eq!(stage.fake.did().len(), 1);
    let last = || stage.fake.drives().last().unwrap().state;
    soon(|| last() == State::Paused);
    sleep(20);
    assert_eq!(last(), State::Paused, "or there would be no button to go on");
}

#[test]
fn escape_belongs_to_the_assistant_while_no_ai_app_works() {
    let stage = Stage::with(false, |limits| limits.quiet = 0.05);
    let heard = Arc::new(AtomicUsize::new(0));
    let count = heard.clone();
    stage.desk.on_escape(Box::new(move || _ = count.fetch_add(1, SeqCst)));
    stage.desk.escaped();
    assert_eq!(heard.load(SeqCst), 1);
    stage.say("look", json!({}));
    assert!(stage.desk.is_at_work());
    soon(|| !stage.desk.is_at_work()); // it has been quiet for a while
    assert_eq!(*stage.fake.drives().last().unwrap(), Default::default(), "the bar folds away");
    stage.desk.escaped();
    assert_eq!((heard.load(SeqCst), stage.session.is_paused()), (2, false));
}

#[test]
fn everybody_waits_as_long_as_measured() {
    let limits = [LIMITS.turn, LIMITS.plan, LIMITS.answer, LIMITS.quiet, LIMITS.open, LIMITS.soon, LIMITS.tab];
    assert_eq!(limits, [3.0, 48.0, 40.0, 25.0, 6.0, 5.0, 5.0]);
    assert_eq!(FORM.len(), 3);
}

#[test]
fn a_reason_tells_no_names() {
    let no = |text: &str| reason(&Refusal::Halt(text.into()));
    assert_eq!(no("That spot has changed."), "That spot has changed.");
    assert_eq!(no("“Pay Ana” is not in “My bank”. Look again."), "“…” is not in “…”. Look again.");
    assert_eq!(no("It opened “a\nb"), "It opened “…”");
}
