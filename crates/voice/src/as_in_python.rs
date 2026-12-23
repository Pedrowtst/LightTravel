// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Asks the same as the Python version was asked (see tests/expected/make.py), and compares the answers.

use serde_json::{Value, json};

use crate::asked::{STOP_WORDS, local_request, named_marks, object_request};
use crate::dialogue::{INSTRUCTIONS, Turn};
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
