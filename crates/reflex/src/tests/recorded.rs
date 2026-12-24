// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Programs and reflexes in made-up windows. Each has to do the same as ever at the same moment, and to be told the
//! same, letter by letter. Version 0.5 (commit c815b32) wrote it down.

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use lighttravel_judge::{Choice, Judge, Trouble};
use lighttravel_script::{Map, Script};
use lighttravel_sight::ColorFinder;
use lighttravel_windows::Window;
use serde::Deserialize;
use serde_json::{Value, json};

use super::made_up::{Board, Made, Oracle, choice, rgb, stop_after};
use crate::program::{Start, keys_in, play, powers};
use crate::{Eye, Limits, Refused, Run, Theirs, by_look, by_rule, on_sight};

#[derive(Deserialize)]
struct Told {
    boards: HashMap<String, Board>,
    programs: Vec<Story>,
    reflexes: Vec<Story>,
    cards: Vec<Card>,
}

#[derive(Deserialize)]
struct Card {
    program: String,
    keys: Vec<String>,
    powers: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Story {
    name: String,
    board: Value,
    program: String,
    area: Option<(usize, usize, usize, usize)>,
    part: Option<(usize, usize, usize, usize)>,
    scale: Option<f64>,
    origin: (i32, i32),
    seconds: Option<f64>,
    stop: Option<f64>,
    gone: Option<f64>,
    theirs: Vec<(f64, f64)>,
    model: Option<bool>,
    answers: HashMap<String, Value>,
    troubles: Vec<f64>,
    late: Vec<usize>,
    refuses: Vec<String>,
    times: Option<u32>,
    color: String,
    see: bool,
    guess: bool,
    pairs: bool,
    told: Value,
}

/// What to click, how sure the model is, what else it could be, and where.
type Answer = (Vec<Vec<String>>, f64, String, Option<(f64, f64, f64, f64)>);

impl Story {
    fn made(&self, boards: &HashMap<String, Board>) -> Made {
        let board = match &self.board {
            Value::String(name) => boards[name].clone(),
            board => serde_json::from_value(board.clone()).unwrap(),
        };
        let made = Made::new(board);
        if let Some(gone) = self.gone {
            let why = made.why.clone();
            made.clock.after(gone, move || *why.borrow_mut() = "“Game” was closed.".into());
        }
        made
    }

    fn judge(&self) -> Arc<Oracle> {
        let texts = |value: &Value| -> Vec<Vec<String>> { serde_json::from_value(value.clone()).unwrap() };
        let mut answers = HashMap::new();
        for (about, answer) in self.answers.iter().filter(|(about, _)| *about != "pairs") {
            let (clicks, sure, rival, area): Answer = serde_json::from_value(answer.clone()).unwrap();
            answers.insert(about.clone(), Choice { clicks, sure, rival, area });
        }
        let pairs = self.answers.get("pairs").map_or(Vec::new(), texts);
        let trouble = |seconds: &f64| {
            if *seconds > 0.0 { Trouble::Busy(*seconds) } else { Trouble::NoAnswer("ValueError".into()) }
        };
        Arc::new(Oracle {
            answers: Mutex::new(answers),
            pairs: pairs.into_iter().map(|pair| (pair[0].clone(), pair[1].clone())).collect(),
            troubles: Mutex::new(self.troubles.iter().map(trouble).collect()),
            ..Oracle::default()
        })
    }

    fn stop(&self, made: &Made) -> &'static AtomicBool {
        let stop = Box::leak(Box::new(AtomicBool::new(false)));
        stop_after(&made.clock, self.stop.unwrap_or(1e9), stop);
        stop
    }

    fn theirs(&self, made: &Made) -> Theirs<'static> {
        let (busy, clock) = (self.theirs.clone(), made.clock.clone());
        Box::new(move || Ok(busy.iter().any(|(from, to)| *from < clock.now() && clock.now() < *to)))
    }
}

fn about(run: &Run) -> Value {
    json!({
        "clicks": run.clicks, "keys": run.keys, "seconds": run.seconds, "delays": run.delays, "paused": run.paused,
        "trouble": run.trouble,
    })
}

/// What two of these differ in. Numbers may be a millionth apart, because they were rounded when they were recorded.
fn differences(recorded: &Value, now: &Value, at: &str, found: &mut Vec<String>) {
    match (recorded, now) {
        (Value::Object(a), Value::Object(b)) => {
            assert_eq!(a.keys().collect::<Vec<_>>(), b.keys().collect::<Vec<_>>());
            a.iter().for_each(|(name, value)| differences(value, &b[name], &format!("{at}.{name}"), found));
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            a.iter().zip(b).enumerate().for_each(|(n, (a, b))| differences(a, b, &format!("{at}[{n}]"), found));
        }
        (Value::Number(a), Value::Number(b)) if (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < 2e-6 => {}
        _ if recorded == now => {}
        _ => found.push(format!("{at}\n  is {now}\n not {recorded}")),
    }
}

/// Until the answers that nobody waited for have been given, too.
fn let_them_answer(made: &Made) {
    made.clock.sleep(1.0);
}

fn told() -> Told {
    serde_json::from_str(include_str!("expected/told.json")).unwrap()
}

fn compare(stories: &[Story], run: impl Fn(&Story) -> Value) {
    let mut wrong = Vec::new();
    for story in stories {
        let mut found = Vec::new();
        differences(&story.told, &run(story), "", &mut found);
        if !found.is_empty() {
            wrong.push(format!("--- {}\n{}\n{}", story.name, story.program, found.join("\n")));
        }
    }
    let shown = wrong.iter().take(12).cloned().collect::<Vec<_>>().join("\n\n");
    assert!(wrong.is_empty(), "{} of {} differ\n{shown}", wrong.len(), stories.len());
}

#[test]
fn programs_do_the_same_and_are_told_the_same() {
    let told = told();
    compare(&told.programs, |story| {
        let (made, judge, script) = (story.made(&told.boards), story.judge(), Script::new(&story.program).unwrap());
        let (width, height) = made.board.borrow().size;
        let last = Arc::new(made.draw(0.0));
        let scale = story.scale.unwrap_or(1.0);
        let shown = |side: usize| (side as f64 / scale).round_ties_even() as usize;
        let (mut touched, mut memory) = (Vec::new(), Map::default());
        let played = play(
            &script,
            &mut memory,
            Start {
                eye: Eye::new(&made, story.area.unwrap_or((0, 0, width, height)), story.theirs(&made)).unwrap(),
                hands: &made,
                window: Window(7),
                last,
                scale,
                origin: story.origin,
                keys: keys_in(&script),
                seconds: story.seconds.unwrap_or(2.0),
                stop: story.stop(&made),
                judge: story.model.unwrap_or(true).then(|| judge.clone() as Arc<dyn Judge>),
                touch: &mut |x, y, size| touched.push((x, y, size.0, size.1)),
                part: story.part,
                shown: (shown(width), shown(height)),
            },
        );
        let_them_answer(&made);
        json!({
            "run": about(&played.run), "why": played.why, "broke": played.broke, "looks": played.looks,
            "settled": played.settled, "moves": played.moves, "notes": played.notes, "steps": played.steps,
            "afterwards": played.afterwards, "film": played.film.len(),
            "moments": played.moments.iter().map(|(at, _)| at).collect::<Vec<_>>(), "thousandths": played.thousandths,
            "did": *made.did.borrow(), "touched": touched, "asked": *judge.asked.lock().unwrap(),
        })
    });
}

#[test]
fn reflexes_click_the_same_at_the_same_moment() {
    let told = told();
    compare(&told.reflexes, |story| {
        let (made, oracle) = (story.made(&told.boards), story.judge());
        let (width, height) = made.board.borrow().size;
        let mut eye = Eye::new(&made, story.area.unwrap_or((0, 0, width, height)), story.theirs(&made)).unwrap();
        let limits = Limits {
            stop: story.stop(&made),
            times: story.times.unwrap_or(100),
            seconds: story.seconds.unwrap_or(8.0),
        };
        let (judge, clock): (Arc<dyn Judge>, _) = (oracle.clone(), made.clock.clone());
        let (mut clicked, mut late) = (Vec::new(), story.late.clone());
        let act = &mut |x: i32, y: i32, item: Option<&lighttravel_eyes::Item>| {
            if late.first() == Some(&clicked.len()) {
                late.remove(0);
                return Ok(false);
            }
            let text = item.map_or(String::new(), |item| item.text.clone());
            if story.refuses.contains(&text) {
                return Err(Refused(format!("“{text}” needs the person's OK.")));
            }
            crate::Fingers::click(&made, Window(7), x, y, "left", 1).unwrap();
            clicked.push(json!([x, y, text, clock.now()]));
            Ok(true)
        };
        let run = if !story.color.is_empty() {
            let mut finder = ColorFinder::new(rgb(&story.color), 26);
            on_sight(&mut eye, &mut |picture, done, now| finder.find(picture, done, now), act, limits)
        } else if story.see {
            by_look(&mut eye, &judge, "r", story.guess, act, limits)
        } else {
            by_rule(&mut eye, &judge, "r", story.pairs, story.guess, act, limits)
        };
        let_them_answer(&made);
        json!({"run": about(&run), "clicked": clicked, "asked": *oracle.asked.lock().unwrap()})
    });
}

#[test]
fn the_card_says_the_same() {
    for Card { program, keys, powers: says } in told().cards {
        let script = Script::new(&program).unwrap();
        assert_eq!((keys_in(&script), powers(&script)), (keys, says), "{program}");
    }
}

#[test]
fn a_choice_can_be_nothing() {
    assert_eq!(choice(&[], 1.0).clicks.len(), 0);
}
