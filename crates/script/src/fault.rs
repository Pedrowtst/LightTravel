// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What can go wrong while a script runs, on its way from the word that failed to the line that used it.

use crate::text::in_words;
use crate::value::Value;

/// Small, because every step can have one.
pub struct Fault(Box<Why>);

pub(crate) enum Why {
    /// A mistake that has no line yet, and how Python calls it.
    Said(String, &'static str),
    /// A mistake with its line. The script can deal with it by "except".
    Trouble(String, &'static str),
    /// It would never end or never have enough, so it gets no chance to deal with that itself.
    Endless(String),
    /// The script has to end, although nothing is wrong with it.
    Over(String),
}

impl Fault {
    /// A mistake, in words for the AI that wrote the script. The line is added later.
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        let kind = kind_of(&text);
        Fault(Box::new(Why::Said(text, kind)))
    }

    /// The same, when its text does not say how Python calls it. Nothing stands for what Python has no name for, such as
    /// something that the host will not do.
    pub fn called(kind: &'static str, text: impl Into<String>) -> Self {
        Fault(Box::new(Why::Said(text.into(), kind)))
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

    /// The text of a mistake that a script can deal with, and how Python calls it.
    pub(crate) fn trouble(&self) -> Option<(&str, &'static str)> {
        if let Why::Trouble(text, kind) = &*self.0 { Some((text, kind)) } else { None }
    }

    pub(crate) fn is_over(&self) -> bool {
        matches!(*self.0, Why::Over(_))
    }

    /// The same with the line that was being carried out, unless it has one.
    pub(crate) fn at(mut self, line: u32) -> Self {
        if let Why::Said(text, kind) = &*self.0 {
            let end = if text.ends_with('?') { "" } else { "." };
            *self.0 = Why::Trouble(format!("Line {line}: {}{end}", text.trim_end_matches('.')), kind);
        }
        self
    }
}

pub(crate) fn said<X>(text: impl Into<String>) -> Result<X, Fault> {
    Err(Fault::new(text))
}

/// How Python calls a mistake. The texts are those that Python has for it, so they are enough to tell.
fn kind_of(text: &str) -> &'static str {
    const TYPES: &[&str] = &[
        " argument must be ",
        " as a key ",
        " for unary ",
        " for abs()",
        " indices must be ",
        " is not a function",
        " is not a list",
        " not supported between ",
        "' object ",
        "cannot unpack ",
        "% does not fill in",
        "() needs ",
        "() takes ",
        "argument of type ",
        "can only concatenate ",
        "can't multiply ",
        "first argument must be ",
        "has no len()",
        "has no parts",
        "int() can't convert ",
        "must be real number",
        "must be str",
        "nested that deeply",
        "only a list ",
        "ord() expected ",
        "requires string",
        "expected str instance",
        "a heap must be ",
        "doesn't define ",
        "unsupported operand ",
    ];
    let has = |parts: &[&str]| parts.iter().any(|part| text.contains(part));
    match text {
        _ if has(&[
            "index out of range",
            "pop from empty list",
            "pop from an empty deque",
            "from an empty sequence",
        ]) =>
        {
            "IndexError"
        }
        _ if text.starts_with("there is no “") => "KeyError",
        _ if has(&["division by zero", "zero to a negative power"]) => "ZeroDivisionError",
        _ if has(&["convert float infinity"]) => "OverflowError",
        _ if has(&["” is not known here"]) => "NameError",
        _ if has(&[" has no “"]) => "AttributeError",
        _ if has(&["calls itself too many times"]) => "RecursionError",
        _ if has(TYPES) => "TypeError",
        _ => "ValueError",
    }
}

/// Whether an "except" that names this error is for a mistake of that kind.
pub(crate) fn is_named(kind: &str, name: &str) -> bool {
    let all = match name {
        "Exception" | "BaseException" => return true,
        "LookupError" => ["IndexError", "KeyError"],
        "ArithmeticError" => ["ZeroDivisionError", "OverflowError"],
        "RuntimeError" => ["RecursionError", name],
        _ => [name, name],
    };
    all.contains(&kind)
}
