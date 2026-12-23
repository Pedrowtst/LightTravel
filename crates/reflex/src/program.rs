// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The world of a script: what it can see in one window, and what the AI's hands can do there. From program.py.
//!
//! A script looks, decides and acts in a loop, up to the speed of the display and without any model. So an AI that needs
//! seconds for a thought can still play a game it has never seen: it works out the rules, writes them down once, and
//! Lightsuit carries them out. What a script can reach is what stands in WORDS below, and nothing else.

mod act;
mod card;
mod explore;
mod see;
mod tell;
mod value;

pub use card::{keys_in, own_words, powers};

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lightsuit_eyes::{Item, Part};
use lightsuit_hands::No;
use lightsuit_judge::{Choice, Judge};
use lightsuit_script::{Args, End, Fault, Map, Script, Steps, Value};
use lightsuit_sight::{Image, Likeness, Mask, SameColors};
use lightsuit_windows::Window;

use crate::needs::memory_used;
use crate::questions::Questions;
use crate::rule::PATIENCE_LOOK_S;
use crate::words::Beside;
use crate::{Eye, Fingers, Run};
use tell::Sought;
use value::{number_or, text_of, whole_or};

const LOOK_S: f64 = 0.1; // a look waits at most this long for something new, so that a script can also count time
const AFTER_S: f64 = 2.0; // for the last words of a script, once its time is up
const STALE_S: f64 = 3.0; // what a script reads this long after its last look is about the past
const ROOM: usize = 1_000_000_000; // bytes that it may fill
const EFFECT_S: f64 = 0.1; // after this, one can see what a key did
const ANY: usize = usize::MAX;

/// Lets the light go to a place on the screen, with how large the thing there is.
pub type Touch<'a> = &'a mut dyn FnMut(i32, i32, (f64, f64));

/// One window for one run of a script. The fields are those of World.__init__ in Python, and mean the same.
pub struct Start<'a> {
    pub eye: Eye<'a>,
    /// Hands, or in a test something that writes down what it was told.
    pub hands: &'a dyn Fingers,
    pub window: Window,
    /// The picture that the AI has seen. Its pixels count, whatever the window shows now.
    pub last: Arc<Image>,
    /// A place in the AI's screenshot, times this, is a place in last.
    pub scale: f64,
    /// What remains then to a place in the window, when the AI has seen the whole screen.
    pub origin: (i32, i32),
    pub keys: Vec<String>,
    pub seconds: f64,
    pub stop: &'a AtomicBool,
    pub judge: Option<Arc<dyn Judge>>,
    pub touch: Touch<'a>,
    /// Where it looks when the script names no other area.
    pub part: Option<Part>,
    /// How wide and high the AI's screenshot is.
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
    /// How often it has looked on until nothing moved.
    pub settled: u32,
    /// How often it moved the mouse without a click.
    pub moves: u32,
    pub notes: Vec<String>,
    /// What each key and each click did, when there were only a few. steps() in Python.
    pub steps: String,
    /// What it needs to find its mistake. afterwards() in Python.
    pub afterwards: String,
    /// Evenly from the whole run, with their seconds.
    pub moments: Vec<(f64, Arc<Image>)>,
    pub film: Vec<Arc<Image>>,
    /// Whether its AI seems to count from 0 to 1000 and not in pixels.
    pub thousandths: bool,
}

struct Word {
    name: &'static str,
    takes: &'static str,
    least: usize, // how many of them it needs
    most: usize,  // and how many it may get without their names
    run: fn(&mut World, Args) -> Result<Value, Fault>,
    is_timed: bool,
}

const fn word(
    name: &'static str,
    takes: &'static str,
    least: usize,
    most: usize,
    run: fn(&mut World, Args) -> Result<Value, Fault>,
) -> Word {
    Word { name, takes, least, most, run, is_timed: false }
}

/// The same for one that takes a while. An AI has no feeling for that, so it is told.
const fn timed(
    name: &'static str,
    takes: &'static str,
    least: usize,
    most: usize,
    run: fn(&mut World, Args) -> Result<Value, Fault>,
) -> Word {
    Word { name, takes, least, most, run, is_timed: true }
}

/// In the order in which an AI is told of them when it has used one that is not there.
static WORDS: &[Word] = &[
    word("look", "most", 0, 1, |w, args| w.look(number_or(args, 0, "most", LOOK_S)?).map(Value::Bool)),
    timed("settle", "quiet, most", 0, 2, |w, args| {
        w.settle(number_or(args, 0, "quiet", 0.12)?, number_or(args, 1, "most", 2.0)?).map(Value::Bool)
    }),
    timed("things", "color, near, inside, least", 1, 4, |w, args| {
        let (near, least) = (whole_or(args, 1, "near", 30)?, number_or(args, 3, "least", 20.0)?);
        w.things(&text_of(args, 0, "color"), near, args.get(2, "inside"), least)
    }),
    timed("like", "area, sure, inside", 1, 3, |w, args| {
        w.like(args.get(0, "area").unwrap_or(&Value::None), number_or(args, 1, "sure", 0.9)?, args.get(2, "inside"))
    }),
    word("color", "x, y", 0, ANY, |w, args| w.color(args.given)),
    word("is_color", "x, y, color, near", 0, ANY, |w, args| w.is_color(args.given, whole_or(args, ANY, "near", 30)?)),
    word("alike", "a, b, near", 2, 3, |_, args| {
        see::are_alike(&text_of(args, 0, "a"), &text_of(args, 1, "b"), whole_or(args, 2, "near", 30)?)
    }),
    timed("words", "text, inside", 0, ANY, |w, args| w.words(args.given, args.get(ANY, "inside")).map(Value::list)),
    timed("read", "inside", 0, 1, |w, args| w.read(args.get(0, "inside")).map(|text| Value::from(&*text))),
    timed("find", "what, inside", 1, 2, |w, args| w.find(&text_of(args, 0, "what"), args.get(1, "inside"))),
    timed("ask", "question, options, inside", 2, 3, |w, args| {
        w.ask(&text_of(args, 0, "question"), args.get(1, "options").unwrap_or(&Value::None), args.get(2, "inside"))
    }),
    timed("press", "keys, times, seconds", 1, 3, |w, args| {
        let (times, seconds) = (whole_or(args, 1, "times", 1)?, number_or(args, 2, "seconds", 0.0)?);
        w.press(&text_of(args, 0, "keys"), times, seconds).map(Value::Bool)
    }),
    word("hold", "keys", 0, ANY, |w, args| w.hold(args.given).map(Value::Bool)),
    word("release", "", 0, 0, |w, _| w.release().map(|()| Value::None)),
    timed("click", "x, y, button, times, seconds", 0, ANY, |w, args| {
        let is_right = args.get(ANY, "button").is_some_and(|button| button.as_str() == Some("right"));
        let (times, seconds) = (whole_or(args, ANY, "times", 1)?, number_or(args, ANY, "seconds", 0.0)?);
        w.click(args.given, is_right, times, seconds).map(Value::Bool)
    }),
    word("move", "x, y", 0, ANY, |w, args| w.go(args.given).map(Value::Bool)),
    timed("drag", "places, curve", 1, 2, |w, args| {
        let curve = args.get(1, "curve").is_some_and(Value::is_true);
        w.drag(args.get(0, "places").unwrap_or(&Value::None), curve).map(Value::Bool)
    }),
    timed("scroll", "direction, amount, x, y", 0, ANY, |w, args| {
        let (is_up, amount) = (text_of(args, 0, "direction") == "up", whole_or(args, 1, "amount", 3)?);
        w.scroll(is_up, amount, args.given.get(2..).unwrap_or(&[])).map(Value::Bool)
    }),
    timed("type", "text", 1, 1, |w, args| w.write(&text_of(args, 0, "text")).map(Value::Bool)),
    timed("wait", "seconds", 1, 1, wait),
    word("note", "values", 0, ANY, |w, args| {
        w.note(&args.given.iter().map(lightsuit_script::in_words).collect::<Vec<_>>().join(" "));
        Ok(Value::None)
    }),
    word("stop", "why", 0, 1, |w, args| {
        w.why = text_of(args, 0, "why").chars().take(tell::LETTERS).collect();
        Err(Fault::over(&*w.why))
    }),
    word("seconds", "", 0, 0, |w, _| Ok(Value::Float(w.seconds()))),
    word("explore", "keys", 0, ANY, |w, args| w.explore(args.given).map(|()| Value::None)),
];
/// time.sleep(), which many write out of habit.
static SLEEP: Word = word("sleep", "seconds", 1, 1, wait);
/// The other names that a script finds there. The first two are words of the language itself.
const MORE: &[&str] = &["numbers", "distance", "width", "height", "memory", "print", "time"];
const READING: &[&str] =
    &["look", "things", "like", "color", "is_color", "alike", "words", "read", "find", "ask", "explore"];

fn wait(world: &mut World, args: Args) -> Result<Value, Fault> {
    world.wait(number_or(args, 0, "seconds", 0.0)?).map(|()| Value::None)
}

/// The names that a script can use in its world, for Script::check().
pub fn known() -> Vec<&'static str> {
    WORDS.iter().map(|word| word.name).chain(MORE.iter().copied()).collect()
}

/// Those of them that read the screen.
pub fn reading() -> Vec<&'static str> {
    READING.to_vec()
}

/// What can end a script, and what has to go on while it waits.
#[derive(Clone, Copy)]
struct Reins<'a> {
    hands: &'a dyn Fingers,
    stop: &'a AtomicBool,
    end: f64,
}

impl Reins<'_> {
    fn is_over(&self, eye: &Eye) -> bool {
        eye.now() > self.end + AFTER_S || self.stop.load(Ordering::Relaxed) || eye.has_gone()
    }

    /// Repeats the keys that are held down, and tells whether it is time to end.
    fn tick(&self, eye: &Eye) -> Result<bool, Fault> {
        self.hands.keep().map_err(refused)?;
        Ok(self.is_over(eye) || eye.now() > self.end)
    }
}

fn refused(no: No) -> Fault {
    let (No::Unreachable(why) | No::Late(why)) = no;
    Fault::called("", why)
}

/// One window for one run of a script.
struct World<'a> {
    run: Run,
    looks: u32,
    changes: u32, // how many of them were something new
    settled: u32,
    moves: u32,
    notes: Vec<String>,
    why: String,
    film: Vec<(f64, Arc<Image>)>, // moments from while it runs, with their seconds
    apart: f64,                   // seconds between two of them
    sought: Vec<Sought>,
    spent: Vec<(&'static str, f64)>, // seconds in each of the things that take a while
    restless: f64,                   // and those that it waited in vain for everything to come to rest
    eye: Eye<'a>,
    reins: Reins<'a>,
    window: Window,
    last: Arc<Image>,
    scale: f64,
    off: (f64, f64),
    keys: Vec<String>,
    asks: Option<Questions<'a>>,
    touch: Option<Touch<'a>>, // away for as long as a drag has it
    all: Option<Part>,
    shown: (usize, usize),
    thousandths: bool,
    start: f64,
    seen: f64, // when it looked last
    new: bool, // whether that was something new, and nothing was done about it yet
    held: Vec<String>,
    steps: lightsuit_sight::Steps,
    mask: Mask,
    samples: HashMap<[u64; 4], (Likeness, SameColors)>,
    written: Vec<(Part, Image, Rc<Vec<Item>>)>, // what was read, and in which picture
    beside: Beside,
    answers: HashMap<(Vec<String>, u64), Choice>, // of the quick model
    full: usize,
    has_rested: bool, // whether it has looked or done something, so that its steps count from zero again
}

/// Whatever happens, no key stays down after it. The memory outlives the run.
pub fn play(script: &Script, memory: &mut Map, start: Start) -> Played {
    let (mut world, kept) = (World::new(start), Value::dict(std::mem::take(memory)));
    let words = world.words_of_a_script(&kept);
    // A mistake of Lightsuit itself ends only this program, where panics unwind.
    let ended = catch_unwind(AssertUnwindSafe(|| script.run(words, &mut world)));
    let _ = world.release();
    let (broke, values) = match ended {
        Ok(run) => {
            if let End::Trouble(text) | End::Over(text) = run.end {
                world.run.trouble = text;
            }
            (run.broke, run.values)
        }
        Err(_) => {
            world.run.trouble = "Lightsuit itself made a mistake in this program, so it ended.".into();
            (0, Vec::new())
        }
    };
    if world.run.trouble.is_empty() {
        world.run.trouble.clone_from(&world.eye.gone);
    }
    world.run.seconds = world.eye.now() - world.start;
    let (steps, afterwards, moments) = (world.tell_steps(), world.afterwards(values, &kept), world.moments(4));
    if let Value::Dict(kept) = &kept {
        *memory = kept.map.take();
    }
    let World { run, why, looks, settled, moves, notes, film, thousandths, .. } = world;
    let film = film.into_iter().map(|(_, picture)| picture).collect();
    Played { run, why, broke, looks, settled, moves, notes, steps, afterwards, moments, film, thousandths }
}

impl<'a> World<'a> {
    fn new(from: Start<'a>) -> Self {
        let Start { eye, hands, window, last, scale, origin, keys, seconds, stop, judge, touch, part, shown } = from;
        let (start, (left, top, right, bottom)) = (eye.now(), eye.part);
        let end = start + seconds;
        let area = part.unwrap_or((0, 0, right - left, bottom - top));
        World {
            run: Run::default(),
            looks: 0,
            changes: 0,
            settled: 0,
            moves: 0,
            notes: Vec::new(),
            why: String::new(),
            film: Vec::new(),
            apart: 0.25,
            sought: Vec::new(),
            spent: Vec::new(),
            restless: 0.0,
            reins: Reins { hands, stop, end },
            window,
            last,
            scale,
            off: (f64::from(origin.0) + left as f64, f64::from(origin.1) + top as f64),
            keys,
            asks: judge.map(|judge| Questions::new(&judge, stop, end, PATIENCE_LOOK_S)),
            touch: Some(touch),
            all: part,
            shown,
            thousandths: false,
            start,
            seen: start,
            new: false,
            held: Vec::new(),
            steps: lightsuit_sight::Steps::new(area),
            mask: Mask::default(),
            samples: HashMap::new(),
            written: Vec::new(),
            beside: Beside::default(),
            answers: HashMap::new(),
            full: memory_used() + ROOM,
            has_rested: false,
            eye,
        }
    }

    fn words_of_a_script(&self, memory: &Value) -> Vec<(Rc<str>, Value)> {
        let of = |name: &str| Value::word(name, WORDS.iter().position(|word| word.name == name).unwrap_or(WORDS.len()));
        let clock = ["sleep", "time", "monotonic", "perf_counter"];
        let clock = clock.map(|name| (name.into(), of(if name == "sleep" { name } else { "seconds" })));
        let long = |side: usize| Value::Int((side as f64 / self.scale).round_ties_even() as i64);
        let mut words: Vec<(Rc<str>, Value)> = WORDS.iter().map(|word| (word.name.into(), of(word.name))).collect();
        words.extend([
            ("width".into(), long(self.last.width)),
            ("height".into(), long(self.last.height)),
            ("print".into(), of("note")),
            ("time".into(), Value::module(clock.into())),
            ("memory".into(), memory.clone()),
        ]);
        words
    }

    // --- time -----------------------------------------------------------------------------------------------

    /// It has done something, so its steps count from zero again. An error when it is time to end.
    fn go_on(&mut self) -> Result<(), Fault> {
        self.has_rested = true;
        if self.reins.is_over(&self.eye) { Err(Fault::over("")) } else { Ok(()) }
    }

    fn use_eyes(&mut self) -> Result<(), Fault> {
        self.go_on()?;
        if self.eye.now() - self.seen > STALE_S {
            let why = "this still reads an old picture. Use look() in that loop, which takes in the new one";
            return Err(Fault::new(why));
        }
        Ok(())
    }

    fn tick(&self) -> Result<bool, Fault> {
        self.reins.tick(&self.eye)
    }

    /// Until the picture changes, which is true, or until it is time to end or there has been enough waiting.
    fn wait_for(&mut self, mut enough: impl FnMut(&mut Eye) -> bool) -> Result<bool, Fault> {
        let (reins, mut fault) = (self.reins, None);
        let new = self.eye.wait(|eye| {
            reins.tick(eye).unwrap_or_else(|no| {
                fault = Some(no);
                true
            }) || enough(eye)
        });
        fault.map_or(Ok(new), Err)
    }

    /// Takes in the newest picture. False when the time is up.
    fn look(&mut self, most: f64) -> Result<bool, Fault> {
        self.go_on()?;
        let limit = self.eye.now() + most.clamp(0.0, 5.0);
        let (mut is_late, mut new) = (false, self.looks == 0);
        while !self.tick()? {
            if self.eye.is_theirs() {
                self.release()?; // the person needs their own keys now
                self.wait_for(|eye| !eye.is_theirs())?;
                self.eye.blink();
            } else if is_late || new {
                break;
            } else {
                new = self.wait_for(|eye| eye.now() > limit)?;
                is_late = self.eye.now() > limit;
            }
        }
        if new {
            self.keep();
        }
        self.changes += u32::from(new && self.looks > 0);
        self.looks += 1;
        (self.seen, self.new) = (self.eye.now(), new);
        if self.tick()? {
            self.release()?;
            self.go_on()?;
            return Ok(false);
        }
        Ok(true)
    }

    /// Looks on until nothing has moved for a moment. False when it keeps on moving.
    fn settle(&mut self, quiet: f64, most: f64) -> Result<bool, Fault> {
        self.go_on()?;
        self.settled += 1;
        let start = self.eye.now();
        let (mut moved, end) = (start, start + most.min(10.0));
        while self.eye.now() < end.min(moved + quiet) && !self.tick()? {
            if self.wait_for(|eye| eye.now() > end.min(moved + quiet))? {
                moved = self.eye.now();
                self.changes += u32::from(self.looks > 0);
            }
        }
        self.keep();
        self.rested();
        self.seen = self.eye.now();
        let is_calm = self.seen - moved >= quiet;
        self.restless += if is_calm { 0.0 } else { self.seen - start };
        Ok(is_calm)
    }

    /// Does nothing for a while, and takes in what is there after it.
    fn wait(&mut self, seconds: f64) -> Result<(), Fault> {
        self.pass(seconds)?;
        if seconds >= EFFECT_S {
            self.rested();
        }
        Ok(())
    }

    fn rested(&mut self) {
        // As long as a key is down, there is more to come.
        if self.held.is_empty() {
            self.steps.rest(&self.eye.image);
        }
    }

    fn pass(&mut self, seconds: f64) -> Result<(), Fault> {
        self.go_on()?;
        let end = self.eye.now() + seconds.clamp(0.0, 30.0);
        while self.eye.now() < end && !self.tick()? {
            self.eye.scene.sleep((end - self.eye.now()).min(0.002));
        }
        self.go_on()?;
        if self.eye.blink() {
            self.keep();
            self.changes += u32::from(self.looks > 0);
        }
        self.seen = self.eye.now();
        Ok(())
    }

    /// How long it has been running.
    fn seconds(&self) -> f64 {
        value::rounded(self.eye.now() - self.start, 3)
    }
}

impl lightsuit_script::World for World<'_> {
    fn over(&mut self) -> Result<bool, Fault> {
        if memory_used() > self.full {
            return Err(Fault::called("", "it keeps far too much in its lists"));
        }
        Ok(self.reins.is_over(&self.eye))
    }

    fn call(&mut self, number: usize, args: Args, steps: &mut Steps) -> Result<Value, Fault> {
        let (word, began) = (WORDS.get(number).unwrap_or(&SLEEP), self.eye.now());
        let result = args.check(word.name, word.takes, word.least, word.most).and_then(|()| (word.run)(self, args));
        if word.is_timed {
            let took = self.eye.now() - began;
            match self.spent.iter_mut().find(|(name, _)| *name == word.name) {
                Some((_, spent)) => *spent += took,
                None => self.spent.push((word.name, took)),
            }
        }
        if std::mem::take(&mut self.has_rested) {
            steps.rest();
        }
        result
    }
}
