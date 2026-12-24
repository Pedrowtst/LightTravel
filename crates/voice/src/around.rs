// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What the assistant needs of the bar, the desk and the record of what was done. Nothing else in here touches them, so tests
//! can put something in their place.

use std::sync::Arc;

use lighttravel_bar::talk::Command;
use lighttravel_host::Halt;
use serde_json::Value;

/// What the person sees of LightTravel.
pub trait Bar: Send + Sync {
    fn send(&self, command: Command);
}

/// The computer, for what this one person has asked for.
pub trait Desk: Send + Sync {
    /// What they want from now on, in their own words, and what they add to it. These words are their yes.
    fn wants(&self, words: &str);
    fn wants_more(&self, words: &str);
    /// What that is about, for the bar.
    fn set_title(&self, title: &str);
    /// Does the steps while they still come. Also whether all of them worked.
    fn act(&self, steps: &mut dyn Iterator<Item = Value>) -> Result<(Vec<Value>, bool), Halt>;
    fn call(&self, tool: &str, args: &Value) -> Result<Vec<Value>, Halt>;
    /// Whether the person has ended it, or said no.
    fn is_stopped(&self) -> bool;
    /// They end it now.
    fn halt(&self);
    /// It is over, and the bar folds away.
    fn finish(&self, done: bool);
    fn minimize_all(&self);
    /// Gives what they say to the AI app that they work with through the bar. False when there is none. request: what is to
    /// be done. said: their own words, which are their yes.
    fn pass_on(&self, request: &str, said: &str) -> bool;
    fn has_partner(&self) -> bool;
    /// What that AI has to say to them comes here first. The answer is whether it is said aloud, or else it is written.
    fn on_say(&self, says: Box<dyn Fn(&str) -> bool + Send + Sync>);
}

/// When it ran, and what thought and heard. What was said only when they want that.
pub trait Diary: Send + Sync {
    fn begin(&self, brain: &str, ears: &str) -> String;
    fn end(&self, session: &str, status: &str);
    /// What was said, thought and done, word for word. It goes nowhere, unless the person has switched that on.
    fn record(&self, what: &str);
}

#[derive(Clone)]
pub struct Around {
    pub bar: Arc<dyn Bar>,
    pub desk: Arc<dyn Desk>,
    pub diary: Arc<dyn Diary>,
}

impl Around {
    pub fn status(&self, state: &str, detail: &str) {
        self.bar.send(Command::Status { state: state.to_owned(), detail: detail.to_owned() });
    }

    /// Tells the person something that no model has said.
    pub fn notice(&self, text: &str) {
        self.bar.send(Command::ClearAnswer);
        self.bar.send(Command::AssistantChunk { text: text.to_owned() });
        self.bar.send(Command::AssistantDone);
    }
}
