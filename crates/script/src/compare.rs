// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Whether two values are equal, which one comes first, and the number that stands for a key in a table.

use std::cell::Cell;
use std::cmp::Ordering;
use std::hash::{DefaultHasher, Hasher};

use crate::fault::{Fault, said};
use crate::table::Map;
use crate::tree::Compare;
use crate::value::*;

const MOST: usize = 30_000_000; // values that one step of a script may look at
const DEEPEST: u32 = 300; // lists inside each other
const DEEPEST_KEY: u32 = 4; // tuples inside each other in a key

thread_local! {
    static WORK: Cell<usize> = const { Cell::new(0) };
}

/// Counts the values that are looked at. Lists that hold the same list many times could keep one step busy for years.
pub fn work(values: usize) -> Result<(), Fault> {
    WORK.set(WORK.get() + values);
    if WORK.get() > MOST { said("that is far too much for one step") } else { Ok(()) }
}

/// How many it were since the last rest().
pub fn worked() -> usize {
    WORK.get()
}

pub fn rest() {
    WORK.set(0);
}

/// As "==" has it.
pub fn equal(a: &Value, b: &Value) -> Result<bool, Fault> {
    equal_at(a, b, 0)
}

/// As a list looks for something in it: whatever is the very same thing is equal, too.
pub fn matches(a: &Value, b: &Value) -> Result<bool, Fault> {
    matches_at(a, b, 0)
}

fn matches_at(a: &Value, b: &Value, deep: u32) -> Result<bool, Fault> {
    Ok(a.same(b) || equal_at(a, b, deep)?)
}

fn equal_at(a: &Value, b: &Value, deep: u32) -> Result<bool, Fault> {
    if deep > DEEPEST {
        return Err(Fault::too_deep());
    }
    let same_rows =
        |a: &[Value], b: &[Value]| Ok(a.len() == b.len() && difference(a.iter(), b.iter(), deep)?.is_none());
    match (a, b) {
        (Value::Int(a), Value::Int(b)) => return Ok(a == b),
        (Value::Str(a), Value::Str(b)) => return Ok(***a == ***b),
        (Value::Pair(a, b), Value::Pair(c, d)) => return Ok((a, b) == (c, d)),
        (Value::List(a), Value::List(b)) => return same_rows(&a.items.borrow(), &b.items.borrow()),
        (Value::Deque(a), Value::Deque(b)) => {
            let (a, b) = (a.items.borrow(), b.items.borrow());
            return Ok(a.len() == b.len() && difference(a.iter(), b.iter(), deep)?.is_none());
        }
        (Value::Range(a), Value::Range(b)) => {
            return Ok(a.len() == b.len() && (0..a.len().min(2)).all(|at| a.at(at) == b.at(at)));
        }
        (Value::Dict(a), Value::Dict(b)) => {
            let (a, b) = (a.map.borrow(), b.map.borrow());
            work(a.len())?;
            for (key, value) in a.iter() {
                match b.get(key)? {
                    Some(other) if matches_at(value, other, deep + 1)? => {}
                    _ => return Ok(false),
                }
            }
            return Ok(a.len() == b.len());
        }
        _ => {}
    }
    if a.is_number() && b.is_number() {
        return Ok(numbers(a, b) == Some(Ordering::Equal));
    }
    if let (Some(a), Some(b)) = (a.parts(), b.parts()) {
        return same_rows(&a, &b);
    }
    Ok(sets(a, b, |a, b| a.len() == b.len() && a.is_inside(b)).unwrap_or_else(|| a.same(b)))
}

/// The first two that are not the same, as far as both rows go.
fn difference<'a>(
    a: impl Iterator<Item = &'a Value>,
    b: impl Iterator<Item = &'a Value>,
    deep: u32,
) -> Result<Option<[&'a Value; 2]>, Fault> {
    let mut many = 1;
    for (a, b) in a.zip(b) {
        if !matches_at(a, b, deep + 1)? {
            work(many)?;
            return Ok(Some([a, b]));
        }
        many += 1;
    }
    work(many)?;
    Ok(None)
}

/// Both as tables, when they are sets.
pub fn sets<X>(a: &Value, b: &Value, use_them: impl FnOnce(&Map, &Map) -> X) -> Option<X> {
    Some(match (a, b) {
        (Value::Set(a), Value::Set(b)) => use_them(&a.map.borrow(), &b.map.borrow()),
        (Value::Set(a), Value::Frozen(b)) => use_them(&a.map.borrow(), &b.map),
        (Value::Frozen(a), Value::Set(b)) => use_them(&a.map, &b.map.borrow()),
        (Value::Frozen(a), Value::Frozen(b)) => use_them(&a.map, &b.map),
        _ => return None,
    })
}

/// Two numbers of any kind, exactly. None when one of them is not a number after all (NaN).
fn numbers(a: &Value, b: &Value) -> Option<Ordering> {
    match (a.as_whole(), b.as_whole()) {
        (Some(a), Some(b)) => Some(a.cmp(&b)),
        (Some(a), None) => whole_and_float(a, b.as_f64()?),
        (None, Some(b)) => whole_and_float(b, a.as_f64()?).map(Ordering::reverse),
        (None, None) => a.as_f64()?.partial_cmp(&b.as_f64()?),
    }
}

fn whole_and_float(a: i64, b: f64) -> Option<Ordering> {
    let whole = b.trunc() as i128; // the largest one there is for what is even larger
    let rest = 0.0.partial_cmp(&(b - b.trunc())).unwrap_or(Ordering::Equal);
    if b.is_nan() { None } else { Some(i128::from(a).cmp(&whole).then(rest)) }
}

/// a < b and the three others like it.
pub fn in_order(a: &Value, how: Compare, b: &Value) -> Result<bool, Fault> {
    in_order_at(a, how, b, 0)
}

fn holds(order: Ordering, how: Compare) -> bool {
    match how {
        Compare::Lt => order.is_lt(),
        Compare::LtE => order.is_le(),
        Compare::Gt => order.is_gt(),
        _ => order.is_ge(),
    }
}

/// The first ones that differ decide, or else the length.
fn rows_in_order<'a, X, Y>(a: X, how: Compare, b: Y, deep: u32) -> Result<bool, Fault>
where
    X: ExactSizeIterator<Item = &'a Value>,
    Y: ExactSizeIterator<Item = &'a Value>,
{
    let long = a.len().cmp(&b.len());
    match difference(a, b, deep)? {
        Some([a, b]) => in_order_at(a, how, b, deep + 1),
        None => Ok(holds(long, how)),
    }
}

fn in_order_at(a: &Value, how: Compare, b: &Value, deep: u32) -> Result<bool, Fault> {
    if deep > DEEPEST {
        return Err(Fault::too_deep());
    }
    match (a, b) {
        (Value::Str(a), Value::Str(b)) => return Ok(holds((***a).cmp(&***b), how)),
        (Value::List(a), Value::List(b)) => {
            return rows_in_order(a.items.borrow().iter(), how, b.items.borrow().iter(), deep);
        }
        (Value::Deque(a), Value::Deque(b)) => {
            return rows_in_order(a.items.borrow().iter(), how, b.items.borrow().iter(), deep);
        }
        _ if a.is_number() && b.is_number() => return Ok(numbers(a, b).is_some_and(|order| holds(order, how))),
        _ => {}
    }
    if let (Some(a), Some(b)) = (a.parts(), b.parts()) {
        return rows_in_order(a.iter(), how, b.iter(), deep);
    }
    let inside = |a: &Map, b: &Map| match how {
        Compare::Lt => a.len() < b.len() && a.is_inside(b),
        Compare::LtE => a.is_inside(b),
        Compare::Gt => b.len() < a.len() && b.is_inside(a),
        _ => b.is_inside(a),
    };
    let sign = match how {
        Compare::Lt => "<",
        Compare::LtE => "<=",
        Compare::Gt => ">",
        _ => ">=",
    };
    sets(a, b, inside).ok_or_else(|| {
        Fault::new(format!("'{sign}' not supported between instances of '{}' and '{}'", a.kind(), b.kind()))
    })
}

// --- keys ------------------------------------------------------------------------------------------------

/// A number for a key. What is equal has the same one, also 1, 1.0 and True.
#[inline]
pub fn hash(key: &Value) -> Result<u64, Fault> {
    match key {
        Value::Pair(a, b) => Ok(pair(i64::from(*a), i64::from(*b))),
        _ => hash_part(key, DEEPEST_KEY, key),
    }
}

#[inline]
fn mix(all: u64, more: u64) -> u64 {
    let mixed = (all.rotate_left(5) ^ more).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    mixed ^ (mixed >> 32)
}

/// The same as for any tuple of two numbers.
#[inline]
fn pair(a: i64, b: i64) -> u64 {
    mix(mix(2, mix(0, a as u64)), mix(0, b as u64))
}

fn hash_part(value: &Value, deep: u32, key: &Value) -> Result<u64, Fault> {
    let whole = |number: i64| mix(0, number as u64);
    Ok(match value {
        Value::Int(number) => whole(*number),
        Value::Bool(truth) => whole(i64::from(*truth)),
        Value::Float(number) if number.trunc() == *number && number.abs() < 9e18 => whole(*number as i64),
        Value::Float(number) => mix(1, number.to_bits()),
        Value::Pair(a, b) => pair(i64::from(*a), i64::from(*b)),
        Value::Str(text) => text.hash(|| {
            let mut hasher = DefaultHasher::new();
            hasher.write(text.as_bytes());
            hasher.finish()
        }),
        Value::Tuple(_) | Value::Frozen(_) if deep == 0 => return said("a key cannot be nested that deeply"),
        Value::Tuple(items) => {
            work(items.len())?;
            items
                .iter()
                .try_fold(items.len() as u64, |all, item| Ok::<_, Fault>(mix(all, hash_part(item, deep - 1, key)?)))?
        }
        Value::Frozen(set) => {
            work(set.map.len())?;
            for item in set.map.keys().filter(|item| matches!(item, Value::Tuple(_) | Value::Frozen(_))) {
                hash_part(item, deep - 1, key)?;
            }
            set.map.hash()
        }
        Value::Range(range) => mix(range.start as u64, range.len() as u64),
        Value::List(_) | Value::Dict(_) | Value::Set(_) | Value::Deque(_) => {
            return said(format!("cannot use '{}' as a key (unhashable type: '{}')", key.kind(), value.kind()));
        }
        _ => mix(3, value.address() as u64),
    })
}

/// Whether two values with the same hash are the same key.
#[inline]
pub fn same_key(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Pair(a, b), Value::Pair(c, d)) => (a, b) == (c, d),
        (Value::Int(a), Value::Int(b)) => a == b,
        _ => matches(a, b).unwrap_or(false),
    }
}

// --- sorting -----------------------------------------------------------------------------------------------

/// The sequence in which these keys are in order. What is equal stays as it is.
pub fn sorted(keys: &[Value]) -> Result<Vec<usize>, Fault> {
    let mut order: Vec<usize> = (0..keys.len()).collect();
    work(keys.len() * 8)?;
    if keys.iter().all(|key| key.as_f64().is_some_and(|number| !number.is_nan())) {
        order.sort_by(|a, b| numbers(&keys[*a], &keys[*b]).unwrap_or(Ordering::Equal));
        return Ok(order);
    }
    // Comparing can fail here, so this merges ever longer pieces by itself.
    let mut size = 1;
    while size < order.len() {
        let mut merged = Vec::with_capacity(order.len());
        for both in order.chunks(2 * size) {
            let (mut a, mut b) = both.split_at(size.min(both.len()));
            while let ([first, rest @ ..], [other, others @ ..]) = (a, b) {
                if in_order(&keys[*other], Compare::Lt, &keys[*first])? {
                    merged.push(*other);
                    b = others;
                } else {
                    merged.push(*first);
                    a = rest;
                }
            }
            merged.extend(a.iter().chain(b));
        }
        order = merged;
        size *= 2;
    }
    Ok(order)
}
