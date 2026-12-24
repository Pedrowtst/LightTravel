// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Takes the place of the quick model, at an address of its own, as any model can. It finds what is lit, knows which cards
//! belong together, and remembers what it was shown.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::patience::{Done, locked};
use crate::picture::{Picture, is_like};
use crate::server::{Answer, Server};

/// The cards, as they are written there. What belongs together has a - in between.
const PAIRS: &str = include_str!("../../app/src/pairs.rs");
const LIT: [u8; 3] = [0x00, 0xD5, 0xF5];
/// Letters above the picture and numbers beside it, which LightTravel adds.
const EDGE: usize = 18;

#[derive(Clone, Default)]
pub struct Shown {
    /// How much of each picture is bright.
    pub bright: Vec<f64>,
    pub words: Vec<String>,
    /// How often something was misread, so that no card belonged to the first one.
    pub guesses: usize,
}

pub struct Model {
    pub address: String,
    shown: Arc<Mutex<Shown>>,
    _server: Server,
}

impl Model {
    pub fn open() -> Done<Model> {
        let (shown, partners) = (Arc::new(Mutex::new(Shown::default())), partners(PAIRS));
        let own = shown.clone();
        let server = Server::open(move |asked| match answer(&asked.body, &partners, &own) {
            Some(said) => {
                let said = json!({"choices": [{"message": {"content": said}, "finish_reason": "stop"}]});
                Answer(200, "application/json", said.to_string().into_bytes())
            }
            None => Answer(400, "", vec![]),
        })?;
        Ok(Model { address: format!("{}/v1", server.address), shown, _server: server })
    }

    /// All that it has been shown until now.
    pub fn shown(&self) -> Shown {
        locked(&self.shown).clone()
    }
}

fn answer(body: &[u8], partners: &HashMap<&str, &str>, shown: &Mutex<Shown>) -> Option<String> {
    let asked: Value = serde_json::from_slice(body).ok()?;
    let asked = &asked["messages"].as_array()?.last()?["content"];
    if let Some(words) = asked.as_str() {
        let mut shown = locked(shown);
        shown.words.push(words.into());
        return Some(reads(words, partners, &mut shown.guesses));
    }
    let (_, picture) = asked[1]["image_url"]["url"].as_str()?.split_once(',')?;
    let (said, bright) = sees(&Picture::read(picture).ok()?.inside(EDGE));
    locked(shown).bright.push(bright);
    Some(said)
}

/// The lit square, such as C7, and how much of the picture is bright.
fn sees(picture: &Picture) -> (String, f64) {
    let bright = picture.rows().flatten().filter(|pixel| pixel.iter().all(|part| *part > 150)).count();
    let bright = bright as f64 / (picture.width * picture.height).max(1) as f64;
    let (columns, rows) = picture.count(|pixel| is_like(pixel, LIT, 60));
    let many: usize = rows.iter().sum();
    if many == 0 {
        return ("none".into(), bright);
    }
    let square = |counts: &[usize]| {
        let middle = counts.iter().enumerate().map(|(i, count)| i * count).sum::<usize>() as f64 / many as f64;
        let squares = (16.0 * counts.len() as f64 / picture.width.max(picture.height) as f64).round_ties_even();
        (middle * squares / counts.len() as f64) as u8
    };
    (format!("{}{}", char::from(b'A' + square(&columns)), square(&rows) + 1), bright)
}

/// The card that belongs with the first one, or all of them, each with its other one.
fn reads(asked: &str, partners: &HashMap<&str, &str>, guesses: &mut usize) -> String {
    let (rule, screen) = asked.split_once("\nScreen:\n").unwrap_or((asked, ""));
    let cards: Vec<&str> = screen.split('\n').flat_map(|line| line.split(" | ")).collect();
    if rule.contains("first line") {
        let other = partner(cards[0], partners);
        if cards.contains(&&*other) {
            return other;
        }
        *guesses += 1; // something was misread, and a guess brings new cards
        return cards[cards.len() - 1].into();
    }
    let there: HashSet<&str> = cards.iter().copied().filter(|card| !card.is_empty()).collect();
    let both = cards.iter().map(|card| (card, partner(card, partners)));
    let both: Vec<_> =
        both.filter(|(_, other)| there.contains(&**other)).map(|(card, other)| format!("{card} = {other}")).collect();
    if both.is_empty() { "none".into() } else { both.join("\n") }
}

fn partner(card: &str, partners: &HashMap<&str, &str>) -> String {
    let sum = || {
        let [a, what, b] = card.split(' ').collect::<Vec<_>>()[..] else { return None };
        let (a, b): (i64, i64) = (a.parse().ok()?, b.parse().ok()?);
        match what {
            "times" => Some(a * b),
            "plus" => Some(a + b),
            "minus" => Some(a - b),
            _ => None,
        }
    };
    sum().map_or_else(|| partners.get(card).copied().unwrap_or_default().into(), |sum| sum.to_string())
}

/// Each card with the one that belongs to it.
fn partners(text: &str) -> HashMap<&str, &str> {
    let words = text.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '-'));
    let pairs = words.filter_map(|word| word.split_once('-')).filter(|(a, b)| !a.is_empty() && !b.is_empty());
    pairs.filter(|(_, b)| !b.contains('-')).flat_map(|(a, b)| [(a, b), (b, a)]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_knows_what_belongs_together() {
        let partners = partners(PAIRS);
        for (card, other) in [("hot", "cold"), ("Paris", "France"), ("livro", "book"), ("12 times 7", "84")] {
            assert_eq!(partner(card, &partners), other);
        }
        assert_eq!((&*partner("30 minus 6", &partners), &*partner("hut", &partners)), ("24", ""));
        assert!(partners.len() > 230, "{}", partners.len());
    }

    #[test]
    fn it_answers_as_a_model_would() {
        let (partners, mut guesses) = (partners(PAIRS), 0);
        let mut said = |asked: &str| reads(asked, &partners, &mut guesses);
        assert_eq!(said("The first line is a card.\nScreen:\nhot\nday | cold | Paris"), "cold");
        assert_eq!(
            said("Every card belongs with one.\nScreen:\nhot | France\nx | Paris"),
            "France = Paris\nParis = France"
        );
        assert_eq!(said("Every card belongs with one.\nScreen:\nhot | x"), "none");
        assert_eq!(said("The first line is a card.\nScreen:\nhqt\nday | cold"), "cold");
        assert_eq!(guesses, 1);
    }
}
