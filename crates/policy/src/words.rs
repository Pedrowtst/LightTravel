// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Finds words in a text, whatever their capitals are, and turns values into text.

use std::fmt::Write;

use serde_json::Value;

use crate::letters::{LETTERS, SEEN};

/// The names of command interpreters. Where a ~ is, there can be any number of spaces.
#[rustfmt::skip]
const TERMINAL: &[&str] = &[
    "power~shell", "pwsh", "cmd", "wt", "windows~terminal", "terminal", "command prompt", "prompt de comando", "conhost",
    "wsl", "git bash", "bash", "cscript", "wscript", "mshta", "rundll32",
];

/// For the names of apps, windows and buttons.
pub fn names_a_terminal(text: &str) -> bool {
    found(text, TERMINAL)
}

/// Whether one of these words stands there by itself, and not as a part of another one.
pub fn found(text: &str, words: &[&str]) -> bool {
    let mut before = None;
    text.char_indices().any(|(at, c)| {
        let begins = !before.replace(c).is_some_and(is_letter);
        let ends = |rest: &str| !rest.starts_with(is_letter);
        begins && words.iter().any(|word| starts(&text[at..], word).is_some_and(ends))
    })
}

#[rustfmt::skip]
const NOT: &[&str] = &[
    "don't", "don’t", "dont", "not", "never", "no", "without", "before", "until", "não", "nao", "nunca", "sem", "antes",
    "nem",
];

/// Whether somebody asks for one of these, and does not say that it shall not happen. Their last word on it counts.
pub fn asked_for(text: &str, words: &[&str]) -> bool {
    let mut before = None;
    let last = text.char_indices().filter(|(at, c)| {
        let begins = !before.replace(*c).is_some_and(is_letter);
        begins && words.iter().any(|word| starts(&text[*at..], word).is_some_and(|rest| !rest.starts_with(is_letter)))
    });
    let Some((at, _)) = last.last() else { return false };
    let its_sentence = text[..at].rsplit(['.', ',', ';', '!', '?', '\n']).next().unwrap_or_default();
    !its_sentence.split(is_space).filter(|word| !word.is_empty()).rev().take(3).any(|word| found(word, NOT))
}

/// What comes after this word, if the text begins with it. The word is written in small letters.
pub fn starts<'a>(text: &'a str, word: &str) -> Option<&'a str> {
    word.chars().try_fold(text, |rest, wanted| match wanted {
        '~' => Some(rest.trim_start_matches(is_space)),
        _ => rest.strip_prefix(|c| small(c) == wanted),
    })
}

/// These four are the only letters beyond ASCII that count as one of ours when capitals do not matter.
fn small(c: char) -> char {
    match c {
        'İ' | 'ı' => 'i',
        'ſ' => 's',
        '\u{212a}' => 'k', // the sign for Kelvin
        _ => c.to_ascii_lowercase(),
    }
}

/// What a word is made of: letters and digits of all scripts, and the line below.
pub fn is_letter(c: char) -> bool {
    is_in(&LETTERS, c)
}

/// The places where the signs of a table begin and end, from how far it is from each to the next.
pub const fn places<const N: usize>(mut steps: [u32; N]) -> [u32; N] {
    let mut i = 1;
    while i < N {
        steps[i] += steps[i - 1];
        i += 1;
    }
    steps
}

fn is_in(table: &[u32], c: char) -> bool {
    table.partition_point(|&place| place <= c as u32) % 2 == 1
}

/// Four more signs count as a space than Rust has.
pub fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\x1c'..='\x1f').contains(&c)
}

/// Neither empty, nor zero, nor false.
pub fn is_something(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(yes) => *yes,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(list) => !list.is_empty(),
        Value::Object(fields) => !fields.is_empty(),
    }
}

/// The text of a field, if there is something in it.
pub fn one_of(args: &Value, name: &str) -> Option<String> {
    args.get(name).filter(|value| is_something(value)).map(said)
}

/// A value as text. An AI can send anything, and a name inside of a list is a name as well.
pub fn said(value: &Value) -> String {
    match value {
        Value::Null => "None".into(),
        Value::Bool(yes) => if *yes { "True" } else { "False" }.into(),
        Value::String(text) => text.clone(),
        Value::Number(n) => n.to_string(),
        Value::Array(list) => format!("[{}]", list.iter().map(quoted).collect::<Vec<_>>().join(", ")),
        Value::Object(fields) => {
            let one = |(name, value)| format!("{}: {}", quoted(&Value::String(String::clone(name))), quoted(value));
            format!("{{{}}}", fields.iter().map(one).collect::<Vec<_>>().join(", "))
        }
    }
}

/// The same, but a text has quotes around it, and nothing in it that could not be seen.
pub fn quoted(value: &Value) -> String {
    let Value::String(text) = value else { return said(value) };
    let quote = if text.contains('\'') && !text.contains('"') { '"' } else { '\'' };
    let mut out = String::from(quote);
    for c in text.chars() {
        match c {
            '\n' => out += "\\n",
            '\r' => out += "\\r",
            '\t' => out += "\\t",
            '\\' => out += "\\\\",
            _ if c == quote => out.extend(['\\', c]),
            '\'' | '"' => out.push(c),
            _ if is_in(&SEEN, c) => out.push(c),
            ..='\u{ff}' => _ = write!(out, "\\x{:02x}", c as u32),
            ..='\u{ffff}' => _ = write!(out, "\\u{:04x}", c as u32),
            _ => _ = write!(out, "\\U{:08x}", c as u32),
        }
    }
    out.push(quote);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sign_is_what_it_has_always_been() {
        let recorded: Value = serde_json::from_str(include_str!("../tests/expected/policy.json")).unwrap();
        for (name, table) in [("letters", &LETTERS[..]), ("seen", &SEEN)] {
            let all = ('\0'..=char::MAX).filter(|c| is_in(table, *c)).map(|c| u64::from(u32::from(c)));
            assert_eq!(recorded[name], all.sum::<u64>(), "{name}");
        }
    }
}
