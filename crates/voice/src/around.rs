// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What the assistant needs of the rest of Lightsuit and of Windows. Nothing else in this crate touches either, so tests
//! can put something in their place.

use std::any::Any;
use std::sync::Arc;

use lightsuit_bar::talk::{Command, Kind};
use lightsuit_eyes::{Control, Label, Shot};
use lightsuit_hands::{No, Opened, Step};
use lightsuit_sight::{Image, Picture};
use lightsuit_windows::{Area, Listed, Window};
use serde_json::Value;

/// What the person sees of Lightsuit.
pub trait Bar: Send + Sync {
    fn send(&self, command: Command);
    /// Sends the light to a place on the screen. Returns how many seconds that takes.
    fn act(&self, at: (f64, f64), size: (f64, f64), press: bool, kind: Kind) -> f64;
}

/// What was done, without what was typed or clicked.
pub trait Diary: Send + Sync {
    fn begin(&self, live_model: &str, grounding_model: &str) -> String;
    fn end(&self, session: &str, status: &str);
    fn start(&self, session: &str, service: &str, tool: &str, args: &Value) -> i64;
    fn finish(&self, action: i64, milliseconds: f64, status: &str, approved: bool, error: Option<&str>);
}

/// What no AI may do, and what needs the person's OK.
pub trait Rules: Send + Sync {
    fn blocked(&self, tool: &str, args: &Value) -> bool;
    fn sensitive(&self, tool: &str, args: &Value) -> bool;
    fn review_text(&self, tool: &str, args: &Value) -> String;
}

/// The words in a picture, row by row.
pub type Rows = Vec<Vec<Label>>;

pub trait Eyes: Send + Sync {
    /// The clock that every picture has its time from, in seconds.
    fn now(&self) -> f64;
    fn grab(&self) -> Result<Shot, String>;
    fn small(&self, shot: &Shot, most_wide: usize) -> Image;
    fn jpeg(&self, picture: Picture, quality: u8) -> Vec<u8>;
    fn read(&self, shot: &Shot) -> Rows;
}

/// The windows of the desktop, and the hands that work in them.
pub trait Body: Send + Sync {
    /// The right to use the computer, until it is dropped. The error says who has it.
    fn turn(&self) -> Result<Box<dyn Any>, String>;
    fn front_window(&self) -> Window;
    /// The window in front, seen past Lightsuit's own bar.
    fn front_app(&self) -> Window;
    /// Lightsuit's own bar and drawings.
    fn is_ours(&self, window: Window) -> bool;
    /// Those of Lightsuit itself are not among them.
    fn windows(&self) -> Vec<Listed>;
    fn window_at(&self, x: i32, y: i32) -> Window;
    fn frame_of(&self, window: Window) -> Area;
    fn is_terminal(&self, window: Window) -> bool;
    fn main_screen(&self) -> Area;
    fn window_control(&self, action: &str, title: Option<&str>) -> Value;
    fn open(&self, target: &str) -> Opened;
    fn controls(&self, window: Window) -> Vec<Control>;
    /// Until the person is not working in that window.
    fn wait_turn(&self, window: Window) -> Result<(), No>;
    fn click(&self, window: Window, x: i32, y: i32, button: &str, count: u32) -> Result<(), No>;
    fn write(&self, window: Window, text: &str) -> Result<(), No>;
    fn press(&self, window: Window, keys: &[String]) -> Result<(), No>;
    fn way_along(&self, points: &[(f64, f64)], curve: bool) -> Vec<Step>;
    fn draw(&self, window: Window, way: &[Step]) -> Result<(), No>;
    fn scroll(&self, window: Window, x: i32, y: i32, direction: &str, amount: i32) -> Result<(), No>;
}

#[derive(Clone)]
pub struct Around {
    pub bar: Arc<dyn Bar>,
    pub diary: Arc<dyn Diary>,
    pub rules: Arc<dyn Rules>,
    pub eyes: Arc<dyn Eyes>,
    pub body: Arc<dyn Body>,
}

impl Around {
    pub fn status(&self, state: &str, detail: &str) {
        self.bar.send(Command::Status { state: state.to_owned(), detail: detail.to_owned() });
    }
}
