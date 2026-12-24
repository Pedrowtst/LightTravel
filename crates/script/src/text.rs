// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! How values are written: in notes, in messages, and as f"{x:.2f}" asks for it.

use std::fmt::Write;

use crate::compare::{sorted, work};
use crate::fault::{Fault, said};
use crate::value::*;

/// A text between quotes, as in a script.
pub fn quoted(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') { '"' } else { '\'' };
    let mut out = String::from(quote);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => out.extend(['\\', c]),
            c if c.is_control() => out.push_str(&format!("\\x{:02x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

// --- numbers -----------------------------------------------------------------------------------------------

/// Without its sign, and with a power where that is shorter. digits: how many of them, or as many as it takes.
/// whole: write 2.0 and not 2.
fn general(number: f64, digits: Option<usize>, whole: bool) -> String {
    let number = number.abs();
    if !number.is_finite() {
        return if number.is_nan() { "nan" } else { "inf" }.into();
    }
    let text = digits.map_or_else(|| format!("{number:e}"), |digits| format!("{number:.*e}", digits.max(1) - 1));
    let (kept, power) = text.split_once('e').unwrap_or((&text, "0"));
    let power: i32 = power.parse().unwrap_or(0);
    let kept = if kept.contains('.') { kept.trim_end_matches('0').trim_end_matches('.') } else { kept };
    let most = digits.map_or(16, |digits| digits.max(1) as i32 - i32::from(whole));
    if power < -4 || power >= most {
        return format!("{kept}e{}{:02}", if power < 0 { '-' } else { '+' }, power.abs());
    }
    let places = kept.trim_start_matches(|c| c != '.').len().saturating_sub(1) as i32;
    let text = format!("{number:.*}", (places - power).max(0) as usize);
    if whole && !text.contains('.') { text + ".0" } else { text }
}

fn is_minus(number: f64) -> bool {
    number.is_sign_negative() && !number.is_nan()
}

/// Six digits are enough for a note.
fn short(number: f64) -> String {
    format!("{}{}", if is_minus(number) { "-" } else { "" }, general(number, Some(6), false))
}

// --- any value ------------------------------------------------------------------------------------------------

/// Any value as a short text.
pub fn in_words(value: &Value) -> String {
    let mut out = String::new();
    add_in_words(value, &mut out);
    out
}

/// The same at the end of a text.
pub fn add_in_words(value: &Value, out: &mut String) {
    match value {
        Value::Str(text) => out.push_str(text),
        _ => SHORT.add(value, SHORT.levels, out),
    }
}

/// Enough of a value to see what is wrong with it.
pub fn briefly(value: &Value) -> String {
    let text = BRIEF.show(value);
    let many = value.len().filter(|many| *many > 8 && !matches!(value, Value::Str(_) | Value::Range(_)));
    many.map_or_else(|| text.clone(), |many| format!("{many} of them, {text}"))
}

/// How much of a value is shown.
struct Limits {
    levels: usize, // lists inside each other
    text: usize,
    list: usize,
    tuple: usize,
    dict: usize,
    frozen: usize,
}

const SHORT: Limits = Limits { levels: 4, text: 300, list: 60, tuple: 60, dict: 60, frozen: 6 };
const BRIEF: Limits = Limits { levels: 3, text: 60, list: 4, tuple: 6, dict: 8, frozen: 6 };
const ENOUGH: usize = 100_000; // letters. Nobody reads more, and a list can hold the same one many times

impl Limits {
    fn show(&self, value: &Value) -> String {
        let mut out = String::new();
        self.add(value, self.levels, &mut out);
        out
    }

    fn add(&self, value: &Value, level: usize, out: &mut String) {
        match value {
            Value::None | Value::Unset => out.push_str("None"),
            Value::Bool(truth) => out.push_str(if *truth { "True" } else { "False" }),
            Value::Int(number) => drop(write!(out, "{number}")),
            Value::Float(number) => out.push_str(&short(*number)),
            Value::Str(text) => {
                let whole = quoted(text.part(0, text.len().min(self.text)));
                if whole.chars().count() <= self.text {
                    return out.push_str(&whole);
                }
                let (half, rest) = ((self.text - 3) / 2, (self.text - 2) / 2); // the beginning and the end say the most
                let ends: Vec<char> =
                    quoted(&[text.part(0, half), text.part(text.len() - rest, text.len())].concat()).chars().collect();
                out.extend(ends[..half].iter().chain(&['.'; 3]).chain(&ends[ends.len() - rest..]));
            }
            Value::Pair(..) | Value::Tuple(_) => {
                let parts = value.parts();
                let items = parts.as_deref().unwrap_or(&[]);
                self.row(items, level, ["(", if items.len() == 1 && level > 0 { ",)" } else { ")" }], self.tuple, out);
            }
            Value::List(list) => self.row(&list.items.borrow(), level, ["[", "]"], self.list, out),
            Value::Deque(deque) => {
                let items = deque.items.borrow();
                self.rows(
                    items.iter().map(|item| [item.clone()]),
                    items.len(),
                    level,
                    ["deque([", "])"],
                    self.list,
                    out,
                );
            }
            Value::Set(set) if !set.map.borrow().is_empty() => {
                self.row(&in_order(set.map.borrow().keys()), level, ["{", "}"], self.list, out)
            }
            Value::Set(_) => out.push_str("set()"),
            Value::Frozen(set) if !set.map.is_empty() => {
                self.row(&in_order(set.map.keys()), level, ["frozenset({", "})"], self.frozen, out)
            }
            Value::Frozen(_) => out.push_str("frozenset()"),
            Value::Dict(dict) => {
                let map = dict.map.borrow();
                let entries = in_order(map.keys()).into_iter().map(|key| {
                    let value = map.get(&key).ok().flatten().cloned();
                    [key, value.unwrap_or(Value::None)]
                });
                self.rows(entries, map.len(), level, ["{", "}"], self.dict, out);
            }
            Value::Range(range) => out.push_str(&format!(
                "range({}, {}{})",
                range.start,
                range.stop,
                if range.step == 1 { String::new() } else { format!(", {}", range.step) }
            )),
            Value::Slice(ends) => {
                out.push_str(&format!("slice({})", ends.iter().map(in_words).collect::<Vec<_>>().join(", ")))
            }
            Value::Iter(_) => out.push_str("<iterator>"),
            Value::Module(_) => out.push_str("<module>"),
            Value::Word(word) => out.push_str(&format!("<function {}>", word.name)),
            Value::Host(word) => out.push_str(&format!("<function {}>", word.name)),
            Value::Function(function) => {
                out.push_str(&format!("<function {}>", function.home.protos[function.which].name))
            }
            Value::Thing(thing) => out.push_str(&thing.shown()),
        }
    }

    fn row(&self, items: &[Value], level: usize, ends: [&str; 2], most: usize, out: &mut String) {
        self.rows(items.iter().map(|item| [item.clone()]), items.len(), level, ends, most, out);
    }

    /// Values, or keys with their values.
    fn rows<const N: usize>(
        &self,
        items: impl Iterator<Item = [Value; N]>,
        many: usize,
        level: usize,
        ends: [&str; 2],
        most: usize,
        out: &mut String,
    ) {
        let _ = work(many.min(most)); // which can be a lot for a small list that holds another one many times
        out.push_str(ends[0]);
        if level == 0 && many > 0 {
            out.push_str("...");
        } else {
            for (at, item) in items.take(most).enumerate() {
                if out.len() > ENOUGH {
                    break;
                }
                out.push_str(if at > 0 { ", " } else { "" });
                for (part, value) in item.iter().enumerate() {
                    out.push_str(if part > 0 { ": " } else { "" });
                    self.add(value, level - 1, out);
                }
            }
            out.push_str(if many > most { ", ..." } else { "" });
        }
        out.push_str(ends[1]);
    }
}

/// Sorted if that is possible.
fn in_order<'a>(items: impl Iterator<Item = &'a Value>) -> Vec<Value> {
    let items: Vec<Value> = items.cloned().collect();
    match sorted(&items) {
        Ok(order) => order.into_iter().map(|at| items[at].clone()).collect(),
        Err(_) => items,
    }
}

// --- f"{x:>8.2f}" ------------------------------------------------------------------------------------------------

/// What stands behind the colon.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Form {
    align: Option<char>,
    plus: bool,
    zeros: bool,
    width: usize,
    comma: bool,
    precision: Option<usize>,
    kind: Option<char>,
}

impl Form {
    /// [<>^] [+] [0] a width up to 99 [,] [. and one digit] [d f g s x %], of which each part can be left out.
    pub fn read(text: &str) -> Option<Form> {
        let mut letters = text.chars().peekable();
        let mut form = Form { align: letters.next_if(|c| "<>^".contains(*c)), ..Form::default() };
        form.plus = letters.next_if_eq(&'+').is_some();
        form.zeros = letters.next_if_eq(&'0').is_some();
        for _ in 0..2 {
            form.width = letters
                .next_if(char::is_ascii_digit)
                .map_or(form.width, |digit| form.width * 10 + digit as usize - '0' as usize);
        }
        form.comma = letters.next_if_eq(&',').is_some();
        if letters.next_if_eq(&'.').is_some() {
            form.precision = Some(letters.next().filter(char::is_ascii_digit)? as usize - '0' as usize);
        }
        form.kind = letters.next_if(|c| "dfgsx%".contains(*c));
        letters.next().is_none().then_some(form)
    }

    pub fn of(&self, value: &Value) -> Result<String, Fault> {
        let unknown = |kind: char| said(format!("Unknown format code '{kind}' for object of type '{}'", value.kind()));
        if let Value::Str(text) = value {
            return match self.kind {
                Some(kind) if kind != 's' => unknown(kind),
                _ if self.comma => said("Cannot specify ',' with 's'."),
                _ if self.plus => said("Sign not allowed in string format specifier"),
                _ => Ok(self.pad(text.part(0, self.precision.unwrap_or(usize::MAX).min(text.len())), '<')),
            };
        }
        let is_whole = value.as_whole().is_some();
        match self.kind {
            Some('s') => unknown('s'),
            Some(kind @ ('d' | 'x')) if !is_whole => unknown(kind),
            Some('x') if self.comma => said("Cannot specify ',' with 'x'."),
            None | Some('d' | 'x') if is_whole => {
                if self.precision.is_some() {
                    return said("Precision not allowed in integer format specifier");
                }
                let number = value.as_whole().unwrap_or(0);
                let digits = number.unsigned_abs();
                Ok(self.number(
                    number < 0,
                    if self.kind == Some('x') { format!("{digits:x}") } else { digits.to_string() },
                ))
            }
            kind => {
                let number = value.as_f64().unwrap_or(0.0) * if kind == Some('%') { 100.0 } else { 1.0 };
                let mut text = match kind {
                    Some('g') => general(number, Some(self.precision.unwrap_or(6)), false),
                    None => general(number, self.precision, true),
                    _ if number.is_finite() => format!("{:.*}", self.precision.unwrap_or(6), number.abs()),
                    _ => general(number, None, false),
                };
                text.push_str(if kind == Some('%') { "%" } else { "" });
                Ok(self.number(is_minus(number), text))
            }
        }
    }

    /// Puts the sign, the commas and the zeros where they belong.
    fn number(&self, minus: bool, text: String) -> String {
        let sign = if minus {
            "-"
        } else if self.plus {
            "+"
        } else {
            ""
        };
        if self.width == 0 && !self.comma {
            return if sign.is_empty() { text } else { [sign, &text].concat() };
        }
        let end = text.find(['.', 'e', '%']).filter(|_| self.kind != Some('x')).unwrap_or(text.len());
        let (whole, rest) = text.split_at(end);
        let mut whole = whole.to_string();
        let room =
            if self.zeros && self.align.is_none() { self.width.saturating_sub(sign.len() + rest.len()) } else { 0 };
        let comma = self.comma && whole.starts_with(|c: char| c.is_ascii_digit()); // and not for "inf"
        let commas = |digits: usize| if comma { (digits - 1) / 3 } else { 0 };
        while whole.len() + commas(whole.len()) < room {
            whole.insert(0, '0');
        }
        if comma {
            for at in (1..whole.len()).rev().filter(|at| (whole.len() - at) % 3 == 0).collect::<Vec<_>>() {
                whole.insert(at, ',');
            }
        }
        self.pad(&format!("{sign}{whole}{rest}"), '>')
    }

    fn pad(&self, text: &str, usual: char) -> String {
        let room = self.width.saturating_sub(text.chars().count());
        let fill = |many| if self.zeros { "0" } else { " " }.repeat(many);
        match self.align.unwrap_or(usual) {
            '<' => format!("{text}{}", fill(room)),
            '^' => format!("{}{text}{}", fill(room / 2), fill(room - room / 2)),
            _ => format!("{}{text}", fill(room)),
        }
    }
}
