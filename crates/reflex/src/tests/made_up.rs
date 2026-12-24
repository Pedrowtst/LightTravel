// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! A window that a test has made up, with a small game in it, hands that write down what they do, and a clock that only
//! goes on when somebody waits. So every test is over at once and always ends the same way, whatever the computer is
//! doing meanwhile. The recorded runs come from the same window, so a change to it needs new ones.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use lighttravel_eyes::{Item, Part, Shot, Unseen};
use lighttravel_hands::{No, Step, Way};
use lighttravel_judge::{Apart, Choice, Judge, Map, Trouble};
use lighttravel_sight::{Image, Picture, Rgb};
use lighttravel_windows::Window;
use serde::Deserialize;

use crate::{Fingers, Scene};

pub const CORNER: (i32, i32) = (1000, 500); // where the window is on the screen
const PICTURES: f64 = 100.0; // a second
const TAP_S: f64 = 0.04;

/// Something that can happen later.
type Event = Box<dyn FnOnce()>;

#[derive(Default)]
pub struct Clock {
    now: Cell<f64>,
    /// How long it takes to look at it. Only for those that never wait.
    pub look: Cell<f64>,
    later: RefCell<Vec<(f64, Event)>>,
}

impl Clock {
    pub fn now(&self) -> f64 {
        self.now.set(self.now.get() + self.look.get());
        self.now.get()
    }

    pub fn after(&self, seconds: f64, event: impl FnOnce() + 'static) {
        self.later.borrow_mut().push((self.now() + seconds, Box::new(event)));
    }

    pub fn sleep(&self, seconds: f64) {
        let end = self.now() + seconds.max(0.0);
        loop {
            let next = {
                let mut later = self.later.borrow_mut();
                let due = later.iter().enumerate().filter(|(_, (at, _))| *at <= end);
                let first = due.min_by(|(_, (a, _)), (_, (b, _))| a.total_cmp(b)).map(|(n, _)| n);
                first.map(|n| later.remove(n))
            };
            let Some((at, event)) = next else { break };
            self.now.set(at.max(self.now()));
            event();
        }
        self.now.set(end);
    }
}

pub fn rgb(text: &str) -> Rgb {
    let part = |at: usize| u8::from_str_radix(&text[at..at + 2], 16).unwrap();
    (part(1), part(3), part(5))
}

/// Something on the board. Its places are those of its middle.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Piece {
    pub color: String,
    pub size: (i64, i64),
    pub at: (f64, f64),
    pub falls: f64,                         // pixels a second, and then again from above
    pub steps: HashMap<String, (f64, f64)>, // how far it goes at once with a key
    pub runs: HashMap<String, f64>,         // and how fast to the side as long as it is down
    pub room: Option<(f64, f64)>,           // no farther to the left and to the right
    pub mouse: bool,                        // whether it follows the AI's own mouse
    pub food: bool,                         // for the last one, which eats it when it is there
    pub click: bool,                        // whether a click makes it go away
    pub from: f64,
    pub until: Option<f64>,
    pub then: Option<(f64, String)>, // another colour from some time on
    pub text: String,
}

#[derive(Clone, Deserialize)]
pub struct Board {
    pub size: (usize, usize),
    pub ground: String,
    pub things: Vec<Piece>,
}

enum Input {
    Down(String),
    Up(String),
    Click(f64, f64),
    Mouse(f64),
}

/// The board in its window, seen and used from outside.
pub struct Made {
    pub clock: Rc<Clock>,
    pub board: RefCell<Board>,
    pub did: RefCell<Vec<String>>,
    pub down: RefCell<Vec<String>>,
    pub why: Rc<RefCell<String>>,  // why it can no longer be seen
    pub refuses: RefCell<Vec<No>>, // what the hands say instead of doing the next things
    inputs: RefCell<Vec<(f64, Input)>>,
}

impl Made {
    pub fn new(board: Board) -> Made {
        Made {
            clock: Rc::default(),
            board: board.into(),
            did: RefCell::default(),
            down: RefCell::default(),
            why: Rc::default(),
            refuses: RefCell::default(),
            inputs: RefCell::default(),
        }
    }

    fn input(&self, input: Input) {
        self.inputs.borrow_mut().push((self.clock.now(), input));
    }

    fn does(&self, what: String) -> Result<Way, No> {
        if !self.refuses.borrow().is_empty() {
            return Err(self.refuses.borrow_mut().remove(0));
        }
        self.did.borrow_mut().push(what);
        Ok(Way::Message)
    }

    /// The middle of everything that is still there at some time, by its number.
    fn places(&self, now: f64) -> Vec<(usize, (f64, f64))> {
        let (board, inputs) = (self.board.borrow(), self.inputs.borrow());
        let mut at: Vec<(f64, f64)> = board.things.iter().map(|thing| thing.at).collect();
        let (mut is_there, mut down) = (vec![true; at.len()], Vec::new());
        let mut since = 0.0;
        let run = |at: &mut Vec<(f64, f64)>, down: &[&String], seconds: f64| {
            for (at, thing) in at.iter_mut().zip(&board.things) {
                for key in down {
                    at.0 += thing.runs.get(*key).unwrap_or(&0.0) * seconds;
                }
                if let Some((left, right)) = thing.room {
                    at.0 = at.0.clamp(left, right);
                }
            }
        };
        for (when, input) in inputs.iter().filter(|(when, _)| *when <= now) {
            run(&mut at, &down, when - since);
            since = *when;
            match input {
                Input::Down(key) => {
                    down.push(key);
                    for (at, thing) in at.iter_mut().zip(&board.things) {
                        let (x, y) = thing.steps.get(key).unwrap_or(&(0.0, 0.0));
                        *at = (at.0 + x, at.1 + y);
                    }
                }
                Input::Up(key) => down.retain(|other| *other != key),
                Input::Mouse(x) => {
                    let follow = at.iter_mut().zip(&board.things).filter(|(_, thing)| thing.mouse);
                    follow.for_each(|(at, _)| at.0 = x * 0.8 + 30.0);
                }
                Input::Click(x, y) => {
                    for (n, thing) in board.things.iter().enumerate().filter(|(_, thing)| thing.click) {
                        let (left, top) = corner(at[n], thing.size);
                        let (right, bottom) = (left + thing.size.0, top + thing.size.1);
                        let is_hit = left as f64 <= *x && *x < right as f64 && top as f64 <= *y && *y < bottom as f64;
                        is_there[n] &= !(is_hit && thing.from <= *when && thing.until.is_none_or(|end| *when < end));
                    }
                }
            }
            for (n, thing) in board.things.iter().enumerate().filter(|(_, thing)| thing.food) {
                is_there[n] &= thing.at != at[at.len() - 1];
            }
        }
        run(&mut at, &down, now - since);
        let high = board.size.1 as f64;
        for (at, thing) in at.iter_mut().zip(&board.things).filter(|(_, thing)| thing.falls > 0.0) {
            let half = (thing.size.1 / 2) as f64;
            at.1 = (thing.at.1 + half + thing.falls * now) % (high + thing.size.1 as f64) - half;
        }
        let is_now = |n: &usize| board.things[*n].from <= now && board.things[*n].until.is_none_or(|end| now < end);
        (0..at.len()).filter(|n| is_there[*n]).filter(is_now).map(|n| (n, at[n])).collect()
    }

    pub fn draw(&self, now: f64) -> Image {
        let (places, board) = (self.places(now), self.board.borrow());
        let (width, height) = board.size;
        let pixel = |(r, g, b): Rgb| [b, g, r, 255];
        let mut pixels = vec![pixel(rgb(&board.ground)); width * height];
        for (n, at) in places {
            let thing = &board.things[n];
            let color = thing.then.as_ref().filter(|(from, _)| *from <= now).map_or(&thing.color, |(_, color)| color);
            let (left, top) = corner(at, thing.size);
            let within = |from: i64, long: i64, most: usize| {
                from.clamp(0, most as i64) as usize..(from + long).clamp(0, most as i64) as usize
            };
            for y in within(top, thing.size.1, height) {
                pixels[y * width..][within(left, thing.size.0, width)].fill(pixel(rgb(color)));
            }
        }
        Image::new(pixels.into_flattened(), width, height)
    }

    fn number(&self) -> u64 {
        (self.clock.now() * PICTURES + 1e-6) as u64
    }
}

fn corner((x, y): (f64, f64), (wide, high): (i64, i64)) -> (i64, i64) {
    (x.floor() as i64 - wide / 2, y.floor() as i64 - high / 2)
}

impl Scene for Made {
    fn grab(&self) -> Result<Shot, Unseen> {
        let image = self.draw(self.number() as f64 / PICTURES).into();
        Ok(Shot { image, left: CORNER.0, top: CORNER.1, number: 0, at: self.now() })
    }

    fn watch(&self, (left, top, right, bottom): Part, seen: u64) -> Result<Option<(Image, f64, u64)>, Unseen> {
        if !self.why.borrow().is_empty() {
            return Err(Unseen { text: self.why.borrow().clone(), hint: String::new() });
        }
        let number = self.number();
        if seen == number + 1 {
            return Ok(None);
        }
        let at = number as f64 / PICTURES;
        Ok(Some((Image::of(self.draw(at).view().part(left, top, right, bottom)), at, number + 1)))
    }

    fn corner(&self) -> (i32, i32) {
        CORNER
    }

    /// Each text on the board has a colour of its own, so whoever knows them can read them.
    fn read(&self, picture: Picture) -> Result<Vec<Item>, String> {
        let board = self.board.borrow();
        let items = board.things.iter().filter(|thing| !thing.text.is_empty()).filter_map(|thing| {
            let color = rgb(&thing.color);
            let there = (0..picture.height).flat_map(|y| (0..picture.width).map(move |x| (x, y)));
            let there: Vec<(usize, usize)> = there.filter(|(x, y)| picture.color(*x, *y) == color).collect();
            let (left, right) = (there.iter().map(|(x, _)| *x).min()?, there.iter().map(|(x, _)| *x).max()? + 1);
            let (top, bottom) = (there[0].1, there[there.len() - 1].1 + 1);
            let (left, width) = (left as f64, (right - left) as f64);
            let letter = width / thing.text.chars().count() as f64;
            let (mut words, mut at) = (Vec::new(), 0.0);
            for word in thing.text.split(' ') {
                let long = word.chars().count() as f64;
                words.push((word.to_string(), at * letter, long * letter));
                at += long + 1.0;
            }
            let (text, top, height) = (thing.text.clone(), top as f64, (bottom - top) as f64);
            Some(Item { kind: "text".into(), text, left, top, width, height, words })
        });
        Ok(items.collect())
    }

    fn now(&self) -> f64 {
        self.clock.now()
    }

    fn sleep(&self, seconds: f64) {
        self.clock.sleep(seconds);
    }

    fn aside(&self, work: Box<dyn FnOnce() + Send>) {
        self.clock.after(THINKS_S, work);
    }
}

pub const THINKS_S: f64 = 0.3; // the quick model

impl Fingers for Made {
    fn tap(&self, _: Window, keys: &[String]) -> Result<Way, No> {
        let way = self.does(format!("tap {}", keys.join("+")))?;
        keys.iter().for_each(|key| self.input(Input::Down(key.clone())));
        self.sleep(TAP_S);
        keys.iter().for_each(|key| self.input(Input::Up(key.clone())));
        Ok(way)
    }

    fn hold(&self, _: Window, keys: &[String]) -> Result<(), No> {
        let before = self.down.borrow().clone();
        if before == keys {
            return Ok(());
        }
        self.does(format!("hold {}", keys.join("+")).trim_end().into())?;
        before.iter().filter(|key| !keys.contains(key)).for_each(|key| self.input(Input::Up(key.clone())));
        keys.iter().filter(|key| !before.contains(key)).for_each(|key| self.input(Input::Down(key.clone())));
        *self.down.borrow_mut() = keys.to_vec();
        Ok(())
    }

    fn keep(&self) -> Result<(), No> {
        Ok(())
    }

    fn click(&self, _: Window, x: i32, y: i32, button: &str, count: u32) -> Result<Way, No> {
        self.input(Input::Click(f64::from(x - CORNER.0), f64::from(y - CORNER.1)));
        self.does(format!("click {x},{y} {button} {count}"))
    }

    fn hold_button(&self, _: Window, x: i32, y: i32, seconds: f64) -> Result<Way, No> {
        let way = self.does(format!("hold_button {x},{y} {seconds}"));
        self.sleep(seconds);
        way
    }

    fn go(&self, _: Window, x: i32, _y: i32) -> Result<Way, No> {
        self.input(Input::Mouse(f64::from(x - CORNER.0)));
        self.does(format!("move {x},{_y}"))
    }

    fn draw(&self, _: Window, way: &[Step], seen: &mut dyn FnMut(i32, i32)) -> Result<Way, No> {
        let (first, last) = (way[0], way[way.len() - 1]);
        way.iter().for_each(|(x, y, _)| seen(*x, *y));
        let (many, takes) = (way.len(), way.iter().map(|(_, _, pause)| pause).sum::<f64>());
        self.does(format!("draw {},{} {},{} in {many} steps and {takes:.4} s", first.0, first.1, last.0, last.1))
    }

    fn scroll(&self, _: Window, x: i32, y: i32, direction: &str, amount: i32) -> Result<Way, No> {
        assert_ne!(amount, 13, "this one is a mistake, so that a test can see what comes of it");
        self.does(format!("scroll {x},{y} {direction} {amount}"))
    }

    fn write(&self, _: Window, text: &str) -> Result<Way, No> {
        self.does(format!("type {text}"))
    }
}

/// Says what a test has told it to say, by the first line of the screen, the rule or the question.
#[derive(Default)]
pub struct Oracle {
    pub answers: Mutex<HashMap<String, Choice>>,
    pub pairs: Vec<(String, String)>,
    /// What it says instead the first times.
    pub troubles: Mutex<Vec<Trouble>>,
    pub asked: Mutex<Vec<String>>,
    pub apart: Mutex<Vec<Apart>>,
}

impl Oracle {
    fn say(&self, about: &str) -> Result<Choice, Trouble> {
        self.asked.lock().unwrap().push(about.into());
        let mut troubles = self.troubles.lock().unwrap();
        if !troubles.is_empty() {
            return Err(troubles.remove(0));
        }
        Ok(self.answers.lock().unwrap().get(about).cloned().unwrap_or(choice(&[], 1.0)))
    }
}

pub fn choice(clicks: &[&[&str]], sure: f64) -> Choice {
    let clicks = clicks.iter().map(|group| group.iter().map(|word| word.to_string()).collect()).collect();
    Choice { clicks, sure, rival: String::new(), area: None }
}

impl Judge for Oracle {
    fn name(&self) -> &str {
        "Test"
    }
    fn warm(&self) {}
    fn pick(&self, _rule: &str, screen: &str, _options: &[String]) -> Result<Choice, Trouble> {
        self.say(screen.lines().next().unwrap_or(""))
    }
    fn pairs(&self, _: &str, screen: &str, _: &[String], apart: &Apart) -> Result<Choice, Trouble> {
        self.apart.lock().unwrap().push(apart.clone());
        let fits = |(a, b): &&(String, String)| {
            !apart.contains(&[a.clone(), b.clone()].into()) && screen.contains(a) && screen.contains(b)
        };
        let first = self.pairs.iter().find(fits).map(|(a, b)| vec![a.clone(), b.clone()]);
        self.asked.lock().unwrap().push(first.as_ref().map_or("nothing".into(), |pair| pair.join(" and ")));
        Ok(Choice { clicks: first.into_iter().collect(), ..choice(&[], 0.9) })
    }
    fn find(&self, rule: &str, _view: &Map) -> Result<Choice, Trouble> {
        self.say(rule)
    }
    fn answer(&self, question: &str, _options: &[String], _view: &Map) -> Result<Choice, Trouble> {
        self.say(question)
    }
}

/// Raises the flag after some time.
pub fn stop_after(clock: &Clock, seconds: f64, stop: &'static AtomicBool) {
    clock.after(seconds, move || stop.store(true, Ordering::Relaxed));
}
