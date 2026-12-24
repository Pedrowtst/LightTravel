// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What a value can do, such as text.split() or list.append(). What does not stand here, no value can do.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::OnceLock;

use crate::compare::{matches, work};
use crate::fault::{Fault, said};
use crate::heap::put_into;
use crate::number::{MOST, index, too_long};
use crate::table::Map;
use crate::value::*;
use crate::walk::iter;
use crate::words::{ANY, Outcome, Word, all_of, fill, sequence, set_of, sort, word};

/// What one name means for each kind of value.
pub type Row = [Option<&'static Word>; 8];

pub fn find(value: &Value, row: Option<&'static Row>) -> Option<&'static Word> {
    let kind = match value {
        Value::Str(_) => 0,
        Value::List(_) => 1,
        Value::Pair(..) | Value::Tuple(_) => 2,
        Value::Dict(dict) => {
            if let DictKind::Counter = dict.kind {
                4
            } else {
                3
            }
        }
        Value::Set(_) => 5,
        Value::Frozen(_) => 6,
        Value::Deque(_) => 7,
        _ => return None,
    };
    row?[kind]
}

/// The compiler of a script asks once for each name.
pub fn named(name: &str) -> Option<&'static Row> {
    static ROWS: OnceLock<HashMap<&str, Row>> = OnceLock::new();
    let rows = ROWS.get_or_init(|| {
        let kinds: [&[&'static [Word]]; 8] =
            [&[STR], &[LIST], &[ROW], &[DICT], &[DICT, COUNTER], &[SET, ALGEBRA], &[ALGEBRA], &[DEQUE]];
        let mut rows: HashMap<&str, Row> = HashMap::new();
        for (kind, parts) in kinds.iter().enumerate() {
            parts.iter().copied().flatten().for_each(|word| rows.entry(word.name).or_default()[kind] = Some(word));
        }
        rows
    });
    rows.get(name)
}

/// Only values of the right kind get to the words below, as find() has looked for it.
fn wrong<X>() -> Result<X, Fault> {
    said("that does not go together")
}

// --- texts ------------------------------------------------------------------------------------------------------------

fn text(value: &Value) -> Result<&Str, Fault> {
    if let Value::Str(text) = value { Ok(text) } else { wrong() }
}

fn as_text(value: &Value) -> Result<&str, Fault> {
    value.as_str().ok_or_else(|| Fault::new(format!("must be str, not {}", value.kind())))
}

/// From where up to where find(x, 2, 5) looks. None when there is nothing in between.
fn window(given: &[Value], long: usize) -> Result<Option<(usize, usize)>, Fault> {
    let end = |value: Option<&Value>, usual: i64| match value {
        None | Some(Value::None) => Ok(usual),
        Some(value) => index(value).map(|at| if at < 0 { (at + long as i64).max(0) } else { at }),
    };
    let (from, to) = (end(given.get(1), 0)?, end(given.get(2), long as i64)?.min(long as i64));
    Ok((from <= to).then_some((from as usize, to as usize)))
}

/// The part of a text that find(x, 2, 5) looks at, and where it begins.
fn part<'a>(holder: &'a Value, given: &[Value]) -> Result<Option<(usize, &'a str)>, Fault> {
    let holder = text(holder)?;
    Ok(window(given, holder.len())?.map(|(from, to)| (from, holder.part(from, to))))
}

/// Where a part of a text begins, in letters.
fn search(holder: &Value, given: &[Value], how: fn(&str, &str) -> Option<usize>) -> Result<Option<i64>, Fault> {
    let wanted = as_text(&given[0])?;
    let Some((from, part)) = part(holder, given)? else { return Ok(None) };
    Ok(how(part, wanted).map(|at| (from + part[..at].chars().count()) as i64))
}

fn begins(holder: &Value, given: &[Value], fits: fn(&str, &str) -> bool) -> Outcome {
    let part = part(holder, given)?;
    let several = given[0].parts();
    for wanted in several.as_deref().unwrap_or(&given[..1]) {
        let wanted = as_text(wanted)?;
        if part.is_some_and(|(_, part)| fits(part, wanted)) {
            return Ok(Value::Bool(true));
        }
    }
    Ok(Value::Bool(false))
}

fn strip(holder: &Value, given: &[Value], left: bool, right: bool) -> Outcome {
    let signs = match given.first() {
        None | Some(Value::None) => None,
        Some(signs) => Some(as_text(signs)?),
    };
    let gone = |c: char| signs.map_or_else(|| c.is_whitespace(), |signs| signs.contains(c));
    let mut rest: &str = text(holder)?;
    rest = if left { rest.trim_start_matches(gone) } else { rest };
    Ok(Value::text(if right { rest.trim_end_matches(gone) } else { rest }))
}

fn is_all(holder: &Value, fits: fn(char) -> bool) -> Outcome {
    let holder = text(holder)?;
    Ok(Value::Bool(!holder.is_empty() && holder.chars().all(fits)))
}

/// Each word with a large letter first.
fn title(holder: &str) -> String {
    let (mut out, mut inside) = (String::new(), false);
    for c in holder.chars() {
        if inside {
            out.extend(c.to_lowercase())
        } else {
            out.extend(c.to_uppercase())
        }
        inside = c.is_alphabetic();
    }
    out
}

static STR: &[Word] = &[
    word("count", "part, start, stop", 1, 3, |_, holder, args| {
        let wanted = as_text(&args.given[0])?;
        Ok(Value::Int(part(holder, args.given)?.map_or(0, |(_, part)| part.matches(wanted).count()) as i64))
    }),
    word("endswith", "part, start, stop", 1, 3, |_, holder, args| begins(holder, args.given, |a, b| a.ends_with(b))),
    word("startswith", "part, start, stop", 1, 3, |_, holder, args| {
        begins(holder, args.given, |a, b| a.starts_with(b))
    }),
    word("find", "part, start, stop", 1, 3, |_, holder, args| {
        Ok(Value::Int(search(holder, args.given, |a, b| a.find(b))?.unwrap_or(-1)))
    }),
    word("rfind", "part, start, stop", 1, 3, |_, holder, args| {
        Ok(Value::Int(search(holder, args.given, |a, b| a.rfind(b))?.unwrap_or(-1)))
    }),
    word("index", "part, start, stop", 1, 3, |_, holder, args| {
        search(holder, args.given, |a, b| a.find(b))?
            .map_or_else(|| said("substring not found"), |at| Ok(Value::Int(at)))
    }),
    word("isalnum", "", 0, 0, |_, holder, _| is_all(holder, char::is_alphanumeric)),
    word("isalpha", "", 0, 0, |_, holder, _| is_all(holder, char::is_alphabetic)),
    word("isdigit", "", 0, 0, |_, holder, _| is_all(holder, |c| c.is_ascii_digit())),
    word("isspace", "", 0, 0, |_, holder, _| is_all(holder, char::is_whitespace)),
    word("lower", "", 0, 0, |_, holder, _| Ok(Value::text(text(holder)?.to_lowercase()))),
    word("upper", "", 0, 0, |_, holder, _| Ok(Value::text(text(holder)?.to_uppercase()))),
    word("title", "", 0, 0, |_, holder, _| Ok(Value::text(title(text(holder)?)))),
    word("strip", "signs", 0, 1, |_, holder, args| strip(holder, args.given, true, true)),
    word("lstrip", "signs", 0, 1, |_, holder, args| strip(holder, args.given, true, false)),
    word("rstrip", "signs", 0, 1, |_, holder, args| strip(holder, args.given, false, true)),
    word("partition", "sep", 1, 1, |_, holder, args| {
        let (holder, between) = (text(holder)?, as_text(&args.given[0])?);
        if between.is_empty() {
            return said("empty separator");
        }
        let (before, middle, after) =
            holder.split_once(between).map_or((&**holder, "", ""), |(before, after)| (before, between, after));
        Ok(Value::tuple([before, middle, after].map(Value::from).into()))
    }),
    word("split", "sep, maxsplit", 0, 2, |_, holder, args| {
        let most = args.get(1, "maxsplit").map_or(Ok(-1), index)?;
        let most = usize::try_from(most).unwrap_or(MOST);
        let holder = text(holder)?;
        let between = match args.get(0, "sep") {
            None | Some(Value::None) => None,
            Some(between) => Some(as_text(between)?),
        };
        let Some(between) = between else {
            let (mut parts, mut rest) = (Vec::new(), holder.trim_start());
            while !rest.is_empty() {
                let end =
                    if parts.len() < most { rest.find(char::is_whitespace).unwrap_or(rest.len()) } else { rest.len() };
                parts.push(Value::from(&rest[..end]));
                rest = rest[end..].trim_start();
            }
            return Ok(Value::list(parts));
        };
        if between.is_empty() {
            return said("empty separator");
        }
        Ok(Value::list(holder.splitn(most + 1, between).map(Value::from).collect()))
    }),
    word("splitlines", "keepends", 0, 1, |_, holder, args| {
        let keep = args.get(0, "keepends").is_some_and(Value::is_true);
        let holder: &str = text(holder)?;
        let lines = if keep {
            holder.split_inclusive('\n').map(Value::from).collect()
        } else {
            holder.lines().map(Value::from).collect()
        };
        Ok(Value::list(lines))
    }),
    word("join", "parts", 1, 1, |_, holder, args| {
        let (between, mut out) = (text(holder)?, String::new());
        for (at, one) in iter(&args.given[0])?.enumerate() {
            let Some(one) = one.as_str() else {
                return said(format!("sequence item {at}: expected str instance, {} found", one.kind()));
            };
            out.push_str(if at > 0 { between } else { "" });
            out.push_str(one);
            if out.len() > 4 * MOST {
                return too_long();
            }
        }
        Ok(Value::text(out))
    }),
    word("replace", "old, new", 2, 2, |_, holder, args| {
        let (holder, old, new) = (text(holder)?, as_text(&args.given[0])?, as_text(&args.given[1])?);
        if holder.len() + holder.matches(old).count() * new.len() > 4 * MOST {
            return too_long();
        }
        Ok(Value::text(holder.replace(old, new)))
    }),
];

// --- lists and tuples ------------------------------------------------------------------------------------------------------

fn list(value: &Value) -> Result<&Rc<List>, Fault> {
    if let Value::List(list) = value { Ok(list) } else { wrong() }
}

/// The values of a list or a tuple.
fn row<X>(holder: &Value, look: impl FnOnce(&[Value]) -> X) -> X {
    if let Value::List(list) = holder {
        look(&list.items.borrow())
    } else {
        look(holder.parts().as_deref().unwrap_or(&[]))
    }
}

/// Where a value is, for index(x, 2, 5) and remove(x).
fn position(holder: &Value, given: &[Value]) -> Result<usize, Fault> {
    row(holder, |items| {
        let (from, to) = window(given, items.len())?.unwrap_or((0, 0));
        work(to - from)?;
        for (at, item) in items.iter().enumerate().take(to).skip(from) {
            if matches(item, &given[0])? {
                return Ok(at);
            }
        }
        said(format!("x not in {}", holder.kind()))
    })
}

static ROW: &[Word] = &[COUNT, INDEX];

const COUNT: Word = word("count", "value", 1, 1, |_, holder, args| {
    row(holder, |items| {
        work(items.len())?;
        items.iter().try_fold(0, |found, item| Ok(found + i64::from(matches(item, &args.given[0])?))).map(Value::Int)
    })
});

const INDEX: Word =
    word("index", "value, start, stop", 1, 3, |_, holder, args| Ok(Value::Int(position(holder, args.given)? as i64)));

static LIST: &[Word] = &[
    word("append", "value", 1, 1, |_, holder, args| {
        put_into(holder, &args.given[0]);
        list(holder)?.items.borrow_mut().push(args.given[0].clone());
        Ok(Value::None)
    }),
    word("clear", "", 0, 0, |_, holder, _| {
        drop(list(holder)?.items.take());
        Ok(Value::None)
    }),
    word("copy", "", 0, 0, |_, holder, _| Ok(Value::list(list(holder)?.items.borrow().clone()))),
    COUNT,
    INDEX,
    word("extend", "values", 1, 1, |_, holder, args| {
        let more = all_of(&args.given[0])?; // first, as it can be the same list
        more.iter().for_each(|one| put_into(holder, one));
        list(holder)?.items.borrow_mut().extend(more);
        Ok(Value::None)
    }),
    word("insert", "place, value", 2, 2, |_, holder, args| {
        let at = index(&args.given[0])?;
        put_into(holder, &args.given[1]);
        let mut items = list(holder)?.items.borrow_mut();
        let long = items.len() as i64;
        let at = if at < 0 { (at + long).max(0) } else { at.min(long) };
        items.insert(at as usize, args.given[1].clone());
        Ok(Value::None)
    }),
    word("pop", "place", 0, 1, |_, holder, args| {
        let at = args.given.first().map_or(Ok(-1), index)?;
        let mut items = list(holder)?.items.borrow_mut();
        if items.is_empty() {
            return said("pop from empty list");
        }
        let at = if at < 0 { at + items.len() as i64 } else { at };
        if (0..items.len() as i64).contains(&at) {
            Ok(items.remove(at as usize))
        } else {
            said("pop index out of range")
        }
    }),
    word("remove", "value", 1, 1, |_, holder, args| {
        let at = position(holder, args.given)?;
        let old = list(holder)?.items.borrow_mut().remove(at);
        drop(old);
        Ok(Value::None)
    }),
    word("reverse", "", 0, 0, |_, holder, _| {
        list(holder)?.items.borrow_mut().reverse();
        Ok(Value::None)
    }),
    word("sort", "key, reverse", 0, 0, |machine, holder, args| {
        let items = list(holder)?.items.borrow().clone();
        let sorted = sort(machine, items, args.get(0, "key"), args.get(1, "reverse"))?;
        drop(list(holder)?.items.replace(sorted));
        Ok(Value::None)
    }),
];

// --- dicts -------------------------------------------------------------------------------------------------------------------

fn dict(value: &Value) -> Result<&Rc<Dict>, Fault> {
    if let Value::Dict(dict) = value { Ok(dict) } else { wrong() }
}

/// All that is in a dict: its keys, its values, or both.
fn entries(holder: &Value, make: fn(&Value, &Value) -> Value) -> Outcome {
    Ok(Value::list(dict(holder)?.map.borrow().iter().map(|(key, value)| make(key, value)).collect()))
}

static DICT: &[Word] = &[
    word("clear", "", 0, 0, |_, holder, _| {
        drop(dict(holder)?.map.take());
        Ok(Value::None)
    }),
    word("copy", "", 0, 0, |_, holder, _| Ok(Value::dict(dict(holder)?.map.borrow().clone()))),
    word("get", "key, default", 1, 2, |_, holder, args| {
        Ok(dict(holder)?.map.borrow().get(&args.given[0])?.or(args.given.get(1)).cloned().unwrap_or(Value::None))
    }),
    word("pop", "key, default", 1, 2, |_, holder, args| {
        let there = dict(holder)?.map.borrow_mut().take(&args.given[0])?;
        there.or(args.given.get(1).cloned()).ok_or_else(|| Fault::no_such_key(&args.given[0]))
    }),
    word("setdefault", "key, default", 1, 2, |_, holder, args| {
        if let Some(there) = dict(holder)?.map.borrow().get(&args.given[0])? {
            return Ok(there.clone());
        }
        let new = args.given.get(1).cloned().unwrap_or(Value::None);
        args.given.iter().for_each(|value| put_into(holder, value));
        dict(holder)?.map.borrow_mut().put(args.given[0].clone(), new.clone())?;
        Ok(new)
    }),
    word("update", "pairs, **", 0, 1, |_, holder, args| {
        let mut more = Map::default();
        args.given.first().map_or(Ok(()), |from| fill(&mut more, from))?;
        for (name, value) in args.named {
            more.put(Value::from(&**name), value.clone())?;
        }
        let mut old = Vec::new();
        for (key, value) in more.iter() {
            put_into(holder, value);
            put_into(holder, key);
            old.extend(dict(holder)?.map.borrow_mut().put(key.clone(), value.clone())?);
        }
        Ok(Value::None)
    }),
    word("items", "", 0, 0, |_, holder, _| {
        entries(holder, |key, value| Value::tuple(vec![key.clone(), value.clone()]))
    }),
    word("keys", "", 0, 0, |_, holder, _| entries(holder, |key, _| key.clone())),
    word("values", "", 0, 0, |_, holder, _| entries(holder, |_, value| value.clone())),
];

static COUNTER: &[Word] = &[word("most_common", "n", 0, 1, |_, holder, args| {
    let (keys, counts): (Vec<Value>, Vec<Value>) =
        dict(holder)?.map.borrow().iter().map(|(key, count)| (key.clone(), count.clone())).unzip();
    let mut found: Vec<Value> = sequence(&counts, true)?
        .into_iter()
        .map(|at| Value::tuple(vec![keys[at].clone(), counts[at].clone()]))
        .collect();
    if let Some(most) = args.get(0, "n").filter(|most| !matches!(most, Value::None)) {
        found.truncate(index(most)?.max(0) as usize);
    }
    Ok(Value::list(found))
})];

// --- sets --------------------------------------------------------------------------------------------------------------------

fn set(value: &Value) -> Result<&Rc<Set>, Fault> {
    if let Value::Set(set) = value { Ok(set) } else { wrong() }
}

/// What sets do with each other, and give back a new one of the same kind.
fn algebra(holder: &Value, others: &[Value], step: fn(&Map, &Map) -> Map) -> Outcome {
    let mut all = set_of(holder)?;
    for other in others {
        all = step(&all, &set_of(other)?);
    }
    Ok(if let Value::Frozen(_) = holder { Value::frozen(all) } else { Value::set(all) })
}

static ALGEBRA: &[Word] = &[
    word("copy", "", 0, 0, |_, holder, _| algebra(holder, &[], Map::with)),
    word("difference", "others", 0, ANY, |_, holder, args| algebra(holder, args.given, |a, b| a.only(b, false))),
    word("intersection", "others", 0, ANY, |_, holder, args| algebra(holder, args.given, |a, b| a.only(b, true))),
    word("union", "others", 0, ANY, |_, holder, args| algebra(holder, args.given, Map::with)),
    word("symmetric_difference", "other", 1, 1, |_, holder, args| algebra(holder, args.given, Map::either)),
    word("isdisjoint", "other", 1, 1, |_, holder, args| {
        Ok(Value::Bool(set_of(holder)?.only(&set_of(&args.given[0])?, true).is_empty()))
    }),
    word("issubset", "other", 1, 1, |_, holder, args| {
        Ok(Value::Bool(set_of(holder)?.is_inside(&set_of(&args.given[0])?)))
    }),
    word("issuperset", "other", 1, 1, |_, holder, args| {
        Ok(Value::Bool(set_of(&args.given[0])?.is_inside(&set_of(holder)?)))
    }),
];

static SET: &[Word] = &[
    word("clear", "", 0, 0, |_, holder, _| {
        drop(set(holder)?.map.take());
        Ok(Value::None)
    }),
    word("pop", "", 0, 0, |_, holder, _| {
        let last = set(holder)?.map.borrow_mut().pop();
        last.ok_or_else(|| Fault::new("pop from an empty set"))
    }),
    word("add", "value", 1, 1, |_, holder, args| {
        set(holder)?.map.borrow_mut().put(args.given[0].clone(), Value::None)?;
        Ok(Value::None)
    }),
    word("discard", "value", 1, 1, |_, holder, args| {
        set(holder)?.map.borrow_mut().take(&args.given[0])?;
        Ok(Value::None)
    }),
    word("remove", "value", 1, 1, |_, holder, args| {
        let there = set(holder)?.map.borrow_mut().take(&args.given[0])?;
        there.ok_or_else(|| Fault::no_such_key(&args.given[0]))
    }),
    word("update", "others", 0, ANY, |_, holder, args| {
        for other in args.given {
            let other = set_of(other)?;
            set(holder)?.map.borrow_mut().add_all(&other);
        }
        Ok(Value::None)
    }),
];

// --- rows with two ends ------------------------------------------------------------------------------------------------------

fn deque(value: &Value) -> Result<&Rc<Deque>, Fault> {
    if let Value::Deque(deque) = value { Ok(deque) } else { wrong() }
}

/// Puts one at the end or at the beginning. If that is too many, one goes at the other end.
fn push(holder: &Value, one: Value, back: bool) -> Result<(), Fault> {
    put_into(holder, &one);
    let deque = deque(holder)?;
    let mut items = deque.items.borrow_mut();
    if back {
        items.push_back(one)
    } else {
        items.push_front(one)
    }
    let too_many = deque.most.is_some_and(|most| items.len() > most);
    let old = if !too_many {
        None
    } else if back {
        items.pop_front()
    } else {
        items.pop_back()
    };
    drop(items);
    drop(old);
    Ok(())
}

static DEQUE: &[Word] = &[
    word("append", "value", 1, 1, |_, holder, args| push(holder, args.given[0].clone(), true).map(|()| Value::None)),
    word("appendleft", "value", 1, 1, |_, holder, args| {
        push(holder, args.given[0].clone(), false).map(|()| Value::None)
    }),
    word("clear", "", 0, 0, |_, holder, _| {
        drop(deque(holder)?.items.take());
        Ok(Value::None)
    }),
    word("extend", "values", 1, 1, |_, holder, args| {
        for one in all_of(&args.given[0])? {
            push(holder, one, true)?;
        }
        Ok(Value::None)
    }),
    word("pop", "", 0, 0, |_, holder, _| {
        let one = deque(holder)?.items.borrow_mut().pop_back();
        one.ok_or_else(|| Fault::new("pop from an empty deque"))
    }),
    word("popleft", "", 0, 0, |_, holder, _| {
        let one = deque(holder)?.items.borrow_mut().pop_front();
        one.ok_or_else(|| Fault::new("pop from an empty deque"))
    }),
];
