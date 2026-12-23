// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The hands on a made-up computer: nothing here moves a real mouse or presses a real key.

use std::sync::Arc;

use lightsuit_windows::fake::{BEGAN, Look, Pane};
use lightsuit_windows::{Desktop, Window};
use serde_json::{Value, json};

use crate::fake::*;
use crate::hands::Hands;
use crate::{No, Step, Way, way_along};

// --- beside the Python version ----------------------------------------------------------------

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
        state.press = story["press"].as_str().unwrap().into();
        state.ticks = story["ticks"].as_str().unwrap().into();
        state.fills = story["fills"].as_bool().unwrap();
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
                "stops" => fake.with(|state| state.stopped = true),
                "moves" => fake.made.change(some[0] as isize, |pane| {
                    pane.area = lightsuit_windows::Area::new(some[1], some[2], some[3], some[4]);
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

/// Carries out one line of a story. The answer is written as Python wrote it.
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

#[test]
fn they_do_the_same_as_in_python() {
    let stories: Vec<Value> = serde_json::from_str(include_str!("../tests/expected/stories.json")).unwrap();
    let mut different = vec![];
    for story in &stories {
        let fake = computer(story);
        let hands = hands_on(&fake);
        hands.set_home(numbers(&story["home"]).into_iter().map(|program| program as u32).collect());
        let orders = story["do"].as_array().unwrap();
        let said: Vec<Value> = orders.iter().filter_map(|order| carry_out(&hands, &fake, order)).collect();
        drop(hands); // which also waits until the last key is up
        let log = fake.with(|state| state.log.clone());
        for (what, ours, theirs) in [("said", json!(said), &story["said"]), ("sent", json!(log), &story["log"])] {
            let (ours, theirs) = (ours.as_array().unwrap(), theirs.as_array().unwrap());
            let same = ours.iter().zip(theirs).take_while(|(a, b)| alike(a, b)).count();
            if same < ours.len().max(theirs.len()) {
                let line = |all: &Vec<Value>| all.get(same).map_or("nothing".into(), |line| line.to_string());
                let name = story["name"].as_str().unwrap();
                different.push(format!(
                    "{name}, {what} {same}:\n    {}\n    and in Python\n    {}",
                    line(ours),
                    line(theirs)
                ));
            }
        }
    }
    assert!(different.is_empty(), "{} of {}\n{}", different.len(), stories.len(), different.join("\n"));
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
        let found = on.key_codes(&[name.clone()]).ok().map(|codes| codes[0] as i64);
        assert_eq!(found, key.as_i64(), "{name:?}");
    }
}
