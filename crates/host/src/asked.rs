// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What an AI asks for is JSON of any shape. This makes the best of it, such as a number out of "12", and has a word for
//! what makes no sense.

use lighttravel_eyes::Unseen;
use lighttravel_hands as hands;
use lighttravel_policy::{is_something, is_space, one_of, said};
use serde_json::Value;

/// Why a call or a step does not go on.
#[derive(Clone, Debug, PartialEq)]
pub enum No {
    /// The text tells the AI what happened and what to do next.
    Halt(String),
    Unseen(Unseen),
    /// The hands had to wait for the person, so the place has to be found once more.
    Late,
    /// What the AI has sent makes no sense. The word says in which way, such as KeyError.
    Broken(&'static str),
}

pub type Done<T> = Result<T, No>;

pub fn halt<T>(text: impl Into<String>) -> Done<T> {
    Err(No::Halt(text.into()))
}

impl From<Unseen> for No {
    fn from(why: Unseen) -> No {
        No::Unseen(why)
    }
}

impl From<hands::No> for No {
    fn from(why: hands::No) -> No {
        match why {
            hands::No::Unreachable(why) => No::Halt(why),
            hands::No::Late(_) => No::Late,
        }
    }
}

/// str(args.get(name) or "")
pub fn text(args: &Value, name: &str) -> String {
    one_of(args, name).unwrap_or_default()
}

/// str(args.get(name, ""))
pub fn any_text(args: &Value, name: &str) -> String {
    args.get(name).map_or(String::new(), said)
}

pub fn is_there(args: &Value, name: &str) -> bool {
    args.get(name).is_some_and(is_something)
}

/// Whether it is just this word.
pub fn is(args: &Value, name: &str, word: &str) -> bool {
    args.get(name).and_then(Value::as_str) == Some(word)
}

/// " ".join(text.split())
pub fn in_one_line(text: &str) -> String {
    text.split(is_space).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ")
}

pub fn strip(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// The first so many letters.
pub fn first(text: &str, most: usize) -> String {
    text.chars().take(most).collect()
}

/// float(args.get(name, default))
pub fn number(args: &Value, name: &str, default: f64) -> Done<f64> {
    args.get(name).map_or(Ok(default), float)
}

/// float(args.get(name) or 0)
pub fn number_or_none(args: &Value, name: &str) -> Done<f64> {
    args.get(name).filter(|value| is_something(value)).map_or(Ok(0.0), float)
}

pub fn float(value: &Value) -> Done<f64> {
    match value {
        Value::Number(n) => Ok(n.as_f64().unwrap_or(f64::INFINITY)),
        Value::Bool(yes) => Ok(f64::from(*yes)),
        Value::String(text) => without_lines(text).and_then(|text| text.parse().ok()).ok_or(No::Broken("ValueError")),
        _ => Err(No::Broken("TypeError")),
    }
}

/// No less than this and no more than that. Of what is no number, the least is left.
pub fn between(least: f64, value: f64, most: f64) -> f64 {
    if value.is_nan() { least } else { value.min(most).max(least) }
}

/// The nearest whole number. A half goes to the even one.
pub fn rounded(value: f64) -> Done<i64> {
    match value {
        _ if value.is_nan() => Err(No::Broken("ValueError")),
        _ if value.is_infinite() => Err(No::Broken("OverflowError")),
        _ => Ok(value.round_ties_even() as i64),
    }
}

/// A whole number, without what comes behind the point.
pub fn whole(args: &Value, name: &str, default: i64) -> Done<i64> {
    match args.get(name) {
        None => Ok(default),
        Some(Value::String(text)) => {
            let text = without_lines(text).ok_or(No::Broken("ValueError"))?;
            let digits = text.strip_prefix(['+', '-']).unwrap_or(&text);
            if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) {
                return Err(No::Broken("ValueError"));
            }
            Ok(text.parse().unwrap_or(if text.starts_with('-') { i64::MIN } else { i64::MAX }))
        }
        Some(value) => Ok(float(value)?.trunc() as i64),
    }
}

/// There may be a line between two digits, as in 1_000.
fn without_lines(text: &str) -> Option<String> {
    let text = strip(text);
    let fine = |(at, _): (usize, &str)| {
        let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
        digit(text[..at].chars().next_back()) && digit(text[at + 1..].chars().next())
    };
    text.match_indices('_').all(fine).then(|| text.replace('_', ""))
}

/// A list of numbers.
pub fn numbers(value: &Value) -> Done<Vec<f64>> {
    match value {
        Value::Array(list) => list.iter().map(float).collect(),
        Value::String(text) => text.chars().map(|c| float(&Value::String(c.into()))).collect(),
        Value::Object(fields) => fields.keys().map(|name| float(&Value::String(name.clone()))).collect(),
        _ => Err(No::Broken("TypeError")),
    }
}

/// The first letter large and all others small, as keys are written.
pub fn capitalized(text: &str) -> String {
    let mut letters = strip(text).chars();
    let first: String = letters.next().map_or(String::new(), |c| c.to_uppercase().collect());
    let mut first = first.chars();
    // Where a letter has two capitals, such as SS, only the first one is large.
    first
        .next()
        .into_iter()
        .chain(first.as_str().to_lowercase().chars())
        .chain(letters.as_str().to_lowercase().chars())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_number_can_come_in_many_ways() {
        for (value, wanted) in [
            (json!(2), Ok(2.0)),
            (json!(" 1_000.5\n"), Ok(1000.5)),
            (json!(true), Ok(1.0)),
            (json!("1__0"), Err("ValueError")),
            (json!("_1"), Err("ValueError")),
            (json!(""), Err("ValueError")),
            (json!(null), Err("TypeError")),
            (json!([1]), Err("TypeError")),
        ] {
            assert_eq!(float(&value), wanted.map_err(No::Broken), "{value}");
        }
        for (value, wanted) in [
            (json!(2.9), Ok(2)),
            (json!("7"), Ok(7)),
            (json!("2.5"), Err("ValueError")),
            (json!("-99999999999999999999"), Ok(i64::MIN)),
            (json!(1e300), Ok(i64::MAX)),
            (json!({}), Err("TypeError")),
        ] {
            assert_eq!(whole(&json!({"n": value}), "n", 1), wanted.map_err(No::Broken));
        }
        assert_eq!((number(&json!({}), "n", 3.0), number_or_none(&json!({"n": null}), "n")), (Ok(3.0), Ok(0.0)));
        assert_eq!([" ctrl ", "F5", "ßa", "", "éA"].map(capitalized), ["Ctrl", "F5", "Ssa", "", "Éa"]);
    }
}
