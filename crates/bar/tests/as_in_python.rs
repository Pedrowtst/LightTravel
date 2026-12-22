// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Plays the stories that the Python version has played (see expected/make.py) and compares what comes out.

use std::rc::Rc;

use lightsuit_bar::area::{Area, Rect};
use lightsuit_bar::bar::{Bar, Control, Input, View};
use lightsuit_bar::ink::Ink;
use lightsuit_bar::motion::{Callout, Of, Place, Ring, Spring};
use lightsuit_bar::show::hear;
use lightsuit_bar::stage::{Act, Stage};
use lightsuit_bar::talk::Item;
use lightsuit_bar::text::Fonts;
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
    assert!(same, "{at}\n   Rust {got:?}\n Python {wanted:?}");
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
fn glass_moves_alike() {
    for case in list(&read(include_str!("expected/motion.json"))["stories"]) {
        let (mut stage, mut seen, mut count) = (Stage::new(K), list(&case["seen"]).iter(), 0);
        for step in list(&case["story"]) {
            let how = &list(step)[1..];
            let number = |i: usize| how[i].as_f64().unwrap();
            let goals = |v: &Value| -> Vec<(Of, f64)> {
                v.as_object().unwrap().iter().map(|(name, goal)| (part(name), goal.as_f64().unwrap())).collect()
            };
            match text(&step[0]) {
                "jump" => stage.bar.jump(&goals(&how[0])),
                "to" => _ = stage.bar.to(number(0), number(1), &goals(&how[2])),
                "act" => stage.act(&Act {
                    kind: serde_json::from_value(how[0].clone()).unwrap(),
                    x: how[1].as_f64(),
                    y: how[2].as_f64(),
                    w: number(3),
                    h: number(4),
                    press: how[5].as_bool().unwrap(),
                    glide: number(6),
                }),
                "home" => stage.cursor.go_home(),
                "busy" => stage.busy = how[0].as_bool().unwrap(),
                "driving" => stage.driving = how[0].as_bool().unwrap(),
                "level" => stage.level.goal = number(0),
                "tone" => _ = stage.tone(|_| Some(number(0))),
                "note" => {
                    let (id, spark, light) = (how[0].as_u64().unwrap(), stage.spark(), stage.bar.light);
                    if !stage.notes.iter().any(|(there, _)| *there == id) {
                        let mut new = Callout::new(K);
                        new.tone(light);
                        stage.notes.push((id, new));
                    }
                    let of = |v: &Value, name: &str| v[name].as_f64().unwrap();
                    let ring = (!how[1].is_null()).then(|| {
                        let v = &how[1];
                        let (x, y, w, h) = (of(v, "x"), of(v, "y"), of(v, "w"), of(v, "h"));
                        Ring { x, y, w, h, radius: of(v, "radius"), tint: of(v, "tint") }
                    });
                    let v = &how[2];
                    let card = Place { x: of(v, "x"), y: of(v, "y"), w: of(v, "w"), h: of(v, "h") };
                    let note = stage.notes.iter_mut().find(|(there, _)| *there == id).unwrap();
                    note.1.show(spark, ring, Some(card));
                }
                "leave" => {
                    let id = how[0].as_u64().unwrap();
                    stage.notes.iter_mut().filter(|(there, _)| *there == id).for_each(|(_, note)| note.leave());
                }
                "step" => {
                    for _ in 0..how[1].as_u64().unwrap() {
                        let moving = stage.step(number(0));
                        count += 1;
                        if count % 5 == 0 {
                            compare(&stage, moving, seen.next().unwrap(), &format!("{}, step {count}", case["name"]));
                        }
                    }
                }
                other => panic!("{other}"),
            }
        }
        assert!(seen.next().is_none());
    }
}

fn part(name: &str) -> Of {
    match name {
        "x" => Of::X,
        "y" => Of::Y,
        "w" => Of::W,
        "h" => Of::H,
        "radius" => Of::Radius,
        "depth" => Of::Depth,
        "frost" => Of::Frost,
        "opacity" => Of::Opacity,
        "tint" => Of::Tint,
        _ => panic!("{name}"),
    }
}

fn compare(stage: &Stage, moving: bool, wanted: &Value, at: &str) {
    let (light, h, shapes) = (stage.light(), stage.helmet(), stage.shapes());
    close(&[light.0, light.1], &numbers(&wanted["light"]), 1e-4, at);
    close(&[h.x, h.y, h.side, h.opacity, h.lit], &numbers(&wanted["helmet"]), 1e-3, at);
    assert_eq!(shapes.len(), list(&wanted["shapes"]).len(), "{at}: {shapes:?}");
    for (s, wanted) in shapes.iter().zip(list(&wanted["shapes"])) {
        let place = [s.x, s.y, s.w, s.h, s.radius, s.opacity, s.bright, s.depth, s.tint, s.frost, s.angle];
        let light = [s.arrow, s.arrow_size, s.pointer, s.glow, s.trail.0, s.trail.1];
        close(&[place.as_slice(), &light].concat(), &numbers(wanted), 1e-3, at);
    }
    assert_eq!(moving, wanted["moving"].as_bool().unwrap(), "{at}");
}

#[test]
fn every_view_has_the_same_size() {
    let fonts = Rc::new(Fonts::new().unwrap());
    for case in list(&read(include_str!("expected/sizes.json"))) {
        let mut bar = Bar::new(fonts.clone(), Rect::new(0, 0, 1536, 864), K, true);
        let mut ink = Ink::new(fonts.clone(), Rect::new(0, 0, 1536, 864));
        for command in list(&case["commands"]) {
            bar.now += 1.0;
            if command.get("point").is_some() {
                bar.input(Input::Move((768.0, 13.0)));
            } else if let Some(words) = command.get("type") {
                bar.field.insert(text(words));
                bar.written();
            } else if let Some(row) = command.get("press") {
                bar.click(Control::App(row.as_u64().unwrap() as usize));
                (bar.active, bar.focus) = (false, None); // the Python one has no window here
            } else {
                hear(serde_json::from_value(command.clone()).unwrap(), &mut bar, &mut ink);
            }
        }
        let at = case["commands"].to_string();
        assert_eq!(format!("{:?}", bar.view).to_lowercase(), text(&case["view"]), "{at}");
        let of = |r: Rect| [r.x, r.y, r.w, r.h].map(|v| v as f64);
        close(&of(bar.bar), &numbers(&case["bar"]), 1.0, &at);
        let wanted = case["controls"].as_object().unwrap();
        assert_eq!(bar.shown.len(), wanted.len(), "{at}: {:?} {:?}", bar.shown, wanted.keys());
        for button in &bar.shown {
            let name = match button.control {
                Control::App(i) => format!("app {i}"),
                other => format!("{other:?}").to_lowercase(),
            };
            let wanted = list(&wanted[&name]);
            close(&of(button.area), &numbers(&wanted[..4].into()), 1.0, &format!("{name} in {at}"));
            assert_eq!(button.says, text(&wanted[4]), "{at}");
        }
        assert_eq!(bar.view == View::Hidden, bar.shown.is_empty() && bar.bar.is_empty());
    }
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

/// The glass is made by the same lines, apart from two things that only save time: what PLAIN leaves out,
/// and how the numbers get to the graphics card.
#[test]
fn the_shader_is_the_same() {
    let python = include_str!("../../../src/lightsuit/glass.py").replace("\r\n", "\n");
    let wanted = python.split_once("SHADER = \"\"\"\n").unwrap().1.split_once("\"\"\"").unwrap().0;
    let (mut lines, mut left_out) = (vec![], false);
    for line in include_str!("../src/glass.hlsl").lines().skip(2) {
        match line {
            "#ifndef PLAIN" => {}
            "#ifdef PLAIN" => left_out = true,
            "#else" | "#endif" => left_out = false,
            _ if left_out => {}
            _ if line.starts_with("tbuffer Scene : register(t3) {") => lines.push("cbuffer Scene : register(b0) {"),
            _ => lines.push(line),
        }
    }
    let different = lines.iter().zip(wanted.lines()).find(|(a, b)| *a != b);
    assert_eq!((different, lines.len()), (None, wanted.lines().count()));
}
