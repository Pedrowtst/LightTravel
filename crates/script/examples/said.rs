// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Carries out programs from stdin and writes down everything that can be seen of them, for tests/compare_script.py.
//! Between two programs, and between two answers, stands a zero byte.

use std::cell::RefCell;
use std::io::{Read, Write};
use std::rc::Rc;
use std::time::Instant;

use lightsuit_script::{Args, End, Fault, Script, Steps, Thing, Value, World, briefly, in_words};

const WORDS: [&str; 9] = ["note", "print", "small", "look", "thing", "fail", "end", "spots", "echo"];

/// The same words as in the Python script.
struct Desk {
    said: Vec<String>,
    looks: u32,
    began: Instant,
}

struct Spot {
    x: f64,
    y: f64,
    color: Rc<str>,
}

impl Thing for Spot {
    fn kind(&self) -> &'static str {
        "Spot"
    }
    fn part(&self, name: &str) -> Option<Value> {
        Some(match name {
            "x" => Value::Float(self.x),
            "y" => Value::Float(self.y),
            "width" => Value::Int(20),
            "color" => Value::from(&*self.color),
            _ => return None,
        })
    }
    fn shown(&self) -> String {
        format!("<{} at {},{}>", self.color, in_words(&Value::Float(self.x)), in_words(&Value::Float(self.y)))
    }
    fn place(&self) -> (f64, f64) {
        (self.x, self.y)
    }
}

fn spot(x: f64, y: f64, color: &str) -> Value {
    Value::thing(Spot { x, y, color: color.into() })
}

fn shown(value: &Value) -> String {
    format!("{} ~ {}", in_words(value), briefly(value))
}

impl World for Desk {
    fn over(&mut self) -> Result<bool, Fault> {
        Ok(self.began.elapsed().as_secs() >= 5)
    }

    fn call(&mut self, word: usize, args: Args, steps: &mut Steps) -> Result<Value, Fault> {
        let given = args.given;
        let number = |value: &Value| value.as_f64().ok_or_else(|| Fault::new("that is no number"));
        match WORDS[word] {
            "note" | "print" => {
                let line = given.iter().map(shown).collect::<Vec<_>>().join(" | ");
                self.said.push(format!("note: {line}"));
                Ok(Value::None)
            }
            "small" => match &given[0] {
                Value::Int(value) if value.abs() > 1000 => Ok(Value::Int(value.rem_euclid(1000))),
                Value::Float(value) if value.abs() > 1000.0 => Ok(Value::Float(value.rem_euclid(1000.0))),
                Value::Int(_) | Value::Float(_) | Value::Bool(_) => Ok(given[0].clone()),
                other => Err(Fault::new(format!("bad operand type for abs(): '{}'", other.kind()))),
            },
            "look" => {
                self.looks += 1;
                steps.rest();
                if self.looks > 40 { Err(Fault::over("the time is up")) } else { Ok(Value::Bool(self.looks <= 5)) }
            }
            "thing" => {
                args.check("thing", "x, y, color", 2, 3)?;
                let color = args.get(2, "color").and_then(Value::as_str).unwrap_or("#ff0000");
                let part = |at, name| number(args.get(at, name).unwrap_or(&Value::None));
                Ok(spot(part(0, "x")?, part(1, "y")?, color))
            }
            "spots" => Ok(Value::list((0..12).map(|n| spot(f64::from(n * 37 % 100), f64::from(n * 53 % 70), "#00ff00")).collect())),
            "fail" => Err(Fault::new(given.first().and_then(Value::as_str).unwrap_or("no reason"))),
            "end" => Err(Fault::over(given.first().map_or(String::new(), in_words))),
            _ => Ok(given.first().cloned().unwrap_or(Value::None)),
        }
    }
}

fn sorted(names: impl IntoIterator<Item = impl AsRef<str>>, between: &str) -> String {
    let mut names: Vec<String> = names.into_iter().map(|name| name.as_ref().into()).collect();
    names.sort();
    names.join(between)
}

fn everything(source: &str, memory: &RefCell<Value>) -> String {
    let script = match Script::new(source) {
        Ok(script) => script,
        Err(no) => return format!("!! {no}"),
    };
    let mut out = vec![
        format!("title: {}", script.title),
        format!("texts: {}", sorted(script.texts.iter().map(|text| text.replace('\n', " ")), "|")),
        format!("names: {}; functions: {}", sorted(script.names.iter().filter(|name| WORDS.contains(&&***name)), ","), sorted(&script.functions, ",")),
        format!("unused: {}; begun: {}", script.unused.join(","), script.begun),
    ];
    let mut known = WORDS.to_vec();
    known.extend(["width", "memory"]);
    out.push(format!("check: {}", script.check(&known).err().unwrap_or("fine".into())));
    let mut words: Vec<(Rc<str>, Value)> = WORDS.iter().enumerate().map(|(at, name)| ((*name).into(), Value::word(name, at))).collect();
    words.push(("width".into(), Value::Int(300)));
    words.push(("memory".into(), memory.borrow().clone()));
    words.push(("time".into(), Value::module(vec![("time".into(), Value::word("look", 3)), ("sleep".into(), Value::word("echo", 8))])));
    let mut desk = Desk { said: Vec::new(), looks: 0, began: Instant::now() };
    let run = script.run(words, &mut desk);
    out.append(&mut desk.said);
    out.push(match run.end {
        End::Done => "end: done".into(),
        End::Trouble(text) => format!("end: {text}"),
        End::Over(text) => format!("over: {text}"),
    });
    out.push(format!("broke: {}; left: {}", run.broke, run.left));
    out.push(format!("values: {}", run.values.iter().map(|(name, value)| format!("{name} = {}", shown(value))).collect::<Vec<_>>().join("; ")));
    out.join("\n")
}

fn main() {
    let mut all = String::new();
    std::io::stdin().read_to_string(&mut all).expect("programs as UTF-8");
    let mut out = std::io::stdout().lock();
    for source in all.split('\0') {
        let memory = RefCell::new(Value::dict(Default::default()));
        write!(out, "{}\0", everything(source, &memory)).expect("somebody who reads");
    }
}
