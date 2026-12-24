// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Finds the steps in a call of act while the model still writes it: {"about": "…", "steps": [{"do": "open", …}, {"do": …

use serde_json::{Value, json};

#[derive(Default)]
pub struct Steps {
    text: String,
    at: usize,
    depth: usize,
    quoted: bool,
    escaped: bool,
    listed: bool, // between the brackets after "steps":
    begins: usize,
    found: usize,
    all: Vec<Value>,
}

impl Steps {
    /// What the model has written since. Gives the steps that are whole now, each with its number.
    pub fn add(&mut self, more: &str) -> Vec<(usize, Value)> {
        self.text.push_str(more);
        let mut whole = vec![];
        while let Some(&sign) = self.text.as_bytes().get(self.at) {
            self.at += 1;
            if self.quoted {
                match sign {
                    _ if self.escaped => self.escaped = false,
                    b'\\' => self.escaped = true,
                    b'"' => self.quoted = false,
                    _ => {}
                }
                continue;
            }
            match sign {
                b'"' => self.quoted = true,
                b'[' | b'{' => {
                    self.depth += 1;
                    if sign == b'[' && self.depth == 2 {
                        let name = self.text[..self.at - 1].trim_end().strip_suffix(':').map(str::trim_end);
                        self.listed = name.is_some_and(|name| name.ends_with("\"steps\""));
                    }
                    if sign == b'{' && self.depth == 3 {
                        self.begins = self.at - 1;
                    }
                }
                b']' | b'}' => {
                    if sign == b'}' && self.depth == 3 && self.listed {
                        if let Ok(step) = serde_json::from_str::<Value>(&self.text[self.begins..self.at]) {
                            self.all.push(step.clone());
                            whole.push((self.found, step));
                        }
                        self.found += 1;
                    }
                    self.depth = self.depth.saturating_sub(1);
                    self.listed &= self.depth > 1;
                }
                _ => {}
            }
        }
        whole
    }

    /// What it is about, as soon as that stands there whole. That comes before everything else.
    pub fn about(&self) -> Option<String> {
        let rest = self.text.trim_start().strip_prefix('{')?.trim_start().strip_prefix("\"about\"")?;
        let rest = rest.trim_start().strip_prefix(':')?;
        serde_json::Deserializer::from_str(rest).into_iter::<String>().next()?.ok()
    }

    /// The steps that are whole already, as a call of their own.
    pub fn so_far(&self) -> Value {
        json!({"about": self.about().unwrap_or_default(), "steps": self.all})
    }

    /// All of it, once the model is through. Nothing when it makes no sense.
    pub fn whole(&self) -> Option<Value> {
        let text = if self.text.trim().is_empty() { "{}" } else { &self.text };
        serde_json::from_str(text).ok().filter(Value::is_object)
    }
}
