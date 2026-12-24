// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Small stories, and what came of them: how a spring moves, and where notes find room.
//! Version 0.5 (commit 139ec54) wrote it down.

use std::rc::Rc;

use lighttravel_bar::area::{Area, Rect};
use lighttravel_bar::ink::Ink;
use lighttravel_bar::motion::Spring;
use lighttravel_bar::stage::Stage;
use lighttravel_bar::talk::Item;
use lighttravel_bar::text::Fonts;
use serde_json::Value;

const K: f64 = 1.25;

fn read(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn numbers(v: &Value) -> Vec<f64> {
    v.as_array().unwrap().iter().map(|n| n.as_f64().unwrap()).collect()
}

fn list(v: &Value) -> &[Value] {
    v.as_array().unwrap()
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap()
}

fn close(got: &[f64], wanted: &[f64], off: f64, at: &str) {
    let same = got.len() == wanted.len() && got.iter().zip(wanted).all(|(a, b)| (a - b).abs() <= off);
    assert!(same, "{at}\n  is {got:?}\n not {wanted:?}");
}

#[test]
fn springs_move_alike() {
    for case in list(&read(include_str!("expected/motion.json"))["springs"]) {
        let of = |name: &str| case[name].as_f64().unwrap();
        let mut spring = Spring::new(of("x"), of("response"), of("damping"));
        (spring.goal, spring.v) = (of("goal"), of("v"));
        for (i, seen) in list(&case["seen"]).iter().enumerate() {
            let moving = spring.step([1.0 / 144.0, 1.0 / 60.0, 1.0 / 30.0][i % 3], of("rest"));
            close(&[spring.x, spring.v], &numbers(&list(seen)[..2].into()), 1e-4, &format!("step {i} of {case}"));
            assert_eq!(moving, seen[2].as_bool().unwrap());
        }
    }
}

#[test]
fn a_movement_that_may_take_no_time_ends_where_it_should() {
    let mut spring = Spring::new(5.0, 0.0, 0.95);
    spring.goal = 80.0;
    (0..30).for_each(|_| _ = spring.step(1.0 / 240.0, 0.15));
    assert_eq!((spring.x, spring.v), (80.0, 0.0));
}

fn area(v: &Value) -> Area {
    let n = numbers(v);
    Area::new(n[0], n[1], n[2], n[3])
}

#[test]
fn notes_find_the_same_room() {
    let expected = read(include_str!("expected/notes.json"));
    let fonts = Rc::new(Fonts::new().unwrap());
    let ink = |full: &Value, w: i32, h: i32| {
        let mut ink = Ink::new(fonts.clone(), Rect::new(0, 0, w, h));
        if full.as_bool().unwrap() {
            ink.room.load(text(&expected["page"]));
        }
        ink
    };
    let of = |a: &Area| [a.x, a.y, a.w, a.h];
    for case in list(&expected["places"]) {
        let ink = ink(&case["full"], 1536, 864);
        let avoid: Vec<Area> = list(&case["avoid"]).iter().map(area).collect();
        let thing = (!case["thing"].is_null()).then(|| area(&case["thing"]));
        let found = ink.room.place(case["w"].as_f64().unwrap(), case["h"].as_f64().unwrap(), &avoid, thing.as_ref());
        close(&of(&found), &numbers(&case["found"]), 1e-3, &case.to_string());
        close(&[ink.room.cost(&found)], &[case["cost"].as_f64().unwrap()], 1e-3, &case.to_string());
    }
    for case in list(&expected["notes"]) {
        let size = numbers(&case["size"]);
        let (mut ink, mut stage) = (ink(&case["full"], size[0] as i32, size[1] as i32), Stage::new(K));
        let items: Vec<Item> = serde_json::from_value(case["items"].clone()).unwrap();
        ink.draw(&items, 14.0, true, Rect::new(608, 12, 320, 48), &mut stage);
        for (m, wanted) in ink.marks.iter().zip(list(&case["marks"])) {
            let at = format!("{} in {}", m.text, case["items"]);
            close(&of(&m.rect), &numbers(&wanted["rect"]), 1e-3, &at);
            assert_eq!(m.words.as_ref().map_or(0, |w| w.lines) as u64, wanted["lines"].as_u64().unwrap(), "{at}");
            assert_eq!(m.note.is_some(), !wanted["note"].is_null(), "{at}");
            if let Some(note) = m.note {
                close(&of(&note), &numbers(&wanted["note"]), 1.0, &at);
            }
        }
        assert_eq!(ink.marks.len(), list(&case["marks"]).len());
    }
}
