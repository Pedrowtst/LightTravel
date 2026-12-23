// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The tool that measures quick models, with replies that are made up. For the same seed it has to ask the same as ever and
//! to say the same about it, or nobody could compare its numbers. The Python version of commit RECORDED wrote it down.

#[path = "../examples/models.rs"]
#[allow(dead_code)]
mod models;
mod server;

use std::sync::Mutex;

use lightsuit_settings::Settings;
use models::{Random, Wish, lit_square, run};
use serde_json::{Value, json};
use server::{Talk, service, without_pictures};

const HERE: &str = "http://127.0.0.1:1"; // stands for the service

fn expected() -> Value {
    serde_json::from_str(include_str!("expected/models.json")).unwrap()
}

fn list(v: &Value) -> &[Value] {
    v.as_array().unwrap()
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap()
}

/// Times differ from one run to the next.
fn without_times(said: &str) -> String {
    let (first, rest) = said.split_once(" ms").unwrap_or((said, ""));
    if first.len() == said.len() {
        return said.into();
    }
    format!("{}# ms{}", first.trim_end_matches(|c: char| c.is_ascii_digit()), without_times(rest))
}

#[test]
fn it_asks_and_counts_as_recorded() {
    for case in list(&expected()["runs"]) {
        let (address, talk) = service();
        let here = |text: &str| text.replace(HERE, &format!("http://{address}"));
        let replies = list(&case["replies"]).iter();
        let replies = replies.map(|reply| (reply[0].as_u64().unwrap() as u16, text(&reply[1]).to_owned())).collect();
        *talk.lock().unwrap() = Talk { replies, ..Default::default() };
        let of = |name: &str| here(text(&case["settings"][name]));
        let settings = Settings {
            quick_url: of("quick_url"),
            quick_model: of("quick_model"),
            quick_key: of("quick_key"),
            gemini_key: of("gemini_api_key"),
            ..Default::default()
        };
        let wish = Wish::of(list(&case["words"]).iter().map(|word| here(text(word)))).unwrap();
        let (mut said, waited) = (String::new(), Mutex::new(vec![]));
        run(&wish, &settings, &mut |line| said += &(line + "\n"), &|seconds| waited.lock().unwrap().push(seconds));
        assert_eq!(without_times(&said), here(text(&case["said"])), "{}", case["words"]);
        assert_eq!(json!(*waited.lock().unwrap()), case["waited"], "{}", case["words"]);
        let sent = list(&case["sent"]).iter().map(|sent| {
            let mut sent = sent.clone();
            sent["body"] = without_pictures(text(&sent["body"])).into();
            sent
        });
        assert_eq!(talk.lock().unwrap().asked, sent.collect::<Vec<_>>(), "{}", case["words"]);
    }
}

#[test]
fn the_lit_square_is_the_same() {
    for case in list(&expected()["pictures"]) {
        let (picture, field) = lit_square(&mut Random::new(case["seed"].as_i64().unwrap()));
        let bytes = picture.view().rows().flat_map(|row| row.as_flattened());
        let sum: u64 = bytes.zip(1..).map(|(byte, place)| u64::from(*byte) * place).sum();
        assert_eq!((json!(field), json!(sum)), (case["field"].clone(), case["sum"].clone()));
    }
}

#[test]
fn words_that_it_does_not_know() {
    let wish = |words: &str| Wish::of(words.split(' ').map(String::from)).err();
    assert_eq!(wish("--seed 3 a b@c"), None);
    assert_eq!(wish("--fast").as_deref(), Some("unrecognized arguments: --fast"));
    assert_eq!(wish("--cards").as_deref(), Some("argument --cards: expected one argument"));
    assert_eq!(wish("--cards=many").as_deref(), Some("argument --cards: invalid int value: 'many'"));
}
