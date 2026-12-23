// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! A small service on this computer that answers like each of the three kinds. It gives the judges the same replies as
//! those in Python have got (see tests/expected/make.py), and what they ask has to be the same to the last byte.

use std::collections::{BTreeMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;

use lightsuit_sight::Image;
use serde_json::{Value, json};

use super::*;
use crate::chat::Chat;
use crate::decide::Decider;

#[derive(Default)]
struct Talk {
    /// So many questions have to be there before one gets an answer.
    together: usize,
    replies: VecDeque<(u16, String)>,
    asked: Vec<Value>,
}

/// Its address, and what is said there.
fn service() -> (String, Arc<Mutex<Talk>>) {
    let (door, talk) = (TcpListener::bind("127.0.0.1:0").unwrap(), Arc::<Mutex<Talk>>::default());
    let (address, talks) = (door.local_addr().unwrap().to_string(), talk.clone());
    thread::spawn(move || {
        for line in door.incoming().flatten() {
            let talk = talks.clone();
            thread::spawn(move || while answer(&line, &talk).is_some() {});
        }
    });
    (address, talk)
}

fn answer(line: &TcpStream, talks: &Mutex<Talk>) -> Option<()> {
    let (mut from, mut first, mut headers) = (BufReader::new(line), String::new(), BTreeMap::new());
    from.read_line(&mut first).ok().filter(|size| *size > 0)?;
    for header in from.by_ref().lines() {
        let header = header.ok()?;
        let Some((name, value)) = header.split_once(": ") else { break };
        headers.insert(name.to_lowercase(), value.to_owned());
    }
    let mut body = vec![0; headers.get("content-length").map_or(0, |length| length.parse().unwrap())];
    from.read_exact(&mut body).ok()?;
    headers.retain(|name, _| ["x-goog-api-key", "authorization", "content-type"].contains(&name.as_str()));
    let (how, path) = first.split_once(' ')?;
    let body = without_pictures(&String::from_utf8(body).unwrap());
    let mut talk = talks.lock().unwrap();
    talk.asked.push(json!({"method": how, "path": path.split(' ').next(), "headers": headers, "body": body}));
    while talk.asked.len() < talk.together {
        drop(talk);
        thread::yield_now();
        talk = talks.lock().unwrap();
    }
    let (status, text) = talk.replies.pop_front().unwrap_or((599, "nobody expected this question".into()));
    let whole = format!("HTTP/1.1 {status} So\r\nContent-Length: {}\r\n\r\n{text}", text.len());
    (&*line).write_all(whole.as_bytes()).ok() // at once, or the network waits between its parts
}

/// Python makes its files of pictures with another encoder, and for Google in another format.
fn without_pictures(body: &str) -> String {
    let mut body = body.replace("image/webp", "image/jpeg");
    for before in ["\"data\":\"", ";base64,"] {
        if let Some(at) = body.find(before).map(|at| at + before.len()) {
            let end = at + body[at..].find('"').unwrap();
            body.replace_range(at..end, "");
        }
    }
    body
}

fn list(v: &Value) -> &[Value] {
    v.as_array().unwrap()
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap()
}

fn texts(v: &Value) -> Vec<String> {
    list(v).iter().map(|text| text.as_str().unwrap().into()).collect()
}

fn size(v: &Value) -> (usize, usize) {
    (v[0].as_u64().unwrap() as usize, v[1].as_u64().unwrap() as usize)
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

/// The judge that Python had, but at the address of our own service.
fn judge(who: &Value, address: &str) -> Box<dyn Judge> {
    let [url, model, key] = ["url", "model", "key"].map(|name| text(&who[name]));
    let host = url.split('/').nth(2).unwrap_or_default();
    let here = if host.is_empty() { String::new() } else { url.replace("https:", "http:").replace(host, address) };
    match text(&who["kind"]) {
        "gemini" => Box::new(Decider::gemini_at(&format!("http://{address}/v1beta"), key, model)),
        "local" => Box::new(Decider::local(&here, model, key)),
        _ => Box::new(Chat::new(&here, model, key)),
    }
}

fn asks(judge: &dyn Judge, call: &Value) -> Option<Result<Choice, Trouble>> {
    let (wide, high) = if call["view"].is_array() { size(&call["view"]) } else { (1, 1) };
    let picture = Image::new(vec![0; wide * high * 4], wide, high);
    let (rule, screen) = (call["rule"].as_str().unwrap_or(""), call["screen"].as_str().unwrap_or(""));
    let options = if call["options"].is_array() { texts(&call["options"]) } else { vec![] };
    Some(match text(&call["do"]) {
        "pick" => judge.pick(rule, screen, &options),
        "pairs" => {
            let apart = call["apart"].as_array().into_iter().flatten();
            let apart = apart.map(|pair| texts(pair).into_iter().collect()).collect();
            judge.pairs(rule, screen, &options, &apart)
        }
        "find" => judge.find(rule, &Map::new(picture.view())),
        "answer" => judge.answer(rule, &options, &Map::photo(picture.view())),
        _ => {
            judge.warm();
            return None;
        }
    })
}

#[test]
fn every_judge_asks_and_decides_as_in_python() {
    let expected: Value = serde_json::from_str(include_str!("../tests/expected/judges.json")).unwrap();
    let mut count = 0;
    for who in list(&expected["judges"]) {
        let (address, talk) = service();
        let judge = judge(who, &address);
        for call in list(&who["calls"]) {
            let reply = |reply: &Value| (reply[0].as_u64().unwrap() as u16, text(&reply[1]).to_owned());
            let replies = list(&call["replies"]).iter().map(reply).collect();
            *talk.lock().unwrap() = Talk { replies, ..Default::default() };
            let answer = asks(&*judge, call);
            let asked = std::mem::take(&mut talk.lock().unwrap().asked);
            let wanted = list(&call["sent"]).iter().map(|sent| {
                let mut sent = sent.clone();
                sent["body"] = without_pictures(text(&sent["body"])).into();
                sent
            });
            assert_eq!(asked, wanted.collect::<Vec<_>>(), "{call}");
            count += asked.len();
            match answer {
                None => {}
                Some(Err(Trouble::Busy(seconds))) => assert_eq!(call["busy"], seconds, "{call}"),
                Some(Err(Trouble::NoAnswer(why))) => assert_eq!(call["trouble"], why, "{call}"),
                Some(Ok(choice)) => {
                    let wanted = &call["choice"];
                    let clicks: Vec<Vec<String>> = list(&wanted["clicks"]).iter().map(texts).collect();
                    assert_eq!((&choice.clicks, choice.rival.as_str()), (&clicks, text(&wanted["rival"])), "{call}");
                    assert!(close(choice.sure, wanted["sure"].as_f64().unwrap()), "{choice:?} {call}");
                    let area = choice.area.map(|(left, top, width, height)| [left, top, width, height]);
                    let sides = |v: &Value| list(v).iter().map(|side| side.as_f64().unwrap()).collect::<Vec<_>>();
                    let wanted = wanted["area"].is_array().then(|| sides(&wanted["area"]));
                    assert!(area.is_some() == wanted.is_some(), "{choice:?} {call}");
                    let sides = area.into_iter().flatten().zip(wanted.into_iter().flatten());
                    assert!(sides.into_iter().all(|(a, b)| close(a, b)), "{choice:?} {call}");
                }
            }
        }
        // The service here has another address, so only a judge at the real one has the right name.
        let [url, model] = ["url", "model"].map(|name| text(&who[name]));
        if text(&who["kind"]) == "chat" {
            assert_eq!(Chat::new(url, model, "").name(), text(&who["name"]));
        } else {
            assert_eq!(judge.name(), text(&who["name"]));
        }
    }
    assert!(count > 120, "{count}");
}

#[test]
fn a_picture_with_a_ruler() {
    let view = Map::new(Image::new(vec![0; 600 * 300 * 4], 600, 300).view());
    let last = |names: &[String]| names.last().unwrap().clone();
    assert_eq!((last(&view.columns), last(&view.rows)), ("P".into(), "8".into()), "as many as fit its shape");
    assert_eq!(view.field("C2"), (75.0, 37.5, 37.5, 37.5));
    assert!(["", "C", "C9", "Z1", "🦊"].iter().all(|name| view.field(name) == (0.0, 0.0, 0.0, 0.0)));
    let (sheet, photo) = (view.sheet(), Map::photo(view.small(600).view()).sheet());
    assert_eq!((sheet.width, sheet.height), (256 + 36, 128 + 36));
    assert_eq!((photo.width, photo.height), (512, 256), "without a ruler around it");
    let inside = |x: usize, y: usize| sheet.view().color(x, y);
    assert_eq!([inside(18, 18), inside(273, 145)], [(0, 0, 0); 2]);
    assert_eq!([inside(17, 18), inside(274, 145), inside(0, 0)], [(255, 255, 255); 3]);
}

/// Windows has another font than Python, but the letters are as large and stand at the same places.
#[test]
fn the_ruler_is_the_same() {
    let expected: Value = serde_json::from_str(include_str!("../tests/expected/judges.json")).unwrap();
    for case in list(&expected["rulers"]) {
        let ((wide, high), sheet_size) = (size(&case["size"]), size(&case["sheet"]));
        let sheet = Map::new(Image::new(vec![255; wide * high * 4], wide, high).view()).sheet();
        assert_eq!((sheet.width, sheet.height), sheet_size);
        for mark in list(&case["marks"]) {
            let [left, top, right, bottom] = [1, 2, 3, 4].map(|i| mark[i].as_f64().unwrap());
            let around = sheet.view();
            let (x, y) = (((left + right) / 2.0) as usize, ((top + bottom) / 2.0) as usize);
            let (from_x, from_y) = (x.saturating_sub(8), y.saturating_sub(8));
            let part = around.part(from_x, from_y, x + 8, y + 8);
            let dark = |x: usize, y: usize| part.color(x, y).0 < 165;
            let (mut xs, mut ys) = (vec![], vec![]);
            for (x, y) in
                (0..part.height).flat_map(|y| (0..part.width).map(move |x| (x, y))).filter(|(x, y)| dark(*x, *y))
            {
                xs.push((from_x + x) as f64);
                ys.push((from_y + y) as f64);
            }
            assert!(!xs.is_empty(), "nothing is written there: {mark}");
            let ends = |all: &[f64]| {
                all.iter().fold((f64::MAX, 0.0f64), |(least, most), n| (least.min(*n), most.max(*n + 1.0)))
            };
            let ((l, r), (t, b)) = (ends(&xs), ends(&ys));
            let off = [(l + r) - (left + right), (t + b) - (top + bottom)].map(|off| (off / 2.0).abs());
            assert!(off.iter().all(|off| *off <= 1.5), "{mark} is at {l},{t} to {r},{b}");
            assert!(((b - t) - (bottom - top)).abs() <= 2.0, "{mark} is at {l},{t} to {r},{b}");
        }
    }
}

#[test]
fn the_address_says_which_kind_it_is() {
    let made = |url: &str, key: &str| {
        let settings =
            Settings { quick_url: url.into(), quick_model: "m".into(), gemini_key: key.into(), ..Default::default() };
        judge_of(&settings).map(|judge| judge.name().to_owned())
    };
    assert_eq!(made("http://127.0.0.1:8080/v1/systemone", "key").as_deref(), Some("m"));
    assert_eq!(made("http://127.0.0.1:11434/v1", "key").as_deref(), Some("m on this computer"));
    assert_eq!(made("https://api.example.com/v1", "").as_deref(), Some("m"));
    assert_eq!(made("", "key").as_deref(), Some("Gemini"));
    assert_eq!(made("", ""), None);
}

#[test]
fn this_computer_has_two_names() {
    let (address, talk) = service();
    let url = format!("http://{}/v1", address.replace("127.0.0.1", "localhost"));
    talk.lock().unwrap().replies.push_back((200, r#"{"choices": [{"message": {"content": "hot"}}]}"#.into()));
    let judge = Chat::new(&url, "m", "");
    assert_eq!(
        (judge.name(), judge.pick("r", "hot", &["hot".into()])),
        ("m on this computer", Ok(Choice::of([["hot"]], 1.0)))
    );
    assert_eq!(question::reachable("http://localhost:80/v1"), "http://127.0.0.1:80/v1");
}

#[test]
fn nobody_there_is_no_answer() {
    let judge = Decider::local("http://127.0.0.1:9/v1/systemone", "", "");
    assert_eq!(judge.pick("r", "hot", &["hot".into()]), Err(Trouble::NoAnswer("ConnectError".into())));
}

/// In Python, two questions that are refused at the same moment give up two ways to ask, though only one was refused.
#[test]
fn two_questions_refused_at_once_give_up_only_one_way() {
    let (address, talk) = service();
    let good = || (200, r#"{"choices": [{"message": {"content": "hot"}}]}"#.to_owned());
    let refused = || (400, String::new());
    let replies = [refused(), refused(), good(), good()].into();
    *talk.lock().unwrap() = Talk { together: 2, replies, ..Default::default() };
    let judge = Chat::new(&format!("http://{address}/v1"), "m", "");
    let ask = || judge.pick("r", "hot", &["hot".into()]);
    thread::scope(|both| [both.spawn(ask), both.spawn(ask)].map(|one| assert!(one.join().unwrap().is_ok())));
    let asked = std::mem::take(&mut talk.lock().unwrap().asked);
    let second_way = asked.iter().filter(|asked| text(&asked["body"]).contains("max_completion_tokens"));
    assert_eq!((asked.len(), second_way.count()), (4, 2), "{asked:?}");
    talk.lock().unwrap().replies = [(200, r#"{"choices": []}"#.to_owned()), good()].into();
    talk.lock().unwrap().together = 0;
    assert!(matches!(ask(), Err(Trouble::NoAnswer(_))), "nothing to choose from is no answer");
    assert!(ask().is_ok());
}
