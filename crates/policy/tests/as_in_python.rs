// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The same calls through the rules of both versions. See expected/make.py for those of Python.

use lightsuit_policy::*;
use serde_json::{Value, json};

fn cases(name: &str) -> Vec<Value> {
    let mut all: Value = serde_json::from_str(include_str!("expected/policy.json")).unwrap();
    serde_json::from_value(all[name].take()).unwrap()
}

#[test]
fn the_same_calls_are_refused_and_asked_about() {
    for case in cases("calls") {
        let (tool, args) = (case[0].as_str().unwrap(), &case[1]);
        // What Python fails at is never done there, so here it is refused.
        assert_eq!(blocked(tool, args), case[2].as_bool().unwrap_or(true), "blocked: {case}");
        assert_eq!(sensitive(tool, args), case[3].as_bool().unwrap_or(true), "sensitive: {case}");
        if let Some(text) = case[4].as_str() {
            assert_eq!(review_text(tool, args), text, "{case}");
        }
    }
}

#[test]
fn the_same_letters_make_a_word() {
    let mut all: Value = serde_json::from_str(include_str!("expected/policy.json")).unwrap();
    let python = String::from(all["letters"].take().as_str().unwrap());
    let number = |text: &str| u32::from_str_radix(text, 16).unwrap();
    let mut next = 0;
    let parts =
        python.split(' ').map(|part| part.split_once('-').unwrap()).map(|(first, last)| (number(first), number(last)));
    for (first, last) in parts.chain([(char::MAX as u32 + 1, 0)]) {
        let is = |n: u32| char::from_u32(n).map(is_letter);
        assert_eq!(
            (next..first).find(|&n| is(n) == Some(true)),
            None,
            "Rust knows more letters now. Run expected/make.py"
        );
        assert_eq!((first..=last).find(|&n| is(n) == Some(false)), None);
        next = last + 1;
    }
}

#[test]
fn the_same_requests_need_no_model() {
    for case in cases("requests") {
        let norm = |_: &str| case[1].as_str().unwrap().to_owned();
        let found = local_request(case[0].as_str().unwrap(), norm).map(|(tool, args)| json!([tool, args]));
        assert_eq!(found.unwrap_or_default(), case[2], "{case}");
    }
}

#[test]
fn the_same_marks_make_sense() {
    for case in cases("marks") {
        assert_eq!(validate_marks(&case[0]).err(), case[1].as_str(), "{case}");
    }
}
