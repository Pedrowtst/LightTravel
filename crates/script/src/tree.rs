// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! A script as a tree of statements and expressions. It holds only what the language has.

use std::collections::VecDeque;
use std::rc::Rc;

use crate::text::Form;

pub type Text = Rc<str>;
pub type E = Rc<Expr>;

#[derive(Debug)]
pub struct Expr {
    pub line: u32,
    pub deep: u32, // how many others are inside each other in it
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Const {
    None,
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(Text),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Two {
    Add,
    Sub,
    Mult,
    Div,
    FloorDiv,
    Mod,
    Pow,
    BitAnd,
    BitOr,
    BitXor,
    LShift,
    RShift,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum One {
    Not,
    Minus,
    Plus,
    Invert,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compare {
    Eq,
    NotEq,
    Lt,
    LtE,
    Gt,
    GtE,
    Is,
    IsNot,
    In,
    NotIn,
}

#[derive(Debug)]
pub enum Kind {
    /// True where it gets a value and is not read.
    Name(Text, bool),
    Constant(Const),
    Tuple(Vec<E>),
    List(Vec<E>),
    Set(Vec<E>),
    Dict(Vec<(E, E)>),
    Attribute(E, Text),
    Subscript(E, E),
    Slice([Option<E>; 3]),
    /// Only in a tuple, a list or a call, and where several names get values.
    Starred(E),
    Call(E, Vec<E>, Vec<(Text, E)>),
    Two(E, Two, E),
    One(One, E),
    /// True for "or".
    Bool(bool, Vec<E>),
    Compare(E, Vec<(Compare, E)>),
    If(E, E, E), // the test, the one, the other
    Lambda(Rc<Def>),
    Named(E, E),
    /// [x for x in y], also without brackets of its own.
    Each(E, Vec<Loop>),
    EachSet(E, Vec<Loop>),
    EachDict(E, E, Vec<Loop>),
    Joined(Vec<E>),
    Formatted(E, Form),
}

#[derive(Debug)]
pub struct Loop {
    pub target: E,
    pub iter: E,
    pub ifs: Vec<E>,
}

/// A def or a lambda.
#[derive(Debug)]
pub struct Def {
    pub name: Text,
    pub params: Vec<Param>,
    pub body: Body,
}

#[derive(Debug)]
pub enum Body {
    Block(Vec<Stmt>),
    Value(E),
}

#[derive(Debug)]
pub struct Param {
    pub name: Text,
    pub preset: Option<E>,
}

#[derive(Debug)]
pub struct Stmt {
    pub line: u32,
    pub kind: Do,
}

/// One name that is imported, and what it is called here.
pub type Alias = (Text, Text);

#[derive(Debug)]
pub enum Do {
    Expr(E),
    Pass,
    Break,
    Continue,
    Return(Option<E>),
    Assign(Vec<E>, E),
    /// x: int, without a value
    Note,
    Change(E, Two, E), // x += 1
    Delete(Vec<(E, E)>),
    If(E, Vec<Stmt>, Vec<Stmt>),
    /// The last block is that of "else", which comes when no break has ended the loop.
    While(E, Vec<Stmt>, Vec<Stmt>),
    For(E, E, Vec<Stmt>, Vec<Stmt>),
    Try {
        body: Vec<Stmt>,
        rescues: Vec<Rescue>,
        good: Vec<Stmt>,
        last: Vec<Stmt>,
    },
    Global(Vec<Text>),
    Import(Vec<Alias>),
    From(Text, Vec<Alias>),
    Def(Rc<Def>),
}

/// An "except".
#[derive(Debug)]
pub struct Rescue {
    /// The errors that it names, or nothing when it is for all of them.
    pub kinds: Option<Vec<Text>>,
    /// The name that it gives to the mistake.
    pub name: Option<Text>,
    pub body: Vec<Stmt>,
}

#[derive(Clone, Copy)]
pub enum Node<'a> {
    Stmt(&'a Stmt),
    Expr(&'a E),
}

impl Def {
    fn presets(&self) -> impl Iterator<Item = &E> {
        self.params.iter().filter_map(|param| param.preset.as_ref())
    }
}

impl Stmt {
    fn children<'a>(&'a self, add: &mut dyn FnMut(Node<'a>)) {
        let (values, blocks): (Vec<&E>, Vec<&Vec<Stmt>>) = match &self.kind {
            Do::Expr(e) => (vec![e], vec![]),
            Do::Return(value) => (value.iter().collect(), vec![]),
            Do::Assign(targets, value) => (targets.iter().chain([value]).collect(), vec![]),
            Do::Change(target, _, value) => (vec![target, value], vec![]),
            Do::Delete(parts) => (parts.iter().flat_map(|(whole, key)| [whole, key]).collect(), vec![]),
            Do::If(test, body, other) => (vec![test], vec![body, other]),
            Do::While(test, body, other) => (vec![test], vec![body, other]),
            Do::For(target, iter, body, other) => (vec![target, iter], vec![body, other]),
            Do::Try { body, rescues, good, last } => {
                (vec![], [body].into_iter().chain(rescues.iter().map(|one| &one.body)).chain([good, last]).collect())
            }
            Do::Def(def) => match &def.body {
                Body::Block(body) => (def.presets().collect(), vec![body]),
                Body::Value(e) => (def.presets().chain([e]).collect(), vec![]),
            },
            Do::Pass | Do::Break | Do::Continue | Do::Note | Do::Global(_) | Do::Import(_) | Do::From(..) => return,
        };
        values.into_iter().for_each(|e| add(Node::Expr(e)));
        blocks.into_iter().flatten().for_each(|s| add(Node::Stmt(s)));
    }
}

impl Kind {
    pub fn children<'a>(&'a self, add: &mut dyn FnMut(&'a E)) {
        let mut all = |them: &mut dyn Iterator<Item = &'a E>| them.for_each(&mut *add);
        let loops =
            |loops: &'a [Loop]| loops.iter().flat_map(|one| [&one.target, &one.iter].into_iter().chain(&one.ifs));
        match self {
            Kind::Name(..) | Kind::Constant(_) => {}
            Kind::Tuple(them) | Kind::List(them) | Kind::Set(them) | Kind::Joined(them) | Kind::Bool(_, them) => {
                all(&mut them.iter())
            }
            Kind::Dict(entries) => all(&mut entries.iter().flat_map(|(key, value)| [key, value])),
            Kind::Attribute(e, _) | Kind::Starred(e) | Kind::One(_, e) | Kind::Formatted(e, _) => {
                all(&mut [e].into_iter())
            }
            Kind::Subscript(a, b) | Kind::Two(a, _, b) | Kind::Named(a, b) => all(&mut [a, b].into_iter()),
            Kind::Slice(ends) => all(&mut ends.iter().flatten()),
            Kind::Call(what, given, named) => {
                all(&mut [what].into_iter().chain(given).chain(named.iter().map(|(_, value)| value)))
            }
            Kind::Compare(left, others) => all(&mut [left].into_iter().chain(others.iter().map(|(_, other)| other))),
            Kind::If(test, yes, no) => all(&mut [test, yes, no].into_iter()),
            Kind::Lambda(def) => {
                all(&mut def.presets().chain(if let Body::Value(e) = &def.body { Some(e) } else { None }))
            }
            Kind::Each(one, them) | Kind::EachSet(one, them) => all(&mut [one].into_iter().chain(loops(them))),
            Kind::EachDict(key, value, them) => all(&mut [key, value].into_iter().chain(loops(them))),
        }
    }
}

/// Everything in it, level by level.
pub fn walk<'a>(from: impl IntoIterator<Item = Node<'a>>) -> Vec<Node<'a>> {
    let mut next: VecDeque<Node<'a>> = from.into_iter().collect();
    let mut found = Vec::new();
    while let Some(node) = next.pop_front() {
        match node {
            Node::Stmt(s) => s.children(&mut |child| next.push_back(child)),
            Node::Expr(e) => e.kind.children(&mut |child| next.push_back(Node::Expr(child))),
        }
        found.push(node);
    }
    found
}
