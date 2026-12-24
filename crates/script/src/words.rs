// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The words that every script knows: len, sorted, math.sqrt and so on. What does not stand here does not exist.

use std::collections::VecDeque;
use std::rc::Rc;

use crate::compare::{in_order, sorted, work};
use crate::fault::{Fault, said};
use crate::number::*;
use crate::run::Machine;
use crate::table::Map;
use crate::text::{Form, in_words};
use crate::tree::{Compare, Two};
use crate::value::*;
use crate::walk::{Walk, at, iter, values};

pub type Outcome = Result<Value, Fault>;
type Run = fn(&mut Machine, &Value, Args) -> Outcome;

/// What a word was called with.
#[derive(Clone, Copy)]
pub struct Args<'a> {
    pub given: &'a [Value],
    pub named: &'a [(Rc<str>, Value)],
}

pub const ANY: usize = usize::MAX;

impl<'a> Args<'a> {
    /// The value in this place or with this name.
    pub fn get(&self, at: usize, name: &str) -> Option<&'a Value> {
        self.given.get(at).or_else(|| self.named.iter().find(|(known, _)| &**known == name).map(|(_, value)| value))
    }

    /// Whether these are the right ones for a word that takes "x, y, color". least says how many of them it needs,
    /// and most how many it takes without their name.
    pub fn check(&self, word: &str, takes: &str, least: usize, most: usize) -> Result<(), Fault> {
        if self.named.is_empty() && (least..=most).contains(&self.given.len()) {
            return Ok(());
        }
        let names: Vec<&str> = takes.split(", ").filter(|name| !name.is_empty()).collect();
        let fits = |name: &str| match names.iter().position(|known| *known == name) {
            Some(at) => most == ANY || at >= self.given.len(),
            None => names.last() == Some(&"**"),
        };
        if self.given.len() > most || !self.named.iter().all(|(name, _)| fits(name)) {
            return said(format!("{word}() takes {}", if takes.is_empty() { "nothing" } else { takes }));
        }
        let missing: Vec<&str> =
            (self.given.len()..least).filter(|at| self.get(*at, names[*at]).is_none()).map(|at| names[at]).collect();
        if missing.is_empty() { Ok(()) } else { said(format!("{word}() needs {}", missing.join(" and "))) }
    }
}

/// One word, or something that a value can do, such as append.
pub struct Word {
    pub name: &'static str,
    takes: &'static str,
    least: usize,
    most: usize,
    run: Run,
}

pub const fn word(name: &'static str, takes: &'static str, least: usize, most: usize, run: Run) -> Word {
    Word { name, takes, least, most, run }
}

impl Word {
    pub fn call(&self, machine: &mut Machine, holder: &Value, args: Args) -> Outcome {
        args.check(self.name, self.takes, self.least, self.most)?;
        (self.run)(machine, holder, args)
    }
}

/// The numbers in what a value looks like as a text.
pub fn numbers_in(value: &Value) -> Result<Value, Fault> {
    let text = if let Value::Float(_) = value { Form::default().of(value)? } else { in_words(value) }; // with all its digits
    Ok(Value::list(numbers(&text)))
}

/// All words that a script knows without the host.
pub fn usual() -> Vec<(Rc<str>, Value)> {
    let part = |word: &'static Word| (Rc::from(word.name), Value::Word(word));
    let numbers = [("pi", std::f64::consts::PI), ("inf", f64::INFINITY)]
        .map(|(name, number)| (name.into(), Value::Float(number)));
    let mut all: Vec<(Rc<str>, Value)> = WORDS.iter().map(part).collect();
    all.extend(MATH.iter().filter(|word| !matches!(word.name, "log" | "exp" | "dist")).chain(&BOXES[..1]).map(part));
    all.extend(numbers.clone());
    for (name, words) in [
        ("math", MATH),
        ("random", CHANCE),
        ("heapq", QUEUES),
        ("itertools", CHOICES),
        ("collections", BOXES),
        ("time", &[]),
    ] {
        let more = if name == "math" { &numbers[..] } else { &[] };
        all.push((name.into(), Value::module(words.iter().map(part).chain(more.iter().cloned()).collect())));
    }
    all.push(("__name__".into(), Value::from("__main__")));
    all
}

/// What can be imported, whether something uses it or not.
pub const MODULES: &str = "math, random, heapq, itertools, collections, time";

static WORDS: &[Word] = &[
    word("abs", "number", 1, 1, |_, _, args| absolute(&args.given[0])),
    word("all", "values", 1, 1, |_, _, args| Ok(Value::Bool(iter(&args.given[0])?.all(|value| value.is_true())))),
    word("any", "values", 1, 1, |_, _, args| Ok(Value::Bool(iter(&args.given[0])?.any(|value| value.is_true())))),
    word("bin", "number", 1, 1, |_, _, args| {
        let number = index(&args.given[0])?;
        Ok(Value::text(format!("{}0b{:b}", if number < 0 { "-" } else { "" }, number.unsigned_abs())))
    }),
    word("bool", "value", 0, 1, |_, _, args| Ok(Value::Bool(args.given.first().is_some_and(Value::is_true)))),
    word("chr", "code", 1, 1, |_, _, args| {
        let code = u32::try_from(index(&args.given[0])?).ok().filter(|code| *code < 0x11_0000);
        let code = code.ok_or_else(|| Fault::new("chr() arg not in range(0x110000)"))?;
        Ok(letter(char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER)))
    }),
    word("dict", "pairs, **", 0, 1, |_, _, args| {
        let mut map = Map::default();
        args.given.first().map_or(Ok(()), |from| fill(&mut map, from))?;
        for (name, value) in args.named {
            map.put(Value::from(&**name), value.clone())?;
        }
        Ok(Value::dict(map))
    }),
    word("distance", "a, b", 2, 2, |_, _, args| {
        let ([x, y], [u, v]) = (place(args.get(0, "a"))?, place(args.get(1, "b"))?);
        Ok(Value::Float((x - u).hypot(y - v)))
    }),
    word("divmod", "a, b", 2, 2, |_, _, args| {
        let [often, rest] = [Two::FloorDiv, Two::Mod].map(|how| two(how, &args.given[0], &args.given[1]));
        Ok(Value::tuple(vec![often?, rest?]))
    }),
    word("enumerate", "values, start", 1, 2, |_, _, args| {
        let start = args.get(1, "start").map_or(Ok(0), index)?;
        Ok(Value::list(
            iter(arg(args, 0, "values"))?
                .zip(start..)
                .map(|(one, at)| Value::tuple(vec![Value::Int(at), one]))
                .collect(),
        ))
    }),
    word("filter", "what, values", 2, 2, |machine, _, args| {
        let (what, mut found) = (arg(args, 0, "what"), Vec::new());
        for one in iter(arg(args, 1, "values"))? {
            let fits =
                if what.is_true() { machine.call(what, std::slice::from_ref(&one))?.is_true() } else { one.is_true() };
            found.extend(fits.then_some(one));
        }
        Ok(Value::list(found))
    }),
    word("float", "value", 0, 1, |_, _, args| match args.given.first() {
        None => Ok(Value::Float(0.0)),
        Some(Value::Str(text)) => float_from_text(text).map(Value::Float),
        Some(value) => match value.as_f64() {
            Some(number) => Ok(Value::Float(number)),
            None => said(format!("float() argument must be a string or a real number, not '{}'", value.kind())),
        },
    }),
    word("frozenset", "values", 0, 1, |_, _, args| {
        Ok(Value::frozen(args.get(0, "values").map_or(Ok(Map::default()), set_of)?))
    }),
    word("int", "value, base", 0, 2, |_, _, args| {
        let value = args.given.first().unwrap_or(&Value::Int(0));
        if let Some(base) = args.get(1, "base") {
            let base = index(base)?;
            let Value::Str(text) = value else { return said("int() can't convert non-string with explicit base") };
            if !(2..=36).contains(&base) {
                return said("int() base must be >= 2 and <= 36");
            }
            return whole_from_text(text, base as u32);
        }
        match (value, value.as_whole()) {
            (_, Some(number)) => Ok(Value::Int(number)),
            (Value::Float(number), _) => from_float(*number),
            (Value::Str(text), _) => whole_from_text(text, 10),
            _ => said(format!("int() argument must be a string or a real number, not '{}'", value.kind())),
        }
    }),
    word("iter", "values", 1, 1, |_, _, args| {
        let all: Vec<Value> = iter(&args.given[0])?.collect();
        Ok(Value::Iter(Rc::new(Iter(all.into_iter().into()))))
    }),
    word("len", "values", 1, 1, |_, _, args| match args.given[0].len() {
        Some(long) => Ok(Value::Int(long as i64)),
        None => said(format!("object of type '{}' has no len()", args.given[0].kind())),
    }),
    word("list", "values", 0, 1, |_, _, args| Ok(Value::list(args.given.first().map_or(Ok(Vec::new()), all_of)?))),
    word("map", "what, values", 2, ANY, |machine, _, args| {
        let mut rows = args.given[1..].iter().map(iter).collect::<Result<Vec<Walk>, Fault>>()?;
        let rows = std::iter::from_fn(|| rows.iter_mut().map(Iterator::next).collect::<Option<Vec<Value>>>());
        machine.call_with_each(&args.given[0], rows).map(Value::list)
    }),
    word("max", "values, key, default", 1, ANY, |machine, _, args| extreme(machine, Compare::Gt, args)),
    word("min", "values, key, default", 1, ANY, |machine, _, args| extreme(machine, Compare::Lt, args)),
    word("next", "values, otherwise", 1, 2, |_, _, args| {
        let first = iter(&args.given[0])?.next().or(args.given.get(1).cloned());
        first.ok_or_else(|| Fault::new("there is nothing in it. Give next() a second value for that case"))
    }),
    word("numbers", "text", 1, 1, |_, _, args| numbers_in(&args.given[0])),
    word("ord", "letter", 1, 1, |_, _, args| match &args.given[0] {
        Value::Str(text) if text.len() == 1 => Ok(Value::Int(text.letter(0) as i64)),
        value => said(format!(
            "ord() expected a character, but {} found",
            value.len().map_or(value.kind().into(), |long| format!("string of length {long}"))
        )),
    }),
    word("pow", "a, b", 2, 2, |_, _, args| power(&args.given[0], &args.given[1])),
    word("range", "start, stop, step", 1, 3, |_, _, args| {
        let ends = args
            .given
            .iter()
            .map(|end| Ok(index(end)?.clamp(-4 * LARGEST, 4 * LARGEST)))
            .collect::<Result<Vec<i64>, Fault>>()?;
        let (start, stop, step) = match ends[..] {
            [stop] => (0, stop, 1),
            [start, stop] => (start, stop, 1),
            _ => (ends[0], ends[1], ends[2]),
        };
        if step == 0 {
            return said("range() arg 3 must not be zero");
        }
        let range = Range { start, stop, step };
        if range.len() > MOST {
            said(format!("a range can have {MOST} numbers here"))
        } else {
            Ok(Value::Range(range.into()))
        }
    }),
    word("reversed", "values", 1, 1, |_, _, args| {
        let mut all = all_of(&args.given[0])?;
        all.reverse();
        Ok(Value::list(all))
    }),
    word("round", "number, ndigits", 1, 2, |_, _, args| round(arg(args, 0, "number"), args.get(1, "ndigits"))),
    word("set", "values", 0, 1, |_, _, args| Ok(Value::set(args.get(0, "values").map_or(Ok(Map::default()), set_of)?))),
    word("sorted", "values, key, reverse", 1, 1, |machine, _, args| {
        sort(machine, all_of(arg(args, 0, "values"))?, args.get(1, "key"), args.get(2, "reverse")).map(Value::list)
    }),
    word("str", "value", 1, 1, |_, _, args| {
        let value = &args.given[0];
        Ok(if let Value::Str(_) = value { value.clone() } else { Value::text(in_words(value)) })
    }),
    word("sum", "values, start", 1, 2, |_, _, args| {
        let mut sum = Sum::default();
        args.get(1, "start").map_or(Ok(()), |start| sum.add(start))?;
        iter(arg(args, 0, "values"))?.try_for_each(|one| sum.add(&one))?;
        Ok(sum.total())
    }),
    word("tuple", "values", 0, 1, |_, _, args| Ok(Value::tuple(args.given.first().map_or(Ok(Vec::new()), all_of)?))),
    word("zip", "values", 0, ANY, |_, _, args| {
        let mut rows = args.given.iter().map(iter).collect::<Result<Vec<Walk>, Fault>>()?;
        let mut found = Rows::default();
        while !rows.is_empty()
            && let Some(row) = rows.iter_mut().map(Iterator::next).collect()
        {
            found.add(row)?;
        }
        Ok(found.done())
    }),
];

static MATH: &[Word] = &[
    word("sqrt", "number", 1, 1, |_, _, args| {
        let number = real(&args.given[0])?;
        if number < 0.0 {
            said(format!("expected a nonnegative input, got {}", in_words(&Value::Float(number))))
        } else {
            Ok(Value::Float(number.sqrt()))
        }
    }),
    word("hypot", "numbers", 0, ANY, |_, _, args| {
        args.given.iter().try_fold(0.0, |far: f64, part| Ok(far.hypot(real(part)?))).map(Value::Float)
    }),
    word("dist", "a, b", 2, 2, |_, _, args| {
        let (a, b) = (all_of(&args.given[0])?, all_of(&args.given[1])?);
        if a.len() != b.len() {
            return said("both points must have the same number of dimensions");
        }
        a.iter().zip(&b).try_fold(0.0, |far: f64, (a, b)| Ok(far.hypot(real(a)? - real(b)?))).map(Value::Float)
    }),
    word("atan2", "y, x", 2, 2, |_, _, args| Ok(Value::Float(real(&args.given[0])?.atan2(real(&args.given[1])?)))),
    word("atan", "number", 1, 1, |_, _, args| Ok(Value::Float(real(&args.given[0])?.atan()))),
    word("sin", "angle", 1, 1, |_, _, args| turn(args, f64::sin)),
    word("cos", "angle", 1, 1, |_, _, args| turn(args, f64::cos)),
    word("tan", "angle", 1, 1, |_, _, args| turn(args, f64::tan)),
    word("degrees", "angle", 1, 1, |_, _, args| Ok(Value::Float(real(&args.given[0])?.to_degrees()))),
    word("radians", "angle", 1, 1, |_, _, args| Ok(Value::Float(real(&args.given[0])?.to_radians()))),
    word("floor", "number", 1, 1, |_, _, args| {
        args.given[0].as_whole().map_or_else(|| from_float(real(&args.given[0])?.floor()), |n| Ok(Value::Int(n)))
    }),
    word("ceil", "number", 1, 1, |_, _, args| {
        args.given[0].as_whole().map_or_else(|| from_float(real(&args.given[0])?.ceil()), |n| Ok(Value::Int(n)))
    }),
    word("exp", "number", 1, 1, |_, _, args| {
        let (number, result) = (real(&args.given[0])?, real(&args.given[0])?.exp());
        if result.is_infinite() && number.is_finite() {
            Err(Fault::called("OverflowError", "that number is too large"))
        } else {
            Ok(Value::Float(result))
        }
    }),
    word("log", "number, base", 1, 2, |_, _, args| {
        let log = |value: &Value| {
            real(value)
                .and_then(|number| if number <= 0.0 { said("expected a positive input") } else { Ok(number.ln()) })
        };
        let number = Value::Float(log(&args.given[0])?);
        args.given.get(1).map_or(Ok(number.clone()), |base| two(Two::Div, &number, &Value::Float(log(base)?)))
    }),
];

static CHANCE: &[Word] = &[
    word("random", "", 0, 0, |machine, _, _| Ok(Value::Float(machine.chance.share()))),
    word("choice", "values", 1, 1, |machine, _, args| match args.given[0].len() {
        None => said(format!("object of type '{}' has no len()", args.given[0].kind())),
        Some(0) => said("Cannot choose from an empty sequence"),
        Some(long) => at(&args.given[0], &Value::Int(machine.chance.below(long as u64) as i64)),
    }),
    word("randint", "a, b", 2, 2, |machine, _, args| {
        let (a, b) = (index(arg(args, 0, "a"))?, index(arg(args, 1, "b"))?);
        if b < a {
            said(format!("empty range in randint({a}, {b})"))
        } else {
            Ok(Value::Int(a + machine.chance.below(b.abs_diff(a) + 1) as i64))
        }
    }),
    word("randrange", "start, stop, step", 1, 3, |machine, _, args| {
        let first = index(&args.given[0])?;
        let step = args.get(2, "step").map_or(Ok(1), index)?;
        let (start, stop) = args.get(1, "stop").map_or(Ok((0, first)), |stop| Ok((first, index(stop)?)))?;
        if step == 0 {
            return said("zero step for randrange()");
        }
        let range = Range { start, stop, step };
        if range.len() == 0 {
            said("empty range for randrange()")
        } else {
            Ok(Value::Int(range.at(machine.chance.below(range.len() as u64) as usize)))
        }
    }),
    word("sample", "population, k", 2, 2, |machine, _, args| {
        let (mut all, count) = (all_of(arg(args, 0, "population"))?, index(arg(args, 1, "k"))?);
        if !(0..=all.len() as i64).contains(&count) {
            return said("Sample larger than population or is negative");
        }
        machine.chance.shuffle(&mut all);
        all.truncate(count as usize);
        Ok(Value::list(all))
    }),
    word("uniform", "a, b", 2, 2, |machine, _, args| {
        let (a, b) = (real(arg(args, 0, "a"))?, real(arg(args, 1, "b"))?);
        Ok(Value::Float(a + (b - a) * machine.chance.share()))
    }),
    word("shuffle", "values", 1, 1, |machine, _, args| {
        let Value::List(list) = &args.given[0] else { return said("only a list can be changed like that") };
        machine.chance.shuffle(&mut list.items.borrow_mut());
        Ok(Value::None)
    }),
];

static QUEUES: &[Word] = &[
    word("heappush", "heap, item", 2, 2, |_, _, args| {
        crate::heap::put_into(&args.given[0], &args.given[1]);
        in_heap(args, |items| {
            let last = items.len();
            items.push(args.given[1].clone());
            bring_up(items, 0, last)?;
            Ok(Value::None)
        })
    }),
    word("heappop", "heap", 1, 1, |_, _, args| {
        in_heap(args, |items| {
            let last = items.pop().ok_or_else(|| Fault::new("index out of range"))?;
            if items.is_empty() {
                return Ok(last);
            }
            let first = std::mem::replace(&mut items[0], last);
            let_down(items, 0)?;
            Ok(first)
        })
    }),
    word("heapify", "heap", 1, 1, |_, _, args| {
        in_heap(args, |items| {
            (0..items.len() / 2).rev().try_for_each(|at| let_down(items, at))?;
            Ok(Value::None)
        })
    }),
    word("nsmallest", "n, iterable, key", 2, 3, |machine, _, args| few(machine, args, false)),
    word("nlargest", "n, iterable, key", 2, 3, |machine, _, args| few(machine, args, true)),
];

static CHOICES: &[Word] = &[
    word("product", "values, repeat", 0, ANY, |_, _, args| {
        let again = args.named.first().map_or(Ok(1), |(_, again)| index(again))?;
        let own = args.given.iter().map(all_of).collect::<Result<Vec<Vec<Value>>, Fault>>()?;
        let rows: Vec<&Vec<Value>> =
            own.iter().cycle().take(own.len().saturating_mul(again.clamp(0, MOST as i64) as usize).min(MOST)).collect();
        let (mut at, mut found) = (vec![0; rows.len()], Rows::default());
        if rows.iter().any(|row| row.is_empty()) {
            return Ok(found.done());
        }
        loop {
            found.add(rows.iter().zip(&at).map(|(row, at)| row[*at].clone()).collect())?;
            // The last one goes round the fastest.
            let Some(place) = (0..rows.len()).rev().find(|place| at[*place] + 1 < rows[*place].len()) else {
                return Ok(found.done());
            };
            at[place] += 1;
            at[place + 1..].fill(0);
        }
    }),
    word("permutations", "iterable, r", 1, 2, |_, _, args| picks(args, true)),
    word("combinations", "iterable, r", 2, 2, |_, _, args| picks(args, false)),
    word("chain", "values", 0, ANY, |_, _, args| {
        let mut found = Vec::new();
        for row in args.given {
            found.extend(iter(row)?.take(MOST + 1));
            if found.len() > MOST {
                return said("those would be too many");
            }
        }
        Ok(Value::list(found))
    }),
    word("pairwise", "values", 1, 1, |_, _, args| {
        Ok(Value::list(all_of(&args.given[0])?.windows(2).map(|both| Value::tuple(both.to_vec())).collect()))
    }),
];

static BOXES: &[Word] = &[
    word("deque", "iterable, maxlen", 0, 2, |_, _, args| {
        let most = match args.get(1, "maxlen") {
            None | Some(Value::None) => None,
            Some(most) => Some(usize::try_from(index(most)?).map_err(|_| Fault::new("maxlen must be non-negative"))?),
        };
        let mut items: VecDeque<Value> = args.get(0, "iterable").map_or(Ok(Vec::new()), all_of)?.into();
        items.drain(..items.len().saturating_sub(most.unwrap_or(MOST + 1)));
        Ok(Value::deque(items, most))
    }),
    word("Counter", "values", 0, 1, |_, _, args| {
        let mut map = Map::default();
        for one in args.given.first().map_or(Ok(Vec::new()), all_of)? {
            let so_far = map.get(&one)?.and_then(Value::as_whole).unwrap_or(0);
            map.put(one, Value::Int(so_far + 1))?;
        }
        Ok(Value::dict_of(DictKind::Counter, map))
    }),
    word("defaultdict", "make, pairs", 0, 2, |_, _, args| {
        let make = args.given.first().cloned().unwrap_or(Value::None);
        if !matches!(make, Value::None) && !make.is_callable() {
            return said("first argument must be callable or None");
        }
        let mut map = Map::default();
        args.given.get(1).map_or(Ok(()), |from| fill(&mut map, from))?;
        Ok(Value::dict_of(DictKind::Default(make), map))
    }),
];

// --- what several of them need ---------------------------------------------------------------------------------------

/// One that has to be there, as check() has seen.
fn arg<'a>(args: Args<'a>, at: usize, name: &str) -> &'a Value {
    args.get(at, name).unwrap_or(&Value::None)
}

thread_local! {
    static LETTERS: Vec<Value> = (0..128u8).map(|code| Value::text((code as char).to_string())).collect();
}

/// A text of one letter. The usual ones are there already.
pub fn letter(c: char) -> Value {
    if c.is_ascii() { LETTERS.with(|all| all[c as usize].clone()) } else { Value::text(c.to_string()) }
}

pub fn all_of(from: &Value) -> Result<Vec<Value>, Fault> {
    match from {
        Value::List(list) => Ok(list.items.borrow().clone()),
        _ => Ok(iter(from)?.collect()),
    }
}

/// These values as the table of a set.
pub fn set_of(from: &Value) -> Result<Map, Fault> {
    match from {
        Value::Set(set) => Ok(set.map.borrow().clone()),
        Value::Frozen(set) => Ok(set.map.clone()),
        _ => {
            let mut map = Map::default();
            for one in values(from)? {
                map.put(one, Value::None)?;
            }
            Ok(map)
        }
    }
}

/// Pairs of keys and values into a dict, as dict([(1, 2)]) has them.
pub fn fill(map: &mut Map, from: &Value) -> Result<(), Fault> {
    if let Value::Dict(dict) = from {
        map.add_all(&dict.map.borrow());
        return Ok(());
    }
    for pair in iter(from)? {
        let Ok(parts) = all_of(&pair) else {
            return said(format!("cannot unpack non-iterable {} object", pair.kind()));
        };
        let Ok([key, value]) = <[Value; 2]>::try_from(parts) else {
            return said(format!(
                "a dict is made of pairs, and {} is none",
                in_words(&pair).chars().take(40).collect::<String>()
            ));
        };
        map.put(key, value)?;
    }
    Ok(())
}

fn extreme(machine: &mut Machine, better: Compare, args: Args) -> Outcome {
    let row;
    let all = if args.given.len() > 1 {
        args.given
    } else {
        row = all_of(&args.given[0])?;
        &row[..]
    };
    let ranks = match args.get(ANY, "key") {
        None | Some(Value::None) => None,
        Some(key) => Some(machine.call_with_each(key, all.iter().map(std::slice::from_ref))?),
    };
    let (ranks, mut best) = (ranks.as_deref().unwrap_or(all), 0);
    for at in 1..ranks.len() {
        if in_order(&ranks[at], better, &ranks[best])? {
            best = at;
        }
    }
    let name = if better == Compare::Gt { "max" } else { "min" };
    let best = all.get(best).or(args.get(ANY, "default")).cloned();
    best.ok_or_else(|| Fault::new(format!("{name}() iterable argument is empty")))
}

/// The sequence in which these are sorted, also from the largest one down. What is equal stays as it is.
pub fn sequence(keys: &[Value], back: bool) -> Result<Vec<usize>, Fault> {
    if !back {
        return sorted(keys);
    }
    let order = sorted(&keys.iter().rev().cloned().collect::<Vec<Value>>())?;
    Ok(order.into_iter().rev().map(|at| keys.len() - 1 - at).collect())
}

pub fn sort(
    machine: &mut Machine,
    items: Vec<Value>,
    key: Option<&Value>,
    back: Option<&Value>,
) -> Result<Vec<Value>, Fault> {
    let back = back.is_some_and(Value::is_true);
    let order = match key {
        None | Some(Value::None) => sequence(&items, back)?,
        Some(key) => sequence(&machine.call_with_each(key, items.iter().map(std::slice::from_ref))?, back)?,
    };
    Ok(order.into_iter().map(|at| items[at].clone()).collect())
}

fn few(machine: &mut Machine, args: Args, largest: bool) -> Outcome {
    let (count, all) = (index(arg(args, 0, "n"))?, all_of(arg(args, 1, "iterable"))?);
    let mut found = sort(machine, all, args.get(2, "key"), Some(&Value::Bool(largest)))?;
    found.truncate(count.max(0) as usize);
    Ok(Value::list(found))
}

/// The x and y of a thing, or of a pair of numbers.
fn place(thing: Option<&Value>) -> Result<[f64; 2], Fault> {
    let thing = thing.unwrap_or(&Value::None);
    if let Value::Thing(thing) = thing {
        let (x, y) = thing.place();
        return Ok([x, y]);
    }
    Ok([real(&at(thing, &Value::Int(0))?)?, real(&at(thing, &Value::Int(1))?)?])
}

fn turn(args: Args, how: fn(f64) -> f64) -> Outcome {
    let number = real(&args.given[0])?;
    if number.is_infinite() {
        said(format!("expected a finite input, got {}", in_words(&args.given[0])))
    } else {
        Ok(Value::Float(how(number)))
    }
}

// --- a heap in a list -------------------------------------------------------------------------------------------------

/// Works on what is in the list. Meanwhile the list itself is empty, because a heap can hold itself, and to compare
/// the values is to look into them.
fn in_heap(args: Args, work: impl FnOnce(&mut Vec<Value>) -> Outcome) -> Outcome {
    let Value::List(list) = &args.given[0] else {
        return said(format!("a heap must be list, not {}", args.given[0].kind()));
    };
    let mut items = list.items.take();
    let result = work(&mut items);
    list.items.replace(items);
    result
}

/// Exchanges the value with the one above it, as long as it is smaller.
fn bring_up(items: &mut [Value], start: usize, mut at: usize) -> Result<(), Fault> {
    while at > start {
        let above = (at - 1) / 2;
        if !in_order(&items[at], Compare::Lt, &items[above])? {
            break;
        }
        items.swap(at, above);
        at = above;
    }
    Ok(())
}

/// Lets the smaller one of each two come up, down to the end, and then brings the value from there back up.
fn let_down(items: &mut [Value], start: usize) -> Result<(), Fault> {
    let mut at = start;
    while 2 * at + 1 < items.len() {
        let mut below = 2 * at + 1;
        if below + 1 < items.len() && !in_order(&items[below], Compare::Lt, &items[below + 1])? {
            below += 1;
        }
        items.swap(at, below);
        at = below;
    }
    bring_up(items, start, at)
}

// --- rows of values ---------------------------------------------------------------------------------------------------

/// Many tuples, or an error when that is too much.
#[derive(Default)]
struct Rows {
    all: Vec<Value>,
    used: usize,
}

impl Rows {
    fn add(&mut self, row: Vec<Value>) -> Result<(), Fault> {
        work(row.len())?;
        self.used += row.len();
        self.all.push(Value::tuple(row));
        if self.used > 50 * MOST || self.all.len() > MOST { said("those would be too many") } else { Ok(()) }
    }

    fn done(self) -> Value {
        Value::list(self.all)
    }
}

/// Every way to take some of the values: in any order, or only in the one that they have.
fn picks(args: Args, any_order: bool) -> Outcome {
    let all = all_of(arg(args, 0, "iterable"))?;
    let count = match args.get(1, "r") {
        None | Some(Value::None) => all.len(),
        Some(count) => usize::try_from(index(count)?).map_err(|_| Fault::new("r must be non-negative"))?,
    };
    let mut found = Rows::default();
    if count > all.len() {
        return Ok(found.done());
    }
    let mut chosen: Vec<usize> = (0..count).collect();
    loop {
        found.add(chosen.iter().map(|at| all[*at].clone()).collect())?;
        // The last place that can still go on does, and those after it begin anew.
        let next = |chosen: &[usize], place: usize| {
            let end = if any_order { all.len() } else { all.len() + 1 - (count - place) };
            (chosen[place] + 1..end).find(|at| !any_order || !chosen[..place].contains(at))
        };
        let Some((place, at)) = (0..count).rev().find_map(|place| next(&chosen, place).map(|at| (place, at))) else {
            return Ok(found.done());
        };
        chosen[place] = at;
        for later in place + 1..count {
            let from = if any_order { 0 } else { chosen[later - 1] + 1 };
            chosen[later] = (from..all.len()).find(|at| !chosen[..later].contains(at)).unwrap_or(0);
        }
    }
}
