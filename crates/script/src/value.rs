// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What a script works with: numbers, texts, lists and the things that the host hands to it.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::VecDeque;
use std::ops::Deref;
use std::rc::Rc;

use crate::compile::Code;
use crate::heap::bury;
use crate::table::Map;
use crate::words::Word;

/// Most numbers and places fit in here without any memory of their own. That is what makes it quick.
#[derive(Clone)]
pub enum Value {
    None,
    Bool(bool),
    Int(i64),
    Float(f64),
    /// A tuple of two whole numbers, as a place in a grid is. Tuples are always made with Value::tuple().
    Pair(i32, i32),
    Str(Rc<Str>),
    Tuple(Rc<Tuple>),
    List(Rc<List>),
    Dict(Rc<Dict>),
    Set(Rc<Set>),
    Frozen(Rc<Frozen>),
    Deque(Rc<Deque>),
    Range(Rc<Range>),
    Slice(Rc<[Value; 3]>),
    Iter(Rc<Iter>),
    Function(Rc<Function>),
    Word(&'static Word),
    Host(Rc<Host>),
    Module(Rc<Module>),
    Thing(Rc<Box<dyn Thing>>),
    /// What a name stands for that has no value yet. It never leaves the machine.
    Unset,
}

/// Something of the host that a script can ask for its parts, such as spot.x, but only for these.
pub trait Thing {
    /// How messages call it, such as "Spot".
    fn kind(&self) -> &'static str;
    fn part(&self, name: &str) -> Option<Value>;
    /// How it looks in a note.
    fn shown(&self) -> String;
    /// Where it is, which is also what it unpacks to.
    fn place(&self) -> (f64, f64);
}

/// A word of the host, by the number under which the host knows it.
pub struct Host {
    pub name: Rc<str>,
    pub number: usize,
}

/// A few words behind a name, such as math.sqrt.
pub struct Module(pub Vec<(Rc<str>, Value)>);

impl Module {
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.0.iter().find(|(part, _)| &**part == name).map(|(_, value)| value)
    }
}

/// A def or a lambda, with the names around it that it can see.
pub struct Function {
    pub home: Rc<Code>,
    pub which: usize, // of the protos there
    pub presets: Vec<Value>,
    pub around: Option<Rc<Frame>>,
}

/// The names of one call, when a function inside it can see them.
pub struct Frame {
    pub slots: RefCell<Vec<Value>>,
    pub around: Option<Rc<Frame>>,
    pub suspect: Cell<bool>,
}

/// What iter() gives: values that next() takes away one by one.
pub struct Iter(pub RefCell<std::vec::IntoIter<Value>>);

pub struct Str {
    text: Box<str>,
    long: u32,
    letters: OnceCell<Box<[char]>>, // only for a text with more than ASCII, once somebody asks for a place in it
    hash: Cell<u64>,                // 0 as long as nobody has asked
}

impl Str {
    pub fn new(text: impl Into<Box<str>>) -> Self {
        let text = text.into();
        let long = if text.is_ascii() { text.len() } else { text.chars().count() } as u32;
        Str { text, long, letters: OnceCell::new(), hash: Cell::new(0) }
    }

    /// In letters.
    pub fn len(&self) -> usize {
        self.long as usize
    }

    pub fn is_ascii(&self) -> bool {
        self.text.len() == self.len()
    }

    pub fn letter(&self, at: usize) -> char {
        if self.is_ascii() {
            return self.text.as_bytes()[at] as char;
        }
        self.letters.get_or_init(|| self.text.chars().collect())[at]
    }

    /// From one letter up to another one, as far as there are any.
    pub fn part(&self, from: usize, to: usize) -> &str {
        let to = to.min(self.len());
        if from >= to {
            return "";
        }
        if self.is_ascii() {
            return &self.text[from..to];
        }
        let mut places = self.text.char_indices().map(|(at, _)| at).chain([self.text.len()]);
        let begin = places.nth(from).unwrap_or(self.text.len());
        &self.text[begin..places.nth(to - from - 1).unwrap_or(self.text.len())]
    }

    pub fn hash(&self, make: impl FnOnce() -> u64) -> u64 {
        if self.hash.get() == 0 {
            self.hash.set(make());
        }
        self.hash.get()
    }
}

impl Deref for Str {
    type Target = str;
    fn deref(&self) -> &str {
        &self.text
    }
}

pub struct Tuple(Vec<Value>);

impl Deref for Tuple {
    type Target = [Value];
    fn deref(&self) -> &[Value] {
        &self.0
    }
}

pub struct List {
    pub items: RefCell<Vec<Value>>,
    pub suspect: Cell<bool>, // whether heap.rs knows it
}

pub struct Dict {
    pub map: RefCell<Map>,
    pub kind: DictKind,
    pub suspect: Cell<bool>,
}

pub enum DictKind {
    Plain,
    /// With what makes a value for a key that is not there.
    Default(Value),
    Counter,
}

pub struct Set {
    pub map: RefCell<Map>,
}

/// A set that cannot change, and so can be a key.
pub struct Frozen {
    pub map: Map,
}

pub struct Deque {
    pub items: RefCell<VecDeque<Value>>,
    pub most: Option<usize>,
    pub suspect: Cell<bool>,
}

impl Deque {
    pub fn all(&self) -> Vec<Value> {
        self.items.borrow().iter().cloned().collect()
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Range {
    pub start: i64,
    pub stop: i64,
    pub step: i64,
}

impl Range {
    pub fn len(&self) -> usize {
        let far = if self.step > 0 { self.stop - self.start } else { self.start - self.stop };
        if far <= 0 { 0 } else { ((far - 1) / self.step.abs() + 1) as usize }
    }

    pub fn at(&self, index: usize) -> i64 {
        self.start + index as i64 * self.step
    }

    pub fn has(&self, value: i64) -> bool {
        let far = value - self.start;
        far % self.step == 0 && far / self.step >= 0 && ((far / self.step) as usize) < self.len()
    }
}

/// The values of a tuple.
pub enum Parts<'a> {
    Pair([Value; 2]),
    Many(&'a [Value]),
}

impl Deref for Parts<'_> {
    type Target = [Value];
    fn deref(&self) -> &[Value] {
        match self {
            Parts::Pair(two) => two,
            Parts::Many(items) => items,
        }
    }
}

impl Value {
    pub fn text(text: impl Into<Box<str>>) -> Value {
        Value::Str(Rc::new(Str::new(text)))
    }

    pub fn tuple(items: Vec<Value>) -> Value {
        if let [Value::Int(a), Value::Int(b)] = items[..]
            && let (Ok(a), Ok(b)) = (a.try_into(), b.try_into())
        {
            return Value::Pair(a, b);
        }
        Value::Tuple(Rc::new(Tuple(items)))
    }

    pub fn pair(a: Value, b: Value) -> Value {
        if let (Value::Int(x), Value::Int(y)) = (&a, &b)
            && let (Ok(x), Ok(y)) = ((*x).try_into(), (*y).try_into())
        {
            return Value::Pair(x, y);
        }
        Value::Tuple(Rc::new(Tuple(vec![a, b])))
    }

    pub fn list(items: Vec<Value>) -> Value {
        Value::List(Rc::new(List { items: items.into(), suspect: Cell::new(false) }))
    }

    pub fn dict(map: Map) -> Value {
        Self::dict_of(DictKind::Plain, map)
    }

    pub(crate) fn dict_of(kind: DictKind, map: Map) -> Value {
        Value::Dict(Rc::new(Dict { map: map.into(), kind, suspect: Cell::new(false) }))
    }

    pub fn set(map: Map) -> Value {
        Value::Set(Rc::new(Set { map: map.into() }))
    }

    pub fn frozen(map: Map) -> Value {
        Value::Frozen(Rc::new(Frozen { map }))
    }

    pub fn deque(items: VecDeque<Value>, most: Option<usize>) -> Value {
        Value::Deque(Rc::new(Deque { items: items.into(), most, suspect: Cell::new(false) }))
    }

    /// A word of the host, by the number under which the host knows it.
    pub fn word(name: &str, number: usize) -> Value {
        Value::Host(Rc::new(Host { name: name.into(), number }))
    }

    /// A few words or values of the host behind a name, such as time.sleep.
    pub fn module(parts: Vec<(Rc<str>, Value)>) -> Value {
        Value::Module(Rc::new(Module(parts)))
    }

    pub fn thing(thing: impl Thing + 'static) -> Value {
        Value::Thing(Rc::new(Box::new(thing)))
    }

    /// The same as clone(), but numbers do not have to look for what they are.
    #[inline(always)]
    pub fn copy(&self) -> Value {
        match self {
            Value::Int(number) => Value::Int(*number),
            Value::Float(number) => Value::Float(*number),
            _ => self.clone(),
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        if let Value::Str(text) = self { Some(text) } else { None }
    }

    /// The values of a tuple.
    pub fn parts(&self) -> Option<Parts<'_>> {
        match self {
            Value::Pair(a, b) => Some(Parts::Pair([Value::Int(i64::from(*a)), Value::Int(i64::from(*b))])),
            Value::Tuple(items) => Some(Parts::Many(items)),
            _ => None,
        }
    }

    pub fn is_number(&self) -> bool {
        matches!(self, Value::Bool(_) | Value::Int(_) | Value::Float(_))
    }

    /// None for anything that is no number.
    pub fn as_f64(&self) -> Option<f64> {
        Some(match self {
            Value::Bool(truth) => f64::from(u8::from(*truth)),
            Value::Int(number) => *number as f64,
            Value::Float(number) => *number,
            _ => return None,
        })
    }

    /// A whole number, or True and False, which are numbers as well.
    pub fn as_whole(&self) -> Option<i64> {
        Some(match self {
            Value::Bool(truth) => i64::from(*truth),
            Value::Int(number) => *number,
            _ => return None,
        })
    }

    pub fn is_callable(&self) -> bool {
        matches!(self, Value::Function(_) | Value::Word(_) | Value::Host(_))
    }

    /// The name of its type, as Python has it.
    pub fn kind(&self) -> &'static str {
        match self {
            Value::None | Value::Unset => "NoneType",
            Value::Bool(_) => "bool",
            Value::Int(_) => "int",
            Value::Float(_) => "float",
            Value::Str(_) => "str",
            Value::Pair(..) | Value::Tuple(_) => "tuple",
            Value::List(_) => "list",
            Value::Dict(dict) => match dict.kind {
                DictKind::Plain => "dict",
                DictKind::Default(_) => "defaultdict",
                DictKind::Counter => "Counter",
            },
            Value::Set(_) => "set",
            Value::Frozen(_) => "frozenset",
            Value::Deque(_) => "deque",
            Value::Range(_) => "range",
            Value::Slice(_) => "slice",
            Value::Iter(_) => "iterator",
            Value::Function(_) | Value::Word(_) | Value::Host(_) => "function",
            Value::Module(_) => "module",
            Value::Thing(thing) => thing.kind(),
        }
    }

    /// Whether it counts as true, as in "if x".
    pub fn is_true(&self) -> bool {
        match self {
            Value::None | Value::Unset => false,
            Value::Bool(truth) => *truth,
            Value::Int(number) => *number != 0,
            Value::Float(number) => *number != 0.0,
            _ => self.len() != Some(0),
        }
    }

    #[allow(clippy::len_without_is_empty)] // most of them have no length at all
    pub fn len(&self) -> Option<usize> {
        Some(match self {
            Value::Str(text) => text.len(),
            Value::Pair(..) => 2,
            Value::Tuple(items) => items.len(),
            Value::List(list) => list.items.borrow().len(),
            Value::Dict(dict) => dict.map.borrow().len(),
            Value::Set(set) => set.map.borrow().len(),
            Value::Frozen(set) => set.map.len(),
            Value::Deque(deque) => deque.items.borrow().len(),
            Value::Range(range) => range.len(),
            _ => return None,
        })
    }

    /// Whether it is the very same object, for "is".
    pub fn same(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::None, Value::None) => true,
            (Value::Bool(a), Value::Bool(b)) => a == b,
            (Value::Int(a), Value::Int(b)) => a == b,
            (Value::Float(a), Value::Float(b)) => a.to_bits() == b.to_bits(),
            (Value::Pair(a, b), Value::Pair(c, d)) => (a, b) == (c, d),
            (Value::Str(a), Value::Str(b)) if a.len() < 2 => ***a == ***b, // there is only one of each letter
            _ => self.address() != 0 && self.address() == other.address(),
        }
    }

    /// Where it lies in memory, if it has a place of its own there.
    pub fn address(&self) -> usize {
        fn of<X: ?Sized>(it: &Rc<X>) -> usize {
            Rc::as_ptr(it).cast::<()>() as usize
        }
        match self {
            Value::Str(it) => of(it),
            Value::Tuple(it) => of(it),
            Value::List(it) => of(it),
            Value::Dict(it) => of(it),
            Value::Set(it) => of(it),
            Value::Frozen(it) => of(it),
            Value::Deque(it) => of(it),
            Value::Range(it) => of(it),
            Value::Slice(it) => of(it),
            Value::Iter(it) => of(it),
            Value::Function(it) => of(it),
            Value::Host(it) => of(it),
            Value::Module(it) => of(it),
            Value::Thing(it) => of(it),
            Value::Word(it) => std::ptr::from_ref(*it) as usize,
            _ => 0,
        }
    }

    /// Whether other values can be inside it.
    pub fn is_box(&self) -> bool {
        matches!(
            self,
            Value::Tuple(_)
                | Value::List(_)
                | Value::Dict(_)
                | Value::Set(_)
                | Value::Frozen(_)
                | Value::Deque(_)
                | Value::Function(_)
                | Value::Iter(_)
                | Value::Slice(_)
        )
    }
}

impl From<i64> for Value {
    fn from(number: i64) -> Self {
        Value::Int(number)
    }
}

impl From<f64> for Value {
    fn from(number: f64) -> Self {
        Value::Float(number)
    }
}

impl From<bool> for Value {
    fn from(truth: bool) -> Self {
        Value::Bool(truth)
    }
}

impl From<&str> for Value {
    fn from(text: &str) -> Self {
        Value::text(text)
    }
}

// Whatever is inside is taken apart step by step, however deeply it is nested.

impl Drop for Tuple {
    fn drop(&mut self) {
        if self.0.iter().any(Value::is_box) {
            bury(std::mem::take(&mut self.0));
        }
    }
}

impl Drop for List {
    fn drop(&mut self) {
        bury(self.items.take());
    }
}

impl Drop for Dict {
    fn drop(&mut self) {
        bury(self.map.take());
    }
}

impl Drop for Set {
    fn drop(&mut self) {
        bury(self.map.take());
    }
}

impl Drop for Frozen {
    fn drop(&mut self) {
        bury(std::mem::take(&mut self.map));
    }
}

impl Drop for Deque {
    fn drop(&mut self) {
        bury(self.items.take());
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        bury((self.slots.take(), self.around.take()));
    }
}

impl Drop for Function {
    fn drop(&mut self) {
        bury((std::mem::take(&mut self.presets), self.around.take()));
    }
}

impl Drop for Iter {
    fn drop(&mut self) {
        bury(self.0.take());
    }
}
