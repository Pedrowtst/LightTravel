// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Loops fast enough to live beside a window: see a change, decide, click. From reflex.py. The world of the programs
//! that an AI writes itself is in program.rs, from program.py.

mod needs;
pub mod program;

pub use needs::{Fingers, Scene};

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use lightsuit_eyes::{Item, Part, Unseen};
use lightsuit_judge::Judge;
use lightsuit_sight::{Picture, Thing};

/// What a reflex did, measured.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run {
    pub clicks: u32,
    pub keys: u32,
    pub seconds: f64,
    /// In milliseconds, from a change on the display to its first click.
    pub delays: Vec<f64>,
    pub paused: f64,
    pub trouble: String,
}

/// A click that Lightsuit will not make on its own. The text says why.
#[derive(Clone, Debug, PartialEq)]
pub struct Refused(pub String);

/// Clicks a place on the screen. False when the moment has passed.
pub type Act<'a> = &'a mut dyn FnMut(i32, i32, Option<&Item>) -> Result<bool, Refused>;
/// Looks for the next thing. It gets what was clicked already, and the time.
pub type Find<'a> = &'a mut dyn FnMut(Picture, &mut Vec<Thing>, f64) -> Option<Thing>;
/// Whether the person is clicking or typing in that window right now. An error is why the window has gone.
pub type Theirs<'a> = Box<dyn FnMut() -> Result<bool, Unseen> + 'a>;

/// What every reflex has to respect.
pub struct Limits<'a> {
    pub stop: &'a AtomicBool,
    pub times: u32,
    pub seconds: f64,
}

/// The newest picture of one area of one window, wherever that window is.
pub struct Eye<'a> {
    _scene: &'a dyn Scene,
}

impl<'a> Eye<'a> {
    /// scene is a WindowScreen, or a made-up window in a test.
    pub fn new(_scene: &'a dyn Scene, _part: Part, _theirs: Theirs<'a>) -> Result<Eye<'a>, Unseen> {
        todo!()
    }
}

pub fn on_sight(_eye: &mut Eye, _find: Find, _act: Act, _limits: Limits) -> Run {
    todo!()
}
/// The model is shared, because an answer that is lost for long must not hold up the end.
pub fn by_rule(
    _eye: &mut Eye,
    _judge: &Arc<dyn Judge>,
    _rule: &str,
    _pairs: bool,
    _guess: bool,
    _act: Act,
    _limits: Limits,
) -> Run {
    todo!()
}
pub fn by_look(_eye: &mut Eye, _judge: &Arc<dyn Judge>, _rule: &str, _guess: bool, _act: Act, _limits: Limits) -> Run {
    todo!()
}
