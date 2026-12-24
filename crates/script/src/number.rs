// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What signs do with values, and the numbers that are made of others or of texts.

use crate::compare::sets;
use crate::fault::{Fault, said};
pub use crate::parse::LARGEST;
use crate::table::Map;
use crate::text::quoted;
use crate::tree::{One, Two};
use crate::value::*;

pub const MOST: usize = 20_000; // things in a list, or letters in a text

pub fn sign(how: Two) -> &'static str {
    match how {
        Two::Add => "+",
        Two::Sub => "-",
        Two::Mult => "*",
        Two::Div => "/",
        Two::FloorDiv => "//",
        Two::Mod => "%",
        Two::Pow => "** or pow()",
        Two::BitAnd => "&",
        Two::BitOr => "|",
        Two::BitXor => "^",
        Two::LShift => "<<",
        Two::RShift => ">>",
    }
}

fn unsupported<X>(how: Two, a: &Value, b: &Value) -> Result<X, Fault> {
    said(format!("unsupported operand type(s) for {}: '{}' and '{}'", sign(how), a.kind(), b.kind()))
}

// --- values stay small -----------------------------------------------------------------------------------

pub fn is_small(number: i64) -> bool {
    number.unsigned_abs() <= LARGEST as u64
}

/// So that a script cannot fill the memory.
pub fn fit(value: &Value) -> Result<(), Fault> {
    match value {
        Value::Int(number) if !is_small(*number) => too_large(),
        Value::Str(_)
        | Value::List(_)
        | Value::Tuple(_)
        | Value::Dict(_)
        | Value::Set(_)
        | Value::Frozen(_)
        | Value::Deque(_) => fit_long(value.len().unwrap_or(0)),
        _ => Ok(()),
    }
}

pub fn fit_long(long: usize) -> Result<(), Fault> {
    if long > MOST { said(format!("that has become longer than {MOST}")) } else { Ok(()) }
}

pub fn too_large<X>() -> Result<X, Fault> {
    said("that number is too large")
}

pub fn too_long<X>() -> Result<X, Fault> {
    said(format!("that would be longer than {MOST}"))
}

/// A whole number, unless it has grown out of all bounds.
fn whole(number: Option<i64>) -> Result<Value, Fault> {
    number.filter(|number| is_small(*number)).map_or_else(too_large, |number| Ok(Value::Int(number)))
}

// --- a sign between two values --------------------------------------------------------------------------------

pub fn two(how: Two, a: &Value, b: &Value) -> Result<Value, Fault> {
    if let (Some(x), Some(y)) = (a.as_whole(), b.as_whole()) {
        return whole_two(how, a, x, b, y);
    }
    if let (Some(x), Some(y)) = (a.as_f64(), b.as_f64()) {
        return match how {
            Two::Add => Ok(Value::Float(x + y)),
            Two::Sub => Ok(Value::Float(x - y)),
            Two::Mult => Ok(Value::Float(x * y)),
            Two::Div | Two::FloorDiv | Two::Mod if y == 0.0 => said("division by zero"),
            Two::Div => Ok(Value::Float(x / y)),
            Two::FloorDiv => Ok(Value::Float(floor_and_rest(x, y).0)),
            Two::Mod => Ok(Value::Float(floor_and_rest(x, y).1)),
            Two::Pow => power(a, b),
            Two::LShift if y > 100.0 => too_large(),
            _ => unsupported(how, a, b),
        };
    }
    match how {
        Two::LShift if b.as_f64().is_some_and(|often| often > 100.0) => too_large(),
        Two::Add => add(a, b),
        Two::Mult => times(a, b),
        Two::Pow => power(a, b),
        Two::Mod if matches!(a, Value::Str(_)) => said("% does not fill in texts here. Write f\"{x}\""),
        _ => {
            if let (Two::BitOr, Value::Dict(a), Value::Dict(b)) = (how, a, b) {
                return Ok(Value::dict(a.map.borrow().with(&b.map.borrow())));
            }
            let work = |x: &Map, y: &Map| {
                Some(match how {
                    Two::Sub => x.only(y, false),
                    Two::BitAnd => x.only(y, true),
                    Two::BitOr => x.with(y),
                    Two::BitXor => x.either(y),
                    _ => return None,
                })
            };
            match sets(a, b, work).flatten() {
                Some(result) => Ok(if let Value::Set(_) = a { Value::set(result) } else { Value::frozen(result) }),
                None => unsupported(how, a, b),
            }
        }
    }
}

fn whole_two(how: Two, a: &Value, x: i64, b: &Value, y: i64) -> Result<Value, Fault> {
    let truths = matches!((a, b), (Value::Bool(_), Value::Bool(_)));
    let bits = |number: i64| Ok(if truths { Value::Bool(number != 0) } else { Value::Int(number) });
    match how {
        Two::Add => whole(x.checked_add(y)),
        Two::Sub => x.checked_sub(y).map_or_else(too_large, |number| Ok(Value::Int(number))),
        Two::Mult => whole(x.checked_mul(y)),
        Two::Div | Two::FloorDiv | Two::Mod if y == 0 => said("division by zero"),
        Two::Div => Ok(Value::Float(x as f64 / y as f64)),
        Two::FloorDiv => Ok(Value::Int(floor(x, y))),
        Two::Mod => Ok(Value::Int(x - floor(x, y) * y)),
        Two::Pow => power(a, b),
        Two::BitAnd => bits(x & y),
        Two::BitOr => bits(x | y),
        Two::BitXor => bits(x ^ y),
        Two::LShift | Two::RShift if y < 0 => said("negative shift count"),
        Two::LShift if x == 0 && y <= 100 => Ok(Value::Int(0)),
        Two::LShift if y > 60 => too_large(),
        Two::LShift => whole(x.checked_mul(1 << y)),
        Two::RShift => Ok(Value::Int(x >> y.min(63))),
    }
}

/// How often one whole number fits into another, always rounded down.
fn floor(x: i64, y: i64) -> i64 {
    let often = x.wrapping_div(y);
    often - i64::from(x.wrapping_rem(y) != 0 && (x < 0) != (y < 0))
}

/// The same for numbers with a fraction, and what is left, which has the sign of the second one.
fn floor_and_rest(x: f64, y: f64) -> (f64, f64) {
    let mut rest = x % y;
    if rest == 0.0 {
        rest = 0f64.copysign(y);
    } else if (rest < 0.0) != (y < 0.0) {
        rest += y;
    }
    let often = ((x - rest) / y).round();
    (if often == 0.0 { 0f64.copysign(x / y) } else { often }, rest)
}

fn add(a: &Value, b: &Value) -> Result<Value, Fault> {
    fit_long(a.len().unwrap_or(0) + b.len().unwrap_or(0))?;
    match (a, b) {
        (Value::Str(x), Value::Str(y)) => return Ok(Value::text([&***x, &***y].concat())),
        (Value::List(x), Value::List(y)) => {
            return Ok(Value::list([&x.items.borrow()[..], &y.items.borrow()[..]].concat()));
        }
        (Value::Deque(x), Value::Deque(y)) => return Ok(Value::deque([x.all(), y.all()].concat().into(), x.most)),
        _ => {}
    }
    match (a.parts(), b.parts(), a) {
        (Some(x), Some(y), _) => Ok(Value::tuple([&x[..], &y[..]].concat())),
        (Some(_), ..) | (.., Value::Str(_) | Value::List(_) | Value::Deque(_)) => {
            said(format!("can only concatenate {0} (not \"{1}\") to {0}", a.kind(), b.kind()))
        }
        _ => unsupported(Two::Add, a, b),
    }
}

fn times(a: &Value, b: &Value) -> Result<Value, Fault> {
    let is_row = |value: &Value| {
        matches!(value, Value::Str(_) | Value::List(_) | Value::Pair(..) | Value::Tuple(_) | Value::Deque(_))
    };
    for (row, often) in [(a, b), (b, a)] {
        let Some(times) = often.as_whole().filter(|_| is_row(row)) else { continue };
        let times = if row.len() == Some(0) { 0 } else { times.max(0) as usize }; // nothing stays nothing
        if row.len().unwrap_or(0).saturating_mul(times) > MOST {
            return too_long();
        }
        let repeated = |items: &[Value]| {
            if matches!(items.first(), Some(Value::List(_) | Value::Dict(_) | Value::Set(_) | Value::Deque(_))) {
                return said("that would be one list many times. Write [[0] * 8 for _ in range(8)]");
            }
            Ok(std::iter::repeat_n(items, times).flatten().cloned().collect::<Vec<Value>>())
        };
        return Ok(match row {
            Value::Str(text) => Value::text(text.repeat(times)),
            Value::List(list) => Value::list(repeated(&list.items.borrow())?),
            Value::Deque(deque) => Value::deque(repeated(&deque.all())?.into(), deque.most),
            _ => Value::tuple(repeated(row.parts().as_deref().unwrap_or(&[]))?),
        });
    }
    if is_row(a) || is_row(b) {
        let other = if is_row(a) { b } else { a };
        return said(format!("can't multiply sequence by non-int of type '{}'", other.kind()));
    }
    unsupported(Two::Mult, a, b)
}

pub fn power(a: &Value, b: &Value) -> Result<Value, Fault> {
    if b.as_f64().is_some_and(|power| power.abs() > 100.0) {
        return said("that power is too large");
    }
    let (Some(x), Some(y)) = (a.as_f64(), b.as_f64()) else { return unsupported(Two::Pow, a, b) };
    if let (Some(x), Some(y @ 0..)) = (a.as_whole(), b.as_whole()) {
        return whole(x.checked_pow(y as u32));
    }
    if x == 0.0 && y < 0.0 {
        return said("zero to a negative power");
    }
    if x < 0.0 && y.fract() != 0.0 {
        return said("a negative number has no real power with a fraction");
    }
    let result = x.powf(y);
    if result.is_infinite() && x.is_finite() {
        Err(Fault::called("OverflowError", "that number is too large"))
    } else {
        Ok(Value::Float(result))
    }
}

pub fn one(how: One, value: &Value) -> Result<Value, Fault> {
    let sign = match how {
        One::Not => return Ok(Value::Bool(!value.is_true())),
        One::Minus => "-",
        One::Plus => "+",
        One::Invert => "~",
    };
    match (how, value.as_whole(), value) {
        (One::Minus, Some(number), _) => Ok(Value::Int(number.saturating_neg())),
        (One::Plus, Some(number), _) => Ok(Value::Int(number)),
        (One::Invert, Some(number), _) => Ok(Value::Int(!number)),
        (One::Minus, _, Value::Float(number)) => Ok(Value::Float(-number)),
        (One::Plus, _, Value::Float(number)) => Ok(Value::Float(*number)),
        _ => said(format!("bad operand type for unary {sign}: '{}'", value.kind())),
    }
}

// --- one number --------------------------------------------------------------------------------------------------

pub fn absolute(value: &Value) -> Result<Value, Fault> {
    match (value.as_whole(), value) {
        (Some(number), _) => Ok(Value::Int(number.saturating_abs())),
        (_, Value::Float(number)) => Ok(Value::Float(number.abs())),
        _ => said(format!("bad operand type for abs(): '{}'", value.kind())),
    }
}

/// For what only works with real numbers.
pub fn real(value: &Value) -> Result<f64, Fault> {
    value.as_f64().ok_or_else(|| Fault::new(format!("must be real number, not {}", value.kind())))
}

/// For what only works with whole numbers, such as a place in a list.
pub fn index(value: &Value) -> Result<i64, Fault> {
    value.as_whole().ok_or_else(|| Fault::new(format!("'{}' object cannot be interpreted as an integer", value.kind())))
}

pub fn from_float(number: f64) -> Result<Value, Fault> {
    if number.is_nan() {
        return said("cannot convert float NaN to integer");
    }
    if number.is_infinite() {
        return said("cannot convert float infinity to integer");
    }
    whole((number.abs() < 9e18).then_some(number as i64))
}

/// To the even neighbour when it is exactly in the middle.
pub fn round(value: &Value, places: Option<&Value>) -> Result<Value, Fault> {
    let places = match places {
        None | Some(Value::None) => None,
        Some(places) => Some(index(places)?.clamp(-20, 300)),
    };
    if let Some(number) = value.as_whole() {
        let Some(places) = places.filter(|places| *places < 0) else { return Ok(Value::Int(number)) };
        let Some(unit) = 10i64.checked_pow(places.unsigned_abs() as u32) else { return Ok(Value::Int(0)) };
        let (low, rest) = (number.div_euclid(unit), number.rem_euclid(unit));
        let up = rest > unit - rest || rest == unit - rest && low % 2 != 0;
        return whole((low + i64::from(up)).checked_mul(unit));
    }
    let Value::Float(number) = *value else {
        return said(format!("type {} doesn't define __round__ method", value.kind()));
    };
    match places {
        None => from_float(number.round_ties_even()),
        Some(places @ 0..) => Ok(Value::Float(format!("{number:.*}", places as usize).parse().unwrap_or(number))),
        Some(places) => {
            let unit = 10f64.powi(-places as i32);
            Ok(Value::Float((number / unit).round_ties_even() * unit))
        }
    }
}

// --- numbers from texts ----------------------------------------------------------------------------------------------

pub fn whole_from_text(text: &str, base: u32) -> Result<Value, Fault> {
    let trimmed = text.trim();
    let (minus, mut digits) = trimmed.strip_prefix('-').map_or((false, trimmed), |rest| (true, rest));
    digits = digits.strip_prefix(if minus { "-" } else { "+" }).filter(|_| !minus).unwrap_or(digits);
    let start = match base {
        2 => ["0b", "0B"],
        8 => ["0o", "0O"],
        _ => ["0x", "0X"],
    };
    if matches!(base, 2 | 8 | 16) {
        digits = start.iter().find_map(|start| digits.strip_prefix(start)).unwrap_or(digits);
    }
    let plain = digits.replace('_', "");
    let fine = !digits.starts_with('_') && !digits.ends_with('_') && !digits.contains("__") && !plain.is_empty();
    if !fine || !plain.chars().all(|c| c.is_digit(base)) {
        return said(format!("invalid literal for int() with base {base}: {}", quoted(text)));
    }
    whole(i64::from_str_radix(&plain, base).ok().map(|number| if minus { -number } else { number }))
}

pub fn float_from_text(text: &str) -> Result<f64, Fault> {
    text.trim()
        .replace('_', "")
        .parse()
        .map_err(|_| Fault::new(format!("could not convert string to float: {}", quoted(text))))
}

/// The numbers in a text, such as 1200 in "Score: 1,200".
pub fn numbers(text: &str) -> Vec<Value> {
    let letters: Vec<char> = text.chars().collect();
    let digit = |all: &[char], at: usize| all.get(at).is_some_and(char::is_ascii_digit);
    // A comma or a space between a digit and three others is only there for people.
    let apart = |at: usize| {
        matches!(letters[at], ',' | ' ')
            && at > 0
            && digit(&letters, at - 1)
            && (1..4).all(|next| digit(&letters, at + next))
            && !digit(&letters, at + 4)
    };
    let plain: Vec<char> = (0..letters.len()).filter(|at| !apart(*at)).map(|at| letters[at]).collect();
    let (mut found, mut at) = (Vec::new(), 0);
    while at < plain.len() {
        let start = at;
        at += usize::from(plain[at] == '-');
        if !digit(&plain, at) {
            at = start + 1;
            continue;
        }
        while digit(&plain, at)
            || plain.get(at) == Some(&'.') && digit(&plain, at + 1) && !plain[start..at].contains(&'.')
        {
            at += 1;
        }
        let number: String = plain[start..at].iter().collect();
        // One with very many digits, such as the number of an order, is not kept to the last of them.
        found.push(number.parse().map_or_else(|_| Value::Float(number.parse().unwrap_or(0.0)), Value::Int));
    }
    found
}

/// The sum of many numbers. What rounding cuts off is kept apart, so that ten times 0.1 is 1.
#[derive(Default)]
pub struct Sum {
    whole: i64,
    float: Option<(f64, f64)>, // the sum, and what it has lost
}

impl Sum {
    pub fn add(&mut self, value: &Value) -> Result<(), Fault> {
        match (value.as_whole(), value.as_f64(), self.float) {
            (Some(number), _, None) => self.whole = self.whole.checked_add(number).map_or_else(too_large, Ok)?,
            (_, Some(number), so_far) => {
                let (sum, lost) = so_far.unwrap_or((self.whole as f64, 0.0));
                let next = sum + number;
                let more = if sum.abs() >= number.abs() { (sum - next) + number } else { (number - next) + sum };
                self.float = Some((next, lost + if more.is_finite() { more } else { 0.0 }));
            }
            _ => return unsupported(Two::Add, &self.total(), value),
        }
        Ok(())
    }

    pub fn total(&self) -> Value {
        self.float.map_or(Value::Int(self.whole), |(sum, lost)| Value::Float(sum + lost))
    }
}
