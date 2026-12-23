// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Seeing windows and the screen, and reading what is in them. From window_screen.py, screen.py, printer.py, uia.py and
//! vision.py.

mod marks;
mod scale;
mod shot;
mod words;

#[cfg(windows)]
mod files;
#[cfg(windows)]
mod gpu;
#[cfg(windows)]
mod paper;
#[cfg(windows)]
mod printer;
#[cfg(windows)]
mod reader;
#[cfg(windows)]
mod reading;
#[cfg(windows)]
mod screen;
#[cfg(windows)]
mod win;
#[cfg(windows)]
mod window_screen;

/// What is where on the desktop.
#[cfg(all(windows, not(test)))]
mod desk {
    pub use lightsuit_windows::{app_inside, frame_of, is_ours, menus_of, outline_of, title_of, why_unseen};
}
#[cfg(all(windows, test))]
#[path = "stand_in.rs"]
mod desk;

#[cfg(all(windows, test))]
mod tests;

#[cfg(not(windows))]
mod elsewhere;

use std::sync::LazyLock;
use std::time::Instant;

use lightsuit_windows::Area;

pub use marks::{FrameLabels, named_marks};
pub use scale::{Way, reduced, resized};
pub use shot::{Looks, Shot, settled, side_by_side, small};
pub use words::{Item, Label, labels_of, meant, norm, phrases};

#[cfg(windows)]
pub use self::{
    files::{jpeg, png},
    gpu::prepare,
    paper::with_texts,
    reader::Reader,
    reading::read_labels,
    screen::Screen,
    window_screen::WindowScreen,
};
#[cfg(not(windows))]
pub use elsewhere::*;

/// There is no picture of the window. The text says why, and the hint what an AI can do about it.
#[derive(Clone, Debug, PartialEq)]
pub struct Unseen {
    pub text: String,
    pub hint: String,
}

impl Unseen {
    pub fn new(text: impl Into<String>) -> Unseen {
        let hint = " Use focus to bring it back, or call look with window \"screen\" to see everything.";
        Unseen { text: text.into(), hint: hint.into() }
    }
}

/// Left, top, right and bottom in a picture.
pub type Part = (usize, usize, usize, usize);

/// Something in a window that a person could name, through the interface for screen readers.
#[derive(Clone, Debug, PartialEq)]
pub struct Control {
    pub kind: &'static str,
    pub name: String,
    pub area: Area,
}

/// Seconds since this program began. Whatever waits or measures in Lightsuit uses this clock.
pub fn now() -> f64 {
    static BEGAN: LazyLock<Instant> = LazyLock::new(Instant::now);
    BEGAN.elapsed().as_secs_f64()
}

/// For pictures that go to an AI.
pub fn base64(data: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(data.len().div_ceil(3) * 4);
    for some in data.chunks(3) {
        let bits = some.iter().fold(0, |bits, byte| bits << 8 | usize::from(*byte)) << (8 * (3 - some.len()));
        for n in 0..4 {
            text.push(if n > some.len() { '=' } else { SIGNS[bits >> (18 - 6 * n) & 63].into() });
        }
    }
    text
}
