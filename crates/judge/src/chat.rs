// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Any chat model: Ollama, LM Studio, vLLM, Groq, OpenAI and so on.

use std::sync::Mutex;
use std::time::Duration;

use lighttravel_eyes::norm;
use lighttravel_web::Client;
use serde::{Deserialize, Serialize};

use crate::map::Map;
use crate::question::{checked, needed, post, were_apart};
use crate::{Apart, Choice, Judge, TIMEOUT, Trouble};

const TASK: &str = "You control a mouse. You get a rule and the words now on the screen, row by row. ";

pub struct Chat {
    name: String,
    model: String,
    web: Client,
    way: Mutex<Way>,
}

/// Services disagree on the options. The first set that is not refused stays in use.
#[derive(Clone, Copy)]
struct Way {
    options: usize,
    room: u32, // tokens for a model that thinks before it answers
}

/// Whether the limit has the newer name, whether chance is off, and whether thinking is.
const OPTIONS: [(bool, bool, bool); 4] =
    [(false, true, true), (true, false, true), (false, true, false), (true, false, false)];

#[derive(Serialize)]
struct Request<'a> {
    model: &'a str,
    messages: [Message<'a>; 2],
    #[serde(skip_serializing_if = "Option::is_none")]
    max_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_completion_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning_effort: Option<&'a str>,
}

#[derive(Serialize)]
struct Message<'a> {
    role: &'a str,
    content: &'a Content,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Content {
    Text(String),
    Parts([Part; 2]),
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Part {
    Text { text: String },
    ImageUrl { image_url: Address },
}

#[derive(Serialize)]
struct Address {
    url: String,
}

impl Content {
    fn with_picture(text: String, view: &Map) -> Content {
        let image_url = Address { url: format!("data:image/jpeg;base64,{}", view.packed()) };
        Content::Parts([Part::Text { text }, Part::ImageUrl { image_url }])
    }
}

#[derive(Deserialize)]
struct Answer {
    choices: Vec<Said>,
}

#[derive(Deserialize)]
struct Said {
    message: Words,
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct Words {
    content: Option<String>,
}

impl Chat {
    pub fn new(url: &str, model: &str, key: &str) -> Chat {
        let whole = format!("{url}/");
        let here = ["127.0.0.1", "localhost", "[::1]"]
            .iter()
            .any(|host| [':', '/'].iter().any(|end| whole.contains(&format!("//{host}{end}"))));
        let bearer = format!("Bearer {key}");
        let headers: &[(&str, &str)] = if key.is_empty() { &[] } else { &[("Authorization", &bearer)] };
        let timeout = if here { Duration::from_secs(60) } else { TIMEOUT }; // a local model may have to load first
        Chat {
            name: if here { format!("{model} on this computer") } else { model.into() },
            model: model.into(),
            web: Client::chosen(url.trim_end_matches('/'), headers, timeout),
            way: Mutex::new(Way { options: 0, room: 0 }),
        }
    }

    fn say(&self, task: &str, text: &Content, tokens: u32) -> Result<String, Trouble> {
        let task = Content::Text(task.into());
        loop {
            let way = *self.way.lock().unwrap();
            let (newer, no_chance, no_thinking) = OPTIONS[way.options];
            let limit = Some(tokens + way.room);
            let request = Request {
                model: &self.model,
                messages: [Message { role: "system", content: &task }, Message { role: "user", content: text }],
                max_tokens: limit.filter(|_| !newer),
                max_completion_tokens: limit.filter(|_| newer),
                temperature: no_chance.then_some(0),
                reasoning_effort: no_thinking.then_some("none"),
            };
            let reply = post(&self.web, "/chat/completions", &request)?;
            if reply.status == 400 && way.options + 1 < OPTIONS.len() {
                let mut now = self.way.lock().unwrap();
                now.options = now.options.max(way.options + 1); // another question may have found that out as well
                continue;
            }
            let answer = needed(checked::<Answer>(&reply)?.choices.into_iter().next())?;
            let said = answer.message.content.unwrap_or_default();
            if !said.is_empty() || way.room > 0 || answer.finish_reason.as_deref() != Some("length") {
                return Ok(said);
            }
            self.way.lock().unwrap().room = 2000;
        }
    }

    /// The option that it said, word for word.
    fn one_of(said: &str, options: &[String]) -> Option<Choice> {
        let said = norm(said);
        let found = options.iter().find(|option| norm(option) == said).filter(|found| !found.is_empty());
        found.map(|found| Choice::of([[found.as_str()]], 1.0))
    }
}

/// It said clearly that there is nothing, or something else.
fn none(clearly: bool) -> Choice {
    Choice::nothing(if clearly { 1.0 } else { 0.0 })
}

impl Judge for Chat {
    fn name(&self) -> &str {
        &self.name
    }

    fn warm(&self) {
        _ = self.ready();
    }

    fn ready(&self) -> Result<(), Trouble> {
        self.say("Reply with the word ready.", &Content::Text("Are you ready?".into()), 4).map(drop)
    }

    fn pick(&self, rule: &str, screen: &str, options: &[String]) -> Result<Choice, Trouble> {
        let task = format!("{TASK}Reply with only the exact words to click, or none.");
        let said = self.say(&task, &Content::Text(format!("Rule: {rule}\nScreen:\n{screen}")), 40)?;
        Ok(Chat::one_of(&said, options).unwrap_or_else(|| none(norm(&said) == "none")))
    }

    fn pairs(&self, rule: &str, screen: &str, options: &[String], apart: &Apart) -> Result<Choice, Trouble> {
        let task = format!("{TASK}Reply with every pair on its own line, as: first = second. Or reply none.");
        let text = Content::Text(format!("Rule: {rule}\nScreen:\n{screen}"));
        let said = self.say(&task, &text, 16 * options.len() as u32)?;
        let known = |words: &str| {
            let words = norm(words);
            options.iter().rfind(|option| norm(option) == words).map_or("", |option| option.as_str())
        };
        let (mut left, mut found): (Vec<&str>, Vec<[&str; 2]>) = (options.iter().map(String::as_str).collect(), vec![]);
        for line in said.split(is_line_end) {
            let (a, b) = line.split_once('=').unwrap_or((line, ""));
            let (a, b) = (known(a), known(b));
            if a != b && left.contains(&a) && left.contains(&b) && !were_apart(apart, a, b) {
                found.push([a, b]);
                left.retain(|other| *other != a && *other != b);
            }
        }
        let clearly = norm(&said) == "none";
        Ok(if found.is_empty() { none(clearly) } else { Choice::of(found, 1.0) })
    }

    fn find(&self, rule: &str, view: &Map) -> Result<Choice, Trouble> {
        let task = "You control a mouse. You get a rule and a picture with letters above it and numbers beside it. \
                    Reply with only the letter and the number of the field to click, such as C7, or none.";
        let said = self.say(task, &Content::with_picture(format!("Rule: {rule}"), view), 10)?;
        let said = said.trim_matches([' ', '.', '\n']).to_uppercase();
        let field = said.split_at_checked(1).map(|(column, row)| (column, row.trim()));
        let there = |(column, row): &(&str, &str)| {
            view.columns.iter().any(|name| name == column) && view.rows.iter().any(|name| name == row)
        };
        Ok(match field.filter(there) {
            Some((column, row)) => Choice::of([[format!("{column}{row}").as_str()]], 1.0),
            None => none(said == "NONE"),
        })
    }

    fn answer(&self, question: &str, options: &[String], view: &Map) -> Result<Choice, Trouble> {
        let task = "You get a picture and a question. Reply with only the exact words of the right option.";
        let text = format!("{question}\nOptions:\n{}", options.join("\n"));
        let said = self.say(task, &Content::with_picture(text, view), 40)?;
        Ok(Chat::one_of(&said, options).unwrap_or_else(|| none(false)))
    }
}

/// Whatever a model may take for the end of a line.
fn is_line_end(c: char) -> bool {
    matches!(c, '\n'..='\r' | '\x1c'..='\x1e' | '\u{85}' | '\u{2028}' | '\u{2029}')
}
