// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Finds out what is wrong with a text that is no program, in the words of Python, from which an AI learns.
//!
//! Python reads such a text a second time with rules for the usual mistakes, and the first rule that fits names it.
//! So this follows the same grammar in the same order. It is slow, but only runs when something is wrong.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::OnceLock;

use crate::parse::{Literal, unescape};
use crate::text::quoted;
use crate::token::{SIGNS, T, Token, Tokens, WORDS, Wrong};

const STACK: usize = 256 << 20; // only reserved. The rules call each other very deeply

pub fn explain(text: &str, tokens: &Tokens) -> Wrong {
    std::thread::scope(|scope| {
        let work = std::thread::Builder::new().stack_size(STACK).spawn_scoped(scope, || Reader::new(text, tokens).find());
        let done = work.map(|thread| thread.join());
        match done {
            Ok(Ok(wrong)) => wrong,
            _ => Wrong::new(0, "invalid syntax"),
        }
    })
}

// --- the grammar as data -------------------------------------------------------------------------

struct Rule {
    memo: bool,
    ways: Vec<Way>,
}

struct Way {
    items: Vec<Item>,
    then: &'static str,
    /// Nothing but a rule for mistakes, which is only tried in the second pass.
    invalid: bool,
}

enum Item {
    Token(T),
    Word(&'static str),
    SoftWord,
    Rule(usize),
    Patterns,
    Named(char, Box<Item>),
    Group(Vec<Way>),
    Maybe(Vec<Way>),
    /// How often at least, and what stands between them.
    Many(Box<Item>, usize, Option<T>),
    Look(bool, Box<Item>),
    Must(T),
    Cut,
}

struct Grammar {
    rules: Vec<Rule>,
    plain: usize, // expression_without_invalid, in which the rules for mistakes do not count
}

fn grammar() -> &'static Grammar {
    static GRAMMAR: OnceLock<Grammar> = OnceLock::new();
    GRAMMAR.get_or_init(|| {
        let mut parts: Vec<(&str, String)> = Vec::new();
        for line in include_str!("grammar.txt").lines().filter(|line| !line.is_empty() && !line.starts_with('#')) {
            match line.split_once(": ").filter(|_| !line.starts_with(' ')) {
                Some((name, rest)) => parts.push((name, rest.into())),
                None => {
                    let last = &mut parts.last_mut().expect("the grammar begins with a rule").1;
                    last.push('\n');
                    last.push_str(line);
                }
            }
        }
        let name_of = |head: &'static str| head.trim_end_matches(" (memo)");
        let names: HashMap<&str, usize> = parts.iter().enumerate().map(|(i, (head, _))| (name_of(head), i)).collect();
        let rules = parts.iter().map(|(head, body)| {
            let mut reader = GrammarReader { rest: String::leak(body.clone()), names: &names };
            Rule { memo: head.ends_with("(memo)"), ways: reader.ways() }
        });
        Grammar { rules: rules.collect(), plain: names["expression_without_invalid"] }
    })
}

struct GrammarReader<'a> {
    rest: &'static str,
    names: &'a HashMap<&'a str, usize>,
}

impl GrammarReader<'_> {
    fn take(&mut self, sign: &str) -> bool {
        self.rest = self.rest.trim_start_matches([' ', '\n']);
        let there = self.rest.starts_with(sign);
        if there {
            self.rest = &self.rest[sign.len()..];
        }
        there
    }

    fn until(&mut self, end: char) -> &'static str {
        let (word, rest) = self.rest.split_once(end).unwrap_or((self.rest, ""));
        self.rest = rest;
        word
    }

    fn ways(&mut self) -> Vec<Way> {
        let mut ways = Vec::new();
        loop {
            let (mut items, before) = (Vec::new(), self.rest);
            while let Some(item) = self.item() {
                items.push(item);
            }
            let text = before[..before.len() - self.rest.len()].trim();
            let invalid = text.starts_with("invalid_") && !text.contains(' ');
            let then = if self.take("=> ") { self.until('\n') } else { "" };
            ways.push(Way { items, then, invalid });
            if !self.take("|") {
                return ways;
            }
        }
    }

    fn item(&mut self) -> Option<Item> {
        if self.take("=>") {
            self.rest = String::leak(format!("=>{}", self.rest));
            return None;
        }
        let item = if self.take("&&") {
            self.take("'");
            return Some(Item::Must(sign(self.until('\''))));
        } else if self.take("&") {
            Item::Look(true, Box::new(self.item()?))
        } else if self.take("!") {
            Item::Look(false, Box::new(self.item()?))
        } else if self.take("~") {
            Item::Cut
        } else if self.take("'") {
            Item::Token(sign(self.until('\'')))
        } else if self.take("\"") {
            Item::Word(self.until('"'))
        } else if self.take("(") {
            let ways = self.ways();
            self.take(")");
            Item::Group(ways)
        } else if self.take("[") {
            let ways = self.ways();
            self.take("]");
            Item::Maybe(ways)
        } else {
            let long = self.rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(self.rest.len());
            if long == 0 {
                return None;
            }
            let (word, rest) = self.rest.split_at(long);
            self.rest = rest;
            if self.rest.starts_with('=') && !self.rest.starts_with("=>") {
                self.rest = &self.rest[1..];
                return Some(Item::Named(word.chars().next()?, Box::new(self.item()?)));
            }
            match word {
                "NAME" => Item::Token(T::Name),
                "NUMBER" => Item::Token(T::Number),
                "STRING" => Item::Token(T::Text),
                "FSTRING_START" => Item::Token(T::FStart),
                "FSTRING_MIDDLE" => Item::Token(T::FMiddle),
                "FSTRING_END" => Item::Token(T::FEnd),
                "NEWLINE" => Item::Token(T::Newline),
                "INDENT" => Item::Token(T::Indent),
                "DEDENT" => Item::Token(T::Dedent),
                "END" => Item::Token(T::End),
                "SOFT_KEYWORD" => Item::SoftWord,
                "patterns" => Item::Patterns,
                _ => Item::Rule(*self.names.get(word).unwrap_or_else(|| panic!("no rule called {word}"))),
            }
        };
        if let Some(rest) = self.rest.strip_prefix('.') {
            self.rest = rest;
            let Item::Token(between) = item else { panic!("only a sign can stand between them") };
            let one = self.one()?;
            self.rest = self.rest.strip_prefix('+').unwrap_or(self.rest);
            return Some(Item::Many(Box::new(one), 1, Some(between)));
        }
        Some(self.repeated(item))
    }

    /// An item without the + or * behind it.
    fn one(&mut self) -> Option<Item> {
        if self.take("(") {
            let ways = self.ways();
            self.take(")");
            return Some(Item::Group(ways));
        }
        let long = self.rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_')?;
        let (word, rest) = self.rest.split_at(long);
        self.rest = rest;
        Some(if word == "NAME" { Item::Token(T::Name) } else { Item::Rule(self.names[word]) })
    }

    fn repeated(&mut self, item: Item) -> Item {
        for (sign, least) in [('*', 0), ('+', 1)] {
            if let Some(rest) = self.rest.strip_prefix(sign) {
                self.rest = rest;
                return Item::Many(Box::new(item), least, None);
            }
        }
        item
    }
}

fn sign(text: &str) -> T {
    let found = SIGNS.iter().chain(WORDS).find(|(_, sign)| *sign == text);
    found.unwrap_or_else(|| panic!("no sign {text}")).0
}

// --- following it --------------------------------------------------------------------------------

/// Something that has been recognized: where it begins, and which kind of value it is.
#[derive(Clone)]
struct Part {
    from: usize,
    kind: &'static str,
    inner: Rc<[Part]>,
}

enum Stop {
    /// Found while cutting the text into words. Nothing goes before that.
    Token,
    Wrong(Wrong),
}

type Got<X> = Result<X, Stop>;

struct Reader<'a> {
    text: &'a str,
    tokens: &'a Tokens,
    at: usize,
    filled: usize, // how many tokens it has looked at
    invalid: bool, // whether the rules for mistakes count now
    memo: HashMap<(usize, usize, bool), Option<(usize, Part)>>,
}

impl<'a> Reader<'a> {
    fn new(text: &'a str, tokens: &'a Tokens) -> Self {
        Reader { text, tokens, at: 0, filled: 0, invalid: false, memo: HashMap::new() }
    }

    fn find(&mut self) -> Wrong {
        let later = || self.tokens.wrong.clone().unwrap_or(Wrong::new(0, "invalid syntax"));
        match self.rule(0) {
            Err(Stop::Token) => return later(),
            Err(Stop::Wrong(wrong)) => return self.or_later(wrong),
            Ok(_) => {}
        }
        let last = self.tokens.all[self.filled - 1];
        (self.at, self.invalid) = (0, true);
        self.memo.clear();
        match self.rule(0) {
            Err(Stop::Token) => later(),
            Err(Stop::Wrong(wrong)) => self.or_later(wrong),
            Ok(_) if last.kind == T::Indent => Wrong::new(self.reached(), "unexpected indent"),
            Ok(_) if last.kind == T::Dedent => Wrong::new(self.reached(), "unexpected unindent"),
            Ok(_) => self.or_later(Wrong::new(last.line, "invalid syntax")),
        }
    }

    /// The line of the last word it has looked at.
    fn reached(&self) -> u32 {
        self.tokens.all[self.filled - 1].line
    }

    /// A mistake further on that shows in the words alone, such as a quote that never ends, says more.
    fn or_later(&self, wrong: Wrong) -> Wrong {
        match (&self.tokens.wrong, &self.tokens.unclosed) {
            (Some(later), _) if self.tokens.loud => later.clone(),
            (Some(_), Some(open)) if self.reached() > open.line => open.clone(),
            _ => wrong,
        }
    }

    fn token(&mut self) -> Got<&'a Token> {
        let token = self.tokens.all.get(self.at).ok_or(Stop::Token)?;
        self.filled = self.filled.max(self.at + 1);
        Ok(token)
    }

    fn word(&self, at: usize) -> &'a str {
        self.tokens.all.get(at).map_or("", |token| &self.text[token.start..token.end])
    }

    fn rule(&mut self, which: usize) -> Got<Option<Part>> {
        let grammar = grammar();
        let rule = &grammar.rules[which];
        let key = (which, self.at, self.invalid && !rule.memo);
        if let Some(known) = self.memo.get(&key) {
            return Ok(known.clone().map(|(end, part)| {
                self.at = end;
                part
            }));
        }
        let (from, usual) = (self.at, self.invalid);
        self.invalid &= which != grammar.plain;
        let part = self.ways(&rule.ways)?;
        self.invalid = usual;
        if part.is_none() {
            self.at = from;
        }
        self.memo.insert(key, part.clone().map(|part| (self.at, part)));
        Ok(part)
    }

    /// The first way that fits.
    fn ways(&mut self, ways: &'static [Way]) -> Got<Option<Part>> {
        let (from, invalid) = (self.at, self.invalid);
        for way in ways.iter().filter(|way| invalid || !way.invalid) {
            self.at = from;
            let (mut parts, mut named, mut cut, mut fits) = (Vec::new(), Vec::new(), false, true);
            for item in &way.items {
                match item {
                    Item::Cut => cut = true,
                    Item::Named(name, item) => {
                        let (begin, before) = (self.at, parts.len());
                        fits = self.item(item, &mut parts)?;
                        let part = match &parts[before.min(parts.len())..] {
                            [one] => one.clone(),
                            many => Part { from: begin, kind: "", inner: many.into() },
                        };
                        named.push((*name, part));
                    }
                    other => fits = self.item(other, &mut parts)?,
                }
                if !fits {
                    break;
                }
            }
            if fits {
                return self.then(way.then, from, parts, &named);
            }
            if cut {
                break;
            }
        }
        self.at = from;
        Ok(None)
    }

    fn item(&mut self, item: &'static Item, parts: &mut Vec<Part>) -> Got<bool> {
        let from = self.at;
        match item {
            Item::Token(kind) => {
                if self.token()?.kind != *kind {
                    return Ok(false);
                }
                self.at += 1;
                let kind = match kind {
                    T::Name => "name",
                    T::Number | T::Text => "literal",
                    _ => return Ok(true),
                };
                parts.push(Part { from, kind, inner: Rc::new([]) });
            }
            Item::Word(word) => {
                if self.token()?.kind != T::Name || self.word(from) != *word {
                    return Ok(false);
                }
                self.at += 1;
            }
            Item::SoftWord => {
                if self.token()?.kind != T::Name || !matches!(self.word(from), "_" | "case" | "match" | "type") {
                    return Ok(false);
                }
                self.at += 1;
            }
            Item::Rule(which) => match self.rule(*which)? {
                Some(part) => parts.push(part),
                None => return Ok(false),
            },
            Item::Patterns => {
                // Not looked at, because there is no match in this language anyway.
                let level = self.tokens.all.get(from.max(1) - 1).map_or(0, |t| t.level);
                while self.token()?.kind != T::Colon || self.token()?.level > level {
                    if matches!(self.token()?.kind, T::Newline | T::End) {
                        self.at = from;
                        return Ok(false);
                    }
                    self.at += 1;
                }
                return Ok(self.at > from);
            }
            Item::Named(_, item) => return self.item(item, parts),
            Item::Group(ways) => match self.ways(ways)? {
                Some(part) if part.kind.is_empty() => parts.extend(part.inner.iter().cloned()),
                Some(part) => parts.push(part),
                None => return Ok(false),
            },
            Item::Maybe(ways) => match self.ways(ways)? {
                Some(part) if part.kind.is_empty() => parts.extend(part.inner.iter().cloned()),
                Some(part) => parts.push(part),
                None => self.at = from,
            },
            Item::Many(one, least, between) => {
                let mut count = 0;
                loop {
                    let begin = self.at;
                    if let Some(sign) = between.filter(|_| count > 0) {
                        if self.token()?.kind != sign {
                            break;
                        }
                        self.at += 1;
                    }
                    if !self.item(one, parts)? || self.at == begin {
                        self.at = begin;
                        break;
                    }
                    count += 1;
                }
                return Ok(count >= *least);
            }
            Item::Look(wanted, one) => {
                let there = self.item(one, &mut Vec::new())?;
                self.at = from;
                return Ok(there == *wanted);
            }
            Item::Must(kind) => {
                let token = self.token()?;
                if token.kind != *kind {
                    let sign = SIGNS.iter().find(|(sign, _)| sign == kind).map_or("", |(_, text)| text);
                    return Err(Stop::Wrong(Wrong::new(token.line, format!("expected '{sign}'"))));
                }
                self.at += 1;
            }
            Item::Cut => {}
        }
        Ok(true)
    }

    /// What a rule makes of its parts, or the mistake that it names.
    fn then(&mut self, then: &'static str, from: usize, parts: Vec<Part>, named: &[(char, Part)]) -> Got<Option<Part>> {
        let all: &'a [Token] = &self.tokens.all;
        let find = |name: char| named.iter().find(|(n, _)| *n == name).map(|(_, part)| part);
        let line = |part: &Part| all.get(part.from).map_or(0, |t| t.line);
        let made = |kind: &'static str, parts: Vec<Part>| Ok(Some(Part { from, kind, inner: parts.into() }));
        let wrong = |line: u32, text: String| Err(Stop::Wrong(Wrong::new(line, text)));
        let a = find('a').cloned().unwrap_or(Part { from, kind: "", inner: Rc::new([]) });
        let is_old = matches!(self.word(a.from), "print" | "exec") && a.kind == "name";
        if let Some(kind) = then.strip_prefix('#') {
            return made(kind, parts);
        }
        if let Some(kind) = then.strip_prefix('?') {
            return if parts.len() > 1 { made(kind, parts) } else { Ok(parts.into_iter().next()) };
        }
        if let Some((sign, text)) = then.split_once(' ') {
            let place = match sign {
                "." => self.reached(),
                ">" => self.token()?.line,
                _ => line(sign.chars().nth(1).and_then(find).unwrap_or(&a)),
            };
            let text = text.replace("{a}", a.kind).replace("{text a}", self.word(a.from));
            return wrong(place, text.replace("{line a}", &line(&a).to_string()));
        }
        match then {
            "" => match parts.len() {
                1 => Ok(parts.into_iter().next()),
                _ => made("", parts),
            },
            "tuple" => {
                let comma = all[self.at - 1].kind == T::Comma;
                if comma || parts.len() > 1 { made("tuple", parts) } else { Ok(parts.into_iter().next()) }
            }
            "last" | "target" => {
                let kind = parts.last().map_or("", |part| part.kind);
                if then == "target" && !matches!(kind, "attribute" | "subscript") {
                    return Ok(None);
                }
                if parts.len() == 1 { Ok(parts.into_iter().next()) } else { made(kind, Vec::new()) }
            }
            "comparison" | "args" | "patterns" => made(then, parts),
            "strings" => {
                let (mut kind, mut inside, mut bytes) = ("literal", 0, Vec::new());
                for at in from..self.at {
                    let string = Literal::of(self.word(at));
                    match all[at].kind {
                        T::FStart => {
                            if inside == 0 {
                                kind = if string.has('t') { "t-string expression" } else { "f-string expression" };
                            }
                            bytes.extend((inside == 0).then_some(false));
                            inside += 1;
                        }
                        T::FEnd => inside -= 1,
                        T::Text if inside == 0 => {
                            if let Err(no) = string.says() {
                                let place = if string.has('b') { all[at].line } else { self.reached() };
                                return wrong(place, no);
                            }
                            bytes.push(string.has('b'));
                        }
                        _ => {}
                    }
                }
                if bytes.iter().any(|b| *b != bytes[0]) {
                    return wrong(self.reached(), "cannot mix bytes and nonbytes literals".into());
                }
                made(kind, Vec::new())
            }
            "fstring" => {
                let mut raw = Vec::new(); // of this one and of those inside it
                for at in from..self.at {
                    match all[at].kind {
                        T::FStart => raw.push(Literal::of(self.word(at)).has('r')),
                        T::FEnd => drop(raw.pop()),
                        T::FMiddle => {
                            if let Err(no) = unescape(self.word(at), raw.last() == Some(&true)) {
                                return wrong(self.reached(), no);
                            }
                        }
                        _ => {}
                    }
                }
                made("", Vec::new())
            }
            "conversion" => {
                let (sign, name) = (&all[a.from], find('b').map_or(a.from, |b| b.from));
                if all[name].start != sign.end {
                    return wrong(sign.line, "f-string: conversion type must come right after the exclamation mark".into());
                }
                let word = self.word(name);
                if matches!(word, "s" | "r" | "a") {
                    return made("", Vec::new());
                }
                wrong(sign.line, format!("f-string: invalid conversion character {}: expected 's', 'r', or 'a'", quoted(word)))
            }
            "legacy" if is_old => {
                let word = self.word(a.from);
                wrong(line(&a), format!("Missing parentheses in call to '{word}'. Did you mean {word}(...)?"))
            }
            "comma" if !is_old && all[self.at - 1].level > 0 => {
                wrong(line(&a), "invalid syntax. Perhaps you forgot a comma?".into())
            }
            "assign" | "delete" | "loop" => match no_target(&a, then) {
                Some(part) => {
                    let verb = if then == "delete" { "delete" } else { "assign to" };
                    wrong(line(part), format!("cannot {verb} {}", part.kind))
                }
                None => Ok(None),
            },
            "generator" => match a.inner.iter().filter(|part| !matches!(part.kind, "=" | "**")).collect::<Vec<_>>()[..] {
                [_, .., last] => wrong(line(last), "Generator expression must be parenthesized".into()),
                _ => Ok(None),
            },
            "order" => {
                let stars = a.inner.iter().any(|part| part.kind == "**");
                let what = if stars { "keyword argument unpacking" } else { "keyword argument" };
                wrong(self.reached(), format!("positional argument follows {what}"))
            }
            _ => Ok(None), // it fits, but is no mistake, and Python then tries no other way either
        }
    }
}

/// The part of it that cannot get a value or be deleted.
fn no_target<'p>(part: &'p Part, how: &str) -> Option<&'p Part> {
    match part.kind {
        "tuple" | "list" => part.inner.iter().find_map(|one| no_target(one, how)),
        "starred" if how != "delete" => part.inner.first().and_then(|one| no_target(one, how)),
        "comparison" if how == "loop" => {
            if part.inner.get(1).is_some_and(|sign| sign.kind == "in") { no_target(&part.inner[0], how) } else { None }
        }
        "name" | "subscript" | "attribute" => None,
        _ => Some(part),
    }
}
