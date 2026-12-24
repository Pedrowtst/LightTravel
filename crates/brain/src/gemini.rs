// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! A model of Google. It thinks for people who have no key for Claude, because the one for Google can be free.

use std::sync::Arc;
use std::thread::sleep;
use std::time::Duration;

use serde_json::{Value, json};

use crate::pieces::Events;
use crate::point::Point;
use crate::{Call, Mind, Outcome, PAUSES, Part, Reply, Said, Thought, Trouble, Used, Wire, first, left_open};

const PICTURES: usize = 3; // Google asks the full price for old ones each time
const LONG: u64 = 30_000; // tokens, after which one that thinks begins a new conversation

pub struct Gemini {
    wire: Arc<dyn Wire>,
    name: String,
    thinks: bool,
    path: String,
    /// What stands behind the conversation.
    behind: String,
    talk: Vec<Value>,
    /// The calls that nobody has answered yet: the number and the tool.
    open: Vec<(String, String)>,
    calls: usize,
    /// How long the conversation was the last time, in tokens.
    long: u64,
    point: Point,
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
        let thinks = ["low", "medium", "high"].contains(&thinking);
        let level = if thinks { thinking.to_uppercase() } else { "MINIMAL".into() };
        Gemini {
            wire,
            name: if thinks { format!("{model}, {thinking}") } else { model.to_owned() },
            thinks,
            path: format!("/v1beta/models/{model}:streamGenerateContent?alt=sse"),
            behind: format!(
                r#", "systemInstruction": {}, "tools": [{}], "toolConfig": {{"functionCallingConfig": {{"mode": "ANY"}}}}, "generationConfig": {}}}"#,
                json!({"parts": [{"text": instructions}]}),
                json!({"functionDeclarations": tools.collect::<Vec<_>>()}),
                json!({"thinkingConfig": {"thinking_level": level}}),
            ),
            talk: vec![],
            open: vec![],
            calls: 0,
            long: 0,
            point: Point::default(),
        }
    }

    /// What becomes of the calls that nobody has answered.
    fn unanswered(&mut self) -> Vec<Value> {
        let left = self.open.drain(..);
        left.flat_map(|(id, tool)| result(&id, &tool, vec![Part::Words(left_open(&tool).1.into())])).collect()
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
    let words = if words.is_empty() { left_open("").1.into() } else { words.join("\n") };
    let mut reply = json!({"name": tool, "response": {"result": words}});
    if !id.starts_with("own-") {
        reply["id"] = id.into();
    }
    let mut all = vec![json!({"functionResponse": reply})];
    all.extend(pictures);
    all
}

impl Mind for Gemini {
    fn begins(&mut self) {
        self.point = Point::of(&self.talk, "parts", &self.open, self.long);
    }

    fn undo(&mut self) {
        (self.open, self.long) = std::mem::take(&mut self.point).back(&mut self.talk, "parts");
    }

    fn hear(&mut self, parts: Vec<Part>) {
        let mut all = self.unanswered();
        all.extend(parts.into_iter().map(part));
        self.push(all);
    }

    fn learn(&mut self, outcomes: Vec<Outcome>, more: Vec<Part>) {
        self.open.retain(|(id, _)| outcomes.iter().all(|outcome| outcome.id != *id));
        let mut all: Vec<_> = outcomes.into_iter().flat_map(|o| result(&o.id, &o.tool, o.parts)).collect();
        all.extend(self.unanswered());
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
                if piece.is_empty() {
                    stopped = !tell(Said::Nothing);
                    return !stopped;
                }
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
                    self.long = thought.used.read + thought.used.again;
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

    /// Google sends whole calls, so there is nothing to cut.
    fn cut_short(&mut self) -> Option<Thought> {
        None
    }

    fn tidy(&mut self) {
        if !self.thinks || self.long > LONG {
            self.forget();
        }
    }

    fn forget(&mut self) {
        (self.talk, self.open, self.long, self.point) = Default::default();
    }

    fn remembers(&self) -> bool {
        !self.talk.is_empty()
    }

    fn name(&self) -> &str {
        &self.name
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
