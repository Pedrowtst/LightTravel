// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Any chat model: Claude, Ollama, LM Studio, vLLM, Groq, OpenAI and so on.

use std::sync::Mutex;
use std::time::Duration;

use lighttravel_eyes::norm;
use lighttravel_web::Client;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::map::Map;
use crate::question::{checked, needed, post, were_apart};
use crate::{Apart, Choice, Judge, TIMEOUT, Trouble};

const TASK: &str = "You control a mouse. You get a rule and the words now on the screen, row by row. ";
const ANTHROPIC: &str = "https://api.anthropic.com";
const VERSION: &str = "2026-10-21";
/// Without this, Claude thinks about one question in ten, and needs twice as long for it.
const AT_ONCE: &str = " Answer at once, without thinking.";
const THOUGHTS: u32 = 2000; // tokens, if it thinks all the same

pub struct Chat {
    name: String,
    model: String,
    web: Client,
    speaks: Speaks,
}

enum Speaks {
    /// As the services of OpenAI do, and most others.
    Common(Mutex<Way>),
    /// Claude has a way of its own.
    Claude,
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
    Image { source: File }, // for Claude
}

#[derive(Serialize)]
struct Address {
    url: String,
}

#[derive(Serialize)]
struct File {
    #[serde(rename = "type")]
    kind: &'static str,
    media_type: &'static str,
    data: String,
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

#[derive(Deserialize)]
struct FromClaude {
    content: Vec<Block>,
}

/// Its thoughts have no text.
#[derive(Deserialize)]
struct Block {
    text: Option<String>,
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
            speaks: Speaks::Common(Mutex::new(Way { options: 0, room: 0 })),
        }
    }

    /// Claude, with its own key. Measured on 24 December 2026 with pictures of a grid in which one of 256 squares was lit:
    /// Sonnet 5.6 was right 96 times of 96, after 0.59 seconds on average. Haiku 5.5 was as quick, and right half of the time.
    pub fn claude(model: &str, key: &str) -> Chat {
        Chat::claude_at(ANTHROPIC, model, key)
    }

    pub(crate) fn claude_at(base: &str, model: &str, key: &str) -> Chat {
        let web = Client::new(base, &[("x-api-key", key), ("anthropic-version", VERSION)], TIMEOUT);
        Chat { name: "Claude".into(), model: model.into(), web, speaks: Speaks::Claude }
    }

    fn with_picture(&self, text: String, view: &Map) -> Content {
        let data = view.packed();
        let picture = match self.speaks {
            Speaks::Claude => Part::Image { source: File { kind: "base64", media_type: "image/jpeg", data } },
            Speaks::Common(_) => {
                Part::ImageUrl { image_url: Address { url: format!("data:image/jpeg;base64,{data}") } }
            }
        };
        Content::Parts([Part::Text { text }, picture])
    }

    fn say(&self, task: &str, text: &Content, tokens: u32) -> Result<String, Trouble> {
        match &self.speaks {
            Speaks::Common(way) => self.say_to_most(way, task, text, tokens),
            Speaks::Claude => self.say_to_claude(task, text, tokens),
        }
    }

    fn say_to_claude(&self, task: &str, text: &Content, tokens: u32) -> Result<String, Trouble> {
        // Only the small ones can do without any thought.
        let thinking = if self.model.contains("haiku") { "disabled" } else { "adaptive" };
        let request = json!({
            "model": self.model,
            "max_tokens": tokens + THOUGHTS,
            "thinking": {"type": thinking},
            "output_config": {"effort": "low"},
            "system": format!("{task}{AT_ONCE}"),
            "messages": [Message { role: "user", content: text }],
        });
        let blocks = checked::<FromClaude>(&post(&self.web, "/v1/messages", &request)?)?.content;
        Ok(blocks.into_iter().filter_map(|block| block.text).collect())
    }

    fn say_to_most(&self, ways: &Mutex<Way>, task: &str, text: &Content, tokens: u32) -> Result<String, Trouble> {
        let task = Content::Text(task.into());
        loop {
            let way = *ways.lock().unwrap();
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
                let mut now = ways.lock().unwrap();
                now.options = now.options.max(way.options + 1); // another question may have found that out as well
                continue;
            }
            let answer = needed(checked::<Answer>(&reply)?.choices.into_iter().next())?;
            let said = answer.message.content.unwrap_or_default();
            if !said.is_empty() || way.room > 0 || answer.finish_reason.as_deref() != Some("length") {
                return Ok(said);
            }
            ways.lock().unwrap().room = 2000;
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
        let said = self.say(task, &self.with_picture(format!("Rule: {rule}"), view), 10)?;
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
        let said = self.say(task, &self.with_picture(text, view), 40)?;
        Ok(Chat::one_of(&said, options).unwrap_or_else(|| none(false)))
    }
}

/// Whatever a model may take for the end of a line.
fn is_line_end(c: char) -> bool {
    matches!(c, '\n'..='\r' | '\x1c'..='\x1e' | '\u{85}' | '\u{2028}' | '\u{2029}')
}
