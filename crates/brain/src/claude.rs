// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Claude, over its Messages API.
//!
//! What stands at the beginning never changes, so Claude reads it again for a tenth of the price and in less time. That
//! is why the conversation only grows at its end, and old pictures go in one sweep and not one by one.

use std::sync::Arc;
use std::thread::sleep;
use std::time::Duration;

use serde_json::{Value, json};

use crate::pieces::Events;
use crate::steps::Steps;
use crate::{Call, Mind, Outcome, PAUSES, Part, Reply, Said, Thought, Trouble, Used, Wire, first};

/// Of the API, which goes along with every request.
pub const VERSION: &str = "2026-10-21";
const PATH: &str = "/v1/messages";
const MOST: u32 = 8000; // tokens of one thought
const PICTURES: usize = 8; // with more than that, all but the newest go,
const KEPT: usize = 2; // which are so many
const SHORT: usize = 240; // letters that stay of what a step said long ago
const REMEMBERED: usize = 12; // sentences of a conversation that has been tidied up

pub struct Claude {
    wire: Arc<dyn Wire>,
    model: String,
    /// What stands before and behind the conversation, ready to send.
    before: String,
    behind: String,
    talk: Vec<Value>,
    /// The calls that nobody has answered yet.
    open: Vec<String>,
    /// Who said what, without anything from the screen.
    said: Vec<(&'static str, String)>,
}

impl Claude {
    /// tools: as MCP describes them. thinking: "quick" for none, or how much: low, medium, high.
    pub fn new(wire: Arc<dyn Wire>, model: &str, thinking: &str, instructions: &str, tools: &Value) -> Claude {
        let tools = tools.as_array().into_iter().flatten().map(|tool| {
            json!({
                "name": tool["name"],
                "description": tool["description"],
                "input_schema": tool["inputSchema"],
                "eager_input_streaming": true,
            })
        });
        let (thinks, effort) = match thinking {
            "low" | "medium" | "high" => (json!({"type": "adaptive"}), thinking),
            _ => (json!({"type": "disabled"}), "low"),
        };
        let system = json!([{"type": "text", "text": instructions, "cache_control": {"type": "ephemeral"}}]);
        Claude {
            wire,
            model: model.to_owned(),
            before: format!(
                r#"{{"model": {}, "max_tokens": {MOST}, "stream": true, "thinking": {thinks}, "output_config": {{"effort": "{effort}"}}, "tools": {}, "system": {system}, "messages": "#,
                json!(model),
                json!(tools.collect::<Vec<_>>()),
            ),
            behind: "}".to_owned(),
            talk: vec![],
            open: vec![],
            said: vec![],
        }
    }

    /// The newest block carries a mark, up to which Claude remembers everything until the next question.
    fn body(&mut self) -> String {
        let last = self.talk.last_mut().and_then(|message| message["content"].as_array_mut()?.last_mut());
        if let Some(block) = last {
            block["cache_control"] = json!({"type": "ephemeral"});
        }
        let talk = serde_json::to_string(&self.talk).unwrap_or_default();
        for block in self.talk.iter_mut().flat_map(|message| message["content"].as_array_mut()).flatten() {
            block.as_object_mut().map(|block| block.remove("cache_control"));
        }
        format!("{}{talk}{}", self.before, self.behind)
    }

    /// Two messages of the same side in a row are one.
    fn push(&mut self, content: Vec<Value>) {
        match self.talk.last_mut().filter(|last| last["role"] == "user") {
            Some(last) => {
                last["content"].as_array_mut().into_iter().for_each(|all| all.extend(content.iter().cloned()))
            }
            None => self.talk.push(json!({"role": "user", "content": content})),
        }
        self.forget_pictures();
    }

    fn forget_pictures(&mut self) {
        let is_picture = |block: &Value| block["type"] == "image";
        let inner =
            |block: &Value| block["content"].as_array().map_or(0, |all| all.iter().filter(|b| is_picture(b)).count());
        let blocks = |talk: &[Value]| -> usize {
            let all = talk.iter().filter_map(|message| message["content"].as_array()).flatten();
            all.map(|block| usize::from(is_picture(block)) + inner(block)).sum()
        };
        let mut left = blocks(&self.talk);
        if left <= PICTURES {
            return;
        }
        for message in &mut self.talk {
            let Some(content) = message["content"].as_array_mut() else { continue };
            // What it thought then was about more than what is left of it now.
            content.retain(|block| block["type"] != "thinking" && block["type"] != "redacted_thinking");
            for block in content.iter_mut() {
                if left <= KEPT {
                    return;
                }
                if is_picture(block) {
                    *block = json!({"type": "text", "text": "(an older picture)"});
                    left -= 1;
                // Not block["content"], which would put an empty one there, and Claude refuses that.
                } else if let Some(parts) = block.get_mut("content").and_then(Value::as_array_mut) {
                    let before = parts.len();
                    parts.retain(|part| !is_picture(part));
                    left -= before - parts.len();
                    parts.iter_mut().for_each(shorten);
                } else if block["text"].as_str().is_some_and(|text| text.starts_with("Screenshot ")) {
                    shorten(block);
                }
            }
        }
    }
}

fn shorten(block: &mut Value) {
    if let Some(text) = block["text"].as_str().filter(|text| text.chars().count() > SHORT) {
        block["text"] = format!("{}… (older)", text.chars().take(SHORT).collect::<String>()).into();
    }
}

fn block(part: Part) -> Option<Value> {
    match part {
        Part::Words(text) => (!text.trim().is_empty()).then(|| json!({"type": "text", "text": text})),
        Part::Picture(data) => {
            Some(json!({"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": data}}))
        }
    }
}

impl Mind for Claude {
    fn hear(&mut self, parts: Vec<Part>) {
        let mut content: Vec<Value> = self.open.drain(..).map(|id| result(&id, vec![], true)).collect();
        if self.talk.is_empty() && !self.said.is_empty() {
            let lines: Vec<_> = self.said.iter().map(|(who, what)| format!("{who}: {what}")).collect();
            content.push(json!({"type": "text", "text": format!("What was said before:\n{}", lines.join("\n"))}));
        }
        if let Some(Part::Words(words)) = parts.iter().rev().find(|part| matches!(part, Part::Words(_))) {
            self.said.push(("The person", words.clone()));
        }
        content.extend(parts.into_iter().filter_map(block));
        self.push(content);
    }

    fn learn(&mut self, outcomes: Vec<Outcome>, more: Vec<Part>) {
        self.open.retain(|id| outcomes.iter().all(|outcome| outcome.id != *id));
        let mut content: Vec<_> = outcomes.into_iter().map(|o| result(&o.id, o.parts, o.failed)).collect();
        content.extend(self.open.drain(..).map(|id| result(&id, vec![], true)));
        content.extend(more.into_iter().filter_map(block));
        self.push(content);
    }

    fn think(&mut self, tell: &mut dyn FnMut(Said) -> bool) -> Result<Thought, Trouble> {
        let body = self.body();
        let mut pauses = PAUSES.into_iter();
        loop {
            let (mut hears, mut events, mut told) = (Hears::default(), Events::default(), false);
            let reply = self.wire.ask(PATH, &body, &mut |piece| {
                events.add(piece, |event| {
                    hears.event(&event, &mut |said| {
                        told = true;
                        tell(said)
                    })
                })
            });
            let trouble = match reply {
                _ if hears.stopped => return Err(Trouble::Stopped),
                Ok(reply) if (200..300).contains(&reply.status) => match hears.trouble.take() {
                    None if hears.is_over => {
                        let (thought, content) = hears.through()?;
                        self.open = thought.calls.iter().map(|call| call.id.clone()).collect();
                        if !thought.words.trim().is_empty() && thought.calls.is_empty() {
                            self.said.push(("You", thought.words.trim().to_owned()));
                        }
                        self.said.drain(..self.said.len().saturating_sub(REMEMBERED));
                        if !content.is_empty() {
                            self.talk.push(json!({"role": "assistant", "content": content}));
                        }
                        return Ok(thought);
                    }
                    None => Trouble::Line("the answer broke off".into()),
                    Some(trouble) => trouble,
                },
                Ok(reply) => why(&reply),
                Err(broken) => Trouble::Line(broken),
            };
            // What the person has seen of an answer must not begin once more.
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

fn result(id: &str, parts: Vec<Part>, failed: bool) -> Value {
    let mut content: Vec<_> = parts.into_iter().filter_map(block).collect();
    if content.is_empty() {
        content.push(json!({"type": "text", "text": "The person stopped this."}));
    }
    // Claude refuses an error with a picture. The picture is worth more, and the words say what has failed.
    let only_words = content.iter().all(|block| block["type"] == "text");
    let mut result = json!({"type": "tool_result", "tool_use_id": id, "content": content});
    if failed && only_words {
        result["is_error"] = true.into();
    }
    result
}

/// What a no of the server means.
fn why(reply: &Reply) -> Trouble {
    let said: Value = serde_json::from_slice(&reply.no).unwrap_or_default();
    let (kind, words) = (said["error"]["type"].as_str(), said["error"]["message"].as_str().unwrap_or_default());
    trouble(reply.status, kind.unwrap_or("no reason"), words)
}

fn trouble(status: u16, kind: &str, words: &str) -> Trouble {
    let low = words.to_lowercase();
    let says = |some: &[&str]| some.iter().any(|word| low.contains(word));
    match (status, kind) {
        _ if says(&["anthropic-workspace-id"]) => {
            Trouble::Key("it is for a whole organization, and has to be for one workspace".into())
        }
        _ if says(&["credit balance", "spend limit", "usage limit"]) => {
            Trouble::Limit("nothing is left of the credit or of the spend limit".into())
        }
        (401, _) | (_, "authentication_error") => Trouble::Key("Claude does not know it, or it has expired".into()),
        (403, _) | (_, "permission_error") => Trouble::Key("it may not be used for this".into()),
        (429, _) | (_, "rate_limit_error") => Trouble::Limit("too many requests in one minute".into()),
        (413, _) | (_, "request_too_large") => Trouble::Limit("that was too much at once".into()),
        (400..=499, _) | (_, "invalid_request_error") => {
            Trouble::Senseless(first(&format!("{status} {kind}: {words}")))
        }
        _ => Trouble::Line(format!("{status} {kind}")),
    }
}

/// One answer while it comes in.
#[derive(Default)]
struct Hears {
    blocks: Vec<Value>,
    /// What stands in the calls among them, by the number of the block.
    calls: Vec<(usize, Steps)>,
    used: Used,
    ended: String,
    is_over: bool,
    stopped: bool,
    trouble: Option<Trouble>,
}

impl Hears {
    fn event(&mut self, event: &Value, tell: &mut dyn FnMut(Said) -> bool) -> bool {
        let count = |of: &Value, name: &str| of[name].as_u64().unwrap_or(0);
        let mut goes_on = true;
        match event["type"].as_str().unwrap_or_default() {
            "message_start" => {
                let used = &event["message"]["usage"];
                self.used.read = count(used, "input_tokens") + count(used, "cache_creation_input_tokens");
                self.used.again = count(used, "cache_read_input_tokens");
            }
            "content_block_start" => {
                let block = event["content_block"].clone();
                if block["type"] == "tool_use" {
                    self.calls.push((self.blocks.len(), Steps::default()));
                    goes_on = tell(Said::Begins);
                }
                self.blocks.push(block);
            }
            "content_block_delta" => {
                let (Some(block), delta) = (self.blocks.last_mut(), &event["delta"]) else { return true };
                let mut add = |name: &str| {
                    let more = delta[name].as_str().unwrap_or_default();
                    let whole = block[name].as_str().unwrap_or_default().to_owned() + more;
                    block[name] = whole.into();
                    more.to_owned()
                };
                match delta["type"].as_str().unwrap_or_default() {
                    "text_delta" => goes_on = tell(Said::Words(add("text"))),
                    "thinking_delta" => drop(add("thinking")),
                    "signature_delta" => drop(add("signature")),
                    "input_json_delta" => {
                        let more = delta["partial_json"].as_str().unwrap_or_default();
                        let call = self.calls.len().saturating_sub(1);
                        let Some((_, steps)) = self.calls.last_mut() else { return true };
                        let knew = steps.about().is_some();
                        let whole = steps.add(more);
                        if let Some(about) = steps.about().filter(|_| !knew) {
                            goes_on = tell(Said::About(about));
                        }
                        for (number, step) in whole {
                            goes_on = goes_on && tell(Said::Step(call, number, step));
                        }
                    }
                    _ => {}
                }
            }
            "message_delta" => {
                self.used.written = count(&event["usage"], "output_tokens");
                self.ended = event["delta"]["stop_reason"].as_str().unwrap_or_default().to_owned();
            }
            "message_stop" => self.is_over = true,
            "error" => {
                let (kind, words) = (event["error"]["type"].as_str(), event["error"]["message"].as_str());
                self.trouble = Some(trouble(0, kind.unwrap_or("error"), words.unwrap_or_default()));
                return false;
            }
            _ => {}
        }
        self.stopped = !goes_on;
        goes_on
    }

    /// What it all means, and how it has to be sent back.
    fn through(mut self) -> Result<(Thought, Vec<Value>), Trouble> {
        if self.ended == "refusal" {
            return Err(Trouble::Refused);
        }
        let mut thought = Thought { used: self.used, ..Default::default() };
        for (at, steps) in &self.calls {
            // A call that was cut off can look whole, and still be only the half of it.
            let args = steps.whole().filter(|_| self.ended == "tool_use");
            let block = &mut self.blocks[*at];
            block["input"] = args.clone().unwrap_or(json!({}));
            let text = |name: &str| block[name].as_str().unwrap_or_default().to_owned();
            thought.calls.push(Call { id: text("id"), tool: text("name"), args });
        }
        let words = self.blocks.iter().filter(|block| block["type"] == "text");
        thought.words = words.filter_map(|block| block["text"].as_str()).collect();
        self.blocks
            .retain(|block| block["type"] != "text" || !block["text"].as_str().unwrap_or_default().trim().is_empty());
        Ok((thought, self.blocks))
    }
}
