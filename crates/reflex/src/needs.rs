// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What reflexes need of a window and of the hands, and no more. So a test can make up both, and even the time.

use std::thread;
use std::time::Duration;

use lightsuit_eyes::{Item, Part, Shot, Unseen, WindowScreen, phrases, read_labels};
use lightsuit_hands::{Hands, No, Step, Way};
use lightsuit_sight::{Image, Picture};
use lightsuit_windows::{Window, frame_of};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::Threading::GetCurrentProcess;

pub use others::*;

/// The window that a reflex lives beside, and the time that goes by there.
pub trait Scene {
    fn grab(&self) -> Result<Shot, Unseen>;
    /// That part, if the window has drawn since the picture with this number, with when it was drawn and its number.
    fn watch(&self, part: Part, seen: u64) -> Result<Option<(Image, f64, u64)>, Unseen>;
    /// Where its left and its top edge are on the screen now. It may have been moved.
    fn corner(&self) -> (i32, i32);

    fn read(&self, picture: Picture) -> Result<Vec<Item>, String> {
        Ok(phrases(&read_labels(picture)?, picture))
    }
    fn now(&self) -> f64 {
        lightsuit_eyes::now()
    }
    fn sleep(&self, seconds: f64) {
        thread::sleep(Duration::from_secs_f64(seconds.max(0.0)));
    }
    /// Does something while the reflex goes on.
    fn aside(&self, work: Box<dyn FnOnce() + Send>) {
        thread::spawn(work);
    }
}

impl Scene for WindowScreen {
    fn grab(&self) -> Result<Shot, Unseen> {
        self.grab()
    }
    fn watch(&self, part: Part, seen: u64) -> Result<Option<(Image, f64, u64)>, Unseen> {
        self.watch(part, seen)
    }
    fn corner(&self) -> (i32, i32) {
        let frame = frame_of(self.window());
        (frame.left, frame.top)
    }
}

macro_rules! fingers {
    ($(fn $name:ident(&self $(, $arg:ident: $kind:ty)*) -> $gives:ty;)*) => {
        /// What a program that an AI has written can do with the hands.
        pub trait Fingers {
            $(fn $name(&self $(, $arg: $kind)*) -> $gives;)*
        }
        impl Fingers for Hands {
            $(fn $name(&self $(, $arg: $kind)*) -> $gives { Hands::$name(self $(, $arg)*) })*
        }
    };
}

fingers! {
    fn tap(&self, window: Window, keys: &[String]) -> Result<Way, No>;
    fn hold(&self, window: Window, keys: &[String]) -> Result<(), No>;
    fn keep(&self) -> Result<(), No>;
    fn click(&self, window: Window, x: i32, y: i32, button: &str, count: u32) -> Result<Way, No>;
    fn hold_button(&self, window: Window, x: i32, y: i32, seconds: f64) -> Result<Way, No>;
    fn go(&self, window: Window, x: i32, y: i32) -> Result<Way, No>;
    fn draw(&self, window: Window, way: &[Step], seen: &mut dyn FnMut(i32, i32)) -> Result<Way, No>;
    fn scroll(&self, window: Window, x: i32, y: i32, direction: &str, amount: i32) -> Result<Way, No>;
    fn write(&self, window: Window, text: &str) -> Result<Way, No>;
}

/// How much memory this program has for itself.
pub fn memory_used() -> usize {
    let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    let mut info = PROCESS_MEMORY_COUNTERS_EX { cb: size, ..Default::default() };
    // SAFETY: Windows writes no more than the size that it is told, which is that of info.
    let _ = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut info).cast(), size) };
    info.PrivateUsage
}

/// What other parts of Lightsuit know better.
#[cfg(not(test))]
mod others {
    use lightsuit_eyes::Item;
    use lightsuit_judge::Map;
    use lightsuit_sight::Picture;

    pub use lightsuit_hands::{key_codes, way_along};
    pub use lightsuit_policy::{blocked, sensitive};

    pub fn parts_of(item: &Item, text: &str) -> Vec<Item> {
        item.parts(text)
    }
    pub fn map_of(picture: Picture) -> Map {
        Map::new(picture)
    }
    pub fn photo_of(picture: Picture) -> Map {
        Map::photo(picture)
    }
    pub fn field(map: &Map, name: &str) -> (f64, f64, f64, f64) {
        map.field(name)
    }
}

/// Until those parts are there, the tests of this crate have to do with these.
#[cfg(test)]
#[path = "tests/stand_in.rs"]
mod others;
