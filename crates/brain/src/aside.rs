// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What people say while LightTravel works for them. Most of it is not meant for it, and a remark must not stop its hand. So
//! somebody quick listens beside the work, without a picture and with few words.
//!
//! Measured on 23 December 2026: 78 of 81 sentences were judged right, after 0.6 seconds.

use serde_json::{Value, json};

use crate::{Mind, Part};

const WHO: &str = "\
    You are the ears of LightTravel, an assistant that uses this person's Windows computer for them while they watch. Right \
    now it is busy with what they have asked for, and you hear what they say meanwhile. Decide what that is. Most of what \
    people say while they watch is not meant for it: they comment, wonder, laugh, or talk with somebody else.";
const KINDS: [(&str, Aside, &str); 4] = [
    (
        "interrupt",
        Aside::Now,
        "It must hear this at once, because it changes, corrects, replaces or ends what is being done right now.",
    ),
    ("queue", Aside::Later, "Something more to do, which can wait until what is being done now is ready."),
    ("ignore", Aside::Nothing, "A remark, praise, surprise, a question to nobody, or talk with somebody else."),
    ("hear_on", Aside::Nothing, "The sentence breaks off, so the rest of it is about to come."),
];

/// What becomes of something that they say while it works.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Aside {
    Now,
    Later,
    Nothing,
}

impl Aside {
    pub fn instructions() -> String {
        WHO.to_owned()
    }

    /// The only things that this mind can call.
    pub fn tools() -> Value {
        let tool = |(name, _, words): &(&str, Aside, &str)| {
            json!({"name": name, "description": words, "inputSchema": {"type": "object", "properties": {}}})
        };
        KINDS.iter().map(tool).collect()
    }

    /// asked: what they have asked for, and what it is busy with. When nobody can decide, it hears all of it.
    pub fn of(mind: &mut dyn Mind, asked: &str, words: &str) -> Aside {
        let ask = format!("They have asked: “{asked}”\nMeanwhile they say: “{words}”");
        mind.hear(vec![Part::Words(ask)]);
        let thought = mind.think(&mut |_| true);
        mind.forget();
        let name = thought.ok().and_then(|thought| Some(thought.calls.first()?.tool.clone())).unwrap_or_default();
        KINDS.iter().find(|(kind, ..)| *kind == name).map_or(Aside::Now, |(_, aside, _)| *aside)
    }
}
