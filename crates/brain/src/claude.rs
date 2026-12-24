// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Claude, over its Messages API.
//!
//! What stands at the beginning never changes, so Claude reads it again for a tenth of the price and in less time. That
//! is why the conversation only grows at its end, and old pictures go in one sweep and not one by one.
//!
//! Its thoughts come back to it, or it would forget why it did something. They only count in the very conversation that they
//! were thought in: once anything before them has changed, all of them have to go.

use std::sync::Arc;
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::pieces::Events;
use crate::point::Point;
use crate::steps::Steps;
use crate::{Call, Mind, Outcome, PAUSES, Part, Reply, Said, Thought, Trouble, Used, Wire, first, left_open};

/// Of the API, which goes along with every request.
pub const VERSION: &str = "2026-10-21";
/// The header anthropic-beta of a line on which it says what it thinks about. And on which another model of the same maker
/// answers when this one takes something harmless for dangerous.
pub const TITLES: &str = "thinking-display-titles-2026-12-01,server-side-fallback-2026-07-01";
const PATH: &str = "/v1/messages";
const MOST: u32 = 8000; // tokens of one reply,
const MOST_THOUGHT: u32 = 24_000; // and of one with thoughts
const PICTURES: (usize, usize) = (8, 2); // with more than the first, all but the newest go, which are the second
const MORE_PICTURES: (usize, usize) = (24, 4); // for one that thinks, because its thoughts go with them
const SHORT: usize = 240; // letters that stay of what a step said long ago
const LONG: u64 = 40_000; // tokens, after which one that thinks begins a new conversation. From 100,000 on, each costs more
const OLD: Duration = Duration::from_secs(600); // after such a pause it does as well

pub struct Claude {
    wire: Arc<dyn Wire>,
    /// Over this one it says what it thinks about.
    titles: Option<Arc<dyn Wire>>,
    name: String,
    thinks: bool,
    has_fallback: bool,
    /// What stands before and behind the way of thinking, and before the conversation. All of it ready to send.
    before: String,
    behind: String,
    talk: Vec<Value>,
    /// The calls that nobody has answered yet: the number and the tool.
    open: Vec<(String, String)>,
    /// How long the conversation was the last time, in tokens, and when that was.
    long: u64,
    last: Instant,
    point: Point,
    /// What it was saying when somebody ended it.
    cut: Option<Hears>,
}

impl Claude {
    /// tools: as MCP describes them. thinking: "quick" for none, or how much: low, medium, high. Only Haiku can do without. The
    /// larger ones always decide for themselves whether they have to think, and with "low" they hardly do for a simple thing.
    pub fn new(wire: Arc<dyn Wire>, model: &str, thinking: &str, instructions: &str, tools: &Value) -> Claude {
        let tools = tools.as_array().into_iter().flatten().map(|tool| {
            json!({
                "name": tool["name"],
                "description": tool["description"],
                "input_schema": tool["inputSchema"],
                "eager_input_streaming": true,
            })
        });
        // One that is quick always has to choose what to do. When it may write, it comments on everything it hears. But whoever
        // has to choose does not think before.
        let (is_small, is_known) = (model.contains("haiku"), ["low", "medium", "high"].contains(&thinking));
        let (thinks, effort) = (is_known || !is_small, if is_known { thinking } else { "low" });
        let (choice, most) = if thinks { ("auto", MOST_THOUGHT) } else { ("any", MOST) };
        let system = json!([{"type": "text", "text": instructions, "cache_control": {"type": "ephemeral"}}]);
        Claude {
            wire,
            titles: None,
            name: if thinks { format!("{model}, {effort}") } else { model.to_owned() },
            thinks,
            has_fallback: !is_small,
            before: format!(r#"{{"model": {}, "max_tokens": {most}, "stream": true, "thinking": "#, json!(model)),
            behind: format!(
                r#", "output_config": {{"effort": "{effort}"}}, "tool_choice": {{"type": "{choice}", "disable_parallel_tool_use": true}}, "tools": {}, "system": {system}, "messages": "#,
                json!(tools.collect::<Vec<_>>()),
            ),
            talk: vec![],
            open: vec![],
            long: 0,
            last: Instant::now(),
            point: Point::default(),
            cut: None,
        }
    }

    /// Over this line it also says what it thinks about. It has the header with TITLES. When Claude does not accept that, the
    /// plain one does.
    pub fn with_titles(self, wire: Arc<dyn Wire>) -> Claude {
        Claude { titles: Some(wire).filter(|_| self.thinks), ..self }
    }

    /// The newest block carries a mark, up to which Claude remembers everything until the next question.
    fn body(&mut self) -> String {
        let how = match (self.thinks, &self.titles) {
            (false, _) => r#"{"type": "disabled"}"#,
            (true, None) => r#"{"type": "adaptive"}"#,
            (true, Some(_)) if self.has_fallback => {
                r#"{"type": "adaptive", "display": "titles"}, "fallbacks": "default""#
            }
            (true, Some(_)) => r#"{"type": "adaptive", "display": "titles"}"#,
        };
        let last = self.talk.last_mut().and_then(|message| message["content"].as_array_mut()?.last_mut());
        if let Some(block) = last {
            block["cache_control"] = json!({"type": "ephemeral"});
        }
        let talk = serde_json::to_string(&self.talk).unwrap_or_default();
        for block in self.talk.iter_mut().flat_map(|message| message["content"].as_array_mut()).flatten() {
            block.as_object_mut().map(|block| block.remove("cache_control"));
        }
        format!("{}{how}{}{talk}}}", self.before, self.behind)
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

    /// What becomes of the calls that nobody has answered.
    fn unanswered(&mut self) -> Vec<Value> {
        let left = self.open.drain(..).map(|(id, tool)| {
            let (failed, words) = left_open(&tool);
            result(&id, vec![Part::Words(words.into())], failed)
        });
        left.collect()
    }

    fn forget_pictures(&mut self) {
        let is_picture = |block: &Value| block["type"] == "image";
        let inner =
            |block: &Value| block["content"].as_array().map_or(0, |all| all.iter().filter(|b| is_picture(b)).count());
        let blocks = |talk: &[Value]| -> usize {
            let all = talk.iter().filter_map(|message| message["content"].as_array()).flatten();
            all.map(|block| usize::from(is_picture(block)) + inner(block)).sum()
        };
        let (most, kept) = if self.thinks { MORE_PICTURES } else { PICTURES };
        let mut left = blocks(&self.talk);
        if left <= most {
            return;
        }
        for content in self.talk.iter_mut().filter_map(|message| message["content"].as_array_mut()) {
            content.retain(|block| block["type"] != "thinking" && block["type"] != "redacted_thinking");
            if content.is_empty() {
                content.push(json!({"type": "text", "text": "(nothing to say)"}));
            }
        }
        for message in &mut self.talk {
            let Some(content) = message["content"].as_array_mut() else { continue };
            for block in content.iter_mut() {
                if left <= kept {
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
    fn begins(&mut self) {
        self.point = Point::of(&self.talk, "content", &self.open, self.long);
    }

    fn undo(&mut self) {
        (self.open, self.long) = std::mem::take(&mut self.point).back(&mut self.talk, "content");
    }

    fn hear(&mut self, parts: Vec<Part>) {
        if self.last.elapsed() > OLD {
            self.forget();
        }
        let mut content = self.unanswered();
        content.extend(parts.into_iter().filter_map(block));
        self.push(content);
    }

    fn learn(&mut self, outcomes: Vec<Outcome>, more: Vec<Part>) {
        self.open.retain(|(id, _)| outcomes.iter().all(|outcome| outcome.id != *id));
        let mut content: Vec<_> = outcomes.into_iter().map(|o| result(&o.id, o.parts, o.failed)).collect();
        content.extend(self.unanswered());
        content.extend(more.into_iter().filter_map(block));
        self.push(content);
    }

    fn think(&mut self, tell: &mut dyn FnMut(Said) -> bool) -> Result<Thought, Trouble> {
        let mut body = self.body();
        let mut pauses = PAUSES.into_iter();
        loop {
            let (mut hears, mut events, mut told) = (Hears::default(), Events::default(), false);
            let wire = self.titles.as_ref().unwrap_or(&self.wire).clone();
            let reply = wire.ask(PATH, &body, &mut |piece| {
                if piece.is_empty() {
                    hears.stopped = !tell(Said::Nothing);
                    return !hears.stopped;
                }
                events.add(piece, |event| {
                    hears.event(&event, &mut |said| {
                        told |= !matches!(said, Said::Ponders(_));
                        tell(said)
                    })
                })
            });
            let trouble = match reply {
                _ if hears.stopped => {
                    self.cut = Some(hears);
                    return Err(Trouble::Stopped);
                }
                Ok(reply) if (200..300).contains(&reply.status) => match hears.trouble.take() {
                    None if hears.is_over => {
                        let (thought, content) = hears.through()?;
                        self.open = thought.calls.iter().map(|call| (call.id.clone(), call.tool.clone())).collect();
                        (self.long, self.last) = (thought.used.read + thought.used.again, Instant::now());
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
            if matches!(trouble, Trouble::Senseless(_)) && self.titles.take().is_some() {
                body = self.body(); // not every account may see them, and it thinks as well without
                continue;
            }
            // What the person has seen of an answer must not begin once more.
            match pauses.next().filter(|_| !told && matches!(trouble, Trouble::Line(_))) {
                Some(pause) => sleep(Duration::from_secs_f64(pause)),
                None => return Err(trouble),
            }
        }
    }

    fn cut_short(&mut self) -> Option<Thought> {
        let (thought, content) = self.cut.take()?.cut_short()?;
        self.open = thought.calls.iter().map(|call| (call.id.clone(), call.tool.clone())).collect();
        self.talk.push(json!({"role": "assistant", "content": content}));
        Some(thought)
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
        !self.talk.is_empty() && self.last.elapsed() <= OLD
    }

    fn name(&self) -> &str {
        &self.name
    }
}

fn result(id: &str, parts: Vec<Part>, failed: bool) -> Value {
    let mut content: Vec<_> = parts.into_iter().filter_map(block).collect();
    if content.is_empty() {
        content.push(json!({"type": "text", "text": left_open("").1}));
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
                    "thinking_delta" => {
                        let title = add("thinking");
                        goes_on = title.trim().is_empty() || tell(Said::Ponders(title.trim().to_owned()));
                    }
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

    /// The same for one that was ended while it wrote its first act: the steps that were whole by then.
    fn cut_short(mut self) -> Option<(Thought, Vec<Value>)> {
        let (at, steps) = self.calls.into_iter().next()?; // whatever came after the first one does not count either
        let is_whole = |block: &Value| match block["type"].as_str().unwrap_or_default() {
            "thinking" => !block["signature"].as_str().unwrap_or_default().is_empty(),
            "text" => !block["text"].as_str().unwrap_or_default().trim().is_empty(),
            other => other == "tool_use" || other == "redacted_thinking",
        };
        self.blocks.truncate(at + 1);
        let block = self.blocks.last_mut().filter(|block| block["name"] == "act")?;
        block["input"] = steps.so_far();
        let text = |name: &str| block[name].as_str().unwrap_or_default().to_owned();
        let call = Call { id: text("id"), tool: text("name"), args: Some(block["input"].clone()) };
        self.blocks.retain(is_whole);
        Some((Thought { calls: vec![call], used: self.used, ..Thought::default() }, self.blocks))
    }

    /// What it all means, and how it has to be sent back.
    fn through(mut self) -> Result<(Thought, Vec<Value>), Trouble> {
        if self.ended == "refusal" {
            return Err(Trouble::Refused);
        }
        let mut thought = Thought { used: self.used, is_cut: self.ended == "max_tokens", ..Default::default() };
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
