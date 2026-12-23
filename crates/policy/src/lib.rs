// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What no AI may do, and what needs the person's OK. From interaction.py, which has the words for it.

use serde_json::Value;

pub fn blocked(_tool: &str, _args: &Value) -> bool {
    todo!()
}
pub fn sensitive(_tool: &str, _args: &Value) -> bool {
    todo!()
}
/// A review describes the effect. Raw payloads never become part of the bar.
pub fn review_text(_tool: &str, _args: &Value) -> String {
    todo!()
}
