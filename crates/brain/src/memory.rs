// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What was said and done before, in a few words, so that a new request knows what it goes on with. There is nothing from the
//! screen in it.
//!
//! All minds share it, because one of them may go on with what another one has begun.

use std::collections::HashMap;

use crate::{ANSWER, Thought};

const REMEMBERED: usize = 16; // lines of it
const PERSON: &str = "The person";

#[derive(Default)]
pub struct Memory {
    /// The number of the line, who, and what.
    lines: Vec<(u64, &'static str, String)>,
    count: u64,
    /// Up to which line each mind was there itself.
    known: HashMap<String, u64>,
}

impl Memory {
    /// The person says this to a mind. What was before comes back, as a text for it. remembers: it still knows its own last
    /// conversation, so it only gets what has happened without it.
    pub fn hears(&mut self, mind: &str, remembers: bool, words: &str) -> Option<String> {
        // They were only taking a breath, and now all of the sentence is there. Or somebody else takes it over.
        self.lines.pop_if(|(_, who, before)| *who == PERSON && goes_on(before, words));
        let known = self.known.get(mind).copied().filter(|_| remembers).unwrap_or(0);
        let news = self.lines.iter().filter(|(number, ..)| *number > known);
        let news: Vec<_> = news.map(|(_, who, what)| format!("{who}: {what}")).collect();
        self.add(mind, PERSON, words);
        let begins = if known == 0 { "What was before:" } else { "Meanwhile:" };
        (!news.is_empty()).then(|| format!("{begins}\n{}", news.join("\n")))
    }

    /// They say more, while that mind is at it.
    pub fn hears_more(&mut self, mind: &str, words: &str) {
        self.add(mind, PERSON, words);
    }

    /// LightTravel has done something for them without any mind.
    pub fn did(&mut self, what: &str) {
        self.hears("", false, what);
        self.add("", "You did", what);
    }

    pub fn thinks(&mut self, mind: &str, thought: &Thought) {
        for call in &thought.calls {
            let said = |name: &str| call.args.as_ref()?[name].as_str().map(str::trim).filter(|text| !text.is_empty());
            match (call.tool == ANSWER, said("text"), said("about")) {
                (true, Some(text), _) => self.add(mind, "You", text),
                (false, _, Some(about)) if call.tool != crate::DEEPER => self.add(mind, "You did", about),
                _ => {}
            }
        }
        if thought.calls.is_empty() && !thought.words.trim().is_empty() {
            self.add(mind, "You", thought.words.trim());
        }
    }

    /// How much there is up to now, for forgets().
    pub fn count(&self) -> u64 {
        self.count
    }

    /// Nobody has seen what LightTravel had in mind since then, so it has not said it. What the person has said counts.
    pub fn forgets(&mut self, since: u64) {
        self.lines.retain(|(number, who, _)| *number <= since || *who == PERSON);
        self.known.values_mut().for_each(|known| *known = since.min(*known)); // whoever was there does not know it any more
    }

    fn add(&mut self, mind: &str, who: &'static str, what: &str) {
        self.count += 1;
        self.lines.push((self.count, who, what.to_owned()));
        self.lines.drain(..self.lines.len().saturating_sub(REMEMBERED));
        self.known.insert(mind.to_owned(), self.count);
    }
}

/// Whether these are the words from before, with more behind them. Whoever writes them down corrects some of them meanwhile.
fn goes_on(before: &str, now: &str) -> bool {
    let plain = |words: &str| -> Vec<String> {
        let words = words.split_whitespace().map(|word| word.trim_matches(|sign: char| !sign.is_alphanumeric()));
        words.filter(|word| !word.is_empty()).map(str::to_lowercase).collect()
    };
    let (before, now) = (plain(before), plain(now));
    let same = before.iter().zip(&now).filter(|(a, b)| a == b).count();
    !before.is_empty() && before.len() <= now.len() && same * 10 >= before.len() * 7
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Call;
    use serde_json::json;

    fn calls(tool: &str, args: serde_json::Value) -> Thought {
        Thought { calls: vec![Call { id: "1".into(), tool: tool.into(), args: Some(args) }], ..Thought::default() }
    }

    #[test]
    fn it_knows_what_was_said_and_done() {
        let mut memory = Memory::default();
        assert_eq!(memory.hears("quick", false, "I want you to"), None);
        assert_eq!(memory.hears("quick", false, "I want you to open Paint."), None, "that is one sentence");
        memory.thinks("quick", &calls("act", json!({"about": "Open Paint", "steps": []})));
        memory.thinks("quick", &calls("seen", json!({})));
        let before = "What was before:\nThe person: I want you to open Paint.\nYou did: Open Paint";
        assert_eq!(memory.hears("quick", false, "and now a circle").unwrap(), before);
        memory.thinks("quick", &calls("answer", json!({"text": " Which colour? "})));
        let before = memory.hears("quick", false, "red").unwrap();
        assert!(before.ends_with("The person: and now a circle\nYou: Which colour?"));
        (0..40).for_each(|i| memory.thinks("quick", &Thought { words: format!("{i}"), ..Thought::default() }));
        assert_eq!(memory.hears("quick", false, "well").unwrap().lines().count(), 1 + REMEMBERED);
    }

    #[test]
    fn what_nobody_has_seen_was_not_said() {
        let mut memory = Memory::default();
        memory.did("Open Paint");
        let since = memory.count();
        memory.hears("quick", false, "My mother turns seventy on Friday,");
        memory.thinks("quick", &calls("answer", json!({"text": "Congratulations!"})));
        memory.forgets(since);
        let before = "What was before:\nThe person: Open Paint\nYou did: Open Paint";
        let all = "My mother turns seventy on Friday, so write her a card.";
        assert_eq!(memory.hears("quick", false, all).unwrap(), before, "and the sentence goes on");
    }

    #[test]
    fn who_takes_over_hears_what_the_others_have_done() {
        let mut memory = Memory::default();
        assert_eq!(memory.hears("quick", false, "Draw a cow."), None);
        memory.thinks("quick", &calls("take_time", json!({"about": "Draw a cow"})));
        assert_eq!(memory.hears("clever", false, "Draw a cow."), None, "it was said only once");
        memory.thinks("clever", &calls("act", json!({"about": "Draw a cow"})));
        memory.hears_more("clever", "a brown one");
        // It was there itself, and still knows it. The quick one was not.
        let before = "What was before:\nThe person: Draw a cow.\nYou did: Draw a cow\nThe person: a brown one";
        assert_eq!(memory.hears("quick", false, "Make it larger.").unwrap(), before);
        assert_eq!(memory.hears("clever", true, "Make it larger."), None);
        memory.thinks("clever", &calls("act", json!({"about": "Larger cow"})));
        memory.hears("quick", false, "Save it.");
        memory.thinks("quick", &calls("act", json!({"about": "Save"})));
        memory.did("Open Word");
        let news = "Meanwhile:\nThe person: Save it.\nYou did: Save\nThe person: Open Word\nYou did: Open Word";
        assert_eq!(memory.hears("clever", true, "And now a horse.").unwrap(), news);
        assert!(memory.hears("clever", false, "And a dog.").unwrap().starts_with("What was before:\nThe person: Draw"));
    }

    #[test]
    fn a_sentence_that_goes_on_is_the_same_one() {
        for (before, now) in [
            ("Open Paint.", "Open Paint and draw a circle."),
            ("compras com leite, pão, ovos.", "compras com leite, pão, e ovos e queijo."),
            ("I want", "I want you"),
        ] {
            assert!(goes_on(before, now), "{before} {now}");
        }
        for (before, now) in [("Open Paint.", "Close it."), ("Open Paint and draw.", "Open Paint."), ("", "Hello")] {
            assert!(!goes_on(before, now), "{before} {now}");
        }
    }
}
