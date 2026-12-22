// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! A script as a tree, in the parts and the order of Python's own ast.

use std::collections::VecDeque;
use std::rc::Rc;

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
    True,
    False,
    Int(i64),
    /// Too large for a script, and only there to be refused.
    TooLarge,
    Float(f64),
    Text(Text),
    /// Bytes, imaginary numbers and "...", which a script does not have.
    Other,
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
    MatMult,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum For {
    Load,
    Store,
    Del,
}

#[derive(Debug)]
pub enum Kind {
    Name(Text, For),
    Constant(Const),
    Tuple(Vec<E>),
    List(Vec<E>),
    Set(Vec<E>),
    Dict(Vec<Option<E>>, Vec<E>),
    Attribute(E, Text),
    Subscript(E, E),
    Slice([Option<E>; 3]),
    Starred(E),
    Call(E, Vec<E>, Vec<(Option<Text>, E)>),
    Two(E, Two, E),
    One(One, E),
    /// True for "or".
    Bool(bool, Vec<E>),
    Compare(E, Vec<Compare>, Vec<E>),
    If(E, E, E), // the test, the one, the other
    Lambda(Rc<Params>, E),
    Named(E, E),
    ListComp(E, Vec<Loop>),
    SetComp(E, Vec<Loop>),
    Generator(E, Vec<Loop>),
    DictComp(E, E, Vec<Loop>),
    Joined(Vec<E>),
    Formatted(E, Option<E>),
    /// What a script does not have, by its name.
    Other(&'static str, Vec<E>),
}

#[derive(Debug)]
pub struct Loop {
    pub target: E,
    pub iter: E,
    pub ifs: Vec<E>,
}

#[derive(Debug, Default)]
pub struct Params {
    pub first: Vec<Param>, // before a "/"
    pub args: Vec<Param>,
    pub star: Option<Param>,
    pub named: Vec<Param>, // after a "*"
    pub named_defaults: Vec<Option<E>>,
    pub stars: Option<Param>,
    pub defaults: Vec<E>,
}

#[derive(Debug)]
pub struct Param {
    pub name: Text,
    pub note: Option<E>,
}

#[derive(Debug)]
pub struct Alias {
    pub name: Text,
    pub other: Option<Text>,
}

#[derive(Debug)]
pub struct Handler {
    pub kind: Option<E>,
    pub name: Option<Text>,
    pub body: Vec<Stmt>,
}

#[derive(Debug)]
pub struct Def {
    pub name: Text,
    pub params: Params,
    pub body: Vec<Stmt>,
    pub decorators: Vec<E>,
    pub returns: Option<E>,
}

#[derive(Debug)]
pub struct Stmt {
    pub line: u32,
    pub kind: Do,
}

#[derive(Debug)]
pub enum Do {
    Expr(E),
    Pass,
    Break,
    Continue,
    Return(Option<E>),
    Assign(Vec<E>, E),
    Note(E, E, Option<E>), // x: int = 1
    Change(E, Two, E),     // x += 1
    Delete(Vec<E>),
    If(E, Vec<Stmt>, Vec<Stmt>),
    While(E, Vec<Stmt>, Vec<Stmt>),
    For(E, E, Vec<Stmt>, Vec<Stmt>),
    Try { body: Vec<Stmt>, handlers: Vec<Handler>, good: Vec<Stmt>, last: Vec<Stmt> },
    Global(Vec<Text>),
    Import(Vec<Alias>),
    From(Option<Text>, Vec<Alias>),
    Def(Rc<Def>),
    Other(&'static str, Vec<E>, Vec<Stmt>),
}

/// Whatever a tree consists of.
#[derive(Clone, Copy)]
pub enum Node<'a> {
    Stmt(&'a Stmt),
    Expr(&'a E),
    Params(&'a Params),
    Param(&'a Param),
    Keyword(&'a E),
    Loop(&'a Loop),
    Handler(&'a Handler),
    Alias(&'a Alias),
}

impl<'a> Node<'a> {
    pub fn children(self, add: &mut impl FnMut(Node<'a>)) {
        match self {
            Node::Stmt(s) => s.kind.children(add),
            Node::Expr(e) => e.kind.children(add),
            Node::Params(p) => {
                p.first.iter().chain(&p.args).chain(&p.star).chain(&p.named).for_each(|p| add(Node::Param(p)));
                p.named_defaults.iter().flatten().for_each(|e| add(Node::Expr(e)));
                p.stars.iter().for_each(|p| add(Node::Param(p)));
                p.defaults.iter().for_each(|e| add(Node::Expr(e)));
            }
            Node::Param(p) => p.note.iter().for_each(|e| add(Node::Expr(e))),
            Node::Keyword(value) => add(Node::Expr(value)),
            Node::Loop(l) => {
                add(Node::Expr(&l.target));
                add(Node::Expr(&l.iter));
                l.ifs.iter().for_each(|e| add(Node::Expr(e)));
            }
            Node::Handler(h) => {
                h.kind.iter().for_each(|e| add(Node::Expr(e)));
                h.body.iter().for_each(|s| add(Node::Stmt(s)));
            }
            Node::Alias(_) => {}
        }
    }
}

impl Do {
    fn children<'a>(&'a self, add: &mut impl FnMut(Node<'a>)) {
        match self {
            Do::Expr(e) => add(Node::Expr(e)),
            Do::Pass | Do::Break | Do::Continue | Do::Global(_) => {}
            Do::Return(value) => value.iter().for_each(|e| add(Node::Expr(e))),
            Do::Assign(targets, value) => targets.iter().chain([value]).for_each(|e| add(Node::Expr(e))),
            Do::Note(target, note, value) => [target, note].into_iter().chain(value).for_each(|e| add(Node::Expr(e))),
            Do::Change(target, _, value) => [target, value].into_iter().for_each(|e| add(Node::Expr(e))),
            Do::Delete(targets) => targets.iter().for_each(|e| add(Node::Expr(e))),
            Do::If(test, body, other) | Do::While(test, body, other) => {
                add(Node::Expr(test));
                body.iter().chain(other).for_each(|s| add(Node::Stmt(s)));
            }
            Do::For(target, iter, body, other) => {
                [target, iter].into_iter().for_each(|e| add(Node::Expr(e)));
                body.iter().chain(other).for_each(|s| add(Node::Stmt(s)));
            }
            Do::Try { body, handlers, good, last } => {
                body.iter().for_each(|s| add(Node::Stmt(s)));
                handlers.iter().for_each(|h| add(Node::Handler(h)));
                good.iter().chain(last).for_each(|s| add(Node::Stmt(s)));
            }
            Do::Import(names) | Do::From(_, names) => names.iter().for_each(|a| add(Node::Alias(a))),
            Do::Def(def) => {
                add(Node::Params(&def.params));
                def.body.iter().for_each(|s| add(Node::Stmt(s)));
                def.decorators.iter().chain(&def.returns).for_each(|e| add(Node::Expr(e)));
            }
            Do::Other(_, values, body) => {
                values.iter().for_each(|e| add(Node::Expr(e)));
                body.iter().for_each(|s| add(Node::Stmt(s)));
            }
        }
    }
}

impl Kind {
    pub fn children<'a>(&'a self, add: &mut impl FnMut(Node<'a>)) {
        let mut all = |them: &mut dyn Iterator<Item = &'a E>| them.for_each(|e| add(Node::Expr(e)));
        match self {
            Kind::Name(..) | Kind::Constant(_) => {}
            Kind::Tuple(them) | Kind::List(them) | Kind::Set(them) | Kind::Joined(them) => all(&mut them.iter()),
            Kind::Bool(_, them) | Kind::Other(_, them) => all(&mut them.iter()),
            Kind::Dict(keys, values) => all(&mut keys.iter().flatten().chain(values)),
            Kind::Attribute(e, _) | Kind::Starred(e) | Kind::One(_, e) => all(&mut [e].into_iter()),
            Kind::Subscript(a, b) | Kind::Two(a, _, b) | Kind::Named(a, b) => all(&mut [a, b].into_iter()),
            Kind::Slice(ends) => all(&mut ends.iter().flatten()),
            Kind::Call(what, given, named) => {
                all(&mut [what].into_iter().chain(given));
                named.iter().for_each(|(_, value)| add(Node::Keyword(value)));
            }
            Kind::Compare(left, _, others) => all(&mut [left].into_iter().chain(others)),
            Kind::If(test, yes, no) => all(&mut [test, yes, no].into_iter()),
            Kind::Lambda(params, body) => {
                add(Node::Params(params));
                add(Node::Expr(body));
            }
            Kind::ListComp(e, loops) | Kind::SetComp(e, loops) | Kind::Generator(e, loops) => {
                add(Node::Expr(e));
                loops.iter().for_each(|l| add(Node::Loop(l)));
            }
            Kind::DictComp(key, value, loops) => {
                [key, value].into_iter().for_each(|e| add(Node::Expr(e)));
                loops.iter().for_each(|l| add(Node::Loop(l)));
            }
            Kind::Formatted(value, form) => all(&mut [value].into_iter().chain(form)),
        }
    }
}

/// Everything in it, level by level, like ast.walk. The order of a script's texts comes from that.
pub fn walk<'a>(from: impl IntoIterator<Item = Node<'a>>) -> Vec<Node<'a>> {
    let mut next: VecDeque<Node<'a>> = from.into_iter().collect();
    let mut found = Vec::new();
    while let Some(node) = next.pop_front() {
        node.children(&mut |child| next.push_back(child));
        found.push(node);
    }
    found
}
