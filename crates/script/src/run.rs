// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The machine that carries out a script, step by step.
//!
//! Calls of a script's own functions inside each other lie in a list here, and not on Rust's stack. So however deeply
//! a script searches, it cannot crash the host. It counts its steps, and between them the host can stop it.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::World;
use crate::chance::Chance;
use crate::compare::{equal, in_order, rest, worked};
use crate::compile::{Code, NOWHERE, Op, Place};
use crate::fault::{Fault, is_named, said};
use crate::heap;
use crate::methods;
use crate::near::nearest;
use crate::number::{MOST, fit, fit_long, is_small, one, two};
use crate::table::Map;
use crate::text::{Form, add_in_words, in_words};
use crate::tree::{Compare, One, Two};
use crate::value::*;
use crate::walk::{self, Walk, values};
use crate::words::{Args, fill, set_of};

pub const STEPS: i64 = 400_000; // between two looks at the screen
const PAUSE: i64 = 1024; // steps until the host is asked again
const DEEPEST: usize = 6_000; // calls inside each other
const OWN_STACK: usize = 400_000; // bytes of Rust's stack for words that call the script back, such as sorted()
const MADE: usize = 4_000_000; // new values, of 16 bytes each, after which it looks at how much there is
const WORKED: usize = 3_000_000; // values that were looked at, after which the host is asked
const HEAVIEST: usize = 200_000_000; // values made and looked at between two looks at the screen, as one step can be large

const ON_AND_ON: &str = "it goes on and on without a look at the screen. Use look() in that loop.";

/// How many steps are left until the script has to look at the screen again.
pub struct Steps {
    next: i64, // how many will be left when it pauses next
    until: u32,
    weight: usize, // the values that all of them have made and looked at
}

impl Steps {
    pub(crate) fn new() -> Self {
        Steps { next: STEPS - STEPS % PAUSE, until: (STEPS % PAUSE) as u32, weight: 0 }
    }

    /// It has looked at the screen or done something, so its steps count from zero again.
    pub fn rest(&mut self) {
        *self = Steps::new();
    }

    pub fn left(&self) -> i64 {
        self.next + i64::from(self.until)
    }
}

/// What the machine goes back to after a call.
struct Call {
    back: usize,
    base: usize,
    line: u32,
    /// The names that it sees of the calls around it, and its own if somebody else can see them.
    frame: Option<Rc<Frame>>,
    around: Option<Rc<Frame>>, // the same for the one that called
    tries: usize,
    walks: usize,
    function: Option<Rc<Function>>,
}

struct Try {
    rescue: u32,
    last: u32,
    height: usize,
    walks: usize,
    now: Now,
}

/// Where a try is, and for what is done in the end: how it goes on after it.
enum Now {
    Body,
    Rescue(&'static str), // how Python calls the mistake
    Last(Then),
}

enum Then {
    GoOn(usize),
    Fail(Fault),
}

pub struct Machine<'w> {
    world: &'w mut dyn World,
    code: Rc<Code>,
    globals: Vec<Value>,
    order: Vec<u16>, // of the globals, as they came
    words: Vec<(Rc<str>, Value)>,
    found: Vec<Value>, // the word for each name in the code, if there is one
    stack: Vec<Value>,
    held: Vec<Value>, // what a word is still collecting, such as map()
    text: String,     // of an f-string that is being put together
    calls: Vec<Call>,
    tries: Vec<Try>,
    walks: Vec<Walk>,
    frame: Option<Rc<Frame>>,
    base: usize,
    line: u32,
    made: usize,
    pub steps: Steps,
    at_break: u32,
    pub broke: u32,
    pub chance: Chance,
    bottom: usize, // of Rust's stack, when this began
}

/// Where Rust's stack is just now. Only the distance to another such place says something.
#[inline(never)]
fn stack_now() -> usize {
    let here = 0u8;
    std::ptr::from_ref(std::hint::black_box(&here)) as usize
}

impl<'w> Machine<'w> {
    pub fn new(code: Rc<Code>, words: Vec<(Rc<str>, Value)>, world: &'w mut dyn World) -> Self {
        let by_name: HashMap<&str, &Value> = words.iter().map(|(name, value)| (&**name, value)).collect();
        let found = code
            .names
            .iter()
            .map(|name| by_name.get(&*name.text).map_or(Value::Unset, |value| (*value).clone()))
            .collect();
        let (globals, slots) = (vec![Value::Unset; code.globals.len()], code.slots as usize);
        rest();
        Machine {
            world,
            code,
            globals,
            found,
            words,
            order: Vec::new(),
            stack: vec![Value::Unset; slots],
            held: Vec::new(),
            text: String::new(),
            calls: Vec::new(),
            tries: Vec::new(),
            walks: Vec::new(),
            frame: None,
            base: 0,
            line: 0,
            made: 0,
            steps: Steps::new(),
            at_break: 0,
            broke: 0,
            chance: Chance::new(),
            bottom: stack_now(),
        }
    }

    /// Carries out the script once, from top to bottom.
    pub fn play(&mut self) -> Result<(), Fault> {
        self.calls.push(Call {
            back: 0,
            base: 0,
            line: 0,
            frame: None,
            around: None,
            tries: 0,
            walks: 0,
            function: None,
        });
        self.run(0, 0).map(drop)
    }

    /// The names of the script and what they stand for, in the order in which they came.
    pub fn names(&self) -> impl Iterator<Item = (&Rc<str>, &Value)> {
        self.order.iter().map(|at| (&self.code.globals[*at as usize], &self.globals[*at as usize]))
    }

    /// Calls a word or a function with these values, for a word that has got it, such as sorted().
    pub fn call(&mut self, what: &Value, given: &[Value]) -> Result<Value, Fault> {
        let args = Args { given, named: &[] };
        match what {
            Value::Function(function) => {
                if stack_now().abs_diff(self.bottom) > OWN_STACK {
                    return Err(Fault::too_deep());
                }
                let (floor, height) = (self.calls.len(), self.stack.len());
                self.stack.push(Value::None);
                self.stack.extend_from_slice(given);
                match self.enter(function.clone(), given.len(), &[], 0) {
                    Ok(start) => self.run(floor, start),
                    Err(no) => {
                        self.stack.truncate(height);
                        Err(no)
                    }
                }
            }
            Value::Word(word) => word.call(self, &Value::None, args),
            Value::Host(word) => self.world.call(word.number, args, &mut self.steps),
            _ => said(format!("'{}' object is not callable", what.kind())),
        }
    }

    /// What it gives for each of these rows of values.
    pub fn call_with_each<X: AsRef<[Value]>>(
        &mut self,
        what: &Value,
        mut rows: impl Iterator<Item = X>,
    ) -> Result<Vec<Value>, Fault> {
        let from = self.held.len();
        let done = rows.try_for_each(|row| {
            let value = self.call(what, row.as_ref())?;
            self.held.push(value);
            Ok(())
        });
        let found = self.held.split_off(from);
        done.map(|()| found)
    }

    /// Goes on until the call with this number has come back.
    fn run(&mut self, floor: usize, mut start: usize) -> Result<Value, Fault> {
        loop {
            match self.go(floor, start) {
                Ok(value) => return Ok(value),
                Err(fault) => start = self.rescue(fault, floor)?,
            }
        }
    }

    // --- when something goes wrong ----------------------------------------------------------------------------

    /// Finds who deals with it: a try in this call, or in one of those around it. Otherwise it goes on to whoever
    /// has called the machine.
    fn rescue(&mut self, mut fault: Fault, floor: usize) -> Result<usize, Fault> {
        loop {
            let Some(call) = self.calls.last() else { return Err(fault) };
            // A lambda has no lines of its own, so the one counts that is being carried out around it.
            let is_lambda = call.function.as_ref().is_some_and(|f| f.home.protos[f.which].is_lambda);
            if !is_lambda {
                fault = fault.at(self.line);
            }
            let (tries, frame) = (call.tries, call.frame.clone());
            while self.tries.len() > tries {
                let Some(Try { rescue, last, height, walks, now }) = self.tries.pop() else { break };
                // Everything that has been begun since that try is given up.
                self.stack.truncate(height);
                self.walks.truncate(walks);
                self.frame.clone_from(&frame);
                match now {
                    Now::Body if rescue != NOWHERE && fault.trouble().is_some() => {
                        let (text, kind) = fault.trouble().unwrap_or_default();
                        self.stack.push(Value::from(text));
                        self.tries.push(Try { rescue, last, height, walks, now: Now::Rescue(kind) });
                        return Ok(rescue as usize);
                    }
                    Now::Body | Now::Rescue(_) if last != NOWHERE => {
                        self.tries.push(Try { rescue, last, height, walks, now: Now::Last(Then::Fail(fault)) });
                        return Ok(last as usize);
                    }
                    Now::Last(then) if fault.is_over() => {
                        // What is done in the end is cut short, and then it goes on as if it were finished.
                        match then {
                            Then::GoOn(at) => return Ok(at),
                            Then::Fail(before) => fault = before,
                        }
                    }
                    _ => {}
                }
            }
            let ends = self.calls.len() == floor + 1;
            self.leave();
            if ends {
                return Err(fault);
            }
        }
    }

    // --- calls ---------------------------------------------------------------------------------------------------

    /// Begins a call. Its values are the last ones on the stack, with a place for the function itself below them.
    fn enter(
        &mut self,
        function: Rc<Function>,
        given: usize,
        named: &[(Rc<str>, Value)],
        back: usize,
    ) -> Result<usize, Fault> {
        let home = function.home.clone();
        let proto = &home.protos[function.which];
        self.tick(proto.line)?;
        if !Rc::ptr_eq(&home, &self.code) {
            return said(format!("{}() belongs to a script that has ended. Write it into this one, too", proto.name));
        }
        let wanted = &proto.params;
        if given > wanted.len() || named.iter().any(|(name, _)| !wanted.contains(name)) {
            let takes = if wanted.is_empty() { "nothing".into() } else { wanted.join(", ") };
            return said(format!("{}() takes {takes}", proto.name));
        }
        if self.calls.len() > DEEPEST {
            return Err(Fault::too_deep());
        }
        let base = self.stack.len() - given;
        self.stack.resize(base + wanted.len(), Value::Unset);
        for (at, value) in proto.presets.iter().zip(&function.presets) {
            let place = &mut self.stack[base + *at as usize];
            if let Value::Unset = place {
                *place = value.clone();
            }
        }
        for (name, value) in named {
            if let Some(at) = wanted.iter().position(|known| known == name) {
                self.stack[base + at] = value.clone();
            }
        }
        if self.stack[base..].iter().any(|value| matches!(value, Value::Unset)) {
            let all = wanted.iter().zip(&self.stack[base..]);
            let missing: Vec<&str> =
                all.filter(|(_, value)| matches!(value, Value::Unset)).map(|(name, _)| &**name).collect();
            return said(format!("{}() needs {}", proto.name, missing.join(" and ")));
        }
        let mut frame = function.around.clone();
        if proto.seen {
            let mut slots: Vec<Value> = self.stack.drain(base..).collect();
            slots.resize(proto.own as usize, Value::Unset);
            frame = Some(Rc::new(Frame { slots: slots.into(), around: frame, suspect: Cell::new(false) }));
        }
        self.stack.resize(base + proto.slots as usize, Value::Unset);
        let around = std::mem::replace(&mut self.frame, frame.clone());
        self.calls.push(Call {
            back,
            base: self.base,
            line: self.line,
            frame,
            around,
            tries: self.tries.len(),
            walks: self.walks.len(),
            function: Some(function),
        });
        self.base = base;
        Ok(proto.start as usize)
    }

    /// Ends a call, and says where the one that called goes on.
    fn leave(&mut self) -> usize {
        let Some(call) = self.calls.pop() else { return 0 };
        self.stack.truncate(self.base.saturating_sub(usize::from(call.function.is_some())));
        self.walks.truncate(call.walks);
        (self.base, self.line, self.frame) = (call.base, call.line, call.around);
        if let (Some(function), Some(frame)) = (call.function, call.frame)
            && function.home.protos[function.which].seen
        {
            // Its names may hold functions that see these names, while nobody else holds either of them.
            let is_own = |value: &&Value| matches!(value, Value::Function(inner) if Rc::strong_count(inner) == 1 && inner.around.as_ref().is_some_and(|f| Rc::ptr_eq(f, &frame)));
            let circle = frame.slots.borrow().iter().filter(is_own).count();
            if circle > 0 && Rc::strong_count(&frame) == circle + 1 {
                drop(frame.slots.take());
            }
        }
        call.back
    }

    /// Carries out a word of the language or of the host with the values on the stack.
    fn word(
        &mut self,
        what: &Value,
        holder: &Value,
        at: usize,
        given: usize,
        named: &[(Rc<str>, Value)],
    ) -> Result<Value, Fault> {
        // Only one that was given something to call can call the script back, which needs the stack as it is. All the
        // others get their values where they are.
        if !named.is_empty() || self.stack[at..at + given].iter().any(Value::is_callable) {
            let given = self.stack[at..at + given].to_vec();
            return self.carry_out(what, holder, Args { given: &given, named });
        }
        let stack = std::mem::take(&mut self.stack);
        let result = self.carry_out(what, holder, Args { given: &stack[at..at + given], named });
        self.stack = stack;
        result
    }

    fn carry_out(&mut self, what: &Value, holder: &Value, args: Args) -> Result<Value, Fault> {
        match what {
            Value::Word(word) => word.call(self, holder, args),
            Value::Host(word) => self.world.call(word.number, args, &mut self.steps),
            _ => said("that is nothing that can be called"),
        }
    }

    // --- steps -----------------------------------------------------------------------------------------------------

    #[inline(always)]
    fn tick(&mut self, line: u32) -> Result<(), Fault> {
        self.steps.until -= 1;
        if self.steps.until == 0 { self.pause(line) } else { Ok(()) }
    }

    #[cold]
    fn pause(&mut self, line: u32) -> Result<(), Fault> {
        let left = self.steps.next;
        (self.steps.next, self.steps.until) = if left > 0 { (left - PAUSE, PAUSE as u32) } else { (left - 1, 1) };
        if heap::is_due() {
            heap::clean_up();
        }
        if left % PAUSE == 0 {
            self.look_around()?;
        }
        if left < 0 { Err(Fault::endless(line, ON_AND_ON)) } else { Ok(()) }
    }

    /// Whether the host wants it to end, and whether it keeps too much.
    #[cold]
    fn look_around(&mut self) -> Result<(), Fault> {
        self.steps.weight += worked();
        rest();
        if self.steps.weight > HEAVIEST {
            return Err(Fault::endless(self.line, ON_AND_ON));
        }
        if self.made > MADE {
            self.steps.weight += self.made;
            self.made = 0;
            heap::clean_up();
            let walks = self.walks.iter().flat_map(Walk::left);
            let values = self
                .stack
                .iter()
                .chain(&self.held)
                .chain(&self.globals)
                .chain(walks)
                .chain(self.words.iter().map(|(_, value)| value));
            let frames = self.calls.iter().flat_map(|call| [&call.frame, &call.around]).chain([&self.frame]);
            if heap::is_too_much(values, frames.flatten().cloned()) {
                return Err(Fault::endless(self.line, "it keeps far too much in its lists."));
            }
        }
        if self.world.over()? { Err(Fault::over("")) } else { Ok(()) }
    }

    /// Looks at something that was made in one go: that it is not too long, and that there is not too much by now.
    #[inline]
    fn check(&mut self, value: &Value) -> Result<(), Fault> {
        match value {
            Value::Int(number) if is_small(*number) => {}
            Value::None | Value::Bool(_) | Value::Float(_) | Value::Pair(..) | Value::Thing(_) => {}
            _ => {
                fit(value)?;
                self.made += value.len().unwrap_or(0);
            }
        }
        if self.made > MADE || worked() > WORKED { self.look_around() } else { Ok(()) }
    }

    // --- names -----------------------------------------------------------------------------------------------------

    /// A name that has no value at its nearest place. So it is looked for further out, and then among the words.
    #[cold]
    #[inline(never)]
    fn elsewhere(&mut self, number: u32) -> Result<Value, Fault> {
        let code = self.code.clone();
        let name = &code.names[number as usize];
        for place in &name.places {
            let value = match *place {
                Place::Slot(slot) => self.stack[self.base + slot as usize].clone(),
                Place::Seen(up, slot) => self.seen(up, slot),
                Place::Global(slot) => self.globals[slot as usize].clone(),
            };
            if !matches!(value, Value::Unset) {
                return Ok(value);
            }
        }
        match &self.found[number as usize] {
            Value::Unset => {
                let known = self.names().map(|(name, _)| &**name).chain(self.words.iter().map(|(name, _)| &**name));
                let hint = nearest(&name.text, known).map_or(String::new(), |near| format!(". Did you mean “{near}”?"));
                said(format!("“{}” is not known here{hint}", name.text))
            }
            word => Ok(word.clone()),
        }
    }

    /// A name of a call further out.
    fn seen(&self, up: u8, slot: u16) -> Value {
        let mut frame = self.frame.as_ref();
        for _ in 0..up {
            frame = frame.and_then(|frame| frame.around.as_ref());
        }
        frame.map_or(Value::Unset, |frame| frame.slots.borrow()[slot as usize].clone())
    }

    #[inline(always)]
    fn pop(&mut self) -> Value {
        self.stack.pop().expect("the compiler puts a value there for each one that is taken")
    }

    #[inline(always)]
    fn push_name(&mut self, value: Value, name: u32) -> Result<(), Fault> {
        let value = if let Value::Unset = value { self.elsewhere(name)? } else { value };
        self.stack.push(value);
        Ok(())
    }

    // --- one step after the other -------------------------------------------------------------------------------------

    fn go(&mut self, floor: usize, start: usize) -> Result<Value, Fault> {
        let code = self.code.clone();
        let ops = &code.ops[..];
        let mut at = start;
        loop {
            let op = ops[at];
            at += 1;
            match op {
                Op::Step(line) => {
                    self.line = line;
                    self.tick(line)?;
                }
                Op::Tick(line) => self.tick(line)?,
                Op::Line(line) => self.line = line,
                Op::Slot(slot, name) => {
                    let value = self.stack[self.base + slot as usize].copy();
                    self.push_name(value, name)?;
                }
                Op::Global(slot, name) => {
                    let value = self.globals[slot as usize].copy();
                    self.push_name(value, name)?;
                }
                Op::Seen(up, slot, name) => {
                    let value = self.seen(up, slot);
                    self.push_name(value, name)?;
                }
                Op::Name(name) => {
                    let value = self.found[name as usize].clone();
                    self.push_name(value, name)?;
                }
                Op::Const(number) => self.stack.push(code.consts[number as usize].copy()),
                Op::StoreSlot(slot) => {
                    let value = self.pop();
                    let place = self.base + slot as usize;
                    self.stack[place] = value;
                }
                Op::StoreGlobal(slot) => {
                    let value = self.pop();
                    let old = std::mem::replace(&mut self.globals[slot as usize], value);
                    if let Value::Unset = old {
                        self.order.push(slot);
                    }
                }
                Op::StoreSeen(slot) => {
                    let value = self.pop();
                    if let Some(frame) = &self.frame {
                        let old = std::mem::replace(&mut frame.slots.borrow_mut()[slot as usize], value);
                        drop(old);
                    }
                }
                Op::OwnSlot(_, name) | Op::OwnSeen(_, name) => {
                    let value = match op {
                        Op::OwnSlot(slot, _) => self.stack[self.base + slot as usize].clone(),
                        Op::OwnSeen(slot, _) => self.seen(0, slot),
                        _ => Value::Unset,
                    };
                    if let Value::Unset = value {
                        let name = &code.names[name as usize].text;
                        return said(format!("write “global {name}” in the function to change the one outside"));
                    }
                    self.stack.push(value);
                }
                Op::Pop => drop(self.pop()),
                Op::Copy => {
                    let value = self.stack.last().cloned().unwrap_or(Value::None);
                    self.stack.push(value);
                }
                Op::Two(how) => {
                    let b = self.pop();
                    let place = self.stack.len() - 1;
                    let a = &mut self.stack[place];
                    if work_out(how, a, &b) {
                        continue;
                    }
                    let value = two(how, a, &b)?;
                    if value.len().is_some() {
                        self.check(&value)?;
                    }
                    self.stack[place] = value;
                }
                Op::One(how) => {
                    let value = self.pop();
                    let value = if let (One::Not, Value::Bool(truth)) = (how, &value) {
                        Value::Bool(!truth)
                    } else {
                        one(how, &value)?
                    };
                    self.stack.push(value);
                }
                Op::Compare(how) => {
                    let (b, a) = (self.pop(), self.pop());
                    let holds = Value::Bool(compare(&a, how, &b)?);
                    if a.is_box() || b.is_box() {
                        self.check(&holds)?;
                    }
                    self.stack.push(holds);
                }
                Op::CompareAnd(how, to) => {
                    let (b, a) = (self.pop(), self.pop());
                    if compare(&a, how, &b)? {
                        self.stack.push(b);
                    } else {
                        self.stack.push(Value::Bool(false));
                        at = to as usize;
                    }
                }
                Op::Jump(to) => at = to as usize,
                Op::JumpIf(truth, to) => {
                    if self.pop().is_true() == truth {
                        at = to as usize;
                    }
                }
                Op::JumpUnless(how, to) => {
                    let (b, a) = (self.pop(), self.pop());
                    let holds = compare(&a, how, &b)?;
                    if a.is_box() || b.is_box() {
                        self.check(&Value::None)?;
                    }
                    if !holds {
                        at = to as usize;
                    }
                }
                Op::JumpWith(truth, to) => {
                    if self.stack.last().is_some_and(|value| value.is_true() == truth) {
                        at = to as usize;
                    } else {
                        self.pop();
                    }
                }
                Op::Walk => {
                    let value = self.pop();
                    self.walks.push(values(&value)?);
                }
                Op::Next(to) => match self.walks.last_mut().and_then(Walk::next) {
                    Some(value) => self.stack.push(value),
                    None => {
                        self.walks.pop();
                        at = to as usize;
                    }
                },
                Op::EndWalk => drop(self.walks.pop()),
                Op::Index => {
                    let (key, holder) = (self.pop(), self.pop());
                    let quick = match (&holder, &key) {
                        (Value::List(list), Value::Int(place)) => list.items.borrow().get(*place as usize).cloned(),
                        _ => None,
                    };
                    let value = match quick {
                        Some(value) => value,
                        None => self.index(&holder, &key)?,
                    };
                    self.stack.push(value);
                }
                Op::Attribute(name) => {
                    let holder = self.pop();
                    let name = &code.texts[name as usize];
                    let value = match &holder {
                        Value::Thing(thing) => thing.part(name),
                        Value::Module(module) => module.get(name).cloned(),
                        _ => None,
                    };
                    self.stack.push(value.ok_or_else(|| no_part(&holder, name))?);
                }
                Op::Method(name, named) => {
                    let holder = &self.stack[self.stack.len() - 1 - named as usize];
                    let method = match holder {
                        Value::Module(module) => module.get(&code.texts[name as usize]).cloned(),
                        _ => methods::find(holder, code.methods[name as usize]).map(Value::Word),
                    };
                    let method = method.ok_or_else(|| no_part(holder, &code.texts[name as usize]))?;
                    self.stack.push(method);
                }
                Op::CanCall(called) => {
                    let called = &code.texts[called as usize];
                    let what = self.pop();
                    // time() for time.time()
                    let what = if let Value::Module(module) = &what {
                        module.get(called).cloned().unwrap_or(Value::None)
                    } else {
                        what
                    };
                    if !what.is_callable() {
                        let name = if called.is_empty() { walk::start(&what) } else { called.to_string() };
                        return said(format!("{name} is not a function"));
                    }
                    self.stack.push(what);
                }
                Op::CallAll(_) | Op::CallMethodAll(_) | Op::Call(..) | Op::CallMethod(..) => {
                    let (which, mut given, is_method) = match op {
                        Op::Call(given, which) => (which, given as usize, false),
                        Op::CallMethod(given, which) => (which, given as usize, true),
                        Op::CallAll(which) => (which, 0, false),
                        Op::CallMethodAll(which) => (which, 0, true),
                        _ => continue,
                    };
                    let names = code.named(which);
                    // Those with a name were worked out before a method was looked for, and after the others of a function.
                    let mut named = if is_method { Vec::new() } else { self.take_named(&code, names) };
                    if let Op::CallAll(_) | Op::CallMethodAll(_) = op {
                        let all = self.unpack_list();
                        given = all.len();
                        self.stack.extend(all);
                    }
                    if is_method && !names.is_empty() {
                        let last = self.stack.split_off(self.stack.len() - given - 1);
                        named = self.take_named(&code, names);
                        self.stack.extend(last);
                    }
                    // Now it is the holder of a method, then what is called, and then its values.
                    let first = self.stack.len() - given;
                    let bottom = first - 1 - usize::from(is_method);
                    let what = std::mem::replace(&mut self.stack[first - 1], Value::None);
                    if let Value::Function(function) = what {
                        at = self.enter(function, given, &named, at)?;
                        continue;
                    }
                    let holder = if is_method { self.stack[bottom].clone() } else { Value::None };
                    let value = self.word(&what, &holder, first, given, &named)?;
                    self.stack.truncate(bottom);
                    if let Value::List(_) | Value::Dict(_) | Value::Set(_) | Value::Deque(_) = holder {
                        fit(&holder)?;
                        self.made += 1;
                    }
                    self.check(&value)?;
                    self.stack.push(value);
                }
                Op::Return => {
                    let value = self.pop();
                    let ends = self.calls.len() == floor + 1;
                    let back = self.leave();
                    if ends {
                        return Ok(value);
                    }
                    fit(&value)?;
                    self.stack.push(value);
                    at = back;
                }
                Op::End => {
                    self.leave();
                    return Ok(Value::None);
                }
                Op::NewList => self.stack.push(Value::list(Vec::new())),
                Op::Add => {
                    let value = self.pop();
                    self.add_to_list(value);
                }
                Op::AddPair => {
                    let (value, key) = (self.pop(), self.pop());
                    self.add_to_list(Value::tuple(vec![key, value]));
                }
                Op::AddAll => {
                    let value = self.pop();
                    values(&value)?.for_each(|value| self.add_to_list(value));
                }
                Op::EndList => {
                    if let Some(list) = self.stack.last().cloned() {
                        self.check(&list)?;
                    }
                }
                Op::ToTuple => {
                    let items = self.unpack_list();
                    self.stack.push(Value::tuple(items));
                }
                Op::ToSet => {
                    let list = self.pop();
                    self.stack.push(Value::set(set_of(&list)?));
                }
                Op::ToDict => {
                    let (list, mut map) = (self.pop(), Map::default());
                    fill(&mut map, &list)?;
                    self.stack.push(Value::dict(map));
                }
                Op::List(many) => {
                    let from = self.stack.len() - many as usize;
                    let items = self.stack.split_off(from);
                    self.made += items.len();
                    self.stack.push(Value::list(items));
                }
                Op::Tuple(2) => {
                    let (b, a) = (self.pop(), self.pop());
                    self.stack.push(Value::pair(a, b));
                }
                Op::Tuple(many) => {
                    let from = self.stack.len() - many as usize;
                    let items = self.stack.split_off(from);
                    self.stack.push(Value::tuple(items));
                }
                Op::NewDict => self.stack.push(Value::dict(Map::default())),
                Op::AddEntry => {
                    let (value, key) = (self.pop(), self.pop());
                    if let Some(Value::Dict(dict)) = self.stack.last() {
                        dict.map.borrow_mut().put(key, value)?;
                    }
                }
                Op::Unpack(many, star) => {
                    let value = self.pop();
                    self.unpack(&value, many as usize, star as usize)?;
                }
                Op::Slice => {
                    let (step, stop, start) = (self.pop(), self.pop(), self.pop());
                    self.stack.push(Value::Slice(Rc::new([start, stop, step])));
                }
                Op::CanPut => {
                    if !matches!(self.stack.last(), Some(Value::List(_) | Value::Dict(_) | Value::Deque(_))) {
                        return said("only a list or a dict can be changed like that");
                    }
                }
                Op::Put => {
                    let (key, holder, value) = (self.pop(), self.pop(), self.pop());
                    self.made += 1;
                    walk::put(&holder, key, value)?;
                }
                Op::Delete => {
                    let (key, holder) = (self.pop(), self.pop());
                    walk::delete(&holder, &key)?;
                }
                Op::Write(which) => {
                    let (form, place) = (code.forms[which as usize], self.stack.len() - 1);
                    let value = &self.stack[place];
                    let is_plain = value.is_number() || matches!(value, Value::Str(_));
                    if !is_plain || form != Form::default() {
                        let text = Value::text(if is_plain { form.of(value)? } else { in_words(value) });
                        self.check(&text)?;
                        self.stack[place] = text;
                    }
                }
                Op::Join(many) => {
                    let from = self.stack.len() - many as usize;
                    self.text.clear();
                    for value in &self.stack[from..] {
                        add_in_words(value, &mut self.text);
                        if self.text.len() > 4 * MOST {
                            fit_long(self.text.len())?; // no letter takes more than four bytes
                        }
                    }
                    let text = Value::text(&*self.text);
                    self.check(&text)?;
                    self.stack.truncate(from);
                    self.stack.push(text);
                }
                Op::Define(which) => {
                    let proto = &code.protos[which as usize];
                    let presets = self.stack.split_off(self.stack.len() - proto.presets.len());
                    if let Some(frame) = &self.frame {
                        heap::is_seen(frame);
                    }
                    let function =
                        Function { home: code.clone(), which: which as usize, presets, around: self.frame.clone() };
                    self.stack.push(Value::Function(Rc::new(function)));
                }
                Op::Import(which) => {
                    let (name, module) = &code.imports[which as usize];
                    let holder =
                        self.words.iter().find(|(known, _)| known == module).map_or(&Value::None, |(_, value)| value);
                    let value = if let Value::Module(parts) = holder { parts.get(name).cloned() } else { None };
                    let value = value.ok_or_else(|| no_part(holder, name))?;
                    self.stack.push(value);
                }
                Op::EnterFrame(many) => {
                    let slots = vec![Value::Unset; many as usize].into();
                    self.frame = Some(Rc::new(Frame { slots, around: self.frame.take(), suspect: Cell::new(false) }));
                }
                Op::LeaveFrame => {
                    let around = self.frame.as_ref().and_then(|frame| frame.around.clone());
                    self.frame = around;
                }
                Op::Clear(from, many) => {
                    let from = self.base + from as usize;
                    self.stack[from..from + many as usize].fill(Value::Unset);
                }
                Op::AtBreak(line) => self.at_break = line,
                Op::Broke(by_break) => self.broke = if by_break { self.at_break } else { 0 },
                Op::Try(which) => {
                    let (rescue, last) = code.tries[which as usize];
                    self.tries.push(Try {
                        rescue,
                        last,
                        height: self.stack.len(),
                        walks: self.walks.len(),
                        now: Now::Body,
                    });
                }
                Op::Other(kinds, to) => {
                    let kind = if let Some(Try { now: Now::Rescue(kind), .. }) = self.tries.last() { kind } else { "" };
                    if !code.kinds[kinds as usize].iter().any(|name| is_named(kind, name)) {
                        at = to as usize;
                    }
                }
                Op::LeaveTry => {
                    if let Some(one) = self.tries.last_mut() {
                        if one.last == NOWHERE {
                            self.tries.pop();
                        } else {
                            one.now = Now::Last(Then::GoOn(at));
                            at = one.last as usize;
                        }
                    }
                }
                Op::EndLast => {
                    if let Some(Try { now: Now::Last(then), .. }) = self.tries.pop() {
                        match then {
                            Then::GoOn(back) => at = back,
                            Then::Fail(fault) => return Err(fault),
                        }
                    }
                }
            }
        }
    }

    /// The last values on the stack, with these names. If one comes twice, the last one counts.
    fn take_named(&mut self, code: &Code, names: &[u32]) -> Vec<(Rc<str>, Value)> {
        if names.is_empty() {
            return Vec::new();
        }
        let values = self.stack.split_off(self.stack.len() - names.len());
        let mut named: Vec<(Rc<str>, Value)> = Vec::with_capacity(names.len());
        for (name, value) in names.iter().map(|name| &code.texts[*name as usize]).zip(values) {
            named.retain(|(known, _)| known != name);
            named.push((name.clone(), value));
        }
        named
    }

    fn index(&mut self, holder: &Value, key: &Value) -> Result<Value, Fault> {
        if let Value::Dict(dict) = holder
            && let DictKind::Default(make) = &dict.kind
            && !matches!(make, Value::None)
            && !dict.map.borrow().has(key)?
        {
            let value = self.call(make, &[])?;
            walk::put(holder, key.clone(), value)?;
        }
        if let Value::Module(module) = holder {
            let value = key.as_str().and_then(|name| module.get(name)).cloned();
            return value.ok_or_else(|| Fault::no_such_key(key));
        }
        let value = walk::at(holder, key)?;
        if let Value::Slice(_) = key {
            self.made += value.len().unwrap_or(0);
        }
        Ok(value)
    }

    /// Puts the parts of a value on the stack, the first one on top.
    fn unpack(&mut self, value: &Value, many: usize, star: usize) -> Result<(), Fault> {
        if let Some(parts) = value.parts().filter(|parts| parts.len() == many && star > many) {
            self.stack.extend(parts.iter().rev().cloned());
            return Ok(());
        }
        let mut items: Vec<Value> = values(value)?.collect();
        if star < many && items.len() + 1 >= many {
            let end = star + items.len() + 1 - many;
            let taken: Vec<Value> = items.drain(star..end).collect();
            self.made += taken.len();
            items.insert(star, Value::list(taken));
        }
        if items.len() != many {
            return said(format!("there are {} values for {many} names", items.len()));
        }
        self.stack.extend(items.into_iter().rev());
        Ok(())
    }

    /// Into the list on top of the stack. One that is too long will be refused anyway, so it does not grow further.
    fn add_to_list(&mut self, value: Value) {
        if let Some(Value::List(list)) = self.stack.last() {
            let mut items = list.items.borrow_mut();
            if items.len() <= MOST {
                items.push(value);
            }
        }
    }

    fn unpack_list(&mut self) -> Vec<Value> {
        if let Value::List(list) = self.pop() { list.items.take() } else { Vec::new() }
    }
}

/// Why something has no such part.
fn no_part(holder: &Value, name: &str) -> Fault {
    if let Value::None = holder {
        return Fault::new(format!("nothing was found there, so it has no “{name}”"));
    }
    let kind = holder.kind().to_lowercase();
    let article = if kind.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" };
    Fault::new(format!("{article} {kind} has no “{name}” here"))
}

/// Two numbers, in the place of the first one. False when it is not that easy.
#[inline(always)]
fn work_out(how: Two, a: &mut Value, b: &Value) -> bool {
    let result = match (&*a, b) {
        (Value::Int(x), Value::Int(y)) => {
            let number = match how {
                Two::Add => x.checked_add(*y),
                Two::Sub => x.checked_sub(*y),
                Two::Mult => x.checked_mul(*y),
                Two::Mod if *y > 0 => Some(x.rem_euclid(*y)),
                Two::FloorDiv if *y > 0 => Some(x.div_euclid(*y)),
                _ => return false,
            };
            match number {
                Some(number) if is_small(number) => Value::Int(number),
                _ => return false,
            }
        }
        (Value::Float(x), Value::Float(y)) => match how {
            Two::Add => Value::Float(x + y),
            Two::Sub => Value::Float(x - y),
            Two::Mult => Value::Float(x * y),
            _ => return false,
        },
        _ => return false,
    };
    *a = result;
    true
}

#[inline(always)]
fn compare(a: &Value, how: Compare, b: &Value) -> Result<bool, Fault> {
    if let (Value::Int(x), Value::Int(y)) = (a, b) {
        match how {
            Compare::Eq | Compare::Is => return Ok(x == y),
            Compare::NotEq | Compare::IsNot => return Ok(x != y),
            Compare::Lt => return Ok(x < y),
            Compare::LtE => return Ok(x <= y),
            Compare::Gt => return Ok(x > y),
            Compare::GtE => return Ok(x >= y),
            Compare::In | Compare::NotIn => {}
        }
    }
    compare_any(a, how, b)
}

fn compare_any(a: &Value, how: Compare, b: &Value) -> Result<bool, Fault> {
    Ok(match how {
        Compare::Eq => equal(a, b)?,
        Compare::NotEq => !equal(a, b)?,
        Compare::Is => a.same(b),
        Compare::IsNot => !a.same(b),
        Compare::In => walk::contains(b, a)?,
        Compare::NotIn => !walk::contains(b, a)?,
        _ => in_order(a, how, b)?,
    })
}
