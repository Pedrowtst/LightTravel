// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The AI's own mouse and keyboard, beside the person's. From hands.py, fast_input.py, takeover.py, awake.py and
//! app_launcher.py. Every number of milliseconds in there was measured in real programs, so they stay as they are.

use std::collections::HashSet;
use std::sync::Arc;

use lightsuit_eyes::{Reader, Unseen};
use lightsuit_windows::Window;

/// "LSUT": all mouse and keyboard input of Lightsuit carries it.
pub const MARKER: usize = 0x4C53_5554;

/// Which way an action took. In Python these are the words message, control, real, changed and crossed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Message,
    Control,
    Real,
    Changed,
    Crossed,
}

/// Why it was not possible. The text tells the AI.
#[derive(Clone, Debug, PartialEq)]
pub enum No {
    Unreachable(String),
    /// The hands had to wait for the person, so make sure of the place and try again.
    Late(String),
}

/// A place on the way of a drawing, with the seconds before it.
pub type Step = (i32, i32, f64);
pub type Asks = Box<dyn Fn() -> bool + Send + Sync>;
pub type Tells = Box<dyn Fn() + Send + Sync>;

/// Knows which window the person used when, and notices Escape.
pub struct HumanWatch {}

impl HumanWatch {
    pub fn new(_on_escape: Tells) -> Arc<HumanWatch> {
        todo!()
    }
    pub fn last_used(&self) -> (Window, f64) {
        todo!()
    }
    pub fn since_used(&self, _window: Window) -> f64 {
        todo!()
    }
    pub fn since_typed(&self) -> f64 {
        todo!()
    }
    pub fn stop(&self) {
        todo!()
    }
}

/// From any thread, but one action at a time.
pub struct Hands {}

impl Hands {
    pub fn new(_watch: Arc<HumanWatch>, _reader: Arc<Reader>, _stopped: Asks) -> Hands {
        todo!()
    }
    /// The processes of the app that the AI lives in.
    pub fn set_home(&self, _home: HashSet<u32>) {
        todo!()
    }
    pub fn click(&self, _window: Window, _x: i32, _y: i32, _button: &str, _count: u32) -> Result<Way, No> {
        todo!()
    }
    /// type() in Python.
    pub fn write(&self, _window: Window, _text: &str) -> Result<Way, No> {
        todo!()
    }
    pub fn press(&self, _window: Window, _keys: &[String]) -> Result<Way, No> {
        todo!()
    }
    pub fn tap(&self, _window: Window, _keys: &[String]) -> Result<Way, No> {
        todo!()
    }
    pub fn hold(&self, _window: Window, _keys: &[String]) -> Result<(), No> {
        todo!()
    }
    pub fn keep(&self) -> Result<(), No> {
        todo!()
    }
    pub fn hold_for(&self, _window: Window, _keys: &[String], _seconds: f64) -> Result<(), No> {
        todo!()
    }
    pub fn hold_button(&self, _window: Window, _x: i32, _y: i32, _seconds: f64) -> Result<Way, No> {
        todo!()
    }
    /// move() in Python.
    pub fn go(&self, _window: Window, _x: i32, _y: i32) -> Result<Way, No> {
        todo!()
    }
    pub fn draw(&self, _window: Window, _way: &[Step], _seen: &mut dyn FnMut(i32, i32)) -> Result<Way, No> {
        todo!()
    }
    pub fn scroll(&self, _window: Window, _x: i32, _y: i32, _direction: &str, _amount: i32) -> Result<Way, No> {
        todo!()
    }
    pub fn drag(&self, _window: Window, _from: (i32, i32), _onto: Window, _to: (i32, i32)) -> Result<Way, No> {
        todo!()
    }
    pub fn is_their_turn(&self, _window: Window) -> bool {
        todo!()
    }
    pub fn must_wait(&self) -> bool {
        todo!()
    }
    pub fn wait_turn(&self, _window: Window) -> Result<(), No> {
        todo!()
    }
    pub fn busy_elsewhere(&self, _window: Window) -> bool {
        todo!()
    }
}

/// Whether an app is ready for more.
pub fn answers(_window: Window, _seconds: f64) -> bool {
    todo!()
}
/// Where text will go on the screen, for the apps that tell Windows.
pub fn caret_of(_window: Window) -> Option<(i32, i32)> {
    todo!()
}
pub fn way_along(_points: &[(f64, f64)], _curve: bool) -> Vec<Step> {
    todo!()
}
/// The numbers of Windows for the names of keys. The error is the text for the AI.
pub fn key_codes(_keys: &[String]) -> Result<Vec<u16>, String> {
    todo!()
}

/// Keeps the window an AI works in awake while the person's own windows cover it.
pub struct Awake {}

impl Awake {
    pub fn new(_changed: Tells) -> Awake {
        todo!()
    }
    pub fn set_home(&self, _home: HashSet<u32>) {
        todo!()
    }
    /// True when it just woke up.
    pub fn keep(&self, _window: Window) -> Result<bool, Unseen> {
        todo!()
    }
    /// Puts one window back, or all of them for NONE.
    pub fn back(&self, _window: Window, _front: bool) {
        todo!()
    }
}

/// Puts back what a Lightsuit that ended without a goodbye has left in a corner.
pub fn rescue() {
    todo!()
}

/// What came of opening an app, a file or a page: the same fields as in Python.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Opened {
    pub ok: bool,
    pub denied: bool,
    pub opened: String,
    pub method: String,
    pub error: String,
}

pub fn open_app_or_url(_query: &str, _own_window: bool) -> Opened {
    todo!()
}
pub fn open_page(_address: &str, _own_window: bool) -> bool {
    todo!()
}
