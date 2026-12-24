// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What only Windows can tell or do about the mouse and the keyboard, one question at a time. The logic asks through this
//! trait, so the tests run through all of it with a made-up computer, on which nothing real is clicked.

use std::sync::{Arc, Mutex, MutexGuard};

use lighttravel_windows::{Area, Desktop, Window};

use crate::No;

pub type Later = Box<dyn FnOnce() + Send>;

/// Error numbers of Windows that mean something here.
pub const DENIED: u32 = 5;
pub const TIMED_OUT: u32 = 1460;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

/// One event of the real mouse or the real keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// The pointer goes to exactly this pixel, and there a button may go down (true) or up.
    Mouse {
        x: i32,
        y: i32,
        button: Option<(Button, bool)>,
    },
    Wheel {
        sideways: bool,
        turn: i32,
    },
    Key {
        key: u16,
        down: bool,
    },
    /// A letter, or one half of it, without any key.
    Letter {
        unit: u16,
        down: bool,
    },
}

impl Event {
    pub fn pointer((x, y): (i32, i32)) -> Event {
        Event::Mouse { x, y, button: None }
    }

    pub fn button((x, y): (i32, i32), button: Button, down: bool) -> Event {
        Event::Mouse { x, y, button: Some((button, down)) }
    }

    /// Keeps a list of what would bring up again all that is down.
    pub fn keep_book(self, ups: &mut Vec<Event>) {
        ups.retain(|up| !up.is_the_same_up(self));
        ups.extend(match self {
            Event::Mouse { x, y, button: Some((button, true)) } => Some(Event::button((x, y), button, false)),
            Event::Key { key, down: true } => Some(Event::Key { key, down: false }),
            Event::Letter { unit, down: true } => Some(Event::Letter { unit, down: false }),
            _ => None,
        });
    }

    /// Wherever the pointer is.
    fn is_the_same_up(self, other: Event) -> bool {
        match (self, other) {
            (Event::Mouse { button: one, .. }, Event::Mouse { button: two, .. }) => one.is_some() && one == two,
            _ => self == other,
        }
    }
}

/// Where the keys of a program go, and what its mouse is busy with.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Keyboard {
    pub focus: Window,
    pub capture: Window,
    /// The window that is being moved or made larger right now.
    pub moved: Option<Window>,
    /// The control with the caret, and where in it.
    pub caret: Option<(Window, Area)>,
}

pub trait Computer: Send + Sync {
    fn desk(&self) -> &dyn Desktop;
    /// The same one, for another thread.
    fn same(&self) -> Arc<dyn Computer>;

    // --- inside of a window
    /// The part of a window at a place of the screen, one level deeper. Neither hidden nor disabled ones count.
    fn child_at(&self, window: Window, x: i32, y: i32) -> Window;
    /// A place of the screen, counted from the corner of a window's inside, and the other way round.
    fn inside_of(&self, window: Window, at: (i32, i32)) -> (i32, i32);
    fn outside_of(&self, window: Window, at: (i32, i32)) -> (i32, i32);
    /// How wide and how high the inside is.
    fn room(&self, window: Window) -> (i32, i32);
    fn knows_double_clicks(&self, window: Window) -> bool;
    fn thread(&self, window: Window) -> u32;
    fn keyboard(&self, thread: u32) -> Keyboard;

    // --- messages. The errors are numbers of Windows
    fn post(&self, window: Window, message: u32, what: usize, place: isize) -> Result<(), u32>;
    /// An empty question, which an app answers between two messages.
    fn ask(&self, window: Window, seconds: f64) -> Result<(), u32>;

    // --- what is held down
    /// Shares the key table with another thread, or stops that.
    fn join(&self, thread: u32, join: bool) -> bool;
    fn table(&self) -> [u8; 256];
    fn set_table(&self, table: &[u8; 256]);
    /// It changes each time that the app has read that key.
    fn is_on(&self, key: u16) -> bool;
    /// Whether it is really down, whoever holds it.
    fn is_down(&self, key: u16) -> bool;
    /// Where a key is on the keyboard.
    fn scan_code(&self, key: u16) -> u16;
    fn key_for(&self, letter: u16) -> Option<u16>;

    // --- the real mouse and keyboard
    fn pointer(&self) -> (i32, i32);
    /// In one piece, never mixed with what the person does. Returns how many of them Windows has taken.
    fn send(&self, events: &[Event]) -> usize;

    /// Does something after so many seconds, meanwhile. Calling what comes back waits until it is done.
    fn later(&self, seconds: f64, what: Later) -> Later;
}

/// What has to happen in the end, whatever fails before that.
pub struct Finally<F: FnMut()>(pub F);

impl<F: FnMut()> Drop for Finally<F> {
    fn drop(&mut self) {
        (self.0)();
    }
}

/// Also when somebody has fallen over with it in the hand.
pub fn open<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|broken| broken.into_inner())
}

pub fn unreachable(text: impl Into<String>) -> No {
    No::Unreachable(text.into())
}
