// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Turns a script into a tree. It knows all of Python's syntax, because "there is no class in this language" helps
//! an AI more than "invalid syntax". It only says that something is wrong. What it is, explain.rs finds out.

use std::rc::Rc;

use crate::token::{T, Token};
use crate::tree::*;

const DEEPEST: u32 = 450; // expressions inside each other. Python gives up at about 470

#[derive(Debug)]
pub enum No {
    Syntax,
    TooDeep,
}

type Got<X> = Result<X, No>;

/// The tokens have to end with End.
pub fn parse(text: &str, tokens: &[Token]) -> Got<Vec<Stmt>> {
    let mut parser = Parser { text, tokens, at: 0, deep: 0 };
    let mut all = Vec::new();
    while !parser.is(T::End) {
        parser.statement(&mut all)?;
    }
    Ok(all)
}

struct Parser<'a> {
    text: &'a str,
    tokens: &'a [Token],
    at: usize,
    deep: u32,
}

/// How strongly a sign binds the values beside it.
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
        T::At => (6, Two::MatMult),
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
        T::AtEqual => Two::MatMult,
        _ => return None,
    })
}

impl<'a> Parser<'a> {
    fn token(&self) -> &'a Token {
        &self.tokens[self.at.min(self.tokens.len() - 1)]
    }

    fn after(&self, ahead: usize) -> T {
        self.tokens.get(self.at + ahead).map_or(T::End, |t| t.kind)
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

    fn need(&mut self, kind: T) -> Got<()> {
        if self.take(kind) { Ok(()) } else { Err(No::Syntax) }
    }

    fn word(&self, token: &Token) -> &'a str {
        &self.text[token.start..token.end]
    }

    fn name(&mut self) -> Got<Text> {
        let token = self.token();
        self.need(T::Name)?;
        Ok(self.word(token).into())
    }

    /// Whether the next one is this word, which can also be a name.
    fn is_word(&self, word: &str) -> bool {
        self.is(T::Name) && self.word(self.token()) == word
    }

    fn expr(&self, line: u32, kind: Kind) -> Got<E> {
        let mut deep = 0;
        kind.children(&mut |node| deep = deep.max(depth(node)));
        if deep >= DEEPEST { Err(No::TooDeep) } else { Ok(Rc::new(Expr { line, deep: deep + 1, kind })) }
    }

    fn inside<X>(&mut self, read: impl FnOnce(&mut Self) -> Got<X>) -> Got<X> {
        self.deep += 1;
        if self.deep > DEEPEST {
            return Err(No::TooDeep);
        }
        let got = read(self);
        self.deep -= 1;
        got
    }

    /// Tries something that begins like something else.
    fn or_back<X>(&mut self, read: impl FnOnce(&mut Self) -> Got<X>) -> Got<Option<X>> {
        let (from, deep) = (self.at, self.deep);
        match read(self) {
            Err(No::Syntax) => {
                (self.at, self.deep) = (from, deep);
                Ok(None)
            }
            other => other.map(Some),
        }
    }

    // --- statements ---------------------------------------------------------------------------

    /// One statement with a block, or all that stand in one line.
    fn statement(&mut self, all: &mut Vec<Stmt>) -> Got<()> {
        let line = self.line();
        let kind = match self.token().kind {
            T::If => self.if_()?,
            T::While => {
                self.at += 1;
                let test = self.named()?;
                Do::While(test, self.block()?, self.else_()?)
            }
            T::For => self.for_()?,
            T::Try => self.try_()?,
            T::Def | T::At | T::Class | T::Async => return self.decorated(all),
            T::With => self.with()?,
            T::Name if self.is_word("match") => match self.or_back(Self::match_)? {
                Some(kind) => kind,
                None => return self.simple_ones(all),
            },
            _ => return self.simple_ones(all),
        };
        all.push(Stmt { line, kind });
        Ok(())
    }

    fn simple_ones(&mut self, all: &mut Vec<Stmt>) -> Got<()> {
        loop {
            let line = self.line();
            all.push(Stmt { line, kind: self.simple()? });
            if self.take(T::Newline) {
                return Ok(());
            }
            self.need(T::Semicolon)?;
            if self.take(T::Newline) {
                return Ok(());
            }
        }
    }

    fn block(&mut self) -> Got<Vec<Stmt>> {
        self.need(T::Colon)?;
        self.inside(|p| {
            let mut all = Vec::new();
            if !p.take(T::Newline) {
                p.simple_ones(&mut all)?;
                return Ok(all);
            }
            p.need(T::Indent)?;
            while !p.take(T::Dedent) {
                p.statement(&mut all)?;
            }
            Ok(all)
        })
    }

    fn else_(&mut self) -> Got<Vec<Stmt>> {
        if self.take(T::Else) { self.block() } else { Ok(Vec::new()) }
    }

    fn if_(&mut self) -> Got<Do> {
        let mut parts = Vec::new();
        while parts.is_empty() || self.is(T::Elif) {
            if parts.len() as u32 > DEEPEST / 2 {
                return Err(No::TooDeep); // each of them is inside the one before it
            }
            let line = self.line();
            self.at += 1;
            let test = self.named()?;
            parts.push((line, test, self.block()?));
        }
        let mut other = self.else_()?;
        while let Some((line, test, body)) = parts.pop() {
            let kind = Do::If(test, body, other);
            if parts.is_empty() {
                return Ok(kind);
            }
            other = vec![Stmt { line, kind }];
        }
        Err(No::Syntax)
    }

    fn for_(&mut self) -> Got<Do> {
        self.need(T::For)?;
        let target = self.targets()?;
        self.need(T::In)?;
        let iter = self.star_expressions()?;
        Ok(Do::For(target, iter, self.block()?, self.else_()?))
    }

    fn try_(&mut self) -> Got<Do> {
        self.need(T::Try)?;
        let (body, mut handlers, mut star) = (self.block()?, Vec::new(), None);
        while self.take(T::Except) {
            let with_star = self.take(T::Star);
            if *star.get_or_insert(with_star) != with_star || with_star && self.is(T::Colon) {
                return Err(No::Syntax);
            }
            let (line, mut kind, mut name) = (self.line(), None, None);
            if !self.is(T::Colon) {
                let (mut kinds, mut many) = (vec![self.expression()?], false);
                while self.take(T::Comma) {
                    many = true;
                    if self.is(T::Colon) {
                        break;
                    }
                    kinds.push(self.expression()?);
                }
                kind = if many { Some(self.expr(line, Kind::Tuple(kinds))?) } else { kinds.pop() };
                if !many && self.take(T::As) {
                    name = Some(self.name()?);
                }
            }
            handlers.push(Handler { kind, name, body: self.block()? });
        }
        let good = if handlers.is_empty() { Vec::new() } else { self.else_()? };
        let last = if self.take(T::Finally) { self.block()? } else { Vec::new() };
        if handlers.is_empty() && last.is_empty() {
            return Err(No::Syntax);
        }
        if star == Some(true) {
            let bodies = [body, handlers.into_iter().flat_map(|h| h.body).collect(), good, last];
            return Ok(Do::Other("try star", Vec::new(), bodies.into_iter().flatten().collect()));
        }
        Ok(Do::Try { body, handlers, good, last })
    }

    fn decorated(&mut self, all: &mut Vec<Stmt>) -> Got<()> {
        let mut decorators = Vec::new();
        while self.take(T::At) {
            decorators.push(self.named()?);
            self.need(T::Newline)?;
        }
        let line = self.line();
        let is_async = self.take(T::Async);
        let kind = match (self.token().kind, is_async && decorators.is_empty()) {
            (T::Def, _) => self.def(decorators, is_async)?,
            (T::Class, _) if !is_async => self.class(decorators)?,
            (T::For, true) => match self.for_()? {
                Do::For(target, iter, body, good) => Do::Other("async for", vec![target, iter], [body, good].into_iter().flatten().collect()),
                other => other,
            },
            (T::With, true) => match self.with()? {
                Do::Other(_, values, body) => Do::Other("async with", values, body),
                other => other,
            },
            _ => return Err(No::Syntax),
        };
        all.push(Stmt { line, kind });
        Ok(())
    }

    fn def(&mut self, decorators: Vec<E>, is_async: bool) -> Got<Do> {
        self.need(T::Def)?;
        let name = self.name()?;
        self.kinds()?;
        self.need(T::LParen)?;
        let params = self.params(T::RParen)?;
        self.need(T::RParen)?;
        let returns = if self.take(T::Arrow) { Some(self.expression()?) } else { None };
        let body = self.block()?;
        if is_async {
            return Ok(Do::Other("async function def", decorators, body));
        }
        Ok(Do::Def(Rc::new(Def { name, params, body, decorators, returns })))
    }

    /// What may stand in square brackets after a name since Python 3.12. A script never looks at it.
    fn kinds(&mut self) -> Got<()> {
        if !self.take(T::LSquare) {
            return Ok(());
        }
        loop {
            let star = self.take(T::Star) || self.take(T::DoubleStar);
            self.name()?;
            if !star && self.take(T::Colon) {
                self.expression()?;
            }
            if self.take(T::Equal) {
                self.star_expression()?;
            }
            if !self.take(T::Comma) || self.is(T::RSquare) {
                return self.need(T::RSquare);
            }
        }
    }

    fn class(&mut self, decorators: Vec<E>) -> Got<Do> {
        self.need(T::Class)?;
        self.name()?;
        self.kinds()?;
        let mut values = decorators;
        if self.take(T::LParen) {
            let (given, named) = self.arguments()?;
            values.extend(given.into_iter().chain(named.into_iter().map(|(_, value)| value)));
        }
        Ok(Do::Other("class def", values, self.block()?))
    }

    fn with(&mut self) -> Got<Do> {
        self.need(T::With)?;
        let grouped = |p: &mut Self| {
            p.need(T::LParen)?;
            let mut values = Vec::new();
            while values.is_empty() || !p.is(T::RParen) {
                p.with_item(&mut values)?;
                if !p.take(T::Comma) {
                    break;
                }
            }
            p.need(T::RParen)?;
            if p.is(T::Colon) { Ok(values) } else { Err(No::Syntax) }
        };
        let values = match self.or_back(grouped)? {
            Some(values) => values,
            None => {
                let mut values = Vec::new();
                self.with_item(&mut values)?;
                while self.take(T::Comma) {
                    self.with_item(&mut values)?;
                }
                values
            }
        };
        Ok(Do::Other("with", values, self.block()?))
    }

    fn with_item(&mut self, values: &mut Vec<E>) -> Got<()> {
        values.push(self.expression()?);
        if self.take(T::As) {
            let target = self.star_target()?;
            values.push(self.goal(target, For::Store)?);
        }
        Ok(())
    }

    /// The patterns are not looked at, because there is no match in this language anyway.
    fn match_(&mut self) -> Got<Do> {
        self.at += 1;
        let (subject, mut body) = (self.star_expressions()?, Vec::new());
        self.need(T::Colon)?;
        self.need(T::Newline)?;
        self.need(T::Indent)?;
        while self.is_word("case") {
            let (from, level) = (self.at + 1, self.token().level);
            self.at = from;
            while !self.is(T::Colon) || self.token().level > level {
                if matches!(self.token().kind, T::Newline | T::End) {
                    return Err(No::Syntax);
                }
                self.at += 1;
            }
            if self.at == from {
                return Err(No::Syntax);
            }
            body.append(&mut self.block()?);
        }
        self.need(T::Dedent)?;
        Ok(Do::Other("match", vec![subject], body))
    }

    fn simple(&mut self) -> Got<Do> {
        let start = self.at;
        self.at += 1;
        match self.tokens[start].kind {
            T::Pass => Ok(Do::Pass),
            T::Break => Ok(Do::Break),
            T::Continue => Ok(Do::Continue),
            T::Return => {
                let bare = matches!(self.token().kind, T::Newline | T::Semicolon);
                Ok(Do::Return(if bare { None } else { Some(self.star_expressions()?) }))
            }
            T::Global => Ok(Do::Global(self.names()?)),
            T::Nonlocal => {
                self.names()?;
                Ok(Do::Other("nonlocal", Vec::new(), Vec::new()))
            }
            T::Raise => {
                let mut values = Vec::new();
                if !matches!(self.token().kind, T::Newline | T::Semicolon) {
                    values.push(self.expression()?);
                    if self.take(T::From) {
                        values.push(self.expression()?);
                    }
                }
                Ok(Do::Other("raise", values, Vec::new()))
            }
            T::Assert => {
                let mut values = vec![self.expression()?];
                if self.take(T::Comma) {
                    values.push(self.expression()?);
                }
                Ok(Do::Other("assert", values, Vec::new()))
            }
            T::Del => {
                let mut targets = Vec::new();
                loop {
                    let target = self.primary()?;
                    targets.push(self.goal(target, For::Del)?);
                    if !self.take(T::Comma) || matches!(self.token().kind, T::Newline | T::Semicolon) {
                        return Ok(Do::Delete(targets));
                    }
                }
            }
            T::Import => {
                let mut names = Vec::new();
                loop {
                    let name = self.dotted()?;
                    names.push(Alias { name, other: self.as_()? });
                    if !self.take(T::Comma) {
                        return Ok(Do::Import(names));
                    }
                }
            }
            T::From => self.from(),
            _ => {
                self.at = start;
                if self.is_word("type")
                    && self.after(1) == T::Name
                    && let Some(kind) = self.or_back(Self::type_)?
                {
                    return Ok(kind);
                }
                self.assign()
            }
        }
    }

    fn type_(&mut self) -> Got<Do> {
        self.at += 1;
        self.name()?;
        self.kinds()?;
        self.need(T::Equal)?;
        Ok(Do::Other("type alias", vec![self.expression()?], Vec::new()))
    }

    fn names(&mut self) -> Got<Vec<Text>> {
        let mut names = vec![self.name()?];
        while self.take(T::Comma) {
            names.push(self.name()?);
        }
        Ok(names)
    }

    fn dotted(&mut self) -> Got<Text> {
        let mut name = self.name()?.to_string();
        while self.take(T::Dot) {
            name = format!("{name}.{}", self.name()?);
        }
        Ok(name.into())
    }

    fn as_(&mut self) -> Got<Option<Text>> {
        if self.take(T::As) { self.name().map(Some) } else { Ok(None) }
    }

    fn from(&mut self) -> Got<Do> {
        let start = self.at;
        while self.take(T::Dot) || self.take(T::Ellipsis) {}
        let module = if self.at > start && self.is(T::Import) { None } else { Some(self.dotted()?) };
        self.need(T::Import)?;
        if self.take(T::Star) {
            return Ok(Do::From(module, vec![Alias { name: "*".into(), other: None }]));
        }
        let (many, mut names) = (self.take(T::LParen), Vec::new());
        loop {
            let name = self.name()?;
            names.push(Alias { name, other: self.as_()? });
            if !self.take(T::Comma) || many && self.is(T::RParen) {
                break;
            }
        }
        if many {
            self.need(T::RParen)?;
        }
        Ok(Do::From(module, names))
    }

    /// Everything that begins with a value: a call, x = 1, x += 1 or x: int = 1.
    fn assign(&mut self) -> Got<Do> {
        let value = self.value()?;
        let single = matches!(value.kind, Kind::Name(..) | Kind::Attribute(..) | Kind::Subscript(..));
        if self.is(T::Colon) && single {
            self.at += 1;
            let (target, note) = (self.goal(value, For::Store)?, self.expression()?);
            let value = if self.take(T::Equal) { Some(self.value()?) } else { None };
            return Ok(Do::Note(target, note, value));
        }
        if let Some(how) = change(self.token().kind).filter(|_| single) {
            self.at += 1;
            return Ok(Do::Change(self.goal(value, For::Store)?, how, self.value()?));
        }
        if !self.is(T::Equal) {
            return Ok(Do::Expr(value));
        }
        let (mut targets, mut value) = (Vec::new(), value);
        while self.take(T::Equal) {
            targets.push(self.goal(value, For::Store)?);
            value = self.value()?;
        }
        Ok(Do::Assign(targets, value))
    }

    /// The same, as something that gets a value or is deleted.
    fn goal(&self, target: E, how: For) -> Got<E> {
        let all = |them: &[E]| them.iter().map(|e| self.goal(e.clone(), how)).collect::<Got<Vec<E>>>();
        let kind = match &target.kind {
            Kind::Name(name, _) => Kind::Name(name.clone(), how),
            Kind::Attribute(..) | Kind::Subscript(..) => return Ok(target),
            Kind::Tuple(them) => Kind::Tuple(all(them)?),
            Kind::List(them) => Kind::List(all(them)?),
            Kind::Starred(one) if how == For::Store && !matches!(one.kind, Kind::Starred(_)) => Kind::Starred(self.goal(one.clone(), how)?),
            _ => return Err(No::Syntax),
        };
        self.expr(target.line, kind)
    }

    /// Where the values of a loop go, up to the "in".
    fn targets(&mut self) -> Got<E> {
        let (line, first) = (self.line(), self.star_target()?);
        let (mut them, many) = (vec![first], self.is(T::Comma));
        while self.take(T::Comma) && !self.is(T::In) {
            them.push(self.star_target()?);
        }
        let target = if many { self.expr(line, Kind::Tuple(them))? } else { them.remove(0) };
        self.goal(target, For::Store)
    }

    fn star_target(&mut self) -> Got<E> {
        let line = self.line();
        if !self.take(T::Star) {
            return self.primary();
        }
        let one = self.primary()?;
        self.expr(line, Kind::Starred(one))
    }

    // --- parameters and arguments -------------------------------------------------------------

    fn params(&mut self, end: T) -> Got<Params> {
        let (mut all, mut named) = (Params::default(), false);
        let param = |p: &mut Self, star: bool| -> Got<Param> {
            let name = p.name()?;
            let note = if end != T::RParen || !p.take(T::Colon) {
                None // what a lambda takes has no kinds: there, the colon is the end
            } else if star {
                Some(p.star_expression()?)
            } else {
                Some(p.expression()?)
            };
            Ok(Param { name, note })
        };
        while !self.is(end) {
            if self.take(T::DoubleStar) {
                all.stars = Some(param(self, false)?);
                self.take(T::Comma);
                break;
            }
            if self.take(T::Star) {
                if named || self.is(T::Comma) && self.after(1) != T::Name {
                    return Err(No::Syntax);
                }
                named = true;
                if !self.is(T::Comma) {
                    all.star = Some(param(self, true)?);
                }
            } else if self.take(T::Slash) {
                if named || all.args.is_empty() || !all.first.is_empty() {
                    return Err(No::Syntax);
                }
                all.first = std::mem::take(&mut all.args);
            } else {
                let one = param(self, false)?;
                let default = if self.take(T::Equal) { Some(self.expression()?) } else { None };
                if named {
                    all.named.push(one);
                    all.named_defaults.push(default);
                } else {
                    if default.is_none() && !all.defaults.is_empty() {
                        return Err(No::Syntax);
                    }
                    all.defaults.extend(default);
                    all.args.push(one);
                }
            }
            if !self.take(T::Comma) {
                break;
            }
        }
        if self.is(end) { Ok(all) } else { Err(No::Syntax) }
    }

    /// After the bracket, and with the one that closes.
    #[allow(clippy::type_complexity)]
    fn arguments(&mut self) -> Got<(Vec<E>, Vec<(Option<Text>, E)>)> {
        let (mut given, mut named, mut stars) = (Vec::new(), Vec::new(), false);
        let start = self.at;
        while !self.take(T::RParen) {
            let line = self.line();
            if self.take(T::DoubleStar) {
                named.push((None, self.expression()?));
                stars = true;
            } else if self.take(T::Star) {
                if stars {
                    return Err(No::Syntax);
                }
                let value = self.expression()?;
                given.push(self.expr(line, Kind::Starred(value))?);
            } else if self.is(T::Name) && self.after(1) == T::Equal {
                let name = self.name()?;
                self.at += 1;
                named.push((Some(name), self.expression()?));
            } else {
                if !named.is_empty() {
                    return Err(No::Syntax);
                }
                let value = self.named()?;
                if matches!(self.token().kind, T::For | T::Async) {
                    if !given.is_empty() {
                        return Err(No::Syntax); // without brackets of its own it has to be alone
                    }
                    let (loops, line) = (self.loops()?, self.tokens[start - 1].line);
                    self.need(T::RParen)?;
                    return Ok((vec![self.expr(line, Kind::Generator(value, loops))?], named));
                }
                given.push(value);
            }
            if !self.take(T::Comma) {
                self.need(T::RParen)?;
                break;
            }
        }
        Ok((given, named))
    }

    // --- expressions ----------------------------------------------------------------------------

    /// Whatever may stand on the right of a "=".
    fn value(&mut self) -> Got<E> {
        if self.is(T::Yield) { self.yield_() } else { self.star_expressions() }
    }

    fn yield_(&mut self) -> Got<E> {
        let line = self.line();
        self.at += 1;
        if self.take(T::From) {
            let value = self.expression()?;
            return self.expr(line, Kind::Other("yield from", vec![value]));
        }
        let value = if self.begins_value() { vec![self.star_expressions()?] } else { Vec::new() };
        self.expr(line, Kind::Other("yield", value))
    }

    fn star_expressions(&mut self) -> Got<E> {
        let (line, first) = (self.line(), self.star_expression()?);
        if !self.is(T::Comma) {
            return Ok(first);
        }
        let mut them = vec![first];
        while self.take(T::Comma) && self.begins_value() {
            them.push(self.star_expression()?);
        }
        self.expr(line, Kind::Tuple(them))
    }

    /// Whether another value follows, or whether this is where the values end.
    fn begins_value(&self) -> bool {
        let ends = matches!(
            self.token().kind,
            T::Newline | T::Semicolon | T::Equal | T::Colon | T::RParen | T::RSquare | T::RBrace | T::Exclamation | T::End
        );
        !ends && change(self.token().kind).is_none()
    }

    fn star_expression(&mut self) -> Got<E> {
        self.starred(Self::expression)
    }

    fn star_named(&mut self) -> Got<E> {
        self.starred(Self::named)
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
        let target = self.expr(line, Kind::Name(name, For::Store))?;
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
                let body = p.expression()?;
                return p.expr(line, Kind::Lambda(Rc::new(params), body));
            }
            let yes = p.or()?;
            if !p.take(T::If) {
                return Ok(yes);
            }
            let test = p.or()?;
            p.need(T::Else)?;
            let no = p.expression()?;
            p.expr(line, Kind::If(test, yes, no))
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
        let left = self.two(1)?;
        let (mut signs, mut others) = (Vec::new(), Vec::new());
        while let Some(sign) = self.compare_sign() {
            signs.push(sign);
            others.push(self.two(1)?);
        }
        if signs.is_empty() { Ok(left) } else { self.expr(line, Kind::Compare(left, signs, others)) }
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
        let line = self.line();
        let waits = self.take(T::Await);
        let mut value = self.atom()?;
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
                    let part = self.slices()?;
                    self.need(T::RSquare)?;
                    Kind::Subscript(value, part)
                }
                _ => break,
            };
            value = self.expr(line, kind)?;
        }
        if waits { self.expr(line, Kind::Other("await", vec![value])) } else { Ok(value) }
    }

    fn slices(&mut self) -> Got<E> {
        let (line, first) = (self.line(), self.slice()?);
        if !self.is(T::Comma) && !matches!(first.kind, Kind::Starred(_)) {
            return Ok(first);
        }
        let mut them = vec![first];
        while self.take(T::Comma) && !self.is(T::RSquare) {
            them.push(self.slice()?);
        }
        self.expr(line, Kind::Tuple(them))
    }

    fn slice(&mut self) -> Got<E> {
        let line = self.line();
        if self.take(T::Star) {
            let value = self.expression()?;
            return self.expr(line, Kind::Starred(value));
        }
        let mut ends = [None, None, None];
        if !self.is(T::Colon) {
            let value = self.named()?;
            if !self.is(T::Colon) || matches!(value.kind, Kind::Named(..)) {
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
        let (token, line) = (self.token(), self.line());
        self.at += 1;
        let value = match token.kind {
            T::Name => return self.expr(line, Kind::Name(self.word(token).into(), For::Load)),
            T::True => Const::True,
            T::False => Const::False,
            T::None => Const::None,
            T::Ellipsis => Const::Other,
            T::Number => number(self.word(token)),
            T::Text | T::FStart => {
                self.at -= 1;
                return self.strings();
            }
            T::LParen => return self.inside(|p| p.brackets(line)),
            T::LSquare => return self.inside(|p| p.list(line)),
            T::LBrace => return self.inside(|p| p.braces(line)),
            _ => return Err(No::Syntax),
        };
        self.expr(line, Kind::Constant(value))
    }

    /// A tuple, a generator, or only brackets around something.
    fn brackets(&mut self, line: u32) -> Got<E> {
        if self.take(T::RParen) {
            return self.expr(line, Kind::Tuple(Vec::new()));
        }
        if self.is(T::Yield) {
            let value = self.yield_()?;
            self.need(T::RParen)?;
            return Ok(value);
        }
        let first = self.star_named()?;
        let star = matches!(first.kind, Kind::Starred(_));
        if matches!(self.token().kind, T::For | T::Async) && !star {
            let loops = self.loops()?;
            self.need(T::RParen)?;
            return self.expr(line, Kind::Generator(first, loops));
        }
        if !star && self.take(T::RParen) {
            return Ok(first);
        }
        if !self.is(T::Comma) {
            return Err(No::Syntax);
        }
        let them = self.rest(first, T::RParen)?;
        self.expr(line, Kind::Tuple(them))
    }

    fn list(&mut self, line: u32) -> Got<E> {
        if self.take(T::RSquare) {
            return self.expr(line, Kind::List(Vec::new()));
        }
        let first = self.star_named()?;
        if matches!(self.token().kind, T::For | T::Async) && !matches!(first.kind, Kind::Starred(_)) {
            let loops = self.loops()?;
            self.need(T::RSquare)?;
            return self.expr(line, Kind::ListComp(first, loops));
        }
        let them = self.rest(first, T::RSquare)?;
        self.expr(line, Kind::List(them))
    }

    /// The others after the first one, and what closes them.
    fn rest(&mut self, first: E, end: T) -> Got<Vec<E>> {
        let mut them = vec![first];
        while self.take(T::Comma) && !self.is(end) {
            them.push(self.star_named()?);
        }
        self.need(end)?;
        Ok(them)
    }

    fn braces(&mut self, line: u32) -> Got<E> {
        let (mut keys, mut values, mut more) = (Vec::new(), Vec::new(), true);
        if !self.is(T::DoubleStar) && !self.is(T::RBrace) {
            let first = self.star_named()?;
            let star = matches!(first.kind, Kind::Starred(_));
            if !self.is(T::Colon) {
                if matches!(self.token().kind, T::For | T::Async) && !star {
                    let loops = self.loops()?;
                    self.need(T::RBrace)?;
                    return self.expr(line, Kind::SetComp(first, loops));
                }
                let them = self.rest(first, T::RBrace)?;
                return self.expr(line, Kind::Set(them));
            }
            if star || matches!(first.kind, Kind::Named(..)) {
                return Err(No::Syntax);
            }
            self.at += 1;
            let value = self.expression()?;
            if matches!(self.token().kind, T::For | T::Async) {
                let loops = self.loops()?;
                self.need(T::RBrace)?;
                return self.expr(line, Kind::DictComp(first, value, loops));
            }
            keys.push(Some(first));
            values.push(value);
            more = self.take(T::Comma);
        }
        while more && !self.is(T::RBrace) {
            if self.take(T::DoubleStar) {
                keys.push(None);
                values.push(self.two(1)?);
            } else {
                keys.push(Some(self.expression()?));
                self.need(T::Colon)?;
                values.push(self.expression()?);
            }
            more = self.take(T::Comma);
        }
        self.need(T::RBrace)?;
        self.expr(line, Kind::Dict(keys, values))
    }

    fn loops(&mut self) -> Got<Vec<Loop>> {
        let mut loops = Vec::new();
        while self.is(T::For) || self.is(T::Async) {
            self.take(T::Async); // which makes no difference here
            self.need(T::For)?;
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

    // --- texts ----------------------------------------------------------------------------------

    /// One or several strings next to each other.
    fn strings(&mut self) -> Got<E> {
        let (line, mut parts, mut form, mut bytes) = (self.line(), Parts::default(), None, None);
        while self.is(T::Text) || self.is(T::FStart) {
            let token = self.token();
            self.at += 1;
            let string = Literal::of(self.word(token));
            if *bytes.get_or_insert(string.has('b')) != string.has('b') {
                return Err(No::Syntax);
            }
            if token.kind == T::FStart {
                let kind = string.has('t');
                if *form.get_or_insert(kind) != kind {
                    return Err(No::Syntax);
                }
                self.formatted(string.has('r'), &mut parts)?;
                self.need(T::FEnd)?;
            } else {
                parts.text.push_str(&string.says().map_err(|_| No::Syntax)?);
            }
        }
        if bytes == Some(true) {
            return self.expr(line, Kind::Constant(Const::Other));
        }
        let Some(template) = form else {
            return self.expr(line, Kind::Constant(Const::Text(parts.text.into())));
        };
        let them = self.end_of(parts, line)?;
        self.expr(line, if template { Kind::Other("template str", them) } else { Kind::Joined(them) })
    }

    fn end_of(&self, mut parts: Parts, line: u32) -> Got<Vec<E>> {
        if !parts.text.is_empty() {
            parts.them.push(self.expr(line, Kind::Constant(Const::Text(parts.text.into())))?);
        }
        Ok(parts.them)
    }

    /// What stands between the quotes of an f-string, or behind the colon of an expression in it.
    fn formatted(&mut self, raw: bool, parts: &mut Parts) -> Got<()> {
        loop {
            let token = self.token();
            if self.take(T::FMiddle) {
                parts.text.push_str(&unescape(self.word(token), raw).map_err(|_| No::Syntax)?);
                continue;
            }
            if !self.take(T::LBrace) {
                return Ok(());
            }
            let value = self.inside(Self::value)?;
            if self.take(T::Equal) {
                parts.text.push_str(&self.text[token.end..self.token().start]);
            }
            if self.is(T::Exclamation) {
                let (sign, how) = (self.token(), self.tokens.get(self.at + 1));
                self.at += 2;
                if !how.is_some_and(|how| how.start == sign.end && matches!(self.word(how), "s" | "r" | "a")) {
                    return Err(No::Syntax);
                }
            }
            let form = if self.take(T::Colon) {
                let mut inner = Parts::default();
                self.inside(|p| p.formatted(raw, &mut inner))?;
                let them = self.end_of(inner, token.line)?;
                Some(self.expr(token.line, Kind::Joined(them))?)
            } else {
                None
            };
            self.need(T::RBrace)?;
            let text = std::mem::take(&mut parts.text);
            if !text.is_empty() {
                parts.them.push(self.expr(token.line, Kind::Constant(Const::Text(text.into())))?);
            }
            parts.them.push(self.expr(token.line, Kind::Formatted(value, form))?);
        }
    }
}

/// An f-string on the way: its parts, and the text since the last of them.
#[derive(Default)]
struct Parts {
    them: Vec<E>,
    text: String,
}

fn depth(node: Node) -> u32 {
    if let Node::Expr(e) = node {
        return e.deep;
    }
    let mut deep = 0;
    node.children(&mut |child| deep = deep.max(depth(child)));
    deep
}

pub const LARGEST: i64 = 1_000_000_000_000_000_000;

fn number(word: &str) -> Const {
    let word = word.replace('_', "").to_ascii_lowercase();
    let whole = |digits: &str, base| match i64::from_str_radix(digits, base) {
        Ok(value) if value <= LARGEST => Const::Int(value),
        _ => Const::TooLarge,
    };
    match word.get(..2) {
        Some("0x") => whole(&word[2..], 16),
        Some("0o") => whole(&word[2..], 8),
        Some("0b") => whole(&word[2..], 2),
        _ if word.ends_with('j') => Const::Other,
        _ if word.contains(['.', 'e']) => Const::Float(word.parse().unwrap_or(f64::NAN)),
        _ => whole(&word, 10),
    }
}

/// A string as it stands in the script, with its letters and quotes.
pub struct Literal<'a> {
    before: &'a str,
    inner: &'a str,
}

impl<'a> Literal<'a> {
    pub fn of(word: &'a str) -> Self {
        let (before, quoted) = word.split_at(word.find(['"', '\'']).unwrap_or(0));
        let size = if quoted.len() >= 6 && (quoted.starts_with("\"\"\"") || quoted.starts_with("'''")) { 3 } else { 1 };
        Literal { before, inner: quoted.get(size..quoted.len().max(2 * size) - size).unwrap_or("") }
    }

    pub fn has(&self, letter: char) -> bool {
        self.before.contains(letter) || self.before.contains(letter.to_ascii_uppercase())
    }

    pub fn says(&self) -> Result<String, String> {
        if self.has('b') && !self.inner.is_ascii() {
            return Err("bytes can only contain ASCII literal characters".into());
        }
        unescape(self.inner, self.has('r') || self.has('b'))
    }
}

/// What a string says, without its backslashes. The error is in Python's words.
pub fn unescape(inner: &str, raw: bool) -> Result<String, String> {
    if raw || !inner.contains('\\') {
        return Ok(inner.into());
    }
    let (mut out, mut rest) = (String::with_capacity(inner.len()), inner);
    let mut place = 0; // Python counts in a text in which every letter beyond ASCII is written with ten signs
    let wide = |text: &str| text.chars().map(|c| if c.is_ascii() { 1 } else { 10 }).sum::<usize>();
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        place += wide(&rest[..at]);
        let after = &rest[at + 1..];
        let c = after.chars().next().unwrap_or('\\');
        let mut long = c.len_utf8().min(after.len());
        let digits = |most: usize, base: u32| after[long..].chars().take(most).take_while(|c| c.is_digit(base)).count();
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
            '0'..='7' => {
                long += digits(2, 8);
                out.push(letter(u32::from_str_radix(&after[..long], 8).unwrap_or(0)));
            }
            'x' | 'u' | 'U' => {
                let (most, what) = match c {
                    'x' => (2, r"\xXX"),
                    'u' => (4, r"\uXXXX"),
                    _ => (8, r"\UXXXXXXXX"),
                };
                let there = digits(most, 16);
                let code = u32::from_str_radix(&after[1..1 + there], 16).unwrap_or(0);
                if there < most || code > 0x10FFFF {
                    let what = if there < most { format!("truncated {what} escape") } else { "illegal Unicode character".into() };
                    let end = place + 1 + there;
                    return Err(format!("(unicode error) 'unicodeescape' codec can't decode bytes in position {place}-{end}: {what}"));
                }
                long += most;
                out.push(letter(code));
            }
            'N' => {
                // Python knows a sign by its name, such as BULLET. That would take a list of all of them here.
                let named = after[1..].starts_with('{').then(|| after.find('}')).flatten();
                let end = place + named.map_or(1, |end| end + 1);
                let what = if named.is_some() { "unknown Unicode character name" } else { "malformed \\N character escape" };
                return Err(format!("(unicode error) 'unicodeescape' codec can't decode bytes in position {place}-{end}: {what}"));
            }
            _ => {
                out.push('\\'); // which means nothing here, so it stays
                out.push(c);
            }
        }
        place += 1 + wide(&after[..long]);
        rest = &after[long..];
    }
    out.push_str(rest);
    Ok(out)
}

/// Half of a sign such as an emoji is no letter for Rust.
fn letter(code: u32) -> char {
    char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER)
}
