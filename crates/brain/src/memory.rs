// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What was said and done before, in a few words, so that a new request knows what it goes on with. There is nothing from the
//! screen in it.

use crate::{ANSWER, Part, Thought};

const REMEMBERED: usize = 16; // lines of it
const PERSON: &str = "The person";

#[derive(Default)]
pub struct Memory(Vec<(&'static str, String)>);

impl Memory {
    /// The person says something. What was before that comes back, as a text for the model.
    pub fn hears(&mut self, parts: &[Part]) -> Option<String> {
        // The last words are theirs. Those in brackets are ours.
        let words = parts.iter().rev().find_map(|part| if let Part::Words(words) = part { Some(words) } else { None });
        let words = words.filter(|words| !words.starts_with('('));
        if let Some(words) = words {
            // They were only taking a breath, and now all of the sentence is there.
            self.0.pop_if(|(who, before)| *who == PERSON && goes_on(before, words));
        }
        let lines: Vec<_> = self.0.iter().map(|(who, what)| format!("{who}: {what}")).collect();
        self.0.extend(words.map(|words| (PERSON, words.clone())));
        (!lines.is_empty()).then(|| format!("What was before:\n{}", lines.join("\n")))
    }

    pub fn thinks(&mut self, thought: &Thought) {
        for call in &thought.calls {
            let said = |name: &str| call.args.as_ref()?[name].as_str().map(str::trim).filter(|text| !text.is_empty());
            match (call.tool == ANSWER, said("text"), said("about")) {
                (true, Some(text), _) => self.0.push(("You", text.to_owned())),
                (false, _, Some(about)) => self.0.push(("You did", about.to_owned())),
                _ => {}
            }
        }
        if thought.calls.is_empty() && !thought.words.trim().is_empty() {
            self.0.push(("You", thought.words.trim().to_owned()));
        }
        self.0.drain(..self.0.len().saturating_sub(REMEMBERED));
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

    #[test]
    fn it_knows_what_was_said_and_done() {
        let mut memory = Memory::default();
        let hears = |memory: &mut Memory, words: &str| {
            memory.hears(&[Part::Words("Screenshot".into()), Part::Words(words.into())])
        };
        assert_eq!(hears(&mut memory, "I want you to"), None);
        assert_eq!(hears(&mut memory, "I want you to open Paint."), None, "that is one sentence");
        let call = |tool: &str, args| Call { id: "1".into(), tool: tool.into(), args: Some(args) };
        memory.thinks(&Thought {
            calls: vec![call("act", json!({"about": "Open Paint", "steps": []}))],
            ..Thought::default()
        });
        memory.thinks(&Thought { calls: vec![call("stay_silent", json!({}))], ..Thought::default() });
        let before = "What was before:\nThe person: I want you to open Paint.\nYou did: Open Paint";
        assert_eq!(hears(&mut memory, "and now a circle").unwrap(), before);
        memory
            .thinks(&Thought { calls: vec![call("answer", json!({"text": " Which colour? "}))], ..Thought::default() });
        assert!(hears(&mut memory, "red").unwrap().ends_with("The person: and now a circle\nYou: Which colour?"));
        (0..40).for_each(|i| memory.thinks(&Thought { words: format!("{i}"), ..Thought::default() }));
        assert_eq!(hears(&mut memory, "well").unwrap().lines().count(), 1 + REMEMBERED);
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
