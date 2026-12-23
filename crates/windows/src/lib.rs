// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What is where on the desktop, and moving windows without taking anything from the person. From win_control.py, with
//! the same names as there.

use std::collections::HashSet;

/// A window of Windows by its handle. NONE is no window, as Windows itself writes it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Window(pub isize);

impl Window {
    pub const NONE: Window = Window(0);

    pub fn is_some(self) -> bool {
        self.0 != 0
    }
}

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
    pub fn width(&self) -> i32 {
        self.right - self.left
    }
    pub fn height(&self) -> i32 {
        self.bottom - self.top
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

macro_rules! later {
    ($($(#[$about:meta])* fn $name:ident($($arg:ident: $kind:ty),*) $(-> $gives:ty)?;)*) => {
        $($(#[$about])* pub fn $name($($arg: $kind),*) $(-> $gives)? { $(let _ = $arg;)* todo!() })*
    };
}

later! {
    fn raise_window(window: Window);
    fn show_window(window: Window, behind: Window);
    fn list_top_windows() -> Vec<Listed>;
    fn title_of(window: Window) -> String;
    fn class_of(window: Window) -> String;
    /// Lightsuit's own bar and drawings. An AI must never be able to press Allow.
    fn is_ours(window: Window) -> bool;
    fn program_of(window: Window) -> u32;
    fn family_of(process: u32) -> HashSet<u32>;
    fn main_window(window: Window) -> Window;
    fn root_window(window: Window) -> Window;
    fn front_window() -> Window;
    fn front_app() -> Window;
    fn dialog_of(window: Window, now: &[Window], new: &[Window]) -> Window;
    fn outline_of(window: Window) -> Area;
    fn frame_of(window: Window) -> Area;
    fn app_inside(window: Window) -> Window;
    fn why_unseen(window: Window) -> String;
    fn stands_alone(window: Window) -> bool;
    fn own_window(window: Window) -> Window;
    fn is_shell(window: Window) -> bool;
    fn is_start_menu(window: Window) -> bool;
    fn is_terminal(window: Window, by_title: bool) -> bool;
    fn window_at(x: f64, y: f64) -> Window;
    fn part_at(window: Window, x: f64, y: f64) -> Window;
    fn menus_of(window: Window) -> Vec<Window>;
    fn is_visible_at(window: Window, x: f64, y: f64) -> bool;
    fn showing() -> Vec<(Window, Area)>;
    fn is_open(window: Window) -> bool;
    fn parts_of(window: Window) -> Vec<Window>;
    fn screens() -> Vec<(Area, Area)>;
    fn on_screen(x: f64, y: f64) -> bool;
    fn is_locked() -> bool;
    fn in_full_screen(but: &HashSet<u32>) -> bool;
    fn covers(window: Window) -> Vec<(Window, Area)>;
    fn nearest_cover(window: Window) -> Window;
    fn uncovered(area: Area, screen: Area, solid: &[Area]) -> i64;
    fn visible_share(window: Window) -> f64;
    /// Behind another window, or ON_TOP and so on.
    fn place_window(window: Window, spot: Option<(i32, i32)>, behind: Window);
    fn spot_of(window: Window) -> (i32, i32);
    fn move_minimized(window: Window, dx: i32, dy: i32);
    fn write_note(window: Window, name: &str, note: i64);
    fn note_on(window: Window, name: &str) -> i64;
    fn taskbar() -> Window;
    fn top_windows() -> Vec<Window>;
    fn open_windows() -> Vec<Window>;
    /// The answer is what the tool of the voice assistant gives back.
    fn window_control(action: &str, window_title: Option<&str>) -> serde_json::Value;
}
