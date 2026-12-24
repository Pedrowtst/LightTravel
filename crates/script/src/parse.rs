// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Turns a script into a tree, or says in which line it cannot, and why.
//!
//! What Python has and this language has not is refused here by its name, because "there is no class in this language"
//! helps an AI more than "invalid syntax". Names of types, as in x: int = 1, are read and forgotten.

use std::rc::Rc;

use crate::text::Form;
use crate::token::{T, Token, Wrong, read};
use crate::tree::*;

const DEEPEST: u32 = 450; // expressions inside each other
const WORDS: &[(T, &str)] = &[
    (T::Class, "class def"),
    (T::With, "with"),
    (T::Raise, "raise"),
    (T::Assert, "assert"),
    (T::Nonlocal, "nonlocal"),
    (T::Async, "async"),
    (T::Await, "await"),
    (T::Yield, "yield"),
];

type Got<X> = Result<X, Wrong>;

pub fn parse(text: &str) -> Got<Vec<Stmt>> {
    let (tokens, wrong) = read(text);
    let mut parser = Parser { text, tokens: &tokens, at: 0, deep: 0 };
    let mut all = Vec::new();
    while !parser.is(T::End) {
        if let Err(no) = parser.statement(&mut all) {
            // Of two mistakes, the one that comes first in the text.
            return Err(wrong.filter(|other| no.line == 0 || other.line <= no.line).unwrap_or(no));
        }
    }
    wrong.map_or(Ok(all), Err)
}

struct Parser<'a> {
    text: &'a str,
    tokens: &'a [Token],
    at: usize,
    deep: u32,
}

/// The sign between two values, and how strongly it binds them.
fn two(kind: T) -> Option<(u8, Two)> {
    Some(match kind {
        T::Bar => (1, Two::BitOr),
        T::Caret => (2, Two::BitXor),
        T::Amper => (3, Two::BitAnd),
        T::LeftShift => (4, Two::LShift),
        T::RightShift => (4, Two::RShift),
        T::Plus => (5, Two::Add),
        T::Minus => (5, Two::Sub),
        T::Star => (6, Two::Mult),
        T::Slash => (6, Two::Div),
        T::DoubleSlash => (6, Two::FloorDiv),
        T::Percent => (6, Two::Mod),
        _ => return None,
    })
}

fn change(kind: T) -> Option<Two> {
    Some(match kind {
        T::PlusEqual => Two::Add,
        T::MinusEqual => Two::Sub,
        T::StarEqual => Two::Mult,
        T::SlashEqual => Two::Div,
        T::DoubleSlashEqual => Two::FloorDiv,
        T::PercentEqual => Two::Mod,
        T::DoubleStarEqual => Two::Pow,
        T::AmperEqual => Two::BitAnd,
        T::BarEqual => Two::BitOr,
        T::CaretEqual => Two::BitXor,
        T::LeftShiftEqual => Two::LShift,
        T::RightShiftEqual => Two::RShift,
        _ => return None,
    })
}

/// The names in an expression, such as those of errors.
fn names_in(e: &E) -> Vec<Text> {
    let names = walk([Node::Expr(e)]).into_iter().filter_map(|node| match node {
        Node::Expr(e) => {
            if let Kind::Name(name, _) = &e.kind {
                Some(name.clone())
            } else {
                None
            }
        }
        Node::Stmt(_) => None,
    });
    names.collect()
}

fn no<X>(line: u32, text: impl Into<String>) -> Got<X> {
    Err(Wrong::new(line, text))
}

impl<'a> Parser<'a> {
    fn token(&self) -> &'a Token {
        &self.tokens[self.at.min(self.tokens.len() - 1)]
    }

    fn after(&self, ahead: usize) -> T {
        self.tokens.get(self.at + ahead).map_or(T::End, |token| token.kind)
    }

    fn is(&self, kind: T) -> bool {
        self.token().kind == kind
    }

    fn line(&self) -> u32 {
        self.token().line
    }

    fn take(&mut self, kind: T) -> bool {
        let there = self.is(kind);
        self.at += usize::from(there);
        there
    }

    fn word(&self) -> &'a str {
        let token = self.token();
        &self.text[token.start..token.end]
    }

    // --- what is wrong --------------------------------------------------------------------------------

    /// The best reason there is for a token that does not belong here.
    fn wrong<X>(&self) -> Got<X> {
        let kind = self.token().kind;
        // for = 3, and class = 3
        let name = &self.tokens[self.at.saturating_sub(usize::from(kind == T::Equal))];
        if name.kind.is_word() && (kind == T::Equal || self.after(1) == T::Equal) {
            return self.no_name(&self.text[name.start..name.end]);
        }
        if let Some((_, name)) = WORDS.iter().find(|(word, _)| *word == kind) {
            return no(self.line(), format!("there is no “{name}” in this language"));
        }
        match kind {
            T::Indent => no(self.line(), "unexpected indent"),
            T::Equal => no(self.line(), "invalid syntax. Maybe you meant '==' or ':=' instead of '='?"),
            T::At => no(self.line(), "that sign does not exist here"),
            _ => no(self.line(), "invalid syntax"),
        }
    }

    fn no_name<X>(&self, word: &str) -> Got<X> {
        no(self.line(), format!("“{word}” cannot be a name, because it is a word of Python"))
    }

    fn need(&mut self, kind: T) -> Got<()> {
        if self.take(kind) {
            Ok(())
        } else if self.is(T::Equal) {
            self.wrong()
        } else {
            no(self.line(), format!("expected '{}'", kind.text()))
        }
    }

    /// The bracket at the end of several values.
    fn close(&mut self, kind: T) -> Got<()> {
        if self.take(kind) {
            Ok(())
        } else if self.begins_value() {
            no(self.line(), "invalid syntax. Perhaps you forgot a comma?")
        } else {
            self.wrong()
        }
    }

    fn name(&mut self) -> Got<Text> {
        let word = self.word();
        if self.token().kind.is_word() {
            return self.no_name(word);
        }
        if self.take(T::Name) { Ok(word.into()) } else { self.wrong() }
    }

    fn begins_value(&self) -> bool {
        use T::*;
        let kind = self.token().kind;
        matches!(
            kind,
            Name | Number
                | Text
                | FStart
                | LParen
                | LSquare
                | LBrace
                | Not
                | Lambda
                | Minus
                | Plus
                | Tilde
                | True
                | False
                | None
        )
    }

    // --- building -----------------------------------------------------------------------------------------

    fn expr(&self, line: u32, kind: Kind) -> Got<E> {
        let mut deep = 0;
        kind.children(&mut |inner| deep = deep.max(inner.deep));
        if deep >= DEEPEST {
            no(0, "The script is nested too deeply")
        } else {
            Ok(Rc::new(Expr { line, deep: deep + 1, kind }))
        }
    }

    fn inside<X>(&mut self, read: impl FnOnce(&mut Self) -> Got<X>) -> Got<X> {
        self.deep += 1;
        if self.deep > DEEPEST {
            return no(0, "The script is nested too deeply");
        }
        let got = read(self);
        self.deep -= 1;
        got
    }

    // --- statements ------------------------------------------------------------------------------------------

    /// One statement with a block, or all that stand in one line.
    fn statement(&mut self, all: &mut Vec<Stmt>) -> Got<()> {
        let line = self.line();
        let kind = match self.token().kind {
            T::If => self.if_()?,
            T::While => {
                self.at += 1;
                let (test, body) = (self.named()?, self.block("'while' statement", line)?);
                Do::While(test, body, self.else_()?)
            }
            T::For => {
                self.at += 1;
                let target = self.targets()?;
                self.need(T::In)?;
                let (iter, body) = (self.values()?, self.block("'for' statement", line)?);
                Do::For(target, iter, body, self.else_()?)
            }
            T::Try => self.try_()?,
            T::Def => {
                self.at += 1;
                let name = self.name()?;
                self.need(T::LParen)?;
                let params = self.params(T::RParen)?;
                self.close(T::RParen)?;
                if self.take(T::Arrow) {
                    self.expression()?;
                }
                let body = Body::Block(self.block("function definition", line)?);
                Do::Def(Rc::new(Def { name, params, body }))
            }
            T::At => return no(line, "there are no decorators in this language"),
            _ => return self.simple_ones(all),
        };
        all.push(Stmt { line, kind });
        Ok(())
    }

    fn simple_ones(&mut self, all: &mut Vec<Stmt>) -> Got<()> {
        loop {
            let line = self.line();
            all.push(Stmt { line, kind: self.simple()? });
            let more = self.take(T::Semicolon);
            if self.take(T::Newline) {
                return Ok(());
            }
            if !more {
                return self.wrong();
            }
        }
    }

    fn block(&mut self, after: &str, line: u32) -> Got<Vec<Stmt>> {
        self.need(T::Colon)?;
        self.inside(|p| {
            let mut all = Vec::new();
            if !p.take(T::Newline) {
                p.simple_ones(&mut all)?;
                return Ok(all);
            }
            if !p.take(T::Indent) {
                return no(p.line(), format!("expected an indented block after {after} on line {line}"));
            }
            while !p.take(T::Dedent) {
                p.statement(&mut all)?;
            }
            Ok(all)
        })
    }

    fn else_(&mut self) -> Got<Vec<Stmt>> {
        let line = self.line();
        if self.take(T::Else) { self.block("'else' statement", line) } else { Ok(Vec::new()) }
    }

    fn if_(&mut self) -> Got<Do> {
        let mut parts = Vec::new();
        while parts.is_empty() || self.is(T::Elif) {
            if parts.len() as u32 > DEEPEST / 2 {
                return no(0, "The script is nested too deeply"); // each of them is inside the one before it
            }
            let (line, word) = (self.line(), self.word());
            self.at += 1;
            let test = self.named()?;
            parts.push((line, test, self.block(&format!("'{word}' statement"), line)?));
        }
        let mut other = self.else_()?;
        while parts.len() > 1 {
            let Some((line, test, body)) = parts.pop() else { break };
            other = vec![Stmt { line, kind: Do::If(test, body, other) }];
        }
        let (_, test, body) = parts.remove(0);
        Ok(Do::If(test, body, other))
    }

    fn try_(&mut self) -> Got<Do> {
        let line = self.line();
        self.at += 1;
        let (body, mut rescues) = (self.block("'try' statement", line)?, Vec::new());
        while self.is(T::Except) {
            let (line, mut kinds, mut name) = (self.line(), None, None);
            self.at += 1;
            if self.is(T::Star) {
                return no(line, "there is no “try star” in this language");
            }
            if !self.is(T::Colon) {
                kinds = Some(names_in(&self.values()?));
                if self.take(T::As) {
                    name = Some(self.name()?);
                }
            }
            rescues.push(Rescue { kinds, name, body: self.block("'except' statement", line)? });
        }
        let good = if rescues.is_empty() { Vec::new() } else { self.else_()? };
        let line = self.line();
        let last = if self.take(T::Finally) { self.block("'finally' statement", line)? } else { Vec::new() };
        if rescues.is_empty() && last.is_empty() {
            return no(self.line(), "expected 'except' or 'finally' block");
        }
        Ok(Do::Try { body, rescues, good, last })
    }

    fn simple(&mut self) -> Got<Do> {
        let (start, line) = (self.at, self.line());
        self.at += 1;
        match self.tokens[start].kind {
            T::Pass => Ok(Do::Pass),
            T::Break => Ok(Do::Break),
            T::Continue => Ok(Do::Continue),
            T::Return => {
                let bare = matches!(self.token().kind, T::Newline | T::Semicolon);
                Ok(Do::Return(if bare { None } else { Some(self.values()?) }))
            }
            T::Global => {
                let mut names = vec![self.name()?];
                while self.take(T::Comma) {
                    names.push(self.name()?);
                }
                Ok(Do::Global(names))
            }
            T::Del => {
                let mut parts = Vec::new();
                loop {
                    match &self.primary()?.kind {
                        Kind::Subscript(whole, key) => parts.push((whole.clone(), key.clone())),
                        _ => return no(line, "del works only on a part of a list or a dict here"),
                    }
                    if !self.take(T::Comma) {
                        return Ok(Do::Delete(parts));
                    }
                }
            }
            T::Import => Ok(Do::Import(self.aliases(true)?)),
            T::From => {
                while self.take(T::Dot) || self.take(T::Ellipsis) {}
                let module = if self.is(T::Import) && self.at > start + 1 { "".into() } else { self.dotted()? };
                self.need(T::Import)?;
                let many = self.take(T::LParen);
                let names = if self.take(T::Star) { vec![("*".into(), "*".into())] } else { self.aliases(false)? };
                if many {
                    self.close(T::RParen)?;
                }
                Ok(Do::From(module, names))
            }
            T::Name if &self.text[self.tokens[start].start..self.tokens[start].end] == "match" && self.is(T::Name) => {
                no(line, "there is no “match” in this language")
            }
            _ => {
                self.at = start;
                self.assign()
            }
        }
    }

    fn dotted(&mut self) -> Got<Text> {
        let mut name = self.name()?.to_string();
        while self.take(T::Dot) {
            name = format!("{name}.{}", self.name()?);
        }
        Ok(name.into())
    }

    fn aliases(&mut self, dotted: bool) -> Got<Vec<Alias>> {
        let mut all = Vec::new();
        loop {
            let name = if dotted { self.dotted()? } else { self.name()? };
            let own = if self.take(T::As) { self.name()? } else { name.clone() };
            all.push((name, own));
            if !self.take(T::Comma) || self.is(T::RParen) {
                return Ok(all);
            }
        }
    }

    /// Everything that begins with a value: a call, x = 1, x += 1 or x: int = 1.
    fn assign(&mut self) -> Got<Do> {
        let mut value = self.values()?;
        if let Some(how) = change(self.token().kind) {
            let target = self.goal(&value)?;
            self.at += 1;
            return Ok(Do::Change(target, how, self.values()?));
        }
        if self.is(T::Colon) && matches!(value.kind, Kind::Name(..) | Kind::Subscript(..)) {
            self.at += 1;
            self.expression()?;
            if !self.is(T::Equal) {
                return Ok(Do::Note);
            }
        }
        if !self.is(T::Equal) {
            return Ok(Do::Expr(value));
        }
        let mut targets = Vec::new();
        while self.take(T::Equal) {
            targets.push(self.goal(&value)?);
            value = self.values()?;
        }
        Ok(Do::Assign(targets, value))
    }

    /// The same, as something that gets a value.
    fn goal(&self, target: &E) -> Got<E> {
        let line = target.line;
        let all = |them: &[E]| {
            if them.iter().filter(|e| matches!(e.kind, Kind::Starred(_))).count() > 1 {
                return no(line, "only one name can have a star here");
            }
            let one = |e: &E| match &e.kind {
                Kind::Starred(inner) => self.expr(e.line, Kind::Starred(self.goal(inner)?)),
                _ => self.goal(e),
            };
            them.iter().map(one).collect::<Got<Vec<E>>>()
        };
        match &target.kind {
            Kind::Name(name, _) => self.expr(line, Kind::Name(name.clone(), true)),
            Kind::Subscript(..) => Ok(target.clone()),
            Kind::Tuple(them) | Kind::List(them) => self.expr(line, Kind::Tuple(all(them)?)),
            Kind::Attribute(..) | Kind::Starred(_) => no(line, "a value cannot be put there"),
            _ => no(line, "a value cannot be put there. Maybe you meant '==' instead of '='?"),
        }
    }

    /// Where the values of a loop go, up to the "in".
    fn targets(&mut self) -> Got<E> {
        let (line, mut them, mut many) = (self.line(), Vec::new(), false);
        loop {
            let (line, star) = (self.line(), self.take(T::Star));
            let one = self.primary()?;
            them.push(if star { self.expr(line, Kind::Starred(one))? } else { one });
            if !self.take(T::Comma) {
                break;
            }
            many = true;
            if self.is(T::In) {
                break;
            }
        }
        let target = if many { self.expr(line, Kind::Tuple(them))? } else { them.remove(0) };
        self.goal(&target)
    }

    // --- parameters and arguments --------------------------------------------------------------------------------

    fn params(&mut self, end: T) -> Got<Vec<Param>> {
        let (mut all, mut named): (Vec<Param>, bool) = (Vec::new(), false);
        while !self.is(end) {
            if self.is(T::DoubleStar) || self.is(T::Slash) || self.is(T::Star) && (named || self.after(1) != T::Comma) {
                return no(self.line(), "a function cannot take * or ** here");
            }
            if self.take(T::Star) {
                named = true; // from here on they can only be given by their names, which is not checked
            } else {
                let name = self.name()?;
                if end == T::RParen && self.take(T::Colon) {
                    self.expression()?;
                }
                let preset = if self.take(T::Equal) { Some(self.expression()?) } else { None };
                if preset.is_none() && !named && all.last().is_some_and(|before| before.preset.is_some()) {
                    return no(self.line(), "parameter without a default follows parameter with a default");
                }
                all.push(Param { name, preset });
            }
            if !self.take(T::Comma) {
                break;
            }
        }
        Ok(all)
    }

    /// After the bracket, and with the one that closes.
    #[allow(clippy::type_complexity)]
    fn arguments(&mut self) -> Got<(Vec<E>, Vec<(Text, E)>)> {
        let (mut given, mut named) = (Vec::new(), Vec::new());
        while !self.is(T::RParen) {
            let line = self.line();
            if self.is(T::DoubleStar) {
                return no(line, "** is not possible here");
            }
            if self.is(T::Name) && self.after(1) == T::Equal {
                let name = self.name()?;
                self.at += 1;
                named.push((name, self.expression()?));
            } else if self.take(T::Star) {
                let value = self.expression()?;
                given.push(self.expr(line, Kind::Starred(value))?);
            } else {
                if !named.is_empty() {
                    return no(line, "positional argument follows keyword argument");
                }
                let value = self.named()?;
                if !self.is(T::For) {
                    given.push(value);
                } else {
                    let loops = self.loops()?;
                    given.push(self.expr(line, Kind::Each(value, loops))?);
                    if given.len() > 1 || !self.is(T::RParen) {
                        return no(line, "Generator expression must be parenthesized");
                    }
                }
            }
            if !self.take(T::Comma) {
                break;
            }
        }
        self.close(T::RParen)?;
        Ok((given, named))
    }

    // --- expressions -------------------------------------------------------------------------------------------------

    /// One value, or several with commas between them, which are a tuple.
    fn values(&mut self) -> Got<E> {
        let (line, first) = (self.line(), self.starred(Self::expression)?);
        if !self.is(T::Comma) {
            return if let Kind::Starred(_) = first.kind {
                no(line, "there is no “starred” in this language")
            } else {
                Ok(first)
            };
        }
        let mut them = vec![first];
        while self.take(T::Comma) && (self.begins_value() || self.is(T::Star)) {
            them.push(self.starred(Self::expression)?);
        }
        self.expr(line, Kind::Tuple(them))
    }

    fn starred(&mut self, other: fn(&mut Self) -> Got<E>) -> Got<E> {
        let line = self.line();
        if !self.take(T::Star) {
            return other(self);
        }
        let value = self.two(1)?;
        self.expr(line, Kind::Starred(value))
    }

    fn named(&mut self) -> Got<E> {
        if !self.is(T::Name) || self.after(1) != T::Walrus {
            return self.expression();
        }
        let line = self.line();
        let name = self.name()?;
        let target = self.expr(line, Kind::Name(name, true))?;
        self.at += 1;
        let value = self.expression()?;
        self.expr(line, Kind::Named(target, value))
    }

    fn expression(&mut self) -> Got<E> {
        self.inside(|p| {
            let line = p.line();
            if p.take(T::Lambda) {
                let params = p.params(T::Colon)?;
                p.need(T::Colon)?;
                let body = Body::Value(p.expression()?);
                return p.expr(line, Kind::Lambda(Rc::new(Def { name: "lambda".into(), params, body })));
            }
            let yes = p.or()?;
            if !p.take(T::If) {
                return Ok(yes);
            }
            let test = p.or()?;
            if !p.take(T::Else) {
                return no(p.line(), "expected 'else' after 'if' expression");
            }
            let other = p.expression()?;
            p.expr(line, Kind::If(test, yes, other))
        })
    }

    fn or(&mut self) -> Got<E> {
        self.chain(T::Or, |p| p.chain(T::And, Self::not))
    }

    fn chain(&mut self, word: T, part: fn(&mut Self) -> Got<E>) -> Got<E> {
        let (line, first) = (self.line(), part(self)?);
        if !self.is(word) {
            return Ok(first);
        }
        let mut them = vec![first];
        while self.take(word) {
            them.push(part(self)?);
        }
        self.expr(line, Kind::Bool(word == T::Or, them))
    }

    fn not(&mut self) -> Got<E> {
        let line = self.line();
        if self.take(T::Not) {
            let value = self.inside(Self::not)?;
            return self.expr(line, Kind::One(One::Not, value));
        }
        let (left, mut others) = (self.two(1)?, Vec::new());
        while let Some(sign) = self.compare_sign() {
            others.push((sign, self.two(1)?));
        }
        if others.is_empty() { Ok(left) } else { self.expr(line, Kind::Compare(left, others)) }
    }

    fn compare_sign(&mut self) -> Option<Compare> {
        let (sign, long) = match (self.token().kind, self.after(1)) {
            (T::EqEqual, _) => (Compare::Eq, 1),
            (T::NotEqual, _) => (Compare::NotEq, 1),
            (T::Less, _) => (Compare::Lt, 1),
            (T::LessEqual, _) => (Compare::LtE, 1),
            (T::Greater, _) => (Compare::Gt, 1),
            (T::GreaterEqual, _) => (Compare::GtE, 1),
            (T::In, _) => (Compare::In, 1),
            (T::Not, T::In) => (Compare::NotIn, 2),
            (T::Is, T::Not) => (Compare::IsNot, 2),
            (T::Is, _) => (Compare::Is, 1),
            _ => return None,
        };
        self.at += long;
        Some(sign)
    }

    /// Two values with a sign between them that binds at least so strongly.
    fn two(&mut self, least: u8) -> Got<E> {
        let (line, mut left) = (self.line(), self.factor()?);
        while let Some((strong, sign)) = two(self.token().kind).filter(|(strong, _)| *strong >= least) {
            self.at += 1;
            let right = self.two(strong + 1)?;
            left = self.expr(line, Kind::Two(left, sign, right))?;
        }
        Ok(left)
    }

    fn factor(&mut self) -> Got<E> {
        let line = self.line();
        let sign = match self.token().kind {
            T::Minus => One::Minus,
            T::Plus => One::Plus,
            T::Tilde => One::Invert,
            _ => {
                let base = self.primary()?;
                if !self.take(T::DoubleStar) {
                    return Ok(base);
                }
                let power = self.inside(Self::factor)?;
                return self.expr(line, Kind::Two(base, Two::Pow, power));
            }
        };
        self.at += 1;
        let value = self.inside(Self::factor)?;
        self.expr(line, Kind::One(sign, value))
    }

    fn primary(&mut self) -> Got<E> {
        let (line, mut value) = (self.line(), self.atom()?);
        loop {
            let kind = match self.token().kind {
                T::Dot => {
                    self.at += 1;
                    Kind::Attribute(value, self.name()?)
                }
                T::LParen => {
                    self.at += 1;
                    let (given, named) = self.arguments()?;
                    Kind::Call(value, given, named)
                }
                T::LSquare => {
                    self.at += 1;
                    let mut key = self.slice()?;
                    if self.is(T::Comma) {
                        let mut keys = vec![key];
                        while self.take(T::Comma) && !self.is(T::RSquare) {
                            keys.push(self.slice()?);
                        }
                        key = self.expr(line, Kind::Tuple(keys))?;
                    }
                    self.close(T::RSquare)?;
                    Kind::Subscript(value, key)
                }
                _ => return Ok(value),
            };
            value = self.expr(line, kind)?;
        }
    }

    fn slice(&mut self) -> Got<E> {
        let (line, mut ends) = (self.line(), [None, None, None]);
        if !self.is(T::Colon) {
            let value = self.named()?;
            if !self.is(T::Colon) {
                return Ok(value);
            }
            ends[0] = Some(value);
        }
        for end in &mut ends[1..] {
            if self.take(T::Colon) && !matches!(self.token().kind, T::Colon | T::Comma | T::RSquare) {
                *end = Some(self.expression()?);
            }
        }
        self.expr(line, Kind::Slice(ends))
    }

    fn atom(&mut self) -> Got<E> {
        let (kind, line, word) = (self.token().kind, self.line(), self.word());
        self.at += 1;
        let value = match kind {
            T::Name => return self.expr(line, Kind::Name(word.into(), false)),
            T::True => Const::Bool(true),
            T::False => Const::Bool(false),
            T::None => Const::None,
            T::Number => number(word).map_err(|text| Wrong::new(line, text))?,
            T::Ellipsis => return no(line, "that kind of value does not exist here"),
            T::LParen => return self.inside(|p| p.brackets(line)),
            T::LSquare => return self.inside(|p| p.list(line)),
            T::LBrace => return self.inside(|p| p.braces(line)),
            _ => {
                self.at -= 1;
                return if matches!(kind, T::Text | T::FStart) { self.strings() } else { self.wrong() };
            }
        };
        self.expr(line, Kind::Constant(value))
    }

    /// A tuple, or only brackets around something.
    fn brackets(&mut self, line: u32) -> Got<E> {
        if self.take(T::RParen) {
            return self.expr(line, Kind::Tuple(Vec::new()));
        }
        let first = self.starred(Self::named)?;
        if self.is(T::For) {
            return self.each(first, T::RParen, line);
        }
        if self.is(T::Comma) {
            let them = self.rest(first, T::RParen)?;
            return self.expr(line, Kind::Tuple(them));
        }
        self.close(T::RParen)?;
        if let Kind::Starred(_) = first.kind { no(line, "cannot use starred expression here") } else { Ok(first) }
    }

    fn list(&mut self, line: u32) -> Got<E> {
        if self.take(T::RSquare) {
            return self.expr(line, Kind::List(Vec::new()));
        }
        let first = self.starred(Self::named)?;
        if self.is(T::For) {
            return self.each(first, T::RSquare, line);
        }
        let them = self.rest(first, T::RSquare)?;
        self.expr(line, Kind::List(them))
    }

    /// The loops after a value, up to the bracket.
    fn each(&mut self, one: E, end: T, line: u32) -> Got<E> {
        if let Kind::Starred(_) = one.kind {
            return no(line, "iterable unpacking cannot be used in comprehension");
        }
        let loops = self.loops()?;
        self.close(end)?;
        self.expr(line, if end == T::RBrace { Kind::EachSet(one, loops) } else { Kind::Each(one, loops) })
    }

    /// The others after the first one, and what closes them.
    fn rest(&mut self, first: E, end: T) -> Got<Vec<E>> {
        let mut them = vec![first];
        while self.take(T::Comma) && !self.is(end) {
            them.push(self.starred(Self::named)?);
        }
        self.close(end)?;
        Ok(them)
    }

    fn braces(&mut self, line: u32) -> Got<E> {
        let mut entries = Vec::new();
        while !self.is(T::RBrace) {
            if self.is(T::DoubleStar) {
                return no(line, "** is not possible here");
            }
            let key = self.starred(Self::named)?;
            if entries.is_empty() && !self.is(T::Colon) {
                if self.is(T::For) {
                    return self.each(key, T::RBrace, line);
                }
                let them = self.rest(key, T::RBrace)?;
                return self.expr(line, Kind::Set(them));
            }
            if matches!(key.kind, Kind::Starred(_)) {
                return self.wrong();
            }
            if !self.take(T::Colon) {
                return no(self.line(), "':' expected after dictionary key");
            }
            let value = self.expression()?;
            if entries.is_empty() && self.is(T::For) {
                let loops = self.loops()?;
                self.close(T::RBrace)?;
                return self.expr(line, Kind::EachDict(key, value, loops));
            }
            entries.push((key, value));
            if !self.take(T::Comma) {
                break;
            }
        }
        self.close(T::RBrace)?;
        self.expr(line, Kind::Dict(entries))
    }

    fn loops(&mut self) -> Got<Vec<Loop>> {
        let mut loops = Vec::new();
        while self.take(T::For) {
            let target = self.targets()?;
            self.need(T::In)?;
            let (iter, mut ifs) = (self.or()?, Vec::new());
            while self.take(T::If) {
                ifs.push(self.or()?);
            }
            loops.push(Loop { target, iter, ifs });
        }
        Ok(loops)
    }

    // --- texts ------------------------------------------------------------------------------------------------------------

    /// One or several strings next to each other.
    fn strings(&mut self) -> Got<E> {
        let (line, mut them, mut text, mut formatted) = (self.line(), Vec::new(), String::new(), false);
        loop {
            let (word, line) = (self.word(), self.line());
            let (letters, quoted) = word.split_at(word.find(['"', '\'']).unwrap_or(0));
            let raw = letters.contains(['r', 'R']);
            if self.take(T::Text) {
                let size = if quoted.len() > 5 && quoted.starts_with(&quoted[..1].repeat(3)) { 3 } else { 1 };
                text += &unescape(&quoted[size..quoted.len() - size], raw).map_err(|no| Wrong::new(line, no))?;
            } else if self.take(T::FStart) {
                formatted = true;
                while !self.take(T::FEnd) {
                    let (word, line) = (self.word(), self.line());
                    if self.take(T::FMiddle) {
                        text += &unescape(word, raw).map_err(|no| Wrong::new(line, no))?;
                        continue;
                    }
                    let value = self.placeholder(&mut text)?;
                    if !text.is_empty() {
                        them.push(self.expr(line, Kind::Constant(Const::Text(std::mem::take(&mut text).into())))?);
                    }
                    them.push(value);
                }
            } else {
                break;
            }
        }
        if !formatted || !text.is_empty() {
            them.push(self.expr(line, Kind::Constant(Const::Text(text.into())))?);
        }
        if formatted { self.expr(line, Kind::Joined(them)) } else { Ok(them.remove(0)) }
    }

    /// {value}, {value=} or {value:.2f} in an f-string. The text before it gets what "=" adds.
    fn placeholder(&mut self, text: &mut String) -> Got<E> {
        let (line, from) = (self.line(), self.token().end);
        self.need(T::LBrace)?;
        if self.is(T::RBrace) {
            return no(line, "f-string: valid expression required before '}'");
        }
        let value = self.inside(Self::values)?;
        if self.take(T::Equal) {
            *text += &self.text[from..self.token().start];
        }
        if self.take(T::Exclamation) && !(matches!(self.word(), "s" | "r" | "a") && self.take(T::Name)) {
            return no(line, "f-string: invalid conversion character");
        }
        let (mut form, mut inner) = (String::new(), 0);
        if self.take(T::Colon) {
            while self.is(T::FMiddle) || self.is(T::LBrace) {
                if self.is(T::LBrace) {
                    self.placeholder(&mut String::new())?;
                    inner += 1; // which does nothing when it is alone, and otherwise is not possible
                } else {
                    form += self.word();
                    self.at += 1;
                }
            }
        }
        let form = Form::read(&form).filter(|_| inner == 0 || inner == 1 && form.is_empty());
        let Some(form) = form else { return no(line, "a number cannot be written that way here") };
        if !self.take(T::RBrace) {
            return no(line, "f-string: expecting '}'");
        }
        self.expr(line, Kind::Formatted(value, form))
    }
}

pub const LARGEST: i64 = 1_000_000_000_000_000_000;

fn number(word: &str) -> Result<Const, &'static str> {
    let plain = word.replace('_', "").to_ascii_lowercase();
    if plain.ends_with('j') && !plain.starts_with("0x") {
        return Err("that kind of value does not exist here");
    }
    let bad = || Err("invalid decimal literal");
    if word.ends_with('_') || word.contains("__") {
        return bad();
    }
    let (digits, base) = match plain.get(..2) {
        Some("0x") => (&plain[2..], 16),
        Some("0o") => (&plain[2..], 8),
        Some("0b") => (&plain[2..], 2),
        _ if plain.contains(['.', 'e']) => {
            return plain.parse().map_or_else(|_| bad(), |number| Ok(Const::Float(number)));
        }
        _ => (&plain[..], 10),
    };
    if digits.is_empty() || !digits.chars().all(|c| c.is_digit(base)) {
        return bad();
    }
    if base == 10 && digits.len() > 1 && digits.starts_with('0') && digits.contains(|c| c != '0') {
        return Err("leading zeros in decimal integer literals are not permitted");
    }
    match i64::from_str_radix(digits, base) {
        Ok(number) if number <= LARGEST => Ok(Const::Int(number)),
        _ => Err("that number is too large"),
    }
}

/// What a string says, without its backslashes.
fn unescape(inner: &str, raw: bool) -> Result<String, String> {
    if raw || !inner.contains('\\') {
        return Ok(inner.into());
    }
    let (mut out, mut rest) = (String::with_capacity(inner.len()), inner);
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let c = after.chars().next().unwrap_or('\\');
        let mut long = c.len_utf8().min(after.len());
        let mut code = |from: usize, most: usize, base: u32| {
            let digits: String = after[from..].chars().take(most).take_while(|c| c.is_digit(base)).collect();
            long = from + digits.len();
            // Half of a sign such as an emoji is no letter.
            let letter = u32::from_str_radix(&digits, base)
                .ok()
                .map(|code| char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER));
            letter
                .filter(|_| base == 8 || digits.len() == most)
                .ok_or(format!("\\{c} has to be followed by {most} digits from 0 to f"))
        };
        match c {
            '\n' => {}
            '\\' | '\'' | '"' => out.push(c),
            'a' => out.push('\u{7}'),
            'b' => out.push('\u{8}'),
            'f' => out.push('\u{c}'),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            'v' => out.push('\u{b}'),
            '0'..='7' => out.push(code(0, 3, 8)?),
            'x' => out.push(code(1, 2, 16)?),
            'u' => out.push(code(1, 4, 16)?),
            'U' => out.push(code(1, 8, 16)?),
            'N' => {
                return Err(
                    "a sign cannot be given by its name here. Write it as it is, or as \\u and four digits".into()
                );
            }
            _ => {
                out.push('\\'); // which means nothing here, so it stays
                out.push_str(&after[..long]);
            }
        }
        rest = &after[long..];
    }
    out.push_str(rest);
    Ok(out)
}
