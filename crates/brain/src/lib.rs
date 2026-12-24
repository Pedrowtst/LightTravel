// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What thinks for LightTravel's own assistant: a model that hears what the person wants, sees what is on their screen, and
//! says what to do next.
//!
//! It answers in pieces, and every piece counts. The title of a task shows while the model still writes, and a step is
//! done as soon as it stands there whole. Nothing in here knows Windows or the internet: both come from outside.

mod aside;
mod claude;
mod errand;
mod gemini;
mod memory;
mod pieces;
mod point;
mod steps;
#[cfg(test)]
mod tests;
mod whom;
mod words;

use std::fmt;

use serde_json::Value;

pub use aside::Aside;
pub use claude::{Claude, TITLES as CLAUDE_TITLES, VERSION as CLAUDE_VERSION};
pub use errand::{Done, End, Errand, Hands, News};
pub use gemini::Gemini;
pub use memory::Memory;
pub use whom::Whom;
pub use words::{instructions, replies, tools};

/// What a model calls when it has something to say. With every other of its replies, it has nothing to say.
pub const ANSWER: &str = "answer";
/// What a quick model calls when a request is too hard for it. Then one that thinks takes over.
pub const DEEPER: &str = "take_time";
/// What a model calls when it has done something, and that was all.
pub const SEEN: &str = "seen";

/// What became of a call that a request has ended with, and whether that was a no. A model wants to hear it with the next one.
fn left_open(tool: &str) -> (bool, &'static str) {
    match tool {
        ANSWER => (false, "They have read it."),
        DEEPER => (false, "That has been done."),
        SEEN => (false, "So be it."),
        _ => (true, "The person stopped this."),
    }
}

/// As much of what a server says as anybody wants to read in a log.
fn first(words: &str) -> String {
    words.chars().take(300).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Seconds before another try.
const PAUSES: [f64; 3] = if cfg!(test) { [0.01; 3] } else { [0.4, 1.5, 4.0] };

/// Asks a server, and hands on what comes back in pieces. The function says false to end it. While nothing comes, it gets an
/// empty piece now and then, because the person can go on speaking or end it at any moment.
pub trait Wire: Send + Sync {
    fn ask(&self, path: &str, body: &str, piece: &mut dyn FnMut(&[u8]) -> bool) -> Result<Reply, String>;
}

/// How a server has answered. What it said comes along only when that was a no.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reply {
    pub status: u16,
    pub no: Vec<u8>,
}

/// Something that a model gets to hear or to see.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Words(String),
    /// A JPEG in base64.
    Picture(String),
}

/// What came of one of its calls.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub id: String,
    pub tool: String,
    pub parts: Vec<Part>,
    pub failed: bool,
}

/// What a model says while it still thinks.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    Words(String),
    /// What it thinks about right now, in a few words.
    Ponders(String),
    /// Now it writes a call, so what it has said before was only talk.
    Begins,
    /// What that is about.
    About(String),
    /// One whole step of a call that is not whole yet: the number of the call, and of the step in it.
    Step(usize, usize, Value),
    /// Nothing yet. This only asks whether anybody still wants to know.
    Nothing,
}

/// Something a model wants done.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub id: String,
    pub tool: String,
    /// Nothing when what it wrote makes no sense.
    pub args: Option<Value>,
}

/// What it said in one go.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Thought {
    pub words: String,
    pub calls: Vec<Call>,
    pub used: Used,
    /// It had more to say than there was room for.
    pub is_cut: bool,
}

/// What it has read and written, in tokens.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Used {
    pub read: u64,
    /// Read before, which costs a tenth.
    pub again: u64,
    pub written: u64,
}

impl std::ops::AddAssign for Used {
    fn add_assign(&mut self, more: Used) {
        (self.read, self.again) = (self.read + more.read, self.again + more.again);
        self.written += more.written;
    }
}

/// Why there is no thought.
#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    /// The person has stopped it.
    Stopped,
    /// The key is wrong, or may not be used for this.
    Key(String),
    /// Nothing is left of what was paid for.
    Spent,
    /// Too much was asked for. That is over by itself.
    Limit(String),
    /// It does not want to do this.
    Refused,
    /// The server does not understand what we have sent. That is our fault, and another try with the same would be of no use.
    Senseless(String),
    /// The line broke, or the server is busy. Another try may work.
    Line(String),
}

impl Trouble {
    /// Whether it lies in the key, so that a model with another key may do it.
    pub fn is_of_the_key(&self) -> bool {
        matches!(self, Trouble::Key(_) | Trouble::Spent | Trouble::Limit(_))
    }
}

impl fmt::Display for Trouble {
    /// For the log: never what the person has said.
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Trouble::Stopped => to.write_str("stopped"),
            Trouble::Key(why) => write!(to, "the key does not work: {why}"),
            Trouble::Spent => to.write_str("nothing is left of the credit or of the spend limit"),
            Trouble::Limit(why) => write!(to, "a limit is reached: {why}"),
            Trouble::Refused => to.write_str("the model refused"),
            Trouble::Senseless(why) => write!(to, "it does not understand us: {why}"),
            Trouble::Line(why) => write!(to, "no answer: {why}"),
        }
    }
}

/// One conversation with a model.
pub trait Mind: Send {
    /// A request begins.
    fn begins(&mut self);
    /// Nobody has seen anything of the last request, so it never was.
    fn undo(&mut self);
    /// The person speaks, and this is what is on their screen.
    fn hear(&mut self, parts: Vec<Part>);
    /// What came of its calls, all of them at once. The person may have said something meanwhile.
    fn learn(&mut self, outcomes: Vec<Outcome>, more: Vec<Part>);
    /// Thinks once. tell hears every piece, and says false to end it.
    fn think(&mut self, tell: &mut dyn FnMut(Said) -> bool) -> Result<Thought, Trouble>;
    /// What it had said until tell ended it. From now on, that was all of it. Nothing when it wanted nothing done yet.
    fn cut_short(&mut self) -> Option<Thought>;
    /// The request is over. A quick one forgets it, so that a long day costs no more than a short one. One that thinks goes on
    /// with the same conversation, because the next request often changes what it has just made.
    fn tidy(&mut self);
    /// Begins with an empty head.
    fn forget(&mut self);
    /// Whether it still knows its last conversation.
    fn remembers(&self) -> bool;
    /// No other mind has the same.
    fn name(&self) -> &str;
}
