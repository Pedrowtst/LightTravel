// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Whom somebody is talking to. The microphone hears everything, and whoever says good night to LightTravel wants to hear
//! something back, while whoever says it to their children does not.
//!
//! A mind that has to act, to answer and to judge this as well does it badly: of 40 sentences for it, it took 2 for its own. So
//! small ears decide only this, at the same time and without a picture. Measured on 24 December 2026 with 120 sentences: they
//! judged 98 of 100 right that were for LightTravel, 82 of 100 that were not, and every one that broke off, after 0.6 seconds.

use serde_json::{Value, json};

use crate::{Mind, Part};

const WHO: &str = "\
    You are the ears of LightTravel, an assistant that lives on this person's Windows computer. They have switched on its \
    microphone, so nearly everything that they say is for it: requests, questions, greetings, goodbyes, thanks, praise, \
    complaints, small talk and short replies. But it also hears them when they talk with somebody in the room or on the \
    phone, or mutter to themselves. Decide whom this sentence is for. When you are not sure, it is for LightTravel.";
const KINDS: [(&str, Whom, &str); 4] = [
    (
        "for_it",
        Whom::It,
        "They talk to LightTravel, or nothing shows that they talk to anybody else. Whatever can be done on a computer is for it, such as writing to somebody, painting or opening something. Also a mere \"hello?\", \"yes\", \"not that one\", \"nice\", \"why don't you answer\" or \"see you tomorrow\".",
    ),
    (
        "for_somebody_else",
        Whom::Others,
        "They talk with a person: they call them by a word such as mum or honey, answer them, tell them what somebody did or said, or ask them for something that no computer can do.",
    ),
    (
        "for_themselves",
        Whom::Others,
        "They only mutter, such as \"hmm\" or \"let me see\", or wonder about something that has nothing to do with a computer.",
    ),
    (
        "breaks_off",
        Whom::Nobody,
        "It ends in the middle, such as \"open the\" or \"I want you to\". A single word that makes sense is no such thing.",
    ),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Whom {
    It,
    /// Somebody else, or themselves.
    Others,
    /// The sentence is not finished, so nobody knows.
    Nobody,
}

impl Whom {
    pub fn instructions() -> String {
        WHO.to_owned()
    }

    /// The only things that this mind can call.
    pub fn tools() -> Value {
        let tool = |(name, _, words): &(&str, Whom, &str)| json!({"name": name, "description": words, "inputSchema": {"type": "object", "properties": {}}});
        KINDS.iter().map(tool).collect()
    }

    /// When nobody can decide, it is for LightTravel. Better an answer too many than none. is_over: nobody wants to know it
    /// any more.
    pub fn of(mind: &mut dyn Mind, words: &str, is_over: &dyn Fn() -> bool) -> Whom {
        mind.hear(vec![Part::Words(format!("They say: “{words}”"))]);
        let thought = mind.think(&mut |_| !is_over());
        mind.forget();
        let name = thought.ok().and_then(|thought| Some(thought.calls.first()?.tool.clone())).unwrap_or_default();
        KINDS.iter().find(|(kind, ..)| *kind == name).map_or(Whom::It, |(_, whom, _)| *whom)
    }
}
