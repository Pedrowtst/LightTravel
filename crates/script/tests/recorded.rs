// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Programs, and what can be seen of each: what it notes, how it ends, and what is left of it. Most of them were made by
//! chance. The Python version of commit c815b32 said the same about all of them, but a few mistakes in other words.

use std::collections::HashMap;

mod desk;

const HEAD: &str = "from collections import deque, Counter, defaultdict\nimport heapq, itertools, collections, math\ndef f(v): return v\n";

/// Tells of all that differ, because the first one alone seldom says why.
fn compare(kind: &str, says: impl Fn(&str) -> String) {
    let mut all: HashMap<String, Vec<[String; 2]>> =
        serde_json::from_str(include_str!("expected/programs.json")).unwrap();
    let (all, mut different) = (all.remove(kind).unwrap(), vec![]);
    for [program, wanted] in &all {
        let said = says(program);
        if said != *wanted {
            different.push(format!("{program}\n--- says\n{said}\n--- and should say\n{wanted}"));
        }
    }
    let some = different[..different.len().min(9)].join("\n\n");
    assert!(different.is_empty(), "{} of {} say something else\n\n{some}", different.len(), all.len());
}

#[test]
fn every_word_and_every_sign() {
    compare("small", |program| {
        let said = desk::everything(&format!("{HEAD}{program}"));
        said.split_once("\ncheck: fine\n").unwrap().1.replacen("\nbroke: 0", "", 1)
    });
}

#[test]
fn every_mistake_has_the_name_that_an_except_expects() {
    const NAMES: [&str; 6] =
        ["IndexError", "KeyError", "ZeroDivisionError", "AttributeError", "TypeError", "ValueError"];
    let excepts: String = NAMES.iter().map(|name| format!("\nexcept {name}: note('{name}')")).collect();
    compare("kinds", |program| {
        let said = desk::everything(&format!("{HEAD}try:\n    {}{excepts}", program.replace('\n', "\n    ")));
        said.split("note: ").nth(1).unwrap_or(&said).split(' ').next().unwrap().into()
    });
}

#[test]
fn whole_programs() {
    compare("whole", desk::everything);
}

#[test]
fn what_cannot_be_read() {
    compare("refused", |program| desk::everything(program).trim_start_matches("!! ").into());
}
