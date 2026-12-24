// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Quick decisions, so that every click can be a thought. The way to ask was found by measuring.
//!
//! The AI in charge is clever but needs seconds for each answer. It states a rule once, and a quick model applies that
//! rule to whatever the screen shows next: to the words in it, or to the picture itself. Gemini Decision 2 is the default,
//! because it weighs the options instead of writing text. The open models that do the same run on a person's own graphics
//! card, where no way to anywhere costs time. Claude works as well, and any chat model behind an OpenAI-style address.

mod chat;
mod decide;
mod map;
mod question;

#[cfg(test)]
mod tests;

use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use lighttravel_settings::Settings;

pub use map::Map;

const TIMEOUT: Duration = Duration::from_secs(8);

/// What to click, in order: single things, or the two halves of a match. Often nothing.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub clicks: Vec<Vec<String>>,
    /// From 0 to 1, also about clicking nothing.
    pub sure: f64,
    /// What else it could have been.
    pub rival: String,
    /// Where, from a model that can point: left, top, width and height in pixels of the picture.
    pub area: Option<(f64, f64, f64, f64)>,
}

impl Choice {
    fn of<'a, G: AsRef<[&'a str]>>(clicks: impl IntoIterator<Item = G>, sure: f64) -> Choice {
        let clicks = clicks.into_iter().map(|group| group.as_ref().iter().map(|name| (*name).to_owned()).collect());
        Choice { clicks: clicks.collect(), sure, rival: String::new(), area: None }
    }

    fn nothing(sure: f64) -> Choice {
        Choice { clicks: Vec::new(), sure, rival: String::new(), area: None }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    /// The provider asks for a pause of so many seconds.
    Busy(f64),
    NoAnswer(Reason),
}

/// What went wrong, in one word such as ConnectError.
#[derive(Clone, Debug, PartialEq)]
pub struct Reason {
    word: String,
    /// Of a reply that says no, such as 401.
    pub status: Option<u16>,
}

impl From<&str> for Reason {
    fn from(word: &str) -> Reason {
        Reason { word: word.into(), status: None }
    }
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.word)
    }
}

pub type Apart = BTreeSet<BTreeSet<String>>;

pub trait Judge: Send + Sync {
    /// How the person knows it.
    fn name(&self) -> &str;
    /// Get ready, so that the first decision is not the slowest.
    fn warm(&self);
    /// The same, and say what is in the way, if something is.
    fn ready(&self) -> Result<(), Trouble> {
        self.warm();
        Ok(())
    }
    /// The one thing that the rule says to click now.
    fn pick(&self, rule: &str, screen: &str, options: &[String]) -> Result<Choice, Trouble>;
    /// Everything that belongs together, except what turned out not to.
    fn pairs(&self, rule: &str, screen: &str, options: &[String], apart: &Apart) -> Result<Choice, Trouble>;
    /// The field of the picture with the thing that the rule says to click now.
    fn find(&self, rule: &str, view: &Map) -> Result<Choice, Trouble>;
    /// The option that is true for the picture. For a question it has the whole of it.
    fn answer(&self, question: &str, options: &[String], view: &Map) -> Result<Choice, Trouble>;
}

/// The quick model from the settings, or nothing when there is not one yet.
pub fn judge_of(settings: &Settings) -> Option<Arc<dyn Judge>> {
    let Settings { quick_url: url, quick_model: model, quick_key, gemini_key, claude_key, .. } = settings;
    let key = match url.as_str() {
        "" if is_claude(model) => claude_key,
        "" => gemini_key,
        _ => quick_key,
    };
    (!url.is_empty() || !key.is_empty()).then(|| judge_at(url, model, key))
}

/// Claude, by its name alone.
pub fn is_claude(model: &str) -> bool {
    model.starts_with("claude")
}

/// The quick model at an address, or without one the model of Google or of Anthropic.
pub fn judge_at(url: &str, model: &str, key: &str) -> Arc<dyn Judge> {
    if url.is_empty() && is_claude(model) {
        Arc::new(chat::Chat::claude(model, key))
    } else if url.is_empty() {
        Arc::new(decide::Decider::gemini(key, model))
    } else if url.ends_with("/systemone") {
        Arc::new(decide::Decider::local(url, model, key))
    } else {
        Arc::new(chat::Chat::new(url, model, key))
    }
}
