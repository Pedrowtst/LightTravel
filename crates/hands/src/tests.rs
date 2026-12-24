// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The hands on a made-up computer: nothing here moves a real mouse or presses a real key.
//! Version 0.5 (commit c815b32) wrote all that is in tests/expected.

use std::sync::Arc;

use lighttravel_windows::fake::{BEGAN, Look, Pane};
use lighttravel_windows::{Area, Desktop, Window};
use serde_json::{Value, json};

use crate::fake::*;
use crate::hands::Hands;
use crate::messages::{ACTIVATE, CHAR, LEFT};
use crate::{No, Step, Way, way_along};

// --- recorded stories --------------------------------------------------------------------------

fn number(value: &Value) -> i32 {
    value.as_i64().unwrap() as i32
}

fn numbers(value: &Value) -> Vec<i32> {
    value.as_array().unwrap().iter().map(number).collect()
}

fn texts(value: &Value) -> Vec<String> {
    value.as_array().unwrap().iter().map(|text| text.as_str().unwrap().to_owned()).collect()
}

/// A made-up computer as it is at the beginning of a story, with all that happens there by itself.
fn computer(story: &Value) -> Arc<Fake> {
    let windows = story["windows"].as_array().unwrap().iter().map(|w| {
        let area = numbers(&w["area"]);
        let text = |key: &str| name(w[key].as_str().unwrap_or(""));
        Pane {
            program: number(&w["program"]) as u32,
            owner: w["owner"].as_i64().unwrap_or(0) as isize,
            look: if text("look") == "menu" { Look::Menu } else { Look::Window },
            kind: text("kind"),
            inside: text("inside"),
            ..Pane::new(number(&w["id"]) as isize, text("title"), (area[0], area[1], area[2], area[3]))
        }
    });
    let fake = Fake::new(windows);
    fake.made.with(|desk| {
        desk.front = number(&story["front"]) as isize;
        desk.notices = number(&story["notices"]);
    });
    let when = |time: &Value| time.as_f64().unwrap();
    fake.with(|state| {
        let keyboard = story["keyboard"].as_object().unwrap();
        state.keyboard = keyboard.iter().map(|(p, w)| (p.parse().unwrap(), number(w) as isize)).collect();
        state.held = numbers(&story["held"]).into_iter().map(|key| key as u16).collect();
        let used = story["used"].as_array().unwrap().iter();
        state.used = used.map(|u| (number(&u[0]) as isize, BEGAN + when(&u[1]))).collect();
        state.typed = BEGAN + when(&story["typed"]);
        state.press = story["press"].as_str().map(str::to_owned);
        state.ticks = story["ticks"].as_str().map(str::to_owned);
        state.fills = story["fills"].as_bool();
    });
    for event in story["meanwhile"].as_array().unwrap().clone() {
        fake.later(when(&event[0]), move |fake| {
            let some: Vec<i32> =
                event.as_array().unwrap()[2..].iter().filter_map(|n| n.as_i64()).map(|n| n as i32).collect();
            let now = fake.made.now();
            match event[1].as_str().unwrap() {
                "holds" => fake.with(|state| state.held = some.iter().map(|key| *key as u16).collect()),
                "uses" => fake.uses(some[0] as isize),
                "types" => {
                    fake.with(|state| state.typed = now);
                    fake.uses(fake.made.front());
                }
                "points" => fake.with(|state| state.pointer = (some[0], some[1])),
                "raises" => fake.made.raise(some[0] as isize),
                "stops" => fake.stops(),
                "moves" => fake.made.change(some[0] as isize, |pane| {
                    pane.area = Area::new(some[1], some[2], some[3], some[4]);
                }),
                "closes" => fake.made.shut(some[0] as isize),
                "carries" => fake.with(|state| state.carrier = some[0] as isize),
                "is_busy" => fake.with(|state| state.busy = (now, now + event[2].as_f64().unwrap())),
                other => panic!("nobody knows what {other} is"),
            }
        });
    }
    fake
}

fn hands_on(fake: &Arc<Fake>) -> Hands {
    let its = fake.clone();
    Hands::on(fake.clone(), fake.clone(), fake.clone(), Box::new(move || its.with(|state| state.stopped)))
}

fn said(way: Result<Way, No>) -> Value {
    match way {
        Ok(way) => json!(format!("{way:?}").to_lowercase()),
        Err(No::Late(text)) => json!({ "late": text }),
        Err(No::Unreachable(text)) => json!({ "no": text }),
    }
}

/// Carries out one line of a story, and writes the answer as it is written there.
fn carry_out(hands: &Hands, fake: &Fake, order: &Value) -> Option<Value> {
    let is = |i: usize| number(&order[i]);
    let window = Window(order[1].as_i64().unwrap_or(0) as isize);
    let nothing = |done: Result<(), No>| done.map_or_else(|no| said(Err(no)), |()| Value::Null);
    let mut seen = vec![];
    let answer = match order[0].as_str().unwrap() {
        "wait" => {
            fake.made.sleep(order[1].as_f64().unwrap());
            return None;
        }
        "click" => said(hands.click(window, is(2), is(3), order[4].as_str().unwrap(), is(5) as u32)),
        "write" => said(hands.write(window, order[2].as_str().unwrap())),
        "press" => said(hands.press(window, &texts(&order[2]))),
        "tap" => said(hands.tap(window, &texts(&order[2]))),
        "hold" => nothing(hands.hold(window, &texts(&order[2]))),
        "hold_for" => nothing(hands.hold_for(window, &texts(&order[2]), order[3].as_f64().unwrap())),
        "hold_button" => said(hands.hold_button(window, is(2), is(3), order[4].as_f64().unwrap())),
        "go" => said(hands.go(window, is(2), is(3))),
        "draw" => {
            let steps = order[2].as_array().unwrap().iter();
            let way: Vec<Step> = steps.map(|s| (number(&s[0]), number(&s[1]), s[2].as_f64().unwrap())).collect();
            said(hands.draw(window, &way, &mut |x, y| seen.push([x, y])))
        }
        "scroll" => said(hands.scroll(window, is(2), is(3), order[4].as_str().unwrap(), is(5))),
        "drag" => said(hands.drag(window, (is(2), is(3)), Window(is(4) as isize), (is(5), is(6)))),
        "wait_turn" => nothing(hands.wait_turn(window)),
        "is_their_turn" => json!(hands.is_their_turn(window)),
        "must_wait" => json!(hands.must_wait()),
        "busy_elsewhere" => json!(hands.busy_elsewhere(window)),
        other => panic!("nobody can {other}"),
    };
    let when = fake.milliseconds();
    Some(if seen.is_empty() { json!([when, answer]) } else { json!([when, answer, seen]) })
}

/// Equal, when a number may differ by what is lost in counting.
fn alike(one: &Value, two: &Value) -> bool {
    match (one, two) {
        (Value::Array(one), Value::Array(two)) => {
            one.len() == two.len() && one.iter().zip(two).all(|(a, b)| alike(a, b))
        }
        (Value::Number(one), Value::Number(two)) => (one.as_f64().unwrap() - two.as_f64().unwrap()).abs() < 0.01,
        _ => one == two,
    }
}

fn stories() -> Vec<Value> {
    serde_json::from_str(include_str!("../tests/expected/stories.json")).unwrap()
}

/// What the hands have answered, and all that was sent.
fn play(story: &Value, fake: &Arc<Fake>) -> (Vec<Value>, Vec<Value>) {
    let hands = hands_on(fake);
    hands.set_home(numbers(&story["home"]).into_iter().map(|program| program as u32).collect());
    let orders = story["do"].as_array().unwrap();
    let said = orders.iter().filter_map(|order| carry_out(&hands, fake, order)).collect();
    drop(hands); // which also waits until the last key is up
    (said, fake.with(|state| state.log.clone()))
}

#[test]
fn every_story_goes_as_recorded() {
    let stories = stories();
    let mut different = vec![];
    for story in &stories {
        let (said, mut log) = play(story, &computer(story));
        log.retain(|line| line[2] != "stops");
        for (what, ours, theirs) in [("said", json!(said), &story["said"]), ("sent", json!(log), &story["log"])] {
            let (ours, theirs) = (ours.as_array().unwrap(), theirs.as_array().unwrap());
            let same = ours.iter().zip(theirs).take_while(|(a, b)| alike(a, b)).count();
            if same < ours.len().max(theirs.len()) {
                let line = |all: &Vec<Value>| all.get(same).map_or("nothing".into(), |line| line.to_string());
                let name = story["name"].as_str().unwrap();
                different.push(format!(
                    "{name}, {what} {same}:\n    {}\n    and not\n    {}",
                    line(ours),
                    line(theirs)
                ));
            }
        }
    }
    assert!(different.is_empty(), "{} of {}\n{}", different.len(), stories.len(), different.join("\n"));
}

// --- whatever fails ----------------------------------------------------------------------------

/// Goes through all that was sent, and tells of each key and each button that goes down (true) or comes up.
fn ups_and_downs(line: &Value) -> Vec<(String, bool)> {
    let is = |i: usize| line[i].as_u64().unwrap_or(0);
    match line[2].as_str().unwrap() {
        "post" => {
            match is(4) {
                // Each of the three buttons has a number for down, for up, and for down once more.
                message @ 0x201..=0x209 => {
                    let (button, does) = ((message - 0x201) / 3, (message - 0x201) % 3);
                    vec![(format!("button {button} of window {}", line[3]), does != 1)]
                }
                0x100 => vec![(format!("key {} of window {}", line[5], line[3]), true)],
                0x101 => vec![(format!("key {} of window {}", line[5], line[3]), false)],
                _ => vec![],
            }
        }
        "sends" => {
            let events = line.as_array().unwrap()[3..].iter();
            let one = |event: &Value| match event[0].as_str().unwrap() {
                "button" => Some((format!("the real button {}", event[3]), event[4].as_bool().unwrap())),
                kind @ ("key" | "letter") => {
                    Some((format!("the real {kind} {}", event[1]), event[2].as_bool().unwrap()))
                }
                _ => None,
            };
            events.filter_map(one).collect()
        }
        _ => vec![],
    }
}

/// What must be true at the end, whatever has gone wrong.
fn is_left_in_order(fake: &Fake, log: &[Value], about: &str) {
    let mut down: Vec<String> = vec![];
    let (mut joined, mut stopped) = (0, false);
    for line in log {
        for (what, goes_down) in ups_and_downs(line) {
            down.retain(|other| *other != what);
            // Escape puts back what the mouse would carry away. That is no new action.
            assert!(!(stopped && goes_down && !what.starts_with("key 27")), "{about}: {what} goes down after a stop");
            if goes_down {
                down.push(what);
            }
        }
        match line[2].as_str().unwrap() {
            "joins" => joined += 1,
            "leaves" => joined -= 1,
            "stops" => stopped = true,
            "post" => assert!(!(stopped && line[4] == 0x102), "{about}: a letter after a stop"),
            _ => {}
        }
    }
    down.retain(|what| {
        !what.contains("window") || fake.made.exists(Window(what.rsplit(' ').next().unwrap().parse().unwrap()))
    });
    assert!(down.is_empty(), "{about}: {down:?} stays down");
    assert_eq!(joined, 0, "{about}: it still shares its keys with an app");
    fake.with(|state| assert!(state.ours.is_empty(), "{about}: {:?} is still down", state.ours));
}

/// Plays all stories again and again, each time with something else that happens at another moment.
fn whatever_happens(at_each: impl Fn(&Arc<Fake>, usize) -> bool) {
    let mut times = 0;
    for story in stories() {
        for number in 1.. {
            let fake = computer(&story);
            if !at_each(&fake, number) {
                break;
            }
            play(&story, &fake);
            let was_there = fake.with(|state| state.calls) >= number;
            fake.made.sleep(9.0); // what could not come up at once does it now
            let about = format!("{}, {number}", story["name"].as_str().unwrap());
            is_left_in_order(&fake, &fake.with(|state| state.log.clone()), &about);
            times += 1;
            if !was_there {
                break;
            }
        }
    }
    assert!(times > 500, "it was only {times} times");
}

#[test]
fn nothing_stays_down_whatever_windows_refuses() {
    whatever_happens(|fake, number| {
        fake.with(|state| state.fails_at = number);
        true
    });
}

#[test]
fn nothing_goes_down_after_a_stop() {
    whatever_happens(|fake, number| {
        fake.with(|state| state.stops_at = number);
        true
    });
}

#[test]
fn nor_when_it_comes_at_any_time() {
    whatever_happens(|fake, number| {
        fake.later(number as f64 * 0.007 - 0.007, |fake| fake.stops());
        number < 60
    });
}

#[test]
fn nor_when_a_window_closes() {
    for window in [1, 3, 4, 5] {
        whatever_happens(|fake, number| {
            fake.later(number as f64 * 0.007 - 0.007, move |fake| fake.made.shut(window));
            number < 40
        });
    }
}

// --- what no story tells -----------------------------------------------------------------------

fn page() -> Pane {
    Pane { kind: "Chrome_WidgetWin_1", ..Pane::new(1, "Page", (0, 0, 300, 200)) }
}

/// Theirs. It leaves the old app uncovered.
fn letter() -> Pane {
    Pane { program: 2, kind: "OpusApp", ..Pane::new(2, "Letter", (0, 200, 640, 360)) }
}

/// It takes only the real mouse and the real keyboard.
fn old_app() -> Pane {
    Pane { program: 3, kind: "Custom", ..Pane::new(3, "Old app", (300, 0, 640, 200)) }
}

/// The person writes their letter.
fn at_work(panes: impl IntoIterator<Item = Pane>) -> (Arc<Fake>, Hands) {
    let fake = Fake::new(panes);
    fake.uses(2);
    let hands = hands_on(&fake);
    (fake, hands)
}

fn sent(fake: &Fake, word: &str) -> usize {
    fake.with(|state| state.log.iter().filter(|line| line[2] == word).count())
}

fn keys(names: &str) -> Vec<String> {
    names.split('+').map(str::to_owned).collect()
}

#[test]
fn a_real_key_does_not_go_to_the_window_they_have_turned_to() {
    let (fake, hands) = at_work([old_app(), letter(), page()]);
    fake.with(|state| state.held.insert(LEFT));
    fake.later(0.3, |fake| fake.made.raise(2)); // while LightTravel waits until they let go of the mouse
    fake.later(0.4, |fake| fake.with(|state| state.held.clear()));
    assert_eq!(hands.press(Window(3), &keys("left")), Ok(Way::Real));
    let fronts = fake.with(|state| {
        state.log.iter().filter(|line| line[2] == "sends").map(|line| line[1].clone()).collect::<Vec<_>>()
    });
    assert_eq!(fronts, [json!(3), json!(3)], "it went to the old app, down and up");
    assert_eq!(fake.made.front(), 2, "and theirs is in front again");
}

#[test]
fn text_stops_when_they_turn_to_another_window() {
    let (fake, hands) = at_work([old_app(), letter()]);
    fake.made.with(|desk| desk.is_closed_off = true); // Windows does not let the old app come forward
    fake.made.raise(2);
    let no = hands.write(Window(3), "a").unwrap_err();
    assert_eq!(no.to_string(), "Windows did not let that window come to the front.");
    assert_eq!(sent(&fake, "sends"), 0);
}

/// LightTravel has looked what is there, and then waits until they let go of the mouse. But that is how windows are moved.
#[test]
fn a_window_that_they_have_moved_there_gets_nothing() {
    for (moved, let_go) in [(0.3, 0.4), (0.05, 0.1)] {
        let (fake, hands) = at_work([letter(), old_app()]);
        fake.with(|state| state.held.insert(LEFT));
        fake.later(moved, |fake| fake.made.change(2, |pane| pane.area = Area::new(300, 0, 640, 200)));
        fake.later(let_go, |fake| fake.with(|state| state.held.clear()));
        let done = match let_go {
            0.4 => hands.scroll(Window(3), 400, 50, "down", 1),
            _ => hands.click(Window(3), 400, 50, "left", 1),
        };
        assert_eq!(done, Err(No::Late("The person was busy for a moment, so look again.".into())));
        assert_eq!(sent(&fake, "sends"), 0);
    }
}

/// For a moment, Windows gives the wheel to nobody where a window has just come forward.
#[test]
fn the_wheel_waits_until_a_window_has_come_forward() {
    let (fake, hands) = at_work([Pane { area: Area::new(0, 0, 640, 360), ..letter() }, old_app()]);
    fake.with(|state| state.used.clear());
    assert_eq!(hands.scroll(Window(3), 400, 50, "down", 1), Ok(Way::Real));
    assert_eq!((fake.made.front(), fake.milliseconds()), (3, 110.0));
    assert_eq!(hands.scroll(Window(3), 400, 50, "down", 1), Ok(Way::Real));
    assert_eq!(fake.milliseconds(), 110.0, "and not when it was there before");
}

#[test]
fn nothing_is_dropped_into_the_window_it_comes_from() {
    let folder = Pane { program: 4, kind: "CabinetWClass", ..Pane::new(4, "Folder", (200, 0, 500, 200)) };
    let fake = Fake::new([folder, old_app()]);
    let hands = hands_on(&fake);
    assert_eq!(hands.drag(Window(3), (550, 50), Window(4), (400, 60)), Ok(Way::Real), "both show");
    fake.made.raise(4);
    let before = sent(&fake, "sends");
    let no = hands.drag(Window(3), (450, 50), Window(4), (400, 60)).unwrap_err(); // it comes forward for that
    assert!(no.to_string().starts_with("“Folder” is behind “Old app” there"), "{no}");
    assert_eq!(sent(&fake, "sends"), before);
}

/// Three lines in the old app, one after the other.
fn three_lines() -> [Vec<Step>; 3] {
    let line = |y: f64| way_along(&[(320.0, y), (600.0, y)], false);
    [line(40.0), line(80.0), line(120.0)]
}

/// How often the real button went down, and where the real pointer has been.
fn drawn(fake: &Fake) -> (usize, Vec<(i32, i32)>) {
    let log = fake.with(|state| state.log.clone());
    let events = log.iter().filter(|line| line[2] == "sends").flat_map(|line| line.as_array().unwrap()[3..].to_vec());
    let events: Vec<_> = events.collect();
    let downs = events.iter().filter(|event| event[0] == "button" && event[4] == true).count();
    (downs, events.iter().map(|event| (number(&event[1]), number(&event[2]))).collect())
}

#[test]
fn a_drawing_borrows_the_mouse_only_once() {
    let (fake, hands) = at_work([letter(), old_app()]);
    let began = fake.milliseconds();
    assert_eq!(hands.sketch(Window(3), &three_lines(), &mut |_, _| ()), Ok(Way::Real));
    let (downs, places) = drawn(&fake);
    assert_eq!((downs, places.iter().filter(|at| **at == (5, 5)).count()), (3, 1), "it goes home at the end");
    assert!([(320, 40), (600, 40), (320, 80), (600, 80), (320, 120), (600, 120)].iter().all(|at| places.contains(at)));
    let took = fake.milliseconds() - began;
    assert!((400.0..1300.0).contains(&took), "it waits for them once, and not three times: {took}");
    // The next drawing does not wait at all, because their mouse has not moved since.
    let began = fake.milliseconds();
    assert_eq!(hands.sketch(Window(3), &three_lines(), &mut |_, _| ()), Ok(Way::Real));
    assert!(fake.milliseconds() - began < took - 300.0);
}

#[test]
fn a_drawing_goes_on_where_somebody_has_bumped_into_the_mouse() {
    let (fake, hands) = at_work([letter(), old_app()]);
    fake.later(0.6, |fake| fake.with(|state| state.pointer = (100, 300)));
    assert_eq!(hands.sketch(Window(3), &three_lines(), &mut |_, _| ()), Ok(Way::Real));
    let (downs, places) = drawn(&fake);
    assert_eq!(downs, 4, "one of the lines has two parts");
    assert!([(600, 40), (600, 80), (600, 120)].iter().all(|at| places.contains(at)), "and none of them is missing");
    // But nobody fights for it.
    let (fake, hands) = at_work([letter(), old_app()]);
    for i in 0..1500 {
        fake.later(0.02 * f64::from(i), move |fake| fake.with(|state| state.pointer = (100 + 20 * (i % 7), 300)));
    }
    let no = hands.sketch(Window(3), &three_lines(), &mut |_, _| ());
    assert!(!matches!(no, Ok(Way::Real)), "{no:?}");
    is_left_in_order(&fake, &fake.with(|state| state.log.clone()), "somebody moves the mouse all the time");
}

#[test]
fn a_drawing_ends_at_once_and_leaves_nothing_down() {
    for window in [1, 3] {
        for number in 0..220 {
            let (fake, hands) = at_work([letter(), old_app(), page()]);
            fake.later(f64::from(number) * 0.006, |fake| fake.stops());
            let lines = match window {
                1 => [40.0, 80.0].map(|y| way_along(&[(20.0, y), (280.0, y)], false)).to_vec(),
                _ => three_lines().to_vec(),
            };
            let _ = hands.sketch(Window(window), &lines, &mut |_, _| ());
            drop(hands);
            fake.made.sleep(9.0);
            is_left_in_order(&fake, &fake.with(|state| state.log.clone()), &format!("window {window}, {number}"));
        }
    }
}

#[test]
fn several_lines_go_to_a_browser_as_messages() {
    let (fake, hands) = at_work([letter(), page()]);
    let lines = [40.0, 80.0, 120.0].map(|y| way_along(&[(20.0, y), (280.0, y)], false));
    let mut seen = 0;
    assert_eq!(hands.sketch(Window(1), &lines, &mut |_, _| seen += 1), Ok(Way::Message));
    let of_kind = |kind| fake.with(|state| state.log.iter().filter(|line| line[4] == kind).count());
    assert_eq!((of_kind(0x201), of_kind(0x202), sent(&fake, "sends")), (3, 3, 0));
    assert!(seen > 20);
}

#[test]
fn whoever_has_asked_for_it_sees_it() {
    let over_it = || Pane { area: Area::new(0, 0, 640, 360), ..letter() };
    let (fake, hands) = at_work([over_it(), old_app()]);
    let no = hands.sketch(Window(3), &three_lines(), &mut |_, _| ()).unwrap_err().to_string();
    assert!(no.contains("“Old app” is behind “Letter” there") && no.contains("Ask the person"), "{no}");
    assert_eq!((fake.made.front(), hands.busy_elsewhere(Window(3))), (2, true), "an AI app does not disturb them");
    hands.is_wanted(true);
    assert!(!hands.busy_elsewhere(Window(3)));
    assert_eq!(hands.sketch(Window(3), &three_lines(), &mut |_, _| ()), Ok(Way::Real));
    assert_eq!((fake.made.front(), drawn(&fake).0), (3, 3), "and it stays in front");
}

#[test]
fn a_window_they_have_just_turned_to_stays_in_front() {
    let (fake, hands) = at_work([letter(), old_app(), Pane { program: 7, ..Pane::new(7, "Mail", (0, 0, 200, 90)) }]);
    fake.later(0.02, |fake| {
        fake.made.raise(7); // in the instant of the click
        fake.uses(7);
    });
    assert_eq!(hands.click(Window(3), 400, 50, "left", 1), Ok(Way::Real));
    assert_eq!(fake.made.front(), 7);
}

#[test]
fn their_window_comes_back_after_a_click_that_failed_too() {
    let (fake, hands) = at_work([letter(), old_app()]);
    fake.with(|state| state.fails_at = 1);
    let no = hands.click(Window(3), 400, 50, "left", 1).unwrap_err();
    assert_eq!(no.to_string(), "Windows did not accept all input events.");
    assert_eq!((fake.made.front(), fake.with(|state| state.pointer)), (2, (5, 5)), "and their pointer, too");
}

#[test]
fn a_window_may_take_its_time_to_come_forward() {
    let (fake, hands) = at_work([Pane { area: Area::new(0, 0, 640, 360), ..letter() }, old_app()]);
    fake.with(|state| state.used = vec![(2, fake.made.now() - 60.0)]);
    fake.made.with(|desk| desk.is_closed_off = true);
    fake.later(1.0, |fake| fake.made.with(|desk| desk.is_closed_off = false));
    fake.later(0.9, |fake| fake.made.raise(2)); // something else comes forward at the same moment
    assert_eq!(hands.click(Window(3), 400, 50, "left", 1), Ok(Way::Real));
}

#[test]
fn a_long_text_arrives_whole_and_ends_with_a_stop() {
    let text = "Lisbon ".repeat(3000); // Windows keeps only 10,000 messages for an app
    let (fake, hands) = at_work([letter(), page()]);
    assert_eq!(hands.write(Window(1), &text), Ok(Way::Message));
    let of_kind = |kind| fake.with(|state| state.log.iter().filter(|line| line[4] == kind).count());
    assert_eq!(of_kind(CHAR), text.len());
    assert!(of_kind(ACTIVATE) > 40, "the browser is reminded all along that it has the keyboard");
    let (fake, hands) = at_work([letter(), page()]);
    fake.with(|state| state.stops_at = 4000);
    assert_eq!(hands.write(Window(1), &text).unwrap_err().to_string(), "The person stopped this.");
    assert!(sent(&fake, "post") < 4000);
}

#[test]
fn a_field_is_only_clicked_where_it_shows() {
    let (fake, hands) = at_work([old_app(), letter()]);
    fake.with(|state| state.press = Some("field".into()));
    assert_eq!(hands.click(Window(3), 400, 50, "left", 1), Ok(Way::Control));
    let clock = Pane { program: 5, on_top: true, ..Pane::new(5, "Clock", (380, 30, 420, 70)) };
    fake.made.with(|desk| desk.panes.insert(0, clock)); // it opens over the field, and stays on top
    let no = hands.write(Window(3), "hello").unwrap_err();
    assert!(no.to_string().starts_with("“Old app” is behind “Clock” there"), "{no}");
    assert_eq!(sent(&fake, "sends"), 0);
}

#[test]
fn what_nobody_knows_is_told() {
    let (fake, hands) = at_work([letter(), page()]);
    let no = |way: Result<Way, No>| way.unwrap_err().to_string();
    assert_eq!(no(hands.click(Window(1), 40, 30, "fourth", 1)), "There is no mouse button called fourth.");
    assert_eq!(no(hands.scroll(Window(1), 40, 30, "inwards", 1)), "Unknown scroll direction: inwards");
    assert_eq!(no(hands.draw(Window(1), &[], &mut |_, _| ())), "Say where.");
    assert_eq!(sent(&fake, "post"), 0);
}

#[test]
fn a_key_that_could_not_come_up_at_once_comes_up_later() {
    let (fake, hands) = at_work([old_app(), letter()]);
    hands.hold(Window(3), &keys("left")).unwrap();
    fake.with(|state| state.fails_at = 2); // the screen is locked at that moment
    hands.hold(Window(3), &[]).unwrap();
    assert_eq!(fake.with(|state| state.ours.len()), 1);
    fake.made.sleep(0.05);
    assert_eq!(fake.with(|state| state.ours.len()), 0);
}

#[test]
fn keys_come_up_by_themselves_after_a_stop() {
    let (fake, hands) = at_work([letter(), page()]);
    hands.hold(Window(1), &keys("left+up")).unwrap();
    fake.stops();
    hands.keep().unwrap();
    is_left_in_order(&fake, &fake.with(|state| state.log.clone()), "after a stop");
}

#[test]
fn hands_that_go_let_go() {
    let (fake, hands) = at_work([letter(), page(), old_app()]);
    hands.hold(Window(1), &keys("left")).unwrap();
    hands.tap(Window(1), &keys("up")).unwrap();
    drop(hands);
    is_left_in_order(&fake, &fake.with(|state| state.log.clone()), "at the end");
}

#[test]
fn ways_go_through_the_same_places() {
    let expected: Vec<Value> = serde_json::from_str(include_str!("../tests/expected/ways.json")).unwrap();
    for one in expected {
        let float = |value: &Value| value.as_f64().unwrap();
        let points: Vec<(f64, f64)> =
            one["points"].as_array().unwrap().iter().map(|p| (float(&p[0]), float(&p[1]))).collect();
        let way = way_along(&points, one["curve"].as_bool().unwrap());
        assert!(alike(&json!(way), &one["way"]), "{:?}", one["points"]);
    }
}

#[test]
fn keys_have_the_same_names() {
    let expected: Value = serde_json::from_str(include_str!("../tests/expected/keys.json")).unwrap();
    let fake = Fake::new([]);
    let on: &dyn crate::computer::Computer = &*fake;
    for (name, key) in expected.as_object().unwrap() {
        let found = on.key_codes(std::slice::from_ref(name)).ok().map(|codes| codes[0] as i64);
        assert_eq!(found, key.as_i64(), "{name:?}");
    }
}
