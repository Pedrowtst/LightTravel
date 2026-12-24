// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Turns the tree of a script into a row of small steps for the machine in run.rs.
//!
//! Every name gets a place here, so that nothing has to be looked up by its letters while the script runs. The rules
//! for names are simpler than Python's own: a name is looked for in the call, then in what is around it, and a name
//! that has no value yet is passed over.

use crate::methods::{self, Row};
use crate::text::Form;
use crate::tree::*;
use crate::value::Value;
use crate::words::MODULES;

/// One step. They are all the same size, and small. An address is the number of a step.
#[derive(Clone, Copy, Debug)]
pub enum Op {
    /// A statement begins: it counts, and what goes wrong is told with its line.
    Step(u32),
    /// Counts, without beginning a line.
    Tick(u32),
    /// Back in the line of a loop, after its body.
    Line(u32),
    AtBreak(u32),
    Broke(bool),
    Pop,
    Copy,
    Const(u32),
    /// A name: its place, and its number in names for when it has no value there.
    Slot(u16, u32),
    Seen(u8, u16, u32), // how many calls further out
    Global(u16, u32),
    Name(u32),
    StoreSlot(u16),
    StoreSeen(u16),
    StoreGlobal(u16),
    /// For x += 1 inside a def: x has to have a value in this call.
    OwnSlot(u16, u32),
    OwnSeen(u16, u32),
    Clear(u16, u16),
    EnterFrame(u16),
    LeaveFrame,
    Two(Two),
    One(One),
    Compare(Compare),
    /// As in a < b < c: goes on with b, or is done with False.
    CompareAnd(Compare, u32),
    Jump(u32),
    JumpIf(bool, u32),
    /// Two values that do not compare like that.
    JumpUnless(Compare, u32),
    /// Keeps the value when it jumps.
    JumpWith(bool, u32),
    Walk,
    /// The next value of the loop, or on to there.
    Next(u32),
    EndWalk,
    NewList,
    Add,
    AddPair,
    AddAll,
    EndList,
    ToTuple,
    ToSet,
    ToDict,
    List(u32),
    Tuple(u32),
    NewDict,
    AddEntry,
    Unpack(u16, u16), // how many names, and which one has the star
    Attribute(u32),
    Index,
    Slice,
    CanPut,
    Put,
    Delete,
    /// Looks for what the value can do, by its name and by how many named values are on top of it.
    Method(u32, u16),
    CanCall(u32),
    /// How many values, and which names.
    Call(u16, u16),
    CallMethod(u16, u16),
    /// The same with the values in a list.
    CallAll(u16),
    CallMethodAll(u16),
    /// A value in a text, in one of forms. That happens at once, because what comes after it can change the value.
    Write(u32),
    /// So many values as one text.
    Join(u32),
    Define(u32),
    Import(u32),
    Return,
    /// By its number in tries.
    Try(u32),
    /// On to there, when the mistake that is dealt with is none of these kinds.
    Other(u16, u32),
    LeaveTry,
    EndLast,
    End,
}

pub const NOWHERE: u32 = u32::MAX;

/// A name that is used somewhere, and all places where it can have a value, the nearest first.
pub struct Name {
    pub text: Text,
    pub places: Vec<Place>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    Slot(u16),
    Seen(u8, u16),
    Global(u16),
}

/// A def or a lambda.
pub struct Proto {
    pub name: Text,
    pub line: u32,
    pub start: u32,
    pub is_lambda: bool,
    pub params: Vec<Text>,
    pub presets: Vec<u16>, // which of them have a value of their own
    /// Whether another one inside it can see its names. Then they live on after the call.
    pub seen: bool,
    pub own: u16,   // how many names it has
    pub slots: u16, // and how many places on the stack
}

#[derive(Default)]
pub struct Code {
    pub ops: Vec<Op>,
    pub consts: Vec<Value>,
    pub names: Vec<Name>,
    pub protos: Vec<Proto>,
    pub forms: Vec<Form>,                   // of values in f-strings
    pub texts: Vec<Text>,                   // of attributes and named values
    pub methods: Vec<Option<&'static Row>>, // what each of texts means as a method
    pub named: Vec<Vec<u32>>,               // the names of named values, as numbers of texts
    pub imports: Vec<(Text, Text)>,         // a part and its module
    pub globals: Vec<Text>,
    /// Where to go when something is wrong, and what to do in the end.
    pub tries: Vec<(u32, u32)>,
    pub kinds: Vec<Vec<Text>>, // of errors, as each "except" names them
    pub slots: u16,
}

impl Code {
    /// The names of named values.
    pub fn named(&self, which: u16) -> &[u32] {
        if which == u16::MAX { &[] } else { &self.named[which as usize] }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Of {
    Module,
    Call,
    /// The names of a list in one line, such as [x for x in y]
    Loop,
}

struct Scope {
    of: Of,
    around: usize,
    /// The call in which it runs.
    home: usize,
    names: Vec<Text>,
    seen: bool,
    first: u16, // its first place on the stack
    shared: Vec<Text>,
    proto: usize,
}

/// What a break or a return has to leave behind, from outside to inside.
enum Around {
    Loop {
        again: u32,
        walks: bool,
        breaks: Vec<usize>,
    },
    Try,
    /// What is done in the end. Nothing leaves that early.
    Last {
        ends: Vec<usize>,
    },
}

pub fn compile(tree: &[Stmt]) -> Code {
    let mut compiler = Compiler::default();
    compiler.scopes.push(Scope {
        of: Of::Module,
        around: 0,
        home: 0,
        names: Vec::new(),
        seen: false,
        first: 0,
        shared: Vec::new(),
        proto: 0,
    });
    compiler.block(tree);
    compiler.op(Op::End);
    while let Some((scope, body)) = compiler.later.pop() {
        compiler.body(scope, body);
    }
    compiler.settle();
    compiler.code
}

#[derive(Default)]
struct Compiler<'a> {
    code: Code,
    scopes: Vec<Scope>,
    scope: usize,
    loads: Vec<(usize, usize)>, // a step that needs the place of a name, and from which scope
    stores: Vec<(usize, usize, u16)>, // a step that changes a name, its scope and the number of the name in it
    clears: Vec<(usize, usize, usize)>, // the steps before and after a loop in one line, and its scope
    around: Vec<Around>,
    later: Vec<(usize, &'a Body)>, // of each def and lambda, which comes behind what is around it
}

impl<'a> Compiler<'a> {
    fn op(&mut self, op: Op) -> usize {
        self.code.ops.push(op);
        self.code.ops.len() - 1
    }

    fn here(&self) -> u32 {
        self.code.ops.len() as u32
    }

    /// Lets a jump that was written before lead to this step.
    fn land_at(&mut self, at: usize, here: u32) {
        if let Op::Jump(to)
        | Op::JumpIf(_, to)
        | Op::JumpUnless(_, to)
        | Op::JumpWith(_, to)
        | Op::Next(to)
        | Op::CompareAnd(_, to)
        | Op::Other(_, to) = &mut self.code.ops[at]
        {
            *to = here;
        }
    }

    fn land(&mut self, them: impl IntoIterator<Item = usize>) {
        let here = self.here();
        them.into_iter().for_each(|at| self.land_at(at, here));
    }

    fn constant(&mut self, value: Value) {
        self.code.consts.push(value);
        self.op(Op::Const(self.code.consts.len() as u32 - 1));
    }

    fn text(&mut self, text: &Text) -> u32 {
        if let Some(at) = self.code.texts.iter().position(|known| known == text) {
            return at as u32;
        }
        self.code.texts.push(text.clone());
        self.code.methods.push(methods::named(text));
        self.code.texts.len() as u32 - 1
    }

    // --- names ------------------------------------------------------------------------------------------

    fn name(&mut self, name: &Text) -> u32 {
        self.code.names.push(Name { text: name.clone(), places: Vec::new() });
        self.code.names.len() as u32 - 1
    }

    fn load(&mut self, name: &Text) {
        let number = self.name(name);
        let at = self.op(Op::Name(number));
        self.loads.push((at, self.scope));
    }

    fn number(&mut self, scope: usize, name: &Text) -> u16 {
        let names = &mut self.scopes[scope].names;
        let at = names.iter().position(|known| known == name).unwrap_or_else(|| {
            names.push(name.clone());
            names.len() - 1
        });
        at as u16
    }

    /// Whether "global" was said about this name in the call around this.
    fn is_shared(&self, name: &Text) -> bool {
        self.scopes[self.scopes[self.scope].home].shared.contains(name)
    }

    fn store_name(&mut self, name: &Text) {
        self.store_in(if self.is_shared(name) { 0 } else { self.scope }, name);
    }

    fn store_in(&mut self, scope: usize, name: &Text) {
        let number = self.number(scope, name);
        let at = self.op(Op::StoreSlot(number));
        self.stores.push((at, scope, number));
    }

    /// Now that all names are known, each one gets its place.
    fn settle(&mut self) {
        let loads = std::mem::take(&mut self.loads);
        for (at, scope) in &loads {
            let Op::Name(number) = self.code.ops[*at] else { continue };
            for around in self.chain(*scope) {
                if self.scopes[around].names.contains(&self.code.names[number as usize].text) {
                    self.scopes[around].seen |= around > 0 && self.scopes[around].home != self.scopes[*scope].home;
                }
            }
        }
        // The names of a call come first on its stack, then those of the loops in it.
        for of in [Of::Call, Of::Loop] {
            for scope in 1..self.scopes.len() {
                if self.scopes[scope].of == of && !self.scopes[scope].seen {
                    self.add_slots(scope);
                }
            }
        }
        for (at, scope) in loads {
            let Op::Name(number) = self.code.ops[at] else { continue };
            let places = self.places(scope, &self.code.names[number as usize].text);
            if let Some(first) = places.first() {
                self.code.ops[at] = match *first {
                    Place::Slot(slot) => Op::Slot(slot, number),
                    Place::Seen(up, slot) => Op::Seen(up, slot, number),
                    Place::Global(slot) => Op::Global(slot, number),
                };
            }
            self.code.names[number as usize].places = places;
        }
        for (at, scope, number) in std::mem::take(&mut self.stores) {
            let of = &self.scopes[scope];
            self.code.ops[at] = match (self.code.ops[at], scope, of.seen) {
                (Op::OwnSlot(_, name), _, true) => Op::OwnSeen(number, name),
                (Op::OwnSlot(_, name), ..) => Op::OwnSlot(of.first + number, name),
                (_, 0, _) => Op::StoreGlobal(number),
                (_, _, true) => Op::StoreSeen(number),
                _ => Op::StoreSlot(of.first + number),
            };
        }
        for (begin, end, scope) in std::mem::take(&mut self.clears) {
            let of = &self.scopes[scope];
            let many = of.names.len() as u16;
            (self.code.ops[begin], self.code.ops[end]) = if of.seen {
                (Op::EnterFrame(many), Op::LeaveFrame)
            } else {
                (Op::Clear(of.first, many), Op::Clear(of.first, many))
            };
        }
        for scope in self.scopes[1..].iter().filter(|scope| scope.of == Of::Call) {
            let proto = &mut self.code.protos[scope.proto];
            (proto.seen, proto.own) = (scope.seen, scope.names.len() as u16);
        }
        self.code.globals = self.scopes[0].names.clone();
    }

    fn add_slots(&mut self, scope: usize) {
        let (many, home) = (self.scopes[scope].names.len() as u16, self.scopes[scope].home);
        let slots = if home == 0 { &mut self.code.slots } else { &mut self.code.protos[self.scopes[home].proto].slots };
        self.scopes[scope].first = *slots;
        *slots += many;
    }

    /// This scope and all around it, from inside to outside.
    fn chain(&self, scope: usize) -> Vec<usize> {
        let mut all = vec![scope];
        while let Some(last) = all.last().filter(|last| **last > 0) {
            all.push(self.scopes[*last].around);
        }
        all
    }

    fn places(&self, scope: usize, name: &Text) -> Vec<Place> {
        let (mut found, mut up) = (Vec::new(), 0);
        for around in self.chain(scope) {
            let of = &self.scopes[around];
            if let Some(number) = of.names.iter().position(|known| known == name) {
                let number = number as u16;
                found.push(match (around, of.seen) {
                    (0, _) => Place::Global(number),
                    (_, true) => Place::Seen(up, number),
                    _ => Place::Slot(of.first + number),
                });
            }
            up += u8::from(of.seen);
        }
        found
    }

    // --- statements ---------------------------------------------------------------------------------------

    fn block(&mut self, block: &'a [Stmt]) {
        for s in block {
            self.op(Op::Step(s.line));
            self.statement(s);
        }
    }

    fn statement(&mut self, s: &'a Stmt) {
        match &s.kind {
            Do::Expr(value) => {
                self.expr(value);
                self.op(Op::Pop);
            }
            Do::Pass | Do::Note => {}
            Do::Break => {
                self.op(Op::AtBreak(s.line));
                self.leave(false);
            }
            Do::Continue => self.leave(true),
            Do::Return(value) => {
                match value {
                    Some(value) => self.expr(value),
                    None => self.constant(Value::None),
                }
                self.return_();
            }
            Do::Import(names) => {
                for (module, own) in names.iter().filter(|(module, _)| is_module(module)) {
                    let number = self.name(module);
                    self.op(Op::Name(number)); // from the words, whatever else has that name
                    self.store_in(self.scope, own);
                }
            }
            Do::From(module, names) => {
                for (part, own) in names.iter().filter(|_| is_module(module)) {
                    self.code.imports.push((part.clone(), module.clone()));
                    self.op(Op::Import(self.code.imports.len() as u32 - 1));
                    self.store_in(self.scope, own);
                }
            }
            Do::Global(names) => {
                let home = self.scopes[self.scope].home;
                if home > 0 {
                    self.scopes[home].shared.extend(names.iter().cloned());
                }
            }
            Do::If(test, body, other) => {
                let no = self.unless(test);
                self.block(body);
                if other.is_empty() {
                    return self.land(no);
                }
                let end = self.op(Op::Jump(NOWHERE));
                self.land(no);
                self.block(other);
                self.land([end]);
            }
            Do::While(test, body, other) => {
                let again = self.here();
                self.op(Op::Line(s.line));
                let no = self.unless(test);
                self.op(Op::Step(s.line));
                self.around.push(Around::Loop { again, walks: false, breaks: Vec::new() });
                self.block(body);
                self.op(Op::Jump(again));
                self.land(no);
                self.end_loop(other);
            }
            Do::For(target, iter, body, other) => {
                self.expr(iter);
                self.op(Op::Walk);
                let next = self.op(Op::Next(NOWHERE));
                self.op(Op::Step(s.line));
                self.store(target);
                self.around.push(Around::Loop { again: next as u32, walks: true, breaks: Vec::new() });
                self.block(body);
                self.op(Op::Jump(next as u32));
                self.land([next]);
                self.end_loop(other);
            }
            Do::Try { body, rescues, good, last } => self.try_(body, rescues, good, last),
            Do::Assign(targets, value) => {
                self.expr(value);
                for (at, target) in targets.iter().enumerate() {
                    if at + 1 < targets.len() {
                        self.op(Op::Copy);
                    }
                    self.store(target);
                }
            }
            Do::Change(target, how, value) => {
                match &target.kind {
                    Kind::Name(name, _) if self.scopes[self.scope].home > 0 && !self.is_shared(name) => {
                        let (number, name) = (self.number(self.scope, name), self.name(name));
                        let at = self.op(Op::OwnSlot(number, name));
                        self.stores.push((at, self.scope, number));
                    }
                    Kind::Name(name, _) => self.load(name),
                    _ => self.expr(target),
                }
                self.expr(value);
                self.op(Op::Two(*how));
                self.store(target);
            }
            Do::Delete(parts) => {
                for (whole, key) in parts {
                    self.expr(whole);
                    self.expr(key);
                    self.op(Op::Delete);
                }
            }
            Do::Def(def) => {
                self.define(def, s.line, false);
                self.store_in(self.scope, &def.name);
            }
        }
    }

    /// other: what comes when no break has ended it. A break in there belongs to the loop around this one.
    fn end_loop(&mut self, other: &'a [Stmt]) {
        self.op(Op::Broke(false));
        let around = self.around.pop();
        self.block(other);
        if let Some(Around::Loop { breaks, .. }) = around
            && !breaks.is_empty()
        {
            let end = self.op(Op::Jump(NOWHERE));
            self.land(breaks);
            self.op(Op::Broke(true));
            self.land([end]);
        }
    }

    /// break and continue. Outside of a loop they end the call.
    fn leave(&mut self, goes_on: bool) {
        for at in (0..self.around.len()).rev() {
            match self.around[at] {
                Around::Try => drop(self.op(Op::LeaveTry)),
                Around::Last { .. } => return self.end_last(at),
                Around::Loop { again, walks, .. } => {
                    if goes_on {
                        self.op(Op::Jump(again));
                        return;
                    }
                    if walks {
                        self.op(Op::EndWalk);
                    }
                    let jump = self.op(Op::Jump(NOWHERE));
                    if let Around::Loop { breaks, .. } = &mut self.around[at] {
                        breaks.push(jump);
                    }
                    return;
                }
            }
        }
        self.constant(Value::None);
        self.op(Op::Return);
    }

    /// The value is on the stack.
    fn return_(&mut self) {
        for at in (0..self.around.len()).rev() {
            match self.around[at] {
                Around::Try => drop(self.op(Op::LeaveTry)),
                Around::Loop { walks, .. } => {
                    if walks {
                        self.op(Op::EndWalk);
                    }
                    self.op(Op::Broke(false));
                }
                Around::Last { .. } => {
                    self.op(Op::Pop);
                    return self.end_last(at);
                }
            }
        }
        self.op(Op::Return);
    }

    fn end_last(&mut self, at: usize) {
        let jump = self.op(Op::Jump(NOWHERE));
        if let Around::Last { ends } = &mut self.around[at] {
            ends.push(jump);
        }
    }

    /// Of several "except", the first one that names the error gets it, or else the last one. So a single one gets them
    /// all, whichever it names: an AI cannot know how LightTravel calls a mistake.
    fn try_(&mut self, body: &'a [Stmt], rescues: &'a [Rescue], good: &'a [Stmt], last: &'a [Stmt]) {
        let number = self.code.tries.len();
        self.code.tries.push((NOWHERE, NOWHERE));
        self.op(Op::Try(number as u32));
        self.around.push(Around::Try);
        self.block(body);
        self.block(good);
        self.op(Op::LeaveTry);
        let mut ends = vec![self.op(Op::Jump(NOWHERE))];
        if !rescues.is_empty() {
            self.code.tries[number].0 = self.here();
        }
        for (at, Rescue { kinds, name, body }) in rescues.iter().enumerate() {
            let other = kinds.as_ref().filter(|_| at + 1 < rescues.len()).map(|kinds| {
                self.code.kinds.push(kinds.clone());
                self.op(Op::Other(self.code.kinds.len() as u16 - 1, NOWHERE))
            });
            match name {
                Some(name) => self.store_in(self.scope, name),
                None => drop(self.op(Op::Pop)),
            }
            self.block(body);
            self.op(Op::LeaveTry);
            ends.push(self.op(Op::Jump(NOWHERE)));
            self.land(other);
        }
        self.around.pop();
        if !last.is_empty() {
            self.code.tries[number].1 = self.here();
            self.around.push(Around::Last { ends: Vec::new() });
            self.block(last);
            if let Some(Around::Last { ends }) = self.around.pop() {
                self.land(ends);
            }
            self.op(Op::EndLast);
        }
        self.land(ends);
    }

    /// Where the value on the stack goes.
    fn store(&mut self, target: &'a E) {
        match &target.kind {
            Kind::Name(name, _) => self.store_name(name),
            Kind::Tuple(them) => {
                let star = them.iter().position(|e| matches!(e.kind, Kind::Starred(_)));
                self.op(Op::Unpack(them.len() as u16, star.map_or(u16::MAX, |at| at as u16)));
                them.iter().for_each(|e| self.store(if let Kind::Starred(inner) = &e.kind { inner } else { e }));
            }
            Kind::Subscript(whole, key) => {
                self.expr(whole);
                self.op(Op::CanPut);
                self.expr(key);
                self.op(Op::Put);
            }
            _ => {}
        }
    }

    // --- expressions ------------------------------------------------------------------------------------------

    /// Jumps away when this is not true. It says from where.
    fn unless(&mut self, test: &'a E) -> Vec<usize> {
        match &test.kind {
            Kind::Bool(false, parts) => parts.iter().flat_map(|part| self.unless(part)).collect(),
            Kind::One(One::Not, inner) => {
                self.expr(inner);
                vec![self.op(Op::JumpIf(true, NOWHERE))]
            }
            Kind::Compare(left, others) if others.len() == 1 => {
                self.expr(left);
                self.expr(&others[0].1);
                vec![self.op(Op::JumpUnless(others[0].0, NOWHERE))]
            }
            _ => {
                self.expr(test);
                vec![self.op(Op::JumpIf(false, NOWHERE))]
            }
        }
    }

    fn define(&mut self, def: &'a Def, line: u32, is_lambda: bool) {
        let mut presets = Vec::new();
        for (at, param) in def.params.iter().enumerate() {
            if let Some(value) = &param.preset {
                self.expr(value);
                presets.push(at as u16);
            }
        }
        let params: Vec<Text> = def.params.iter().map(|param| param.name.clone()).collect();
        let (proto, home) = (self.code.protos.len(), self.scopes.len());
        self.scopes.push(Scope {
            of: Of::Call,
            around: self.scope,
            home,
            names: params.clone(),
            seen: false,
            first: 0,
            shared: Vec::new(),
            proto,
        });
        self.code.protos.push(Proto {
            name: def.name.clone(),
            line,
            start: 0,
            is_lambda,
            params,
            presets,
            seen: false,
            own: 0,
            slots: 0,
        });
        self.op(Op::Define(proto as u32));
        self.later.push((home, &def.body));
    }

    fn body(&mut self, scope: usize, body: &'a Body) {
        let proto = self.scopes[scope].proto;
        self.code.protos[proto].start = self.here();
        self.scope = scope;
        match body {
            Body::Block(body) => {
                self.block(body);
                self.constant(Value::None);
            }
            Body::Value(value) => self.expr(value),
        }
        self.op(Op::Return);
    }

    /// Several values as a list, of which some have a star. False when none has, and they are only on the stack.
    fn spread(&mut self, them: &'a [E]) -> bool {
        if !them.iter().any(|e| matches!(e.kind, Kind::Starred(_))) {
            them.iter().for_each(|e| self.expr(e));
            return false;
        }
        self.op(Op::NewList);
        for e in them {
            let (inner, how) = if let Kind::Starred(inner) = &e.kind { (inner, Op::AddAll) } else { (e, Op::Add) };
            self.expr(inner);
            self.op(how);
        }
        self.op(Op::EndList);
        true
    }

    /// All values of [x for x in y], or of the two others like it.
    fn loops(&mut self, loops: &'a [Loop], line: u32, add: impl FnOnce(&mut Self)) {
        let begin = self.op(Op::Clear(0, 0));
        let (scope, home) = (self.scopes.len(), self.scopes[self.scope].home);
        self.scopes.push(Scope {
            of: Of::Loop,
            around: self.scope,
            home,
            names: Vec::new(),
            seen: false,
            first: 0,
            shared: Vec::new(),
            proto: 0,
        });
        let before = std::mem::replace(&mut self.scope, scope);
        self.op(Op::NewList);
        let mut starts = Vec::new();
        for one in loops {
            self.expr(&one.iter);
            self.op(Op::Walk);
            let again = self.op(Op::Next(NOWHERE));
            starts.push(again);
            self.op(Op::Tick(line));
            self.store(&one.target);
            for test in &one.ifs {
                self.unless(test).into_iter().for_each(|no| self.land_at(no, again as u32));
            }
        }
        add(self);
        for again in starts.into_iter().rev() {
            self.op(Op::Jump(again as u32));
            self.land([again]);
        }
        self.op(Op::EndList);
        let end = self.op(Op::LeaveFrame);
        self.clears.push((begin, end, scope));
        self.scope = before;
    }

    fn expr(&mut self, e: &'a E) {
        match &e.kind {
            Kind::Name(name, _) => self.load(name),
            Kind::Constant(value) => self.constant(value.into()),
            Kind::Tuple(them) if !them.is_empty() && them.iter().all(|e| matches!(e.kind, Kind::Constant(_))) => {
                // One that never changes is made only once.
                let items = them
                    .iter()
                    .filter_map(|e| if let Kind::Constant(value) = &e.kind { Some(value.into()) } else { None });
                self.constant(Value::tuple(items.collect()));
            }
            Kind::Tuple(them) => {
                let list = self.spread(them);
                self.op(if list { Op::ToTuple } else { Op::Tuple(them.len() as u32) });
            }
            Kind::List(them) => {
                if !self.spread(them) {
                    self.op(Op::List(them.len() as u32));
                }
            }
            Kind::Set(them) => {
                if !self.spread(them) {
                    self.op(Op::List(them.len() as u32));
                }
                self.op(Op::ToSet);
            }
            Kind::Dict(entries) => {
                self.op(Op::NewDict);
                for (key, value) in entries {
                    self.expr(key);
                    self.expr(value);
                    self.op(Op::AddEntry);
                }
            }
            Kind::Attribute(holder, name) => {
                self.expr(holder);
                let name = self.text(name);
                self.op(Op::Attribute(name));
            }
            Kind::Subscript(whole, key) => {
                self.expr(whole);
                self.expr(key);
                self.op(Op::Index);
            }
            Kind::Slice(ends) => {
                for end in ends {
                    match end {
                        Some(end) => self.expr(end),
                        None => self.constant(Value::None),
                    }
                }
                self.op(Op::Slice);
            }
            Kind::Call(what, given, named) => self.call(what, given, named),
            Kind::Two(a, how, b) => {
                self.expr(a);
                self.expr(b);
                self.op(Op::Two(*how));
            }
            Kind::One(how, value) => {
                self.expr(value);
                self.op(Op::One(*how));
            }
            Kind::Bool(is_or, parts) => {
                let mut ends = Vec::new();
                for (at, part) in parts.iter().enumerate() {
                    self.expr(part);
                    if at + 1 < parts.len() {
                        ends.push(self.op(Op::JumpWith(*is_or, NOWHERE)));
                    }
                }
                self.land(ends);
            }
            Kind::Compare(left, others) => {
                self.expr(left);
                let mut ends = Vec::new();
                for (at, (sign, other)) in others.iter().enumerate() {
                    self.expr(other);
                    if at + 1 < others.len() {
                        ends.push(self.op(Op::CompareAnd(*sign, NOWHERE)));
                    } else {
                        self.op(Op::Compare(*sign));
                    }
                }
                self.land(ends);
            }
            Kind::If(test, yes, no) => {
                let other = self.unless(test);
                self.expr(yes);
                let end = self.op(Op::Jump(NOWHERE));
                self.land(other);
                self.expr(no);
                self.land([end]);
            }
            Kind::Lambda(def) => self.define(def, e.line, true),
            Kind::Named(target, value) => {
                self.expr(value);
                self.op(Op::Copy);
                self.store(target);
            }
            Kind::Each(one, loops) | Kind::EachSet(one, loops) => {
                self.loops(loops, e.line, |it| {
                    it.expr(one);
                    it.op(Op::Add);
                });
                if matches!(e.kind, Kind::EachSet(..)) {
                    self.op(Op::ToSet);
                }
            }
            Kind::EachDict(key, value, loops) => {
                self.loops(loops, e.line, |it| {
                    it.expr(key);
                    it.expr(value);
                    it.op(Op::AddPair);
                });
                self.op(Op::ToDict);
            }
            Kind::Joined(parts) => {
                for part in parts {
                    if let Kind::Formatted(value, form) = &part.kind {
                        self.expr(value);
                        self.op(Op::Write(self.code.forms.len() as u32));
                        self.code.forms.push(*form);
                    } else {
                        self.expr(part);
                    }
                }
                self.op(Op::Join(parts.len() as u32));
            }
            Kind::Formatted(..) | Kind::Starred(_) => {} // the parser lets them stand only where they were seen above
        }
    }

    fn call(&mut self, what: &'a E, given: &'a [E], named: &'a [(Text, E)]) {
        let names: Vec<u32> = named.iter().map(|(name, _)| self.text(name)).collect();
        let which = if names.is_empty() {
            u16::MAX
        } else {
            self.code.named.push(names);
            self.code.named.len() as u16 - 1
        };
        if let Kind::Attribute(holder, name) = &what.kind {
            self.expr(holder);
            named.iter().for_each(|(_, value)| self.expr(value));
            let name = self.text(name);
            self.op(Op::Method(name, named.len() as u16));
            let all = self.spread(given);
            self.op(if all { Op::CallMethodAll(which) } else { Op::CallMethod(given.len() as u16, which) });
            return;
        }
        self.expr(what);
        let called = if let Kind::Name(name, _) = &what.kind { self.text(name) } else { self.text(&"".into()) };
        self.op(Op::CanCall(called));
        let all = self.spread(given);
        named.iter().for_each(|(_, value)| self.expr(value));
        self.op(if all { Op::CallAll(which) } else { Op::Call(given.len() as u16, which) });
    }
}

pub fn is_module(name: &str) -> bool {
    MODULES.split(", ").any(|module| module == name)
}

impl From<&Const> for Value {
    fn from(value: &Const) -> Self {
        match value {
            Const::None => Value::None,
            Const::Bool(truth) => Value::Bool(*truth),
            Const::Int(number) => Value::Int(*number),
            Const::Float(number) => Value::Float(*number),
            Const::Text(text) => Value::from(&**text),
        }
    }
}
