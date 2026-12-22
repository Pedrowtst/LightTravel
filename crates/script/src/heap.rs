// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Memory. A value goes when nobody holds it any more. Two things need help with that.
//!
//! Lists in lists in lists would be taken apart one inside the other, and a script could use up Rust's own stack like
//! that. And values that hold each other in a circle would stay for good: a def inside a def is one already, because
//! the names of the outer one hold the inner one, which can see those names. So from time to time somebody has to look
//! for circles that nothing else leads to.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use crate::value::*;

const DEEP: u32 = 40; // containers that are taken apart one inside the other
const FIRST_LOOK: usize = 256; // suspects until it looks for circles

thread_local! {
    static DEPTH: Cell<u32> = const { Cell::new(0) };
    static LATER: RefCell<Vec<Box<dyn Any>>> = const { RefCell::new(Vec::new()) };
    static SUSPECTS: RefCell<Vec<Suspect>> = const { RefCell::new(Vec::new()) };
    static ENOUGH: Cell<usize> = const { Cell::new(FIRST_LOOK) };
}

/// Drops what was in a container, and soon what is far inside it.
pub fn bury<X: 'static>(content: X) {
    let depth = DEPTH.get();
    if depth >= DEEP {
        let _ = LATER.try_with(|later| later.borrow_mut().push(Box::new(content)));
        return;
    }
    DEPTH.set(depth + 1);
    drop(content);
    DEPTH.set(depth);
    if depth == 0 {
        while let Ok(Some(more)) = LATER.try_with(|later| later.borrow_mut().pop()) {
            DEPTH.set(1);
            drop(more);
            DEPTH.set(0);
        }
    }
}

/// Something that can change and so can be the last piece of a circle.
enum Suspect {
    List(Weak<List>),
    Dict(Weak<Dict>),
    Deque(Weak<Deque>),
    Frame(Weak<Frame>),
}

fn remember(suspect: Suspect) {
    SUSPECTS.with_borrow_mut(|all| all.push(suspect));
}

/// Whether a circle can go through it.
#[inline]
fn leads_on(value: &Value) -> bool {
    if let Value::Tuple(items) = value { items.iter().any(Value::is_box) } else { value.is_box() }
}

/// To be called when a value is put into something that was there before it.
#[inline]
pub fn put_into(holder: &Value, value: &Value) {
    if !leads_on(value) {
        return;
    }
    match holder {
        Value::List(list) if !list.suspect.replace(true) => remember(Suspect::List(Rc::downgrade(list))),
        Value::Dict(dict) if !dict.suspect.replace(true) => remember(Suspect::Dict(Rc::downgrade(dict))),
        Value::Deque(deque) if !deque.suspect.replace(true) => remember(Suspect::Deque(Rc::downgrade(deque))),
        _ => {}
    }
}

/// To be called when something can see the names of this call.
pub fn is_seen(frame: &Rc<Frame>) {
    if !frame.suspect.replace(true) {
        remember(Suspect::Frame(Rc::downgrade(frame)));
    }
}

/// Whether so much has come together that it is worth a look.
pub fn is_due() -> bool {
    SUSPECTS.with_borrow(Vec::len) > ENOUGH.get()
}

/// One thing in memory, held while it is looked at.
enum Node {
    Value(Value),
    Frame(Rc<Frame>),
}

impl Node {
    fn address(&self) -> usize {
        match self {
            Node::Value(value) => value.address(),
            Node::Frame(frame) => Rc::as_ptr(frame) as usize,
        }
    }

    /// By how many it is held.
    fn holders(&self) -> usize {
        match self {
            Node::Value(Value::List(it)) => Rc::strong_count(it),
            Node::Value(Value::Dict(it)) => Rc::strong_count(it),
            Node::Value(Value::Deque(it)) => Rc::strong_count(it),
            Node::Value(Value::Set(it)) => Rc::strong_count(it),
            Node::Value(Value::Frozen(it)) => Rc::strong_count(it),
            Node::Value(Value::Tuple(it)) => Rc::strong_count(it),
            Node::Value(Value::Iter(it)) => Rc::strong_count(it),
            Node::Value(Value::Slice(it)) => Rc::strong_count(it),
            Node::Value(Value::Function(it)) => Rc::strong_count(it),
            Node::Value(_) => usize::MAX,
            Node::Frame(it) => Rc::strong_count(it),
        }
    }

    /// Everything it holds through which a circle can go. None while somebody is changing it.
    fn inside(&self) -> Option<Vec<Node>> {
        let mut found = Vec::new();
        let mut value = |value: &Value| {
            if leads_on(value) {
                found.push(Node::Value(value.clone()));
            }
        };
        let mut around = &None;
        match self {
            Node::Value(Value::List(it)) => it.items.try_borrow().ok()?.iter().for_each(value),
            Node::Value(Value::Deque(it)) => it.items.try_borrow().ok()?.iter().for_each(value),
            Node::Value(Value::Dict(it)) => {
                if let DictKind::Default(make) = &it.kind {
                    value(make);
                }
                it.map.try_borrow().ok()?.iter().for_each(|(key, one)| [key, one].into_iter().for_each(&mut value));
            }
            Node::Value(Value::Set(it)) => it.map.try_borrow().ok()?.keys().for_each(value),
            Node::Value(Value::Frozen(it)) => it.map.keys().for_each(value),
            Node::Value(Value::Tuple(it)) => it.iter().for_each(value),
            Node::Value(Value::Slice(it)) => it.iter().for_each(value),
            Node::Value(Value::Iter(it)) => it.0.try_borrow().ok()?.as_slice().iter().for_each(value),
            Node::Value(Value::Function(it)) => {
                it.presets.iter().for_each(value);
                around = &it.around;
            }
            Node::Value(_) => {}
            Node::Frame(it) => {
                it.slots.try_borrow().ok()?.iter().for_each(value);
                around = &it.around;
            }
        }
        found.extend(around.iter().map(|frame| Node::Frame(frame.clone())));
        Some(found)
    }

    /// Lets go of all that it holds, as far as it can be changed. That breaks every circle.
    fn empty(&self) -> Option<Box<dyn Any>> {
        Some(match self {
            Node::Value(Value::List(it)) => Box::new(it.items.take()),
            Node::Value(Value::Dict(it)) => Box::new(it.map.take()),
            Node::Value(Value::Deque(it)) => Box::new(it.items.take()),
            Node::Value(Value::Set(it)) => Box::new(it.map.take()),
            Node::Frame(it) => Box::new(it.slots.take()),
            Node::Value(_) => return None,
        })
    }
}

/// Finds circles that nobody can reach any more, and lets them go.
///
/// It counts how often the things around the suspects hold each other. Whatever is held by more than that is held
/// from outside, so it stays, with everything that can be reached from it.
pub fn clean_up() {
    let mut nodes: Vec<Node> = Vec::new();
    let mut known: HashMap<usize, usize> = HashMap::new();
    let mut find = |node: Node, nodes: &mut Vec<Node>| -> usize {
        *known.entry(node.address()).or_insert_with(|| {
            nodes.push(node);
            nodes.len() - 1
        })
    };
    SUSPECTS.with_borrow_mut(|all| {
        all.retain(|suspect| {
            let node = match suspect {
                Suspect::List(it) => it.upgrade().map(|it| Node::Value(Value::List(it))),
                Suspect::Dict(it) => it.upgrade().map(|it| Node::Value(Value::Dict(it))),
                Suspect::Deque(it) => it.upgrade().map(|it| Node::Value(Value::Deque(it))),
                Suspect::Frame(it) => it.upgrade().map(Node::Frame),
            };
            node.map(|node| find(node, &mut nodes)).is_some()
        });
    });
    // What each of them holds, by its number, and how often each is held by others here.
    let (mut holds, mut inner, mut stays): (Vec<Vec<usize>>, Vec<usize>, Vec<usize>) = Default::default();
    let mut at = 0;
    while at < nodes.len() {
        let inside = nodes[at].inside().unwrap_or_else(|| {
            stays.push(at);
            Vec::new()
        });
        let found: Vec<usize> = inside.into_iter().map(|child| find(child, &mut nodes)).collect();
        inner.resize(nodes.len(), 0);
        found.iter().for_each(|child| inner[*child] += 1);
        holds.push(found);
        at += 1;
    }
    stays.extend((0..nodes.len()).filter(|i| nodes[*i].holders() > inner[*i] + 1)); // one of them is this list
    let mut is_held = vec![false; nodes.len()];
    while let Some(i) = stays.pop() {
        if !std::mem::replace(&mut is_held[i], true) {
            stays.extend(&holds[i]);
        }
    }
    let gone: Vec<Box<dyn Any>> = nodes.iter().zip(&is_held).filter(|(_, held)| !**held).filter_map(|(node, _)| node.empty()).collect();
    ENOUGH.set(FIRST_LOOK.max(nodes.len() / 4) + SUSPECTS.with_borrow(Vec::len));
    bury((gone, nodes));
}
