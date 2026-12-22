// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What can go wrong while a script runs, on its way from the word that failed to the line that used it.

use crate::text::in_words;
use crate::value::Value;

/// Small, because every step can have one.
pub struct Fault(Box<Why>);

pub(crate) enum Why {
    /// A mistake that has no line yet.
    Said(String),
    /// A mistake with its line. The script can deal with it by "except".
    Trouble(String),
    /// It would never end or never have enough, so it gets no chance to deal with that itself.
    Endless(String),
    /// The script has to end, although nothing is wrong with it.
    Over(String),
}

impl Fault {
    /// A mistake, in words for the AI that wrote the script. The line is added later.
    pub fn new(text: impl Into<String>) -> Self {
        Fault(Box::new(Why::Said(text.into())))
    }

    /// The script has to end here, for this reason.
    pub fn over(why: impl Into<String>) -> Self {
        Fault(Box::new(Why::Over(why.into())))
    }

    pub(crate) fn endless(line: u32, text: &str) -> Self {
        Fault(Box::new(Why::Endless(format!("Line {line}: {text}"))))
    }

    pub(crate) fn no_such_key(key: &Value) -> Self {
        Fault::new(format!("there is no “{}” in it", in_words(key)))
    }

    pub(crate) fn too_deep() -> Self {
        Fault::new("a function calls itself too many times")
    }

    pub(crate) fn into_why(self) -> Why {
        *self.0
    }

    /// The text of a mistake that a script can deal with.
    pub(crate) fn trouble(&self) -> Option<&str> {
        if let Why::Trouble(text) = &*self.0 { Some(text) } else { None }
    }

    pub(crate) fn is_over(&self) -> bool {
        matches!(*self.0, Why::Over(_))
    }

    /// The same with the line that was being carried out, unless it has one.
    pub(crate) fn at(mut self, line: u32) -> Self {
        if let Why::Said(text) = &*self.0 {
            let end = if text.ends_with('?') { "" } else { "." };
            *self.0 = Why::Trouble(format!("Line {line}: {}{end}", text.trim_end_matches('.')));
        }
        self
    }
}

pub(crate) fn said<X>(text: impl Into<String>) -> Result<X, Fault> {
    Err(Fault::new(text))
}
