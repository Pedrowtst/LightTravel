// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Asks the same as the Python version was asked (see tests/expected/make.py), and compares the answers.

use std::sync::{Arc, Mutex};

use lightsuit_bar::talk::Command;
use lightsuit_hands::No;
use lightsuit_windows::{Area, Window};
use serde_json::{Value, json};

use crate::asked::{STOP_WORDS, local_request, named_marks, object_request};
use crate::dialogue::{INSTRUCTIONS, Turn};
use crate::grounder::Grounder;
use crate::leash::{Leash, Stop, lock};
use crate::live::setup;
use crate::marks::Frame;
use crate::server::{Server, say};
use crate::sound::{HEARD, Mixer, SPOKEN};
use crate::stand_ins::{Desk, label, shot, window};
use crate::stories::settings;
use crate::tools::Tools;
use crate::words::{names_a_terminal, norm};

fn read(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn list(value: &Value) -> &Vec<Value> {
    value.as_array().unwrap()
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

/// All that differ at once, because the first one alone seldom says why.
fn compare<'a>(cases: impl Iterator<Item = (&'a Value, Value, Value)>) {
    let mut wrong = vec![];
    for (asked, ours, theirs) in cases {
        if ours != theirs {
            wrong.push(format!("{asked}\n   in Rust {ours}\n in Python {theirs}"));
        }
    }
    assert!(wrong.is_empty(), "{} are different:\n{}", wrong.len(), wrong[..wrong.len().min(20)].join("\n"));
}

#[test]
fn it_understands_the_same_words() {
    let expected = read(include_str!("../tests/expected/words.json"));
    assert_eq!(INSTRUCTIONS, text(&expected["instructions"]));
    compare(list(&expected["norm"]).iter().map(|case| (&case[0], json!(norm(text(&case[0]))), case[1].clone())));
    compare(list(&expected["asked"]).iter().map(|case| {
        let said = text(&case[0]);
        let stops = STOP_WORDS.contains(&norm(said).as_str());
        let ours =
            json!([said, local_request(said), named_marks(said), object_request(said), stops, names_a_terminal(said)]);
        (&case[0], ours, case.clone())
    }));
}

#[test]
fn it_speaks_and_is_silent_at_the_same_times() {
    let expected = read(include_str!("../tests/expected/words.json"));
    compare(list(&expected["turns"]).iter().map(|case| {
        let flag = |at: usize| text(&case[2]).as_bytes()[at] == b'1';
        let mut turn = Turn { text: text(&case[1]).to_owned(), ..Turn::new(text(&case[0])) };
        (turn.success, turn.failed, turn.denied, turn.drew) = (flag(0), flag(1), flag(2), flag(3));
        (case, json!([turn.direct_answer(), turn.should_publish()]), json!([case[3], case[4]]))
    }));
}

// --- what tests/expected/cases.py has asked ------------------------------------------------------

fn cases(name: &str) -> Value {
    read(include_str!("../tests/expected/tools.json"))[name].take()
}

fn numbers(value: &Value) -> Option<Vec<i64>> {
    value.as_array().map(|all| all.iter().map(|n| n.as_i64().unwrap()).collect())
}

fn desk_for(case: &Value) -> Desk {
    let windows = |name: &str| numbers(&case[name]).map(|all| all.into_iter().map(|n| Window(n as isize)).collect());
    let rows = case["rows"].as_array().into_iter().flatten().map(|row| {
        let words = list(row).iter().map(|word| {
            let n = |i: usize| word[i].as_f64().unwrap();
            label(text(&word[0]), n(1), n(2), n(3), n(4))
        });
        words.collect()
    });
    let shots = numbers(&case["shots"]).unwrap_or(vec![100]);
    let shots = shots.iter().enumerate().map(|(i, wide)| window(*wide as usize, i as u64)).collect();
    let frame = numbers(&case["frame"]).unwrap_or(vec![0, 0, 192, 108]);
    let [left, top, right, bottom] = [0, 1, 2, 3].map(|i| frame[i] as i32);
    Desk {
        rows: Mutex::new(rows.collect()),
        shots: Mutex::new(shots),
        front: Mutex::new(windows("front").unwrap_or(vec![Window(1)])),
        terminals: Mutex::new(windows("terminals").unwrap_or_default()),
        frame: Mutex::new(Area { left, top, right, bottom }),
        refuses: Mutex::new(case["refuses"].as_str().map(|why| No::Unreachable(why.to_owned()))),
        ..Default::default()
    }
}

#[test]
fn the_tools_answer_the_same_and_do_the_same() {
    let cases = cases("cases");
    compare(list(&cases).iter().map(|case| {
        let desk = Arc::new(desk_for(case));
        let mode = case["mode"].as_str().unwrap_or("smart");
        let grounder = Grounder::new("http://127.0.0.1:9", "", "");
        let tools = Tools::new(desk.around(), grounder, "test", mode, || {});
        tools.pause(case["paused"] == true);
        let frame = Frame { jpeg: vec![], width: 1280, height: 720, at: 0.0, density: vec![], shot: shot(1, 1, 0, 0) };
        tools.labels.update(Some(Arc::new(frame)));
        let leash = Arc::new(Leash::default());
        if let Some(answer) = case["answer"].as_bool() {
            leash.answer(answer); // before the question, so that nobody has to wait for it
        }
        let result = tools.execute(text(&case["tool"]), &case["args"], &leash).unwrap();
        let seen: Vec<Command> = desk
            .seen()
            .into_iter()
            .filter(|one| !matches!(one, Command::ApprovalRequest { .. } | Command::ApprovalClear { .. }))
            .collect();
        let wanted: Vec<Command> = read(&case["seen"].to_string().replace(r#""kind":"left""#, r#""kind":"point""#)) // the bar knows no other
            .as_array()
            .unwrap()
            .iter()
            .map(|one| serde_json::from_value(one.clone()).unwrap())
            .collect();
        let noted = lock(&desk.noted).clone();
        let ours = json!([result, desk.done(), noted, format!("{seen:?}")]);
        (case, ours, json!([case["result"], case["done"], case["noted"], format!("{wanted:?}")]))
    }));
}

#[test]
fn it_says_the_same_about_itself() {
    let setups = cases("setups");
    compare(list(&setups).iter().map(|case| {
        let (mut settings, given) = (settings(), &case["settings"]);
        let or = |name: &str, other: &str| given[name].as_str().unwrap_or(other).to_owned();
        settings.thinking = or("thinking_level", &settings.thinking);
        settings.voice = or("voice_name", &settings.voice);
        settings.media_resolution = or("media_resolution", &settings.media_resolution).to_uppercase();
        settings.live_model = or("live_model", &settings.live_model);
        settings.proactive_video = given["proactive_video"] == true;
        (given, read(&setup(&settings, given["handle"].as_str())), case["message"].clone())
    }));
}

#[test]
fn it_asks_the_same_where_something_is() {
    let expected = cases("grounder");
    let (asked, answers) = (Arc::new(Mutex::new(vec![])), Arc::new(Mutex::new(vec![])));
    let (heard, says) = (asked.clone(), answers.clone());
    let google = Server::new(move |request, to| {
        let mut body = read(std::str::from_utf8(&request.body).unwrap());
        body["input"][0]["content"][0]["data"] = json!("");
        lock(&heard).push(json!({"path": request.path, "key": request.header("x-goog-api-key"), "body": body}));
        let answer: Value = lock(&says).remove(0);
        match answer[0].as_u64().unwrap() as u16 {
            0 => Ok(false), // it hangs up
            status => say(to, status, "", answer[1].to_string().as_bytes()),
        }
    });
    let desk = Desk::default();
    compare(list(&expected["said"]).iter().map(|case| {
        *lock(&answers) = list(&case["answers"]).clone();
        let grounder = Grounder::new(&google.at("http"), "a-key", text(&case["model"]));
        let found = grounder.locate(&desk, &window(100, 1), text(&case["wanted"]), &Leash::default());
        let ours = match found {
            Ok(it) => json!({
                "found": it.found, "x_norm": it.x as i64, "y_norm": it.y as i64, "confidence": it.sure,
                "label": it.label, "reason": it.reason,
            }),
            Err(Stop::Fault(kind)) => json!(kind),
            Err(Stop::Cut) => json!(null),
        };
        (case, json!([ours, lock(&answers).len()]), json!([case["found"], case["left"]]))
    }));
    let asked = lock(&asked);
    assert_eq!(json!([asked[0], asked[asked.len() - 1]]), expected["asked"]);
}

#[test]
fn it_hears_and_keeps_out_the_same() {
    let sounds = cases("sounds");
    let mut mixer = Mixer::new(true);
    compare(list(&sounds).iter().map(|case| {
        let (at, number) = (case[1].as_f64().unwrap(), case[3].as_i64().unwrap() as i16);
        if case[0] == false && at == 0.0 {
            mixer = Mixer::new(false);
        }
        let came = match text(&case[2]) {
            "hear" => {
                let heard = mixer.hear(&[number; HEARD], at);
                let level = heard.as_ref().map_or(0.0, |(_, level)| (level * 10_000.0).round() / 10_000.0);
                json!([heard.map(|(sound, _)| i16::from_le_bytes([sound[0], sound[1]])), level])
            }
            "say" => {
                mixer.play([number; 1500].map(i16::to_le_bytes).as_flattened().to_vec());
                Value::Null
            }
            "speak" => {
                let mut room = [1; SPOKEN];
                mixer.speak(&mut room, at);
                json!([room[0], room.iter().filter(|n| **n != 0).count()])
            }
            "clear" => {
                mixer.clear();
                Value::Null
            }
            _ => {
                mixer.mute(number != 0);
                Value::Null
            }
        };
        (case, json!([came, mixer.is_playing(at)]), json!([case[4], case[5]]))
    }));
}
