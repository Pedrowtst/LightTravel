// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Asks a quick model where a small thing without a name is on the screen. From grounder.py.

use std::sync::Arc;
use std::time::{Duration, Instant};

use lightsuit_eyes::Shot;
use lightsuit_web::{Client, Reply, Trouble};
use serde_json::{Value, json};

use crate::around::Eyes;
use crate::leash::{Leash, Stop};
use crate::live::base64;

pub const GOOGLE: &str = "https://generativelanguage.googleapis.com";
const TIMEOUT: Duration = Duration::from_millis(4500);

/// Where it is, in thousandths of the screen, and how large in pixels when that is known.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub found: bool,
    pub x: f64,
    pub y: f64,
    pub size: (f64, f64),
    pub sure: f64,
    pub label: String,
    pub reason: String,
}

impl Found {
    fn nothing(reason: String) -> Found {
        Found { x: 500.0, y: 500.0, reason, ..Default::default() }
    }
}

pub struct Grounder {
    web: Arc<Client>,
    model: String,
}

impl Grounder {
    pub fn new(base: &str, key: &str, model: &str) -> Grounder {
        Grounder { web: Arc::new(Client::new(base, &[("x-goog-api-key", key)], TIMEOUT)), model: model.to_owned() }
    }

    pub fn locate(&self, eyes: &dyn Eyes, shot: &Shot, wanted: &str, leash: &Leash) -> Result<Found, Stop> {
        let end = Instant::now() + TIMEOUT;
        // 1024 pixels are enough: a thousandth of them is less than two pixels of the screen.
        let picture = base64(&eyes.jpeg(eyes.small(shot, 1024).view(), 74));
        let body = self.question(&picture.replace('-', "+").replace('_', "/"), (shot.width(), shot.height()), wanted);
        // A server that says it is busy is asked again after half a second, one, two and so on, as Google's library does it.
        for again in 0.. {
            let (web, body, left) = (self.web.clone(), body.clone(), end.saturating_duration_since(Instant::now()));
            let reply = leash.within(left.as_secs_f64(), move || web.post("/v1/interactions", &body))?;
            match reply {
                None | Some(Err(Trouble::TookTooLong)) => break,
                Some(Err(_)) => return Err(Stop::Fault("APIConnectionError")), // it may have arrived
                Some(Ok(Reply { status: 200..300, body })) => return self.answer(&body),
                Some(Ok(Reply { status: 408 | 409 | 429 | 500.., .. })) => {
                    let pause = 0.5 * 2f64.powi(again);
                    if pause > end.saturating_duration_since(Instant::now()).as_secs_f64() {
                        leash.rest(end.saturating_duration_since(Instant::now()).as_secs_f64())?;
                        break;
                    }
                    leash.rest(pause)?;
                }
                Some(Ok(Reply { status, .. })) => {
                    return Err(Stop::Fault(match status {
                        400 => "BadRequestError",
                        401 => "AuthenticationError",
                        403 => "PermissionDeniedError",
                        404 => "NotFoundError",
                        _ => "APIStatusError",
                    }));
                }
            }
        }
        Ok(Found::nothing("No reliable location in time. Recheck the screen.".to_owned()))
    }

    fn question(&self, picture: &str, (wide, high): (usize, usize), wanted: &str) -> String {
        let model = self.model.to_lowercase();
        let fast = model.contains("helium") || model.contains("flash-lite");
        let large = ["hydrogen", "neon", "carbon", "argon"].iter().any(|name| model.contains(name));
        let thousandth = |about: &str, title: &str| json!({"default": 500, "description": about, "maximum": 1000, "minimum": 0, "title": title, "type": "integer"});
        let text =
            |about: &str, title: &str| json!({"default": "", "description": about, "title": title, "type": "string"});
        json!({
            "model": self.model,
            "generation_config": {"thinking_level": if large && !fast { "low" } else { "minimal" }},
            "input": [{"type": "user_input", "content": [
                {"type": "image", "mime_type": "image/jpeg", "data": picture},
                {"type": "text", "text": format!(
                    "Locate the exact clickable UI element described as: {}.\nOriginal screen size: {wide}x{high}.\nReturn \
                     normalized integer coordinates in 0..1000 where (0,0) is top-left and (1000,1000) is bottom-right. \
                     Place (x_norm, y_norm) dead-center on the clickable target. If not visible, set found=false.",
                    quoted(wanted)
                )},
            ]}],
            "response_format": {"type": "text", "mime_type": "application/json", "schema": {
                "title": "VisualTargetMatch",
                "type": "object",
                "required": ["found"],
                "properties": {
                    "found": {
                        "description": "True if the target UI element is clearly visible in the screenshot.",
                        "title": "Found",
                        "type": "boolean",
                    },
                    "x_norm": thousandth(
                        "Horizontal center of the target on a 0..1000 normalized scale (0=left, 1000=right).", "X Norm"),
                    "y_norm": thousandth(
                        "Vertical center of the target on a 0..1000 normalized scale (0=top, 1000=bottom).", "Y Norm"),
                    "confidence": {
                        "default": 0.0,
                        "description": "Confidence score 0.0..1.0.",
                        "maximum": 1.0,
                        "minimum": 0.0,
                        "title": "Confidence",
                        "type": "number",
                    },
                    "label": text("Short visible label or name of the located target.", "Label"),
                    "reason": text("Short reason if not found.", "Reason"),
                },
            }},
            "store": false,
        })
        .to_string()
    }

    fn answer(&self, body: &[u8]) -> Result<Found, Stop> {
        let wrong = Stop::Fault("ValidationError");
        let Ok(body) = serde_json::from_slice::<Value>(body) else { return Err(wrong) };
        let steps = body["steps"].as_array().into_iter().flatten().filter(|step| step["type"] == "model_output");
        let texts = steps.flat_map(|step| step["content"].as_array().into_iter().flatten()).map(|part| &part["text"]);
        let said: String = texts.filter_map(Value::as_str).collect();
        if said.trim().is_empty() {
            return Ok(Found::nothing(format!("{} returned an empty response.", self.model)));
        }
        let said: Value = serde_json::from_str(said.trim()).unwrap_or_default();
        let number = |name: &str, other: f64, most: f64| {
            let number = said.get(name).map_or(Some(other), Value::as_f64);
            number.filter(|number| (0.0..=most).contains(number))
        };
        let whole = |name: &str| number(name, 500.0, 1000.0).filter(|number| number.fract() == 0.0);
        let text = |name: &str| said.get(name).map_or(Some(""), Value::as_str).map(str::to_owned);
        let found = || {
            Some(Found {
                found: said["found"].as_bool()?,
                x: whole("x_norm")?,
                y: whole("y_norm")?,
                size: (0.0, 0.0),
                sure: number("confidence", 0.0, 1.0)?,
                label: text("label")?,
                reason: text("reason")?,
            })
        };
        found().ok_or(wrong)
    }
}

/// A text as Python writes it with quotes around it, in which the model gets to see it.
pub fn quoted(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') { '"' } else { '\'' };
    let mut quoted = String::from(quote);
    for c in text.chars() {
        match c {
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '\t' => quoted.push_str("\\t"),
            '\\' => quoted.push_str("\\\\"),
            c if c == quote => quoted.extend(['\\', c]),
            c if c.is_control() => quoted.push_str(&format!("\\x{:02x}", c as u32)),
            c => quoted.push(c),
        }
    }
    quoted.push(quote);
    quoted
}
