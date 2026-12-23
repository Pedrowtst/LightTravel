// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! A made-up computer: a desktop that also takes messages, keys and clicks. It writes down all that is sent, in the words
//! of tests/expected/make.py, where the Python version has the same one.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use lightsuit_windows::fake::{BEGAN, INSIDE, Made, Pane};
use lightsuit_windows::{Desktop, Window};
use serde_json::{Value, json};

use crate::computer::{Button, Computer, Event, Keyboard, Later, TIMED_OUT, open};
use crate::hands::{Controls, Person};
use crate::messages::KEY_UP;

const GONE: u32 = 1400;
/// As the reader of the eyes says it.
const NO_ANSWER: &str = "That app has not answered yet and may still do it, so look before you repeat that.";

#[derive(Default)]
pub struct State {
    /// When in milliseconds, the window that was in front, and what was sent.
    pub log: Vec<Value>,
    pub held: HashSet<u16>,            // by the person
    pub ours: Vec<Event>,              // what brings up again the real keys and buttons that Lightsuit has down
    pub keyboard: HashMap<u32, isize>, // which window has the keyboard of a program
    pub pointer: (i32, i32),
    pub carrier: isize,   // what holds the mouse while something is carried
    pub busy: (f64, f64), // from when to when an app does not answer
    pub used: Vec<(isize, f64)>,
    pub typed: f64,
    pub stopped: bool,
    pub beliefs: HashMap<u32, HashSet<u16>>, // what an app takes to be held down
    pub joined: u32,
    unread: usize, // real keys that the app has not read yet
    read: usize,
    asked: usize,
    /// What controls do, or nothing when their app does not say whether it did it.
    pub press: Option<String>,
    pub ticks: Option<String>,
    pub fills: Option<bool>,
    /// How often something was asked that can go wrong. At one of these numbers it does, or right after it the person
    /// stops the AI.
    pub calls: usize,
    pub fails_at: usize,
    pub stops_at: usize,
}

pub struct Fake {
    pub made: Arc<Made>,
    state: Mutex<State>,
    me: Weak<Fake>,
}

impl Fake {
    pub fn new(panes: impl IntoIterator<Item = Pane>) -> Arc<Fake> {
        let nothing = Some(String::new());
        let state = State {
            pointer: (5, 5),
            typed: BEGAN - 99.0,
            press: nothing.clone(),
            ticks: nothing,
            fills: Some(false),
            ..Default::default()
        };
        Arc::new_cyclic(|me| Fake { made: Made::new(panes), state: Mutex::new(state), me: me.clone() })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        open(&self.state)
    }

    pub fn with<T>(&self, use_: impl FnOnce(&mut State) -> T) -> T {
        use_(&mut self.state())
    }

    fn me(&self) -> Arc<Fake> {
        self.me.upgrade().unwrap()
    }

    fn note(&self, mut what: Vec<Value>) {
        let mut line = vec![json!(self.milliseconds()), json!(self.made.front())];
        line.append(&mut what);
        self.state().log.push(Value::Array(line));
    }

    /// Since the beginning.
    pub fn milliseconds(&self) -> f64 {
        ((self.made.now() - BEGAN) * 1e6).round_ties_even() / 1e3
    }

    /// Something that can go wrong. It gets to know whether it does.
    fn call<T>(&self, does: impl FnOnce(bool) -> T) -> T {
        let (number, wrong) = self.with(|state| {
            state.calls += 1;
            (state.calls, state.calls == state.fails_at)
        });
        let done = does(wrong);
        if self.with(|state| number == state.stops_at) {
            self.stops();
        }
        done
    }

    pub fn stops(&self) {
        self.with(|state| state.stopped = true);
        self.note(vec![json!("stops")]);
    }

    /// Something that happens by itself after a while.
    pub fn later(&self, seconds: f64, what: impl FnOnce(&Fake) + Send + 'static) {
        let me = self.me.clone();
        self.made.later(seconds, move || {
            if let Some(me) = me.upgrade() {
                what(&me);
            }
        });
    }

    pub fn uses(&self, window: isize) {
        let now = self.made.now();
        self.with(|state| {
            state.used.retain(|(used, _)| *used != window);
            state.used.push((window, now));
        });
    }
}

impl Fake {
    fn happens(&self, event: Event) {
        self.with(|state| {
            state.unread += usize::from(event == Event::Key { key: 0xE8, down: true });
            event.keep_book(&mut state.ours);
        });
        if let Event::Mouse { x, y, button } = event {
            self.with(|state| state.pointer = (x, y));
            let there = self.made.under(x, y);
            if button.is_some_and(|(_, down)| down) && there.is_some() {
                self.made.raise(there.0);
            }
        }
    }
}

impl Computer for Fake {
    fn desk(&self) -> &dyn Desktop {
        &*self.made
    }
    fn same(&self) -> Arc<dyn Computer> {
        self.me()
    }

    fn child_at(&self, window: Window, _x: i32, _y: i32) -> Window {
        let has_one = window.0 < INSIDE && !self.made.pane(window.0).inside.is_empty();
        if has_one { Window(window.0 + INSIDE) } else { window }
    }
    fn inside_of(&self, window: Window, at: (i32, i32)) -> (i32, i32) {
        let (left, top) = self.made.pane(window.0).area.corner();
        (at.0 - left, at.1 - top)
    }
    fn outside_of(&self, window: Window, at: (i32, i32)) -> (i32, i32) {
        let (left, top) = self.made.pane(window.0).area.corner();
        (at.0 + left, at.1 + top)
    }
    fn room(&self, window: Window) -> (i32, i32) {
        let area = self.made.pane(window.0).area;
        (area.width(), area.height())
    }
    fn knows_double_clicks(&self, _window: Window) -> bool {
        true
    }
    fn thread(&self, window: Window) -> u32 {
        self.made.pane(window.0).program
    }
    fn keyboard(&self, thread: u32) -> Keyboard {
        let state = self.state();
        let focus = Window(state.keyboard.get(&thread).copied().unwrap_or(0));
        Keyboard { focus, capture: Window(state.carrier), ..Default::default() }
    }

    fn post(&self, window: Window, message: u32, what: usize, place: isize) -> Result<(), u32> {
        self.call(|wrong| {
            let there = self.made.exists(window) && !wrong;
            let word = if there { "post" } else { "lost" };
            self.note(vec![json!(word), json!(window.0), json!(message), json!(what), json!(place)]);
            if message == KEY_UP && what == 0x1B {
                self.state().carrier = 0;
            }
            if there { Ok(()) } else { Err(GONE) }
        })
    }
    fn ask(&self, window: Window, seconds: f64) -> Result<(), u32> {
        self.call(|wrong| {
            if !self.made.exists(window) || wrong {
                return Err(GONE);
            }
            let (from, to) = self.state().busy;
            let busy = if from <= self.made.now() { to - self.made.now() } else { 0.0 };
            self.made.sleep(busy.max(0.0).min(seconds));
            if busy > seconds { Err(TIMED_OUT) } else { Ok(()) }
        })
    }

    fn join(&self, thread: u32, join: bool) -> bool {
        self.call(|wrong| {
            if wrong && join {
                return false;
            }
            self.state().joined = if join { thread } else { 0 };
            self.note(vec![json!(if join { "joins" } else { "leaves" }), json!(thread)]);
            true
        })
    }
    fn table(&self) -> [u8; 256] {
        [0; 256]
    }
    fn set_table(&self, table: &[u8; 256]) {
        let held: Vec<u16> = (0..256).filter(|key| table[*key as usize] & 0x80 != 0).collect();
        let joined = self.state().joined;
        self.state().beliefs.insert(joined, held.iter().copied().collect());
        self.note(vec![json!("believes"), json!(joined), json!(held)]);
    }
    /// The app takes its time to read what was typed.
    fn is_on(&self, _key: u16) -> bool {
        let mut state = self.state();
        state.asked += 1;
        if state.asked.is_multiple_of(4) {
            state.read += std::mem::take(&mut state.unread);
        }
        state.read & 1 != 0
    }
    fn is_down(&self, key: u16) -> bool {
        let state = self.state();
        state.held.contains(&key) || state.ours.contains(&Event::Key { key, down: false })
    }
    fn scan_code(&self, key: u16) -> u16 {
        key + 100
    }
    fn key_for(&self, _letter: u16) -> Option<u16> {
        None
    }

    fn pointer(&self) -> (i32, i32) {
        self.state().pointer
    }
    fn send(&self, events: &[Event]) -> usize {
        // When Windows does not take all of it, it takes one half.
        self.call(|wrong| {
            let events = if wrong { &events[..events.len() / 2] } else { events };
            if !events.is_empty() {
                let line = events.iter().map(|event| in_words(*event));
                self.note(std::iter::once(json!("sends")).chain(line).collect());
            }
            events.iter().for_each(|event| self.happens(*event));
            events.len()
        })
    }

    fn later(&self, seconds: f64, what: Later) -> Later {
        let (made, due) = (self.made.clone(), self.made.now() + seconds);
        made.later(seconds, what);
        Box::new(move || made.sleep(due - made.now()))
    }
}

fn in_words(event: Event) -> Value {
    match event {
        Event::Mouse { x, y, button: None } => json!(["pointer", x, y]),
        Event::Mouse { x, y, button: Some((button, down)) } => {
            let name = match button {
                Button::Left => "left",
                Button::Right => "right",
                Button::Middle => "middle",
            };
            json!(["button", x, y, name, down])
        }
        Event::Wheel { sideways, turn } => json!(["wheel", sideways, turn]),
        Event::Key { key, down } => json!(["key", key, down]),
        Event::Letter { unit, down } => json!(["letter", unit, down]),
    }
}

impl Person for Fake {
    fn last_used(&self) -> (Window, f64) {
        let last = self.state().used.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1));
        last.map_or((Window::NONE, f64::INFINITY), |(window, when)| (Window(window), self.made.now() - when))
    }
    fn since_used(&self, window: Window) -> f64 {
        let root = self.desk().root_window(window).0;
        let when = self.state().used.iter().find(|(used, _)| *used == root).map(|(_, when)| *when);
        when.map_or(f64::INFINITY, |when| self.made.now() - when)
    }
    fn since_typed(&self) -> f64 {
        self.made.now() - self.state().typed
    }
}

impl Controls for Fake {
    fn press(&self, window: Window, x: i32, y: i32, double: bool, heard: bool) -> Result<String, String> {
        self.note(vec![json!("presses"), json!(window.0), json!(x), json!(y), json!(double), json!(heard)]);
        let state = self.state();
        if heard { &state.press } else { &state.ticks }.clone().ok_or(NO_ANSWER.into())
    }
    fn write(&self, window: Window, x: i32, y: i32, text: &str) -> Result<bool, String> {
        self.note(vec![json!("fills"), json!(window.0), json!(x), json!(y), json!(text)]);
        self.state().fills.ok_or(NO_ANSWER.into())
    }
}

thread_local!(static LEAKED: Cell<usize> = const { Cell::new(0) });

/// The made-up windows have names for as long as the tests run.
pub fn name(text: &str) -> &'static str {
    LEAKED.set(LEAKED.get() + text.len());
    Box::leak(text.to_owned().into_boxed_str())
}
