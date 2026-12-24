// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Puts the events of a server back together. Each is a line that begins with "data:", and they come cut anywhere.

use serde_json::Value;

#[derive(Default)]
pub struct Events(Vec<u8>);

impl Events {
    /// each says false to end it, and then this does as well.
    pub fn add(&mut self, piece: &[u8], mut each: impl FnMut(Value) -> bool) -> bool {
        self.0.extend(piece);
        let (mut from, mut goes_on) = (0, true);
        while goes_on && let Some(length) = self.0[from..].iter().position(|byte| *byte == b'\n') {
            let line = self.0[from..from + length].trim_ascii();
            from += length + 1;
            if let Some(event) = line.strip_prefix(b"data:").and_then(|data| serde_json::from_slice(data).ok()) {
                goes_on = each(event);
            }
        }
        self.0.drain(..from);
        goes_on
    }
}
