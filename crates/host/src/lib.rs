// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The one process that owns the desktop, the bar and the rules, for every AI app. From desk.py, host.py, audit.py and
//! the part of overlay.py that talks to the bar.

use std::sync::Arc;

use lightsuit_bar::talk::{Command, Event, Kind};
use lightsuit_hands::Hands;
use lightsuit_settings::Settings;
use serde_json::Value;

/// Ends a call. The text tells the AI what happened and what to do next.
#[derive(Clone, Debug, PartialEq)]
pub struct Halt(pub String);

pub type Hears = Box<dyn Fn(&Event) + Send + Sync>;

/// The bar, from the side of the rest of Lightsuit. ScreenOverlay in Python. It runs on a thread of this process.
pub struct Overlay {}

impl Overlay {
    /// Waits until the bar is there, however long that takes. It is started once more if it ends before that.
    pub fn open(_assistant: bool, _calm: bool) -> Result<Arc<Overlay>, String> {
        todo!()
    }
    pub fn send(&self, _command: Command) {
        todo!()
    }
    pub fn listen(&self, _hears: Hears) {
        todo!()
    }
    /// Sends the light to a place in pixels. Returns how long that takes.
    pub fn act(&self, _at: Option<(f64, f64)>, _size: (f64, f64), _press: bool, _kind: Kind) -> f64 {
        todo!()
    }
    pub fn is_assistant(&self) -> bool {
        todo!()
    }
    pub fn stop(&self) {
        todo!()
    }
}

/// Which AI did what kind of step, when, and whether it worked. The same database as in Python, with the SQLite that
/// Windows has (winsqlite3.dll).
pub struct Audit {}

impl Audit {
    pub fn open(_settings: &Settings) -> Audit {
        todo!()
    }
    pub fn session(&self, _live_model: &str, _grounding_model: &str) -> String {
        todo!()
    }
    pub fn end(&self, _session: &str, _status: &str) {
        todo!()
    }
    pub fn start(&self, _session: &str, _service: &str, _tool: &str, _args: &Value) -> i64 {
        todo!()
    }
    pub fn finish(&self, _action: i64, _milliseconds: f64, _status: &str, _approved: bool, _error: Option<&str>) {
        todo!()
    }
}

/// One connected AI app.
pub struct Session {}

/// The right to use the computer, until it is dropped.
pub struct Turn {}

/// One desktop shared by every AI.
pub struct Desk {}

impl Desk {
    /// look, act, react or show. It comes back when it is done. The answer is the content for MCP.
    pub fn call(&self, _session: &Session, _tool: &str, _args: &Value) -> Result<Vec<Value>, Halt> {
        todo!()
    }
    /// One AI at a time, so that the person can follow what happens.
    pub fn turn(&self, _who: &str) -> Result<Turn, Halt> {
        todo!()
    }
    pub fn hands(&self) -> &Hands {
        todo!()
    }
    /// Escape was held: for Lightsuit's own assistant.
    pub fn on_escape(&self, _hears: Box<dyn Fn() + Send + Sync>) {
        todo!()
    }
    pub fn is_at_work(&self) -> bool {
        todo!()
    }
}

/// Everything that AI apps need, behind a bar that is on the screen already. desktop() in Python.
pub struct Host {}

impl Host {
    /// stay: this is the app, which takes over from a small host and never leaves by itself.
    pub fn open(_overlay: Arc<Overlay>, _settings: &Settings, _stay: bool) -> Result<Host, String> {
        todo!()
    }
    pub fn desk(&self) -> Arc<Desk> {
        todo!()
    }
    /// Until the person closes it, or a small host has nothing to do any more.
    pub fn wait(&self) {
        todo!()
    }
}

/// What runs when an AI needs the desktop and the app is not open. serve() in Python.
pub fn serve() -> Result<(), String> {
    todo!()
}
