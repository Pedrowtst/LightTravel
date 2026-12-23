// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Loops fast enough to live beside a window: see a change, decide, click. From reflex.py. The world of the programs
//! that an AI writes itself is in program.rs, from program.py.
//!
//! on_sight() reacts to a colour or a look-alike within milliseconds. by_rule() reads the words, and a quick model
//! decides what the rule calls for, every single time. by_look() shows that model the picture itself, for things
//! without words. When these two cannot go on, they hand back to the AI in charge and say why, instead of waiting for
//! a change that never comes.

mod needs;
pub mod program;
mod questions;
mod rule;
#[cfg(test)]
mod tests;
mod words;

pub use needs::{Fingers, Scene};
pub use rule::{by_look, by_rule};

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lightsuit_eyes::{Item, Part, Unseen};
use lightsuit_sight::{Image, Picture, Thing};

const NEXT_S: f64 = 0.05; // how long a click may take to show, before the next thing in sight gets its own
const BLINK_S: f64 = 0.0004; // between two looks at whether there is a new picture
const MOVED: usize = 10; // the average change of a spot's pixels, of 255, that means it is not the same

/// What a reflex did, measured.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run {
    pub clicks: u32,
    pub keys: u32,
    pub seconds: f64,
    /// In milliseconds, from a change on the display to its first click.
    pub delays: Vec<f64>,
    /// Seconds that the model's provider made it wait.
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

/// The same for one run that has begun.
#[derive(Clone, Copy)]
struct Until<'a> {
    stop: &'a AtomicBool,
    times: u32,
    start: f64,
    end: f64,
}

impl<'a> Until<'a> {
    fn new(limits: &Limits<'a>, eye: &Eye) -> Self {
        let start = eye.now();
        Until { stop: limits.stop, times: limits.times, start, end: start + limits.seconds }
    }

    fn is_over(&self, run: &Run, eye: &Eye) -> bool {
        self.stop.load(Ordering::Relaxed) || run.clicks >= self.times || eye.now() > self.end
    }

    fn finish(&self, mut run: Run, eye: &Eye) -> Run {
        if run.trouble.is_empty() {
            run.trouble.clone_from(&eye.gone);
        }
        run.seconds = eye.now() - self.start;
        run
    }
}

/// The newest picture of one area of one window, wherever that window is.
pub struct Eye<'a> {
    pub image: Arc<Image>,
    /// When it was on the display.
    pub appeared: f64,
    /// Why the window can no longer be seen.
    pub gone: String,
    pub part: Part,
    scene: &'a dyn Scene,
    theirs: Theirs<'a>,
    seen: u64,
}

impl<'a> Eye<'a> {
    /// scene is a WindowScreen, or a made-up window in a test.
    pub fn new(scene: &'a dyn Scene, part: Part, theirs: Theirs<'a>) -> Result<Eye<'a>, Unseen> {
        let (shot, (left, top, right, bottom)) = (scene.grab()?, part);
        let image = Arc::new(Image::of(shot.view().part(left, top, right, bottom)));
        Ok(Eye { image, appeared: scene.now(), gone: String::new(), part, scene, theirs, seen: 0 })
    }

    fn now(&self) -> f64 {
        self.scene.now()
    }

    fn has_gone(&self) -> bool {
        !self.gone.is_empty()
    }

    /// Whether the person is busy in there. Nobody touches a window that has gone, either.
    fn is_theirs(&mut self) -> bool {
        (self.theirs)().unwrap_or_else(|why| {
            self.gone = why.text;
            true
        })
    }

    /// Takes in the newest picture. False when nothing in the area has changed.
    fn blink(&mut self) -> bool {
        match self.scene.watch(self.part, self.seen) {
            Err(why) => self.gone = why.text,
            Ok(None) => {}
            Ok(Some((new, appeared, seen))) => {
                self.seen = seen;
                if !alike(new.view(), self.image.view()) {
                    (self.image, self.appeared) = (Arc::new(new), appeared);
                    return true;
                }
            }
        }
        false
    }

    /// Until the area changes, which is true, or until there has been enough waiting.
    fn wait(&mut self, mut enough: impl FnMut(&mut Self) -> bool) -> bool {
        while !self.blink() {
            if self.has_gone() || enough(self) {
                return false;
            }
            self.scene.sleep(BLINK_S);
        }
        true
    }

    /// Where a place in the picture is on the screen now.
    fn spot(&self, x: f64, y: f64) -> (i32, i32) {
        let (left, top) = self.scene.corner();
        ((f64::from(left) + self.part.0 as f64 + x) as i32, (f64::from(top) + self.part.1 as f64 + y) as i32)
    }

    /// Milliseconds since a picture was on the display. It can get here even earlier.
    fn since(&self, appeared: f64) -> f64 {
        ((self.now() - appeared) * 1000.0).max(0.0)
    }

    fn is_same(&self, before: &Image, item: &Item) -> bool {
        let start = |side: f64| side.max(0.0) as usize;
        let (left, top) = (start(item.left), start(item.top));
        let (right, bottom) = (left + start(item.width).max(4), top + start(item.height).max(4));
        let [old, new] = [before, &*self.image].map(|image| image.view().part(left, top, right, bottom));
        let mut change = [0; 3];
        for (a, b) in old.all().zip(new.all()) {
            (0..3).for_each(|channel| change[channel] += usize::from(a[channel].abs_diff(b[channel])));
        }
        change.iter().all(|sum| *sum < MOVED * old.width * old.height)
    }
}

/// Whether two pictures are the same to the last pixel.
fn alike(a: Picture, b: Picture) -> bool {
    (a.width, a.height) == (b.width, b.height) && a.rows().zip(b.rows()).all(|(a, b)| a == b)
}

/// Reacts to everything that find() sees, once for each time it appears.
pub fn on_sight(eye: &mut Eye, find: Find, act: Act, limits: Limits) -> Run {
    let (mut run, until, mut done) = (Run::default(), Until::new(&limits, eye), Vec::new());
    while !until.is_over(&run, eye) && !eye.has_gone() {
        if eye.is_theirs() {
            eye.wait(|eye| until.is_over(&run, eye) || !eye.is_theirs());
            continue;
        }
        let Some(mut thing) = find(eye.image.view(), &mut done, eye.now()) else {
            eye.wait(|eye| until.is_over(&run, eye));
            continue;
        };
        let (x, y) = eye.spot(thing.spot.0 as f64, thing.spot.1 as f64);
        match act(x, y, None) {
            Ok(true) => {}
            Ok(false) => continue, // too late for this one, so look again
            Err(Refused(no)) => {
                run.trouble = no;
                break;
            }
        }
        run.delays.push(eye.since(eye.appeared));
        run.clicks += 1;
        thing.clicked = eye.now();
        let next = thing.clicked + NEXT_S;
        done.push(thing);
        eye.wait(|eye| until.is_over(&run, eye) || eye.now() > next);
    }
    until.finish(run, eye)
}
