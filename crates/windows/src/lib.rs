// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What is where on the desktop, and moving windows without taking anything from the person. From win_control.py, with
//! the same names as there.
//!
//! Each function asks the real desktop. The logic is in desktop.rs, and all that talks to Windows is in sys.rs. Between
//! them stands the trait [`Desktop`], so tests can go through the same logic with a made-up desktop (fake.rs, which other
//! crates get with the feature "fake").

mod desktop;
#[cfg(any(test, feature = "fake"))]
pub mod fake;
mod names;
#[cfg(windows)]
mod sys;
#[cfg(test)]
mod tests;

use std::collections::HashSet;

pub use desktop::{Desktop, Show, uncovered};
pub use names::{names_terminal, quoted};
#[cfg(windows)]
pub use sys::{share_keys, this_desktop};

/// "LSUT": all mouse and keyboard input of Lightsuit carries it.
pub const MARKER: usize = 0x4C53_5554;

/// A window of Windows by its handle. NONE is no window, as Windows itself writes it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Window(pub isize);

impl Window {
    pub const NONE: Window = Window(0);

    pub fn is_some(self) -> bool {
        self.0 != 0
    }

    /// This one, or another one if there is none.
    pub fn or(self, other: Window) -> Window {
        if self.is_some() { self } else { other }
    }
}

/// In place of a window to go behind: always in front, or not.
pub const ON_TOP: Window = Window(-1);
pub const NOT_ON_TOP: Window = Window(-2);

/// In pixels of the whole desktop, which begins left of or above zero when a screen stands there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Area {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Area {
        Area { left, top, right, bottom }
    }
    pub fn width(&self) -> i32 {
        self.right - self.left
    }
    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }
    /// The place of its upper left corner.
    pub fn corner(&self) -> (i32, i32) {
        (self.left, self.top)
    }
    pub fn moved(&self, dx: i32, dy: i32) -> Area {
        Area::new(self.left + dx, self.top + dy, self.right + dx, self.bottom + dy)
    }
    /// holds() in Python.
    pub fn holds(&self, x: f64, y: f64) -> bool {
        self.left as f64 <= x && x < self.right as f64 && self.top as f64 <= y && y < self.bottom as f64
    }
}

/// One line of list_top_windows().
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub window: Window,
    pub title: String,
    pub app: String,
    pub focused: bool,
    pub minimized: bool,
    pub maximized: bool,
    pub area: Area,
}

/// Only Windows has a desktop to work on. Elsewhere, the tests bring one of their own.
#[cfg(not(windows))]
pub fn this_desktop() -> &'static dyn Desktop {
    unimplemented!("only Windows has this")
}

macro_rules! on_this_desktop {
    ($($(#[$about:meta])* fn $name:ident($($arg:ident: $kind:ty),*) $(-> $gives:ty)?;)*) => {
        $($(#[$about])* pub fn $name($($arg: $kind),*) $(-> $gives)? { this_desktop().$name($($arg),*) })*
    };
}

on_this_desktop! {
    /// Brings a window to the front, or at least above all others.
    fn raise_window(window: Window);
    /// The same, but only if Windows lets it have the keyboard. Else it stays where it is.
    fn come_forward(window: Window) -> bool;
    /// Brings a minimized window back. With behind, it stays behind that one and out of the way.
    fn show_window(window: Window, behind: Window);
    /// The open windows of all apps, front to back, without their dialogs.
    fn list_top_windows() -> Vec<Listed>;
    fn title_of(window: Window) -> String;
    fn class_of(window: Window) -> String;
    /// Lightsuit's own bar and drawings. An AI must never be able to press Allow.
    fn is_ours(window: Window) -> bool;
    fn program_of(window: Window) -> u32;
    /// A process, the one that started it, and so on up to the app that the person sees.
    fn family_of(process: u32) -> HashSet<u32>;
    /// The window that holds a control.
    fn main_window(window: Window) -> Window;
    /// The window that a dialog or a menu was opened from, however many are in between.
    fn root_window(window: Window) -> Window;
    fn front_window() -> Window;
    /// The window in front, seen past Lightsuit's own bar.
    fn front_app() -> Window;
    /// The dialog that a window has just opened, or the one it is waiting for.
    fn dialog_of(window: Window, now: &[Window], new: &[Window]) -> Window;
    /// The whole window, with the invisible border where it can be made larger.
    fn outline_of(window: Window) -> Area;
    /// What can be seen of it, without its invisible border.
    fn frame_of(window: Window) -> Area;
    /// The app in a window that Windows itself frames, such as Settings. It moves in late.
    fn app_inside(window: Window) -> Window;
    /// Why there is no picture of a window right now, or nothing.
    fn why_unseen(window: Window) -> String;
    /// Whether it is a window or a dialog of its own, and not a menu, a list or a tip.
    fn stands_alone(window: Window) -> bool;
    /// The window that a menu or a list belongs to. Any other window is its own.
    fn own_window(window: Window) -> Window;
    /// The desktop, the taskbar or the Start menu.
    fn is_shell(window: Window) -> bool;
    /// The Start menu or its search, where whatever is typed can be started.
    fn is_start_menu(window: Window) -> bool;
    /// Whether what is typed there can run as a command. A title only hints at it.
    fn is_terminal(window: Window, by_title: bool) -> bool;
    /// The window that shows at a place on the screen, seen past Lightsuit's own bar.
    fn window_at(x: f64, y: f64) -> Window;
    /// The window itself, or the menu, list or dialog it has open at that place.
    fn part_at(window: Window, x: f64, y: f64) -> Window;
    /// The menus and lists that a window has open, back to front.
    fn menus_of(window: Window) -> Vec<Window>;
    /// Whether the person can see that place of the window.
    fn is_visible_at(window: Window, x: f64, y: f64) -> bool;
    /// The windows that a picture of the screen shows, front to back, and where each one is.
    fn showing() -> Vec<(Window, Area)>;
    /// Whether it is there and not minimized.
    fn is_open(window: Window) -> bool;
    /// The windows inside a window, such as the browser that some apps have in them.
    fn parts_of(window: Window) -> Vec<Window>;
    /// Each screen, and the room that the taskbar leaves on it.
    fn screens() -> Vec<(Area, Area)>;
    /// Whether a place is on any screen at all. Windows can reach beyond their edges.
    fn on_screen(x: f64, y: f64) -> bool;
    /// Whether the computer is locked or shows its screen saver.
    fn is_locked() -> bool;
    /// Whether the person plays, watches or presents something. "but" are programs to leave out.
    fn in_full_screen(but: &HashSet<u32>) -> bool;
    /// The solid windows in front of a window, nearest first, and where they are.
    fn covers(window: Window) -> Vec<(Window, Area)>;
    /// The ordinary window right in front of this one, or NONE.
    fn nearest_cover(window: Window) -> Window;
    /// How much of a window the person can see, from 0 to 1.
    fn visible_share(window: Window) -> f64;
    /// Moves a window and puts it behind another one, or ON_TOP and so on. It never becomes the active one by that.
    fn place_window(window: Window, spot: Option<(i32, i32)>, behind: Window);
    /// The place of its upper left corner, also while it is minimized.
    fn spot_of(window: Window) -> (i32, i32);
    /// Changes where a minimized window will be when it comes back.
    fn move_minimized(window: Window, dx: i32, dy: i32);
    /// Leaves a number on a window. It stays there until the window closes. 0 takes it away.
    fn write_note(window: Window, name: &str, note: i64);
    fn note_on(window: Window, name: &str) -> i64;
    /// The taskbar, as long as it stays in front of other windows.
    fn taskbar() -> Window;
    /// Every window that is not inside another one, front to back, hidden ones too.
    fn top_windows() -> Vec<Window>;
    /// Every window that is open, dialogs included, front to back.
    fn open_windows() -> Vec<Window>;
    /// Something quick with the window in front, or with one that has these words in its title. The answer is what the
    /// tool of the voice assistant gives back.
    fn window_control(action: &str, window_title: Option<&str>) -> serde_json::Value;
}
