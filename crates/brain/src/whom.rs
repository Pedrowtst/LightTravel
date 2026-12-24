// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Whom somebody is talking to. The microphone hears everything, and whoever says good night to LightTravel wants to hear
//! something back, while whoever says it to their children does not.
//!
//! A mind that has to act, to answer and to judge this as well does it badly: of 40 sentences for it, it took 2 for its own. So
//! small ears decide only this, at the same time and without a picture. Measured on 24 December 2026 with 199 sentences, 50 of
//! them never seen before: they were right with 307 of 314 that were for LightTravel, with 88 of 98 that were not, and with all
//! 36 that broke off, after 0.6 seconds. Remarks came later: whoever tells what they think of something wants no answer in the
//! middle of that. Without the examples, “Tell Ana that I love it” was for Ana. And with “I want you to”
//! as the only one that begins like that, every whole sentence that did was taken for half of one.

use serde_json::{Value, json};

use crate::{Mind, Part, Trouble};

const WHO: &str = "\
    You are the ears of LightTravel, an assistant that lives on this person's Windows computer. They have switched on its \
    microphone, so nearly everything that they say is for it: requests, questions, greetings, goodbyes, thanks, praise, \
    complaints, small talk and short replies. But it also hears them when they talk with somebody in the room or on the \
    phone, or mutter to themselves. Decide whom this sentence is for. When you are not sure, it is for LightTravel.\n\
    \n\
    Examples:\n\
    “Let Marcos know that I am late”: for_it, because it writes that to him.\n\
    “Forward it to my boss”: for_it.\n\
    “Avisa o João que eu chego às nove”: for_it.\n\
    “The one from yesterday”: for_it, because it has asked which one.\n\
    “Lucas”: for_it, for the same reason.\n\
    “Wow, look at that horse!”: only_a_remark.\n\
    “These programs never understand what I mean”: only_a_remark.\n\
    “Good evening”: for_it.\n\
    “That did nothing”: for_it.\n\
    “No, that is not right”: for_it.\n\
    “Honey, have you seen my keys?”: for_somebody_else.\n\
    “So she told me to come back on Monday”: for_somebody_else.\n\
    “Hmm, what was that again”: for_themselves.\n\
    “I want you to close this window”: for_it, because it is whole.\n\
    “I want you to”: breaks_off.\n\
    “Can you look for the”: breaks_off.";
const KINDS: [(&str, Whom, &str); 5] = [
    (
        "for_it",
        Whom::It,
        "They talk to LightTravel, or nothing shows that they talk to anybody else. Whatever can be done on a computer is for it, such as painting or opening something, and also to tell, ask, answer, write or send somebody something, because it does that for them by mail or chat. Also a mere \"hello?\", \"yes\", \"not that one\", \"nice\", \"why don't you answer\", \"see you tomorrow\", or a name.",
    ),
    (
        "only_a_remark",
        Whom::Remark,
        "They want nothing and ask nothing. They only say what they think or feel, such as an opinion, praise, a complaint in general, or how it goes, to LightTravel or to nobody in particular.",
    ),
    (
        "for_somebody_else",
        Whom::Others,
        "They talk with a person: they call them by a word such as mum or honey, react to what that one has said, tell them what somebody did or said, or ask them for something that no computer can do.",
    ),
    (
        "for_themselves",
        Whom::Others,
        "They only mutter, such as \"hmm\" or \"let me see\", or wonder about something that has nothing to do with a computer.",
    ),
    (
        "breaks_off",
        Whom::Nobody,
        "Its last words need others after them, such as \"open the\" or \"look for the mail from\". A sentence that makes sense is whole, and so is a single word that does.",
    ),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Whom {
    It,
    /// It, or nobody in particular. They want nothing, and whoever tells more than one thing does not want to be interrupted.
    Remark,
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

    /// is_over: nobody wants to know it any more. An answer that makes no sense stands for LightTravel, because one answer too
    /// many is better than none.
    pub fn of(mind: &mut dyn Mind, words: &str, is_over: &dyn Fn() -> bool) -> Result<Whom, Trouble> {
        mind.hear(vec![Part::Words(format!("They say: “{words}”"))]);
        let thought = mind.think(&mut |_| !is_over());
        mind.forget();
        let name = thought?.calls.first().map(|call| call.tool.clone()).unwrap_or_default();
        Ok(KINDS.iter().find(|(kind, ..)| *kind == name).map_or(Whom::It, |(_, whom, _)| *whom))
    }
}
