// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Seeing windows and the screen, and reading what is in them. From window_screen.py, screen.py, printer.py, uia.py and
//! vision.py.

use std::sync::Arc;
use std::time::Duration;

use lightsuit_sight::{Image, Picture};
use lightsuit_windows::{Area, Window};

/// There is no picture of the window. The text says why, and the hint what an AI can do about it.
#[derive(Clone, Debug, PartialEq)]
pub struct Unseen {
    pub text: String,
    pub hint: String,
}

/// One full picture of a screen or a window. Equal numbers mean equal pixels.
#[derive(Clone)]
pub struct Shot {
    pub image: Arc<Image>,
    pub left: i32,
    pub top: i32,
    pub number: u64,
    /// When it was known to be right, on now()'s clock.
    pub at: f64,
}

impl Shot {
    pub fn width(&self) -> usize {
        self.image.width
    }
    pub fn height(&self) -> usize {
        self.image.height
    }
    pub fn view(&self) -> Picture<'_> {
        self.image.view()
    }
    /// image() in Python: made smaller, never larger.
    pub fn small(&self, _most_wide: usize) -> Image {
        todo!()
    }
    /// On grey ground, so that a pixel is a thousandth in both directions.
    pub fn in_square(&self, _side: usize) -> Image {
        todo!()
    }
}

pub fn side_by_side(_pictures: &[Picture], _width: usize, _gap: usize) -> Image {
    todo!()
}
/// Files of pictures, made by Windows (WIC).
pub fn jpeg(_image: Picture, _quality: u8) -> Vec<u8> {
    todo!()
}
pub fn png(_image: Picture) -> Vec<u8> {
    todo!()
}
pub fn base64(_data: &[u8]) -> String {
    todo!()
}
/// Seconds since this program began. Whatever waits or measures in Lightsuit uses this clock.
pub fn now() -> f64 {
    todo!()
}
/// Warms up what the first picture of a window needs, on a thread that nobody waits for.
pub fn prepare() {
    todo!()
}

/// Left, top, right and bottom in a picture.
pub type Part = (usize, usize, usize, usize);

/// The picture of one window, also while others cover it. From any thread.
pub struct WindowScreen {}

impl WindowScreen {
    pub fn new(_window: Window) -> Result<WindowScreen, Unseen> {
        todo!()
    }
    pub fn window(&self) -> Window {
        todo!()
    }
    pub fn title(&self) -> String {
        todo!()
    }
    pub fn grab(&self) -> Result<Shot, Unseen> {
        todo!()
    }
    /// That part, if the window has drawn since the picture with this number, with when it was drawn and its number.
    pub fn watch(&self, _part: Part, _seen: u64) -> Result<Option<(Image, f64, u64)>, Unseen> {
        todo!()
    }
    pub fn wake(&self, _action: &mut dyn FnMut() -> bool) -> bool {
        todo!()
    }
    pub fn close(&self) {
        todo!()
    }
}

/// The whole main screen, for when an AI starts or asks for it. The bar records that screen already, and Windows allows
/// one recording for each program. So give() lets the bar hand over what it has.
pub struct Screen {}

impl Screen {
    pub fn new() -> Screen {
        todo!()
    }
    pub fn grab(&self) -> Result<Shot, Unseen> {
        todo!()
    }
}

impl Default for Screen {
    fn default() -> Self {
        Self::new()
    }
}

/// What can be looked at again and again: a window, or the whole screen.
pub trait Looks {
    fn grab(&self) -> Result<Shot, Unseen>;
}

impl Looks for WindowScreen {
    fn grab(&self) -> Result<Shot, Unseen> {
        self.grab()
    }
}

impl Looks for Screen {
    fn grab(&self) -> Result<Shot, Unseen> {
        self.grab()
    }
}

/// The picture once it has reacted to an action and stopped moving, and the app answers again.
pub fn settled(_eye: &dyn Looks, _since: &Shot, _limit: f64, _answers: &dyn Fn() -> bool) -> Result<Shot, Unseen> {
    todo!()
}

/// Something in a window that a person could name, through the interface for screen readers.
#[derive(Clone, Debug, PartialEq)]
pub struct Control {
    pub kind: &'static str,
    pub name: String,
    pub area: Area,
}

/// Which of these names a title means.
pub fn meant(_title: &str, _names: &[String]) -> Option<usize> {
    todo!()
}

/// Asks an app what is in its window, on a thread of its own, so that an app that hangs holds nobody up.
pub struct Reader {}

impl Reader {
    pub fn new() -> Reader {
        todo!()
    }
    pub fn controls(&self, _window: Window, _limit: Duration) -> Vec<Control> {
        todo!()
    }
    /// What it did, in the words of uia.py, or an empty text.
    pub fn press(&self, _window: Window, _x: i32, _y: i32, _double: bool, _heard: bool) -> Result<String, String> {
        todo!()
    }
    pub fn tabs(&self, _window: Window) -> Result<Vec<String>, String> {
        todo!()
    }
    pub fn choose(&self, _window: Window, _title: &str) -> Result<String, String> {
        todo!()
    }
    pub fn write(&self, _window: Window, _x: i32, _y: i32, _text: &str) -> Result<bool, String> {
        todo!()
    }
}

impl Default for Reader {
    fn default() -> Self {
        Self::new()
    }
}

/// A word that was read, with its place in thousandths of the picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Something that can be named: a control or a phrase. The place is in pixels of the picture it was read from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub kind: String,
    pub text: String,
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    /// Each with how far it is from the left, and its width.
    pub words: Vec<(String, f64, f64)>,
}

impl Item {
    /// Rounded as Python does it: a half goes to the even one.
    pub fn middle(&self) -> (i32, i32) {
        (
            (self.left + self.width / 2.0).round_ties_even() as i32,
            (self.top + self.height / 2.0).round_ties_even() as i32,
        )
    }
    pub fn holds(&self, x: f64, y: f64) -> bool {
        self.left <= x && x <= self.left + self.width && self.top <= y && y <= self.top + self.height
    }
    pub fn parts(&self, _text: &str) -> Vec<Item> {
        todo!()
    }
}

/// Reads the words in a picture with what Windows has for that. The rows are from top to bottom.
pub fn read_labels(_image: Picture) -> Result<Vec<Vec<Label>>, String> {
    todo!()
}
pub fn phrases(_rows: &[Vec<Label>], _image: Picture) -> Vec<Item> {
    todo!()
}
/// find() in vision.py: the labels that a target means.
pub fn labels_of(_rows: &[Vec<Label>], _target: &str) -> Vec<Label> {
    todo!()
}
/// _norm() in app_launcher.py: how two names are compared, without accents, capitals and signs.
pub fn norm(_text: &str) -> String {
    todo!()
}
