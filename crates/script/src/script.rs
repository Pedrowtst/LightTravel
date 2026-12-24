// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! A script that has been read and understood. What it can see and do comes with run().

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::World;
use crate::compare::equal;
use crate::compile::{Code, compile, is_module};
use crate::fault::Why;
use crate::heap;
use crate::number::one;
use crate::parse::parse;
use crate::run::Machine;
use crate::table::Map;
use crate::token::Wrong;
use crate::tree::*;
use crate::value::Value;
use crate::words::{MODULES, set_of, usual};

const LONGEST: usize = 16_000; // letters in a script

pub struct Script {
    /// Its first line, if that is a comment.
    pub title: String,
    /// Those that can stand for something, such as a key.
    pub texts: Vec<String>,
    /// Every name that is used in it.
    pub names: HashSet<Rc<str>>,
    pub functions: HashSet<Rc<str>>,
    /// The functions that nothing calls.
    pub unused: Vec<String>,
    /// The one that it begins with, when nothing calls that one either and it is clear that it was meant.
    pub begun: String,
    read: Vec<(u32, Rc<str>)>, // names and where they are read
    own: HashSet<Rc<str>>,
    given: HashMap<Rc<str>, Value>, // what the script itself says and never changes
    code: Rc<Code>,
}

/// How a script ended, in words for the AI that wrote it.
#[derive(Clone, Debug, PartialEq)]
pub enum End {
    Done,
    Trouble(String),
    /// Although nothing is wrong with it. The text is what the host has said.
    Over(String),
}

/// What is left of a script when it has run.
pub struct Run {
    pub end: End,
    /// The line of the break that ended its last loop, if one did.
    pub broke: u32,
    /// How many steps it still had.
    pub left: i64,
    /// What its names stand for now, except for what anyone can read in the script.
    pub values: Vec<(Rc<str>, Value)>,
}

impl Script {
    /// The error says what is wrong with it, and where.
    pub fn new(source: &str) -> Result<Script, String> {
        Self::understand(source).map_err(|Wrong { line, text }| {
            let end = if text.ends_with('?') { "" } else { "." };
            if line > 0 { format!("Line {line}: {text}{end}") } else { format!("{text}{end}") }
        })
    }

    fn understand(source: &str) -> Result<Script, Wrong> {
        if source.chars().count() > LONGEST {
            return Err(Wrong::new(0, format!("The script is longer than {LONGEST} characters")));
        }
        let mut tree = parse(&source.replace("\r\n", "\n").replace('\r', "\n"))?;
        let first = source.trim_start().lines().next().unwrap_or("");
        let title = if first.starts_with('#') {
            first.trim_matches(['#', ' ']).split_whitespace().collect::<Vec<_>>().join(" ")
        } else {
            String::new()
        };

        let everything = walk(tree.iter().map(Node::Stmt));
        let mere = mere_words(&everything);
        let mut script = Script {
            title,
            texts: Vec::new(),
            names: HashSet::new(),
            functions: HashSet::new(),
            unused: Vec::new(),
            begun: String::new(),
            read: Vec::new(),
            own: HashSet::new(),
            given: HashMap::new(),
            code: Rc::default(),
        };
        let mut made: HashMap<Text, usize> = HashMap::new();
        for node in &everything {
            match node {
                Node::Expr(e) => match &e.kind {
                    Kind::Constant(Const::Text(text)) if !mere.contains(&Rc::as_ptr(e)) => {
                        script.texts.push(text.to_string())
                    }
                    Kind::Name(name, stores) => {
                        script.names.insert(name.clone());
                        if *stores {
                            *made.entry(name.clone()).or_default() += 1
                        } else {
                            script.read.push((e.line, name.clone()))
                        }
                    }
                    Kind::Lambda(def) => script.own.extend(def.params.iter().map(|param| param.name.clone())),
                    _ => {}
                },
                Node::Stmt(s) => match &s.kind {
                    Do::Def(def) => {
                        script.functions.insert(def.name.clone());
                        script.own.extend(def.params.iter().map(|param| &param.name).chain([&def.name]).cloned());
                    }
                    Do::Try { rescues, .. } => script.own.extend(rescues.iter().filter_map(|one| one.name.clone())),
                    Do::Import(names) | Do::From(_, names) => {
                        script.own.extend(names.iter().map(|(_, own)| own.clone()))
                    }
                    _ => {}
                },
            }
        }
        script.read.sort();
        script.own.extend(made.keys().cloned());
        for part in &tree {
            if let Do::Assign(targets, value) = &part.kind
                && let Kind::Name(name, _) = &targets[0].kind
                && made.get(name) == Some(&1)
                && let Some(value) = literal(value)
            {
                script.given.insert(name.clone(), value);
            }
        }
        check_imports(&everything, &script.names)?;
        let (unused, begin) = beginning(&tree, &everything)?;
        script.unused = unused;
        if let Some((line, name)) = begin {
            script.begun = name.to_string();
            let what = Rc::new(Expr { line, deep: 1, kind: Kind::Name(name, false) });
            let call = Rc::new(Expr { line, deep: 2, kind: Kind::Call(what, Vec::new(), Vec::new()) });
            tree.push(Stmt { line, kind: Do::Expr(call) });
        }
        script.code = Rc::new(compile(&tree));
        Ok(script)
    }

    /// Finds a name that nothing makes now, and not only when its line is reached. words are those of the host.
    pub fn check(&self, words: &[&str]) -> Result<(), String> {
        let usual = usual();
        for (line, name) in &self.read {
            if !words.contains(&&**name) && !self.own.contains(name) && !usual.iter().any(|(known, _)| known == name) {
                return Err(format!(
                    "Line {line}: “{name}” is not known here. To see and to act there are: {}.",
                    words.join(" ")
                ));
            }
        }
        Ok(())
    }

    /// Carries it out once, from top to bottom. words are those of the host, and go before those of the language.
    pub fn run(&self, words: Vec<(Rc<str>, Value)>, world: &mut dyn World) -> Run {
        let mut all = usual();
        all.retain(|(name, _)| !words.iter().any(|(own, _)| own == name));
        all.extend(words);
        let mut machine = Machine::new(self.code.clone(), all, world);
        let end = match machine.play().map_err(|fault| fault.into_why()) {
            Ok(()) => End::Done,
            Err(Why::Trouble(text, _) | Why::Endless(text)) => End::Trouble(text),
            Err(Why::Over(text) | Why::Said(text, _)) => End::Over(text),
        };
        let values = machine
            .names()
            .filter(|(name, value)| self.is_news(name, value))
            .map(|(name, value)| (name.clone(), value.clone()));
        let run = Run { end, broke: machine.broke, left: machine.steps.left(), values: values.collect() };
        drop(machine);
        heap::clean_up();
        run
    }

    fn is_news(&self, name: &Rc<str>, value: &Value) -> bool {
        let as_written = self.given.get(name).is_some_and(|given| equal(given, value).unwrap_or(false));
        !as_written && !value.is_callable() && !matches!(value, Value::Module(_))
    }
}

/// One module that is not there does no harm as long as nothing uses it.
fn check_imports(everything: &[Node], names: &HashSet<Text>) -> Result<(), Wrong> {
    for node in everything {
        let Node::Stmt(s) = node else { continue };
        let is_missing =
            |module: &str, own: &str| !is_module(module) && names.contains(own.split('.').next().unwrap_or(""));
        let missing = match &s.kind {
            Do::Import(modules) => modules.iter().any(|(module, own)| is_missing(module, own)),
            Do::From(module, parts) => parts.iter().any(|(_, own)| is_missing(module, own)),
            _ => false,
        };
        if missing {
            return Err(Wrong::new(s.line, format!("only {MODULES} can be imported here")));
        }
    }
    Ok(())
}

/// The texts that can only be there to put others together, to take them apart or to be read, such as ": ".
fn mere_words(everything: &[Node]) -> HashSet<*const Expr> {
    let (mut found, mut joined, mut shown): (Vec<&E>, Vec<&E>, Vec<&E>) = Default::default();
    for node in everything {
        let Node::Expr(e) = node else { continue };
        match &e.kind {
            Kind::Joined(parts) => joined.extend(parts),
            Kind::Two(a, Two::Add, b) => joined.extend([a, b]),
            Kind::Call(what, given, _) => match &what.kind {
                Kind::Name(name, _) if matches!(&**name, "note" | "print" | "stop") => shown.extend(given),
                Kind::Attribute(holder, name) => {
                    joined.push(holder);
                    if matches!(
                        &**name,
                        "split" | "replace" | "strip" | "lstrip" | "rstrip" | "startswith" | "endswith"
                    ) {
                        found.extend(given);
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
    while let Some(part) = shown.pop() {
        found.push(part);
        if !matches!(part.kind, Kind::Call(..)) {
            part.kind.children(&mut |child| shown.push(child)); // but a call in it can press something: note(press("up"))
        }
    }
    // A letter that is joined to others may well be a key: path + "w" remembers a way.
    let is_word = |text: &str| !text.is_empty() && text.chars().all(char::is_alphanumeric);
    found.extend(joined.into_iter().filter(|e| matches!(&e.kind, Kind::Constant(Const::Text(text)) if !is_word(text))));
    found.into_iter().map(Rc::as_ptr).collect()
}

type Beginning = (Vec<String>, Option<(u32, Text)>);

/// The functions that nothing calls, and the one that it has to begin with.
///
/// Many models put everything into def run() and leave it at that, as if somebody else would call it. When a script
/// does nothing but define, that is what it means, so the call is added.
fn beginning(tree: &[Stmt], everything: &[Node]) -> Result<Beginning, Wrong> {
    let reads = |nodes: &[Node], wanted: &Text| {
        nodes
            .iter()
            .filter(
                |node| matches!(node, Node::Expr(e) if matches!(&e.kind, Kind::Name(name, false) if name == wanted)),
            )
            .count()
    };
    let mut unused: Vec<(u32, &Rc<Def>)> = Vec::new();
    for (at, part) in tree.iter().enumerate() {
        let Do::Def(def) = &part.kind else { continue };
        let is_last =
            !tree[at + 1..].iter().any(|other| matches!(&other.kind, Do::Def(other) if other.name == def.name));
        // One that calls only itself is not called.
        if is_last && reads(everything, &def.name) == reads(&walk([Node::Stmt(part)]), &def.name) {
            unused.push((part.line, def));
        }
    }
    let defines = |part: &Stmt| match &part.kind {
        Do::Def(_) | Do::Import(_) | Do::From(..) | Do::Assign(..) | Do::Note | Do::Pass => true,
        Do::Expr(e) => matches!(e.kind, Kind::Constant(_)),
        _ => false,
    };
    if unused.is_empty() || !tree.iter().all(defines) {
        return Ok((unused.iter().map(|(_, def)| def.name.to_string()).collect(), None));
    }
    let ready: Vec<_> =
        unused.iter().filter(|(_, def)| def.params.iter().all(|param| param.preset.is_some())).collect();
    if let [(line, def)] = ready[..] {
        return Ok((Vec::new(), Some((*line, def.name.clone()))));
    }
    let them = if ready.is_empty() { unused.iter().collect() } else { ready };
    let calls: Vec<String> = them.iter().map(|(_, def)| format!("{}()", def.name)).collect();
    let line = unused[unused.len() - 1].0;
    Err(Wrong::new(
        line,
        format!("nothing calls {}, so nothing would happen. Do it in the last line", calls.join(" or ")),
    ))
}

/// The value of something that is only written down, such as [1, "a"].
fn literal(e: &E) -> Option<Value> {
    let all = |them: &[E]| them.iter().map(literal).collect::<Option<Vec<Value>>>();
    Some(match &e.kind {
        Kind::Constant(value) => value.into(),
        Kind::Tuple(them) => Value::tuple(all(them)?),
        Kind::List(them) => Value::list(all(them)?),
        Kind::Set(them) => Value::set(set_of(&Value::list(all(them)?)).ok()?),
        Kind::Dict(entries) => {
            let mut map = Map::default();
            for (key, value) in entries {
                map.put(literal(key)?, literal(value)?).ok()?;
            }
            Value::dict(map)
        }
        Kind::One(how @ (One::Plus | One::Minus), inner) => one(*how, &literal(inner)?).ok()?,
        _ => return None,
    })
}
