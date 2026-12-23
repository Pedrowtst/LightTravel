// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The world of a script: what it can see in one window, and what the AI's hands can do there. From program.py.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use lightsuit_eyes::Part;
use lightsuit_judge::Judge;
use lightsuit_script::{Map, Script};
use lightsuit_sight::Image;
use lightsuit_windows::Window;

use crate::{Eye, Fingers, Run};

/// One window for one run of a script. The fields are those of World.__init__ in Python, and mean the same.
pub struct Start<'a> {
    pub eye: Eye<'a>,
    /// Hands, or in a test something that writes down what it was told.
    pub hands: &'a dyn Fingers,
    pub window: Window,
    pub last: Arc<Image>,
    pub scale: f64,
    pub origin: (i32, i32),
    pub keys: Vec<String>,
    pub seconds: f64,
    pub stop: &'a AtomicBool,
    pub judge: Option<Arc<dyn Judge>>,
    pub touch: &'a mut dyn FnMut(i32, i32, (f64, f64)),
    pub part: Option<Part>,
    pub shown: (usize, usize),
}

/// What is left when it has run, for the AI that wrote it.
#[derive(Default)]
pub struct Played {
    pub run: Run,
    /// What it said when it stopped itself.
    pub why: String,
    /// The line of the break that ended its last loop, if one did.
    pub broke: u32,
    pub looks: u32,
    pub settled: u32,
    pub moves: u32,
    pub notes: Vec<String>,
    /// steps() and afterwards() in Python.
    pub steps: String,
    pub afterwards: String,
    pub moments: Vec<(f64, Arc<Image>)>,
    pub film: Vec<Arc<Image>>,
    pub thousandths: bool,
}

/// The names that a script can use in its world, for Script::check().
pub fn known() -> Vec<&'static str> {
    todo!()
}
/// Those of them that read the screen.
pub fn reading() -> Vec<&'static str> {
    todo!()
}
/// Whatever happens, no key stays down after it. The memory outlives the run.
pub fn play(_script: &Script, _memory: &mut Map, _start: Start) -> Played {
    todo!()
}
/// Every key that it can press, because it stands there as a text of its own.
pub fn keys_in(_script: &Script) -> Vec<String> {
    todo!()
}
/// The functions of its own that go before Lightsuit's with the same name, in order.
pub fn own_words(_script: &Script) -> Vec<String> {
    todo!()
}
/// What it can do, for the card that asks the person.
pub fn powers(_script: &Script) -> String {
    todo!()
}
