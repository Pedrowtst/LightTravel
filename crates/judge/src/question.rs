// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What goes to a service and what comes back, in the same order as in Python, because the order is part of the question.

use std::collections::BTreeSet;
use std::fmt;

use lightsuit_web::{Client, Reply, Trouble as Lost};
use serde::de::{DeserializeOwned, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::Trouble;

/// Names with something to each of them, in their own order. The same name counts once.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InOrder<T>(pub Vec<(String, T)>);

impl<T> InOrder<T> {
    pub fn get(&self, name: &str) -> Option<&T> {
        self.0.iter().find(|(other, _)| other == name).map(|(_, value)| value)
    }

    pub fn set(&mut self, name: &str, value: T) {
        match self.0.iter_mut().find(|(other, _)| other == name) {
            Some((_, there)) => *there = value,
            None => self.0.push((name.into(), value)),
        }
    }
}

impl<T: Serialize> Serialize for InOrder<T> {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.collect_map(self.0.iter().map(|(name, value)| (name, value)))
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for InOrder<T> {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct Reads<T>(InOrder<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for Reads<T> {
            type Value = InOrder<T>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("names with something to each of them")
            }
            fn visit_map<A: MapAccess<'de>>(mut self, mut all: A) -> Result<Self::Value, A::Error> {
                while let Some((name, value)) = all.next_entry::<String, T>()? {
                    self.0.set(&name, value);
                }
                Ok(self.0)
            }
        }
        from.deserialize_map(Reads(InOrder(Vec::new())))
    }
}

/// One question to a model that decides.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Question {
    /// Yes or no, and how sure.
    Noul {
        instructions: String,
    },
    Choice {
        instructions: String,
        criteria: InOrder<&'static str>,
    },
    /// Where something is.
    Box {
        instructions: String,
    },
}

impl Question {
    pub fn yes_or_no(instructions: &str) -> Question {
        Question::Noul { instructions: instructions.into() }
    }

    pub fn choice<'a>(instructions: String, options: impl IntoIterator<Item = &'a String>) -> Question {
        let mut criteria = InOrder::default();
        options.into_iter().for_each(|option| criteria.set(option, ""));
        Question::Choice { instructions, criteria }
    }
}

pub type Questions = InOrder<Question>;
/// How likely each option is.
pub type Likely = InOrder<f64>;

#[derive(Debug, Default, Deserialize)]
pub struct Answer {
    pub noul: Option<f64>,
    pub probabilities: Option<Likely>,
    pub found: Option<f64>,
    #[serde(rename = "box")]
    pub area: Option<Sides>,
}

/// As far from the left and the top as the picture is wide and high.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Sides {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
}

#[derive(Debug, Deserialize)]
pub struct Answers {
    pub answers: InOrder<Answer>,
}

/// Something that the answer has to have, by the name that Python gives to what is wrong without it.
pub fn needed<T>(what: Option<T>) -> Result<T, Trouble> {
    what.ok_or_else(|| Trouble::NoAnswer("KeyError".into()))
}

/// The best one, and of two that are equal the first.
pub fn best<'a, T: 'a>(all: impl IntoIterator<Item = &'a (T, f64)>) -> Option<&'a (T, f64)> {
    all.into_iter().reduce(|best, next| if next.1 > best.1 { next } else { best })
}

/// The same place, but this computer by its number, because lightsuit-web knows it only by that.
pub fn reachable(url: &str) -> String {
    url.replacen("//localhost:", "//127.0.0.1:", 1)
}

/// The options that were tried and did not belong together.
pub fn were_apart(apart: &BTreeSet<BTreeSet<String>>, a: &str, b: &str) -> bool {
    apart.contains(&BTreeSet::from([a.to_owned(), b.to_owned()]))
}

pub fn post(web: &Client, path: &str, body: &impl Serialize) -> Result<Reply, Trouble> {
    let body = serde_json::to_string(body).map_err(|_| Trouble::NoAnswer("ValueError".into()))?;
    web.post(path, &body).map_err(|why| match why {
        Lost::TookTooLong => Trouble::NoAnswer("ReadTimeout".into()),
        Lost::Broken(_) => Trouble::NoAnswer("ConnectError".into()),
    })
}

/// What a reply says, if it is a good one.
pub fn checked<T: DeserializeOwned>(reply: &Reply) -> Result<T, Trouble> {
    if reply.status == 429 {
        return Err(Trouble::Busy(pause_in(&String::from_utf8_lossy(&reply.body)).unwrap_or(2.0).min(30.0)));
    }
    if !(200..300).contains(&reply.status) {
        return Err(Trouble::NoAnswer("HTTPStatusError".into()));
    }
    serde_json::from_slice(&reply.body).map_err(|why| {
        let missing = why.classify() == serde_json::error::Category::Data;
        Trouble::NoAnswer(if missing { "KeyError" } else { "JSONDecodeError" }.into())
    })
}

/// Such as: Please retry in 7.5s
fn pause_in(text: &str) -> Option<f64> {
    text.match_indices("retry in ").find_map(|(at, before)| {
        let rest = &text[at + before.len()..];
        let number = &rest[..rest.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(rest.len())];
        let unit = &rest[number.len()..];
        (unit.starts_with('s') || unit.starts_with(" s")).then(|| number.parse().ok())?
    })
}
