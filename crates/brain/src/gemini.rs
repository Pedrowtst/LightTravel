// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! A model of Google. It thinks for people who have no key for Claude, because the one for Google can be free.

use std::sync::Arc;
use std::thread::sleep;
use std::time::Duration;

use serde_json::{Value, json};

use crate::pieces::Events;
use crate::{Call, Mind, Outcome, PAUSES, Part, Reply, Said, Thought, Trouble, Used, Wire, first};

const PICTURES: usize = 3; // Google asks the full price for old ones each time
const REMEMBERED: usize = 12; // sentences of a conversation that has been tidied up

pub struct Gemini {
    wire: Arc<dyn Wire>,
    model: String,
    path: String,
    /// What stands behind the conversation.
    behind: String,
    talk: Vec<Value>,
    /// The calls that nobody has answered yet: the number and the tool.
    open: Vec<(String, String)>,
    said: Vec<(&'static str, String)>,
    calls: usize,
}

impl Gemini {
    pub fn new(wire: Arc<dyn Wire>, model: &str, thinking: &str, instructions: &str, tools: &Value) -> Gemini {
        let tools = tools.as_array().into_iter().flatten().map(|tool| {
            json!({
                "name": tool["name"],
                "description": tool["description"],
                "parameters_json_schema": tool["inputSchema"],
            })
        });
        let level = match thinking {
            "low" | "medium" | "high" => thinking.to_uppercase(),
            _ => "MINIMAL".into(),
        };
        Gemini {
            wire,
            model: model.to_owned(),
            path: format!("/v1beta/models/{model}:streamGenerateContent?alt=sse"),
            behind: format!(
                r#", "systemInstruction": {}, "tools": [{}], "generationConfig": {}}}"#,
                json!({"parts": [{"text": instructions}]}),
                json!({"functionDeclarations": tools.collect::<Vec<_>>()}),
                json!({"thinkingConfig": {"thinking_level": level}}),
            ),
            talk: vec![],
            open: vec![],
            said: vec![],
            calls: 0,
        }
    }

    fn push(&mut self, parts: Vec<Value>) {
        match self.talk.last_mut().filter(|last| last["role"] == "user") {
            Some(last) => last["parts"].as_array_mut().into_iter().for_each(|all| all.extend(parts.iter().cloned())),
            None => self.talk.push(json!({"role": "user", "parts": parts})),
        }
        let pictures = self.talk.iter_mut().filter_map(|message| message["parts"].as_array_mut()).flatten();
        let mut pictures: Vec<_> = pictures.filter(|part| !part["inlineData"].is_null()).collect();
        let old = pictures.len().saturating_sub(PICTURES);
        pictures.drain(..old).for_each(|part| *part = json!({"text": "(an older picture)"}));
    }
}

fn part(part: Part) -> Value {
    match part {
        Part::Words(text) => json!({"text": text}),
        Part::Picture(data) => json!({"inlineData": {"mimeType": "image/jpeg", "data": data}}),
    }
}

fn result(id: &str, tool: &str, parts: Vec<Part>) -> Vec<Value> {
    let (mut words, mut pictures) = (vec![], vec![]);
    for one in parts {
        match one {
            Part::Words(text) => words.push(text),
            Part::Picture(_) => pictures.push(part(one)),
        }
    }
    let words = if words.is_empty() { "The person stopped this.".into() } else { words.join("\n") };
    let mut reply = json!({"name": tool, "response": {"result": words}});
    if !id.starts_with("own-") {
        reply["id"] = id.into();
    }
    let mut all = vec![json!({"functionResponse": reply})];
    all.extend(pictures);
    all
}

impl Mind for Gemini {
    fn hear(&mut self, parts: Vec<Part>) {
        let mut all: Vec<_> = self.open.drain(..).flat_map(|(id, tool)| result(&id, &tool, vec![])).collect();
        if self.talk.is_empty() && !self.said.is_empty() {
            let lines: Vec<_> = self.said.iter().map(|(who, what)| format!("{who}: {what}")).collect();
            all.push(json!({"text": format!("What was said before:\n{}", lines.join("\n"))}));
        }
        if let Some(Part::Words(words)) = parts.iter().rev().find(|part| matches!(part, Part::Words(_))) {
            self.said.push(("The person", words.clone()));
        }
        all.extend(parts.into_iter().map(part));
        self.push(all);
    }

    fn learn(&mut self, outcomes: Vec<Outcome>, more: Vec<Part>) {
        self.open.retain(|(id, _)| outcomes.iter().all(|outcome| outcome.id != *id));
        let mut all: Vec<_> = outcomes.into_iter().flat_map(|o| result(&o.id, &o.tool, o.parts)).collect();
        all.extend(self.open.drain(..).flat_map(|(id, tool)| result(&id, &tool, vec![])));
        all.extend(more.into_iter().map(part));
        self.push(all);
    }

    fn think(&mut self, tell: &mut dyn FnMut(Said) -> bool) -> Result<Thought, Trouble> {
        let talk = serde_json::to_string(&self.talk).unwrap_or_default();
        let body = format!(r#"{{"contents": {talk}{}"#, self.behind);
        let mut pauses = PAUSES.into_iter();
        loop {
            let (mut parts, mut thought, mut events) = (vec![], Thought::default(), Events::default());
            let (mut told, mut stopped, mut calls) = (false, false, self.calls);
            let reply = self.wire.ask(&self.path, &body, &mut |piece| {
                events.add(piece, |event| {
                    let used = &event["usageMetadata"];
                    let count = |name: &str| used[name].as_u64().unwrap_or(0);
                    if used.is_object() {
                        let again = count("cachedContentTokenCount");
                        let written = count("candidatesTokenCount") + count("thoughtsTokenCount");
                        thought.used = Used { read: count("promptTokenCount") - again, again, written };
                    }
                    for new in event["candidates"][0]["content"]["parts"].as_array().into_iter().flatten() {
                        parts.push(new.clone());
                        let mut goes_on = true;
                        if new["functionCall"].is_object() {
                            calls += 1;
                            let (call, number) = (&new["functionCall"], thought.calls.len());
                            let tool = call["name"].as_str().unwrap_or_default().to_owned();
                            let id = call["id"].as_str().map_or(format!("own-{calls}"), str::to_owned);
                            let args = if call["args"].is_object() { call["args"].clone() } else { json!({}) };
                            goes_on = tell(Said::Begins);
                            if let Some(about) = args["about"].as_str() {
                                goes_on = goes_on && tell(Said::About(about.to_owned()));
                            }
                            for (i, step) in args["steps"].as_array().into_iter().flatten().enumerate() {
                                goes_on = goes_on && tell(Said::Step(number, i, step.clone()));
                            }
                            thought.calls.push(Call { id, tool, args: Some(args) });
                        } else if let Some(text) = new["text"].as_str().filter(|_| new["thought"] != true) {
                            thought.words += text;
                            goes_on = tell(Said::Words(text.to_owned()));
                        }
                        told = true;
                        stopped |= !goes_on;
                    }
                    !stopped
                })
            });
            let trouble = match reply {
                _ if stopped => return Err(Trouble::Stopped),
                Ok(reply) if reply.status == 200 && !parts.is_empty() => {
                    self.calls = calls;
                    self.open = thought.calls.iter().map(|call| (call.id.clone(), call.tool.clone())).collect();
                    if thought.calls.is_empty() && !thought.words.trim().is_empty() {
                        self.said.push(("You", thought.words.trim().to_owned()));
                    }
                    self.said.drain(..self.said.len().saturating_sub(REMEMBERED));
                    self.talk.push(json!({"role": "model", "parts": parts}));
                    return Ok(thought);
                }
                Ok(reply) if reply.status == 200 => Trouble::Line("there was nothing in the answer".into()),
                Ok(reply) => why(&reply),
                Err(broken) => Trouble::Line(broken),
            };
            match pauses.next().filter(|_| !told && matches!(trouble, Trouble::Line(_))) {
                Some(pause) => sleep(Duration::from_secs_f64(pause)),
                None => return Err(trouble),
            }
        }
    }

    fn tidy(&mut self) {
        (self.talk, self.open) = (vec![], vec![]);
    }

    fn name(&self) -> &str {
        &self.model
    }
}

fn why(reply: &Reply) -> Trouble {
    let words = String::from_utf8_lossy(&reply.no).to_lowercase();
    match reply.status {
        401 | 403 => Trouble::Key("Google does not accept it".into()),
        400 if words.contains("api_key_invalid") || words.contains("api key not valid") => {
            Trouble::Key("Google does not know it".into())
        }
        429 if words.contains("per day") || words.contains("perday") => {
            Trouble::Limit("the free limit of Google for today".into())
        }
        429 => Trouble::Limit("the limit of Google for this minute".into()),
        status @ 400..=499 => Trouble::Senseless(first(&format!("{status} {words}"))),
        status => Trouble::Line(format!("{status}")),
    }
}
