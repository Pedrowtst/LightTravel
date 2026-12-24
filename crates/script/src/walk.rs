// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Getting into a value: one part after the other, one place, or several of them as in x[1:3].

use std::rc::Rc;

use crate::compare::{matches, work};
use crate::fault::{Fault, said};
use crate::heap::put_into;
use crate::number::fit;
use crate::text::in_words;
use crate::value::*;
use crate::words::{letter, set_of};

/// One part after the other.
pub enum Walk {
    Items(std::vec::IntoIter<Value>),
    /// The next number, how far it is to the one after it, and how many are left.
    Range(i64, i64, usize),
    /// A text or a row of values, and where it is in there.
    Row(Value, usize),
    /// Of which next() takes away one by one, and which several can share.
    Iter(Rc<Iter>),
}

impl Iterator for Walk {
    type Item = Value;

    #[inline]
    fn next(&mut self) -> Option<Value> {
        match self {
            Walk::Items(items) => items.next(),
            Walk::Range(next, step, left) => {
                *left = left.checked_sub(1)?;
                let number = *next;
                *next += *step;
                Some(Value::Int(number))
            }
            Walk::Row(row, at) => {
                *at += 1;
                match row {
                    Value::List(list) => list.items.borrow().get(*at - 1).cloned(),
                    Value::Tuple(items) => items.get(*at - 1).cloned(),
                    Value::Str(text) => (*at <= text.len()).then(|| letter(text.letter(*at - 1))),
                    Value::Deque(deque) => deque.items.borrow().get(*at - 1).cloned(),
                    _ => row.parts().and_then(|parts| parts.get(*at - 1).cloned()),
                }
            }
            Walk::Iter(iter) => iter.0.borrow_mut().next(),
        }
    }
}

impl Walk {
    /// What it still holds.
    pub fn left(&self) -> &[Value] {
        match self {
            Walk::Items(items) => items.as_slice(),
            Walk::Row(row, _) => std::slice::from_ref(row),
            _ => &[],
        }
    }
}

/// What a loop of a script goes through: what is in a list now, because the loop may change it.
pub fn values(value: &Value) -> Result<Walk, Fault> {
    let now = match value {
        Value::List(list) => list.items.borrow().clone(),
        Value::Deque(deque) => deque.all(),
        Value::Thing(thing) => <[f64; 2]>::from(thing.place()).map(Value::Float).into(),
        Value::Iter(_) => return said(format!("{} is not a list", start(value))),
        _ => return iter(value).map_err(|_| Fault::new(format!("{} is not a list", start(value)))),
    };
    Ok(Walk::Items(now.into_iter()))
}

/// What a word goes through.
pub fn iter(value: &Value) -> Result<Walk, Fault> {
    work(value.len().unwrap_or(0))?;
    let keys: Vec<Value> = match value {
        Value::Range(range) => return Ok(Walk::Range(range.start, range.step, range.len())),
        Value::Iter(iter) => return Ok(Walk::Iter(iter.clone())),
        Value::List(_) | Value::Pair(..) | Value::Tuple(_) | Value::Str(_) | Value::Deque(_) => {
            return Ok(Walk::Row(value.clone(), 0));
        }
        Value::Dict(dict) => dict.map.borrow().keys().cloned().collect(),
        Value::Set(set) => set.map.borrow().keys().cloned().collect(),
        Value::Frozen(set) => set.map.keys().cloned().collect(),
        _ => return said(format!("'{}' object is not iterable", value.kind())),
    };
    Ok(Walk::Items(keys.into_iter()))
}

/// The beginning of a value, for a message.
pub fn start(value: &Value) -> String {
    in_words(value).chars().take(40).collect()
}

// --- one place -------------------------------------------------------------------------------------------------

/// Which place a key means. It counts from the end when it is less than nothing.
fn place(key: &Value, long: usize, holder: &Value, how: &str) -> Result<usize, Fault> {
    let kind = holder.kind();
    let kind = if kind == "str" { "string" } else { kind };
    let Some(at) = key.as_whole() else {
        return said(format!("{kind} indices must be integers or slices, not {}", key.kind()));
    };
    let at = if at < 0 { at + long as i64 } else { at };
    if (0..long as i64).contains(&at) { Ok(at as usize) } else { said(format!("{kind} {how}index out of range")) }
}

/// holder[key]
pub fn at(holder: &Value, key: &Value) -> Result<Value, Fault> {
    if let Value::Dict(dict) = holder {
        return match (dict.map.borrow().get(key)?, &dict.kind) {
            (Some(value), _) => Ok(value.clone()),
            (None, DictKind::Counter) => Ok(Value::Int(0)),
            _ => Err(Fault::no_such_key(key)),
        };
    }
    let Some(long) = holder.len().filter(|_| !matches!(holder, Value::Set(_) | Value::Frozen(_))) else {
        return said(format!("{} has no parts", start(holder)));
    };
    if let Value::Slice(ends) = key {
        return cut_out(holder, &Cut::new(ends, long)?);
    }
    let at = place(key, long, holder, "")?;
    Ok(match holder {
        Value::List(list) => list.items.borrow()[at].clone(),
        Value::Deque(deque) => deque.items.borrow()[at].clone(),
        Value::Str(text) => letter(text.letter(at)),
        Value::Range(range) => Value::Int(range.at(at)),
        _ => holder.parts().map_or(Value::None, |parts| parts[at].clone()),
    })
}

/// holder[key] = value
pub fn put(holder: &Value, key: Value, value: Value) -> Result<(), Fault> {
    put_into(holder, &value);
    // What was there before goes when nothing is borrowed any more, as it may be a list that leads back here.
    let old = match holder {
        Value::List(list) => {
            if let Value::Slice(ends) = &key {
                return put_several(holder, list, ends, &value);
            }
            let at = place(&key, list.items.borrow().len(), holder, "assignment ")?;
            Some(std::mem::replace(&mut list.items.borrow_mut()[at], value))
        }
        Value::Deque(deque) => {
            let at = place(&key, deque.items.borrow().len(), holder, "")?;
            Some(std::mem::replace(&mut deque.items.borrow_mut()[at], value))
        }
        Value::Dict(dict) => {
            put_into(holder, &key);
            dict.map.borrow_mut().put(key, value)?
        }
        _ => return said("only a list or a dict can be changed like that"),
    };
    drop(old);
    fit(holder)
}

/// del holder[key]
pub fn delete(holder: &Value, key: &Value) -> Result<(), Fault> {
    let old = match (holder, key) {
        (Value::List(list), Value::Slice(ends)) => {
            let mut places: Vec<usize> = Cut::new(ends, list.items.borrow().len())?.places().collect();
            places.sort_unstable();
            let (items, mut next) = (list.items.take(), places.into_iter().peekable());
            let (gone, kept) =
                items.into_iter().enumerate().partition::<Vec<_>, _>(|(at, _)| next.next_if_eq(at).is_some());
            list.items.replace(kept.into_iter().map(|(_, item)| item).collect());
            drop(gone);
            None
        }
        (Value::List(list), _) => {
            let at = place(key, list.items.borrow().len(), holder, "assignment ")?;
            Some(list.items.borrow_mut().remove(at))
        }
        (Value::Deque(deque), _) => {
            let at = place(key, deque.items.borrow().len(), holder, "")?;
            deque.items.borrow_mut().remove(at)
        }
        (Value::Dict(dict), _) => {
            let old = dict.map.borrow_mut().take(key)?;
            Some(old.ok_or_else(|| Fault::no_such_key(key))?)
        }
        _ => return said(format!("'{}' object does not support item deletion", holder.kind())),
    };
    drop(old);
    Ok(())
}

/// value in holder
pub fn contains(holder: &Value, value: &Value) -> Result<bool, Fault> {
    let search = |items: &[Value]| {
        work(items.len())?;
        for item in items {
            if matches(item, value)? {
                return Ok(true);
            }
        }
        Ok(false)
    };
    match holder {
        Value::Set(_) | Value::Frozen(_) if matches!(value, Value::Set(_)) => {
            contains(holder, &Value::frozen(set_of(value)?)) // which can be in there, as a set itself cannot
        }
        Value::Dict(dict) => dict.map.borrow().has(value),
        Value::Set(set) => set.map.borrow().has(value),
        Value::Frozen(set) => set.map.has(value),
        Value::List(list) => search(&list.items.borrow()),
        Value::Str(text) => match value.as_str() {
            Some(part) => Ok(text.contains(part)),
            None => said(format!("'in <string>' requires string as left operand, not {}", value.kind())),
        },
        Value::Range(range) => match value.as_f64() {
            Some(number) if number.fract() == 0.0 && number.abs() < 1e15 => Ok(range.has(number as i64)),
            _ => Ok(false),
        },
        Value::Deque(_) | Value::Pair(..) | Value::Tuple(_) => search(&iter(holder)?.collect::<Vec<_>>()),
        _ => said(format!("argument of type '{}' is not a container or iterable", holder.kind())),
    }
}

// --- several places ------------------------------------------------------------------------------------------------

/// Which places x[1:9:2] means in something that is so long.
struct Cut {
    start: i64,
    stop: i64,
    step: i64,
    many: usize,
}

impl Cut {
    fn new(ends: &[Value; 3], long: usize) -> Result<Cut, Fault> {
        let number = |end: &Value| match (end, end.as_whole()) {
            (Value::None, _) => Ok(None),
            (_, Some(number)) => Ok(Some(number.clamp(-(1 << 40), 1 << 40))),
            _ => said("slice indices must be integers or None"),
        };
        let step = number(&ends[2])?.unwrap_or(1);
        if step == 0 {
            return said("slice step cannot be zero");
        }
        let (long, back) = (long as i64, step < 0);
        let (first, last) = if back { (-1, long - 1) } else { (0, long) };
        let end = |value: Option<i64>, usual: i64| {
            value.map_or(usual, |at| if at < 0 { at + long } else { at }.clamp(first, last))
        };
        let start = end(number(&ends[0])?, if back { last } else { first });
        let stop = end(number(&ends[1])?, if back { first } else { last });
        let far = if back { start - stop } else { stop - start };
        Ok(Cut { start, stop, step, many: if far > 0 { ((far - 1) / step.abs() + 1) as usize } else { 0 } })
    }

    fn places(&self) -> impl Iterator<Item = usize> + use<> {
        let (start, step) = (self.start, self.step);
        (0..self.many as i64).map(move |i| (start + i * step) as usize)
    }

    fn of(&self, items: &[Value]) -> Vec<Value> {
        self.places().map(|at| items[at].clone()).collect()
    }
}

fn cut_out(holder: &Value, cut: &Cut) -> Result<Value, Fault> {
    Ok(match holder {
        Value::List(list) => Value::list(cut.of(&list.items.borrow())),
        Value::Str(text) if cut.step == 1 => Value::text(text.part(cut.start as usize, cut.start as usize + cut.many)),
        Value::Str(text) => Value::text(cut.places().map(|at| text.letter(at)).collect::<String>()),
        Value::Range(range) => {
            // A step can become larger than any number here. Then only the first value is left, whatever the step is.
            let within = |number: i128| number.clamp(-(1 << 61), 1 << 61) as i64;
            let at = |place: i64| within(i128::from(range.start) + i128::from(place) * i128::from(range.step));
            let step = within(i128::from(range.step) * i128::from(cut.step));
            Value::Range(Rc::new(Range { start: at(cut.start), stop: at(cut.stop), step }))
        }
        Value::Deque(_) => return said("deque indices must be integers, not slice"),
        _ => Value::tuple(cut.of(holder.parts().as_deref().unwrap_or(&[]))),
    })
}

/// x[1:3] = values
fn put_several(holder: &Value, list: &Rc<List>, ends: &[Value; 3], value: &Value) -> Result<(), Fault> {
    let cut = Cut::new(ends, list.items.borrow().len())?;
    let new: Vec<Value> = iter(value)?.collect();
    new.iter().for_each(|one| put_into(holder, one));
    let old: Vec<Value> = if cut.step == 1 {
        let start = cut.start as usize;
        list.items.borrow_mut().splice(start..start + cut.many, new).collect()
    } else {
        if new.len() != cut.many {
            return said(format!(
                "attempt to assign sequence of size {} to extended slice of size {}",
                new.len(),
                cut.many
            ));
        }
        let mut items = list.items.borrow_mut();
        cut.places().zip(new).map(|(at, one)| std::mem::replace(&mut items[at], one)).collect()
    };
    drop(old);
    fit(holder)
}
