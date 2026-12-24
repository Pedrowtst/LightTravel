// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! LightTravel thinks ahead whenever somebody pauses. When they go on, nobody has seen what it had in mind, so it has never
//! said it. A mind that remembers its conversation has to go back to the point where that began.

use serde_json::Value;

/// How long a conversation was when a request began.
#[derive(Debug, Default)]
pub struct Point {
    messages: usize,
    /// In the last one, when that was from the person.
    parts: usize,
    open: Vec<(String, String)>,
    long: u64,
}

impl Point {
    /// inside: what the maker of the model calls the parts of a message.
    pub fn of(talk: &[Value], inside: &str, open: &[(String, String)], long: u64) -> Point {
        let last = talk.last().filter(|last| last["role"] == "user");
        let parts = last.and_then(|last| last[inside].as_array()).map_or(0, Vec::len);
        Point { messages: talk.len(), parts, open: open.to_vec(), long }
    }

    /// Takes back everything since then. The calls that were open at that time are open once more.
    pub fn back(self, talk: &mut Vec<Value>, inside: &str) -> (Vec<(String, String)>, u64) {
        talk.truncate(self.messages);
        if let Some(last) = talk.last_mut().filter(|last| last["role"] == "user") {
            last[inside].as_array_mut().into_iter().for_each(|parts| parts.truncate(self.parts));
        }
        if talk.is_empty() { Default::default() } else { (self.open, self.long) }
    }
}
