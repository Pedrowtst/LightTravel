// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Notices where the person clicks and types, so an AI can work beside them, and notices Escape. From takeover.py.
//!
//! Lightsuit marks the input it sends, so everything unmarked is the person. Which keys they press
//! is never looked at, apart from Escape, and nothing is stored but the time and the window. Moving
//! the mouse means nothing here: it is theirs, and the AI does not use it.
//!
//! Holding Escape stops the AI. A short press never does, because those belong to the person's own
//! apps: they close a menu or leave a mode with it, often twice in a row.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use lightsuit_windows::{MARKER, Window};

use crate::Tells;
use crate::computer::Computer;
use crate::hands::Person;

/// Keys and clicks with these marks are not the person's. The second mark says "MSAA": to open a menu
/// for Lightsuit, the part of Windows that helps people who cannot see presses the menu's keys itself.
const NOT_THEIRS: [u32; 2] = [MARKER as u32, 0x4141_534D];
const ESCAPE: u16 = 0x1B;
const HOLD_S: f64 = 0.6; // held this long, Escape means the AI
const HURRY: usize = 4; // and so do this many presses in this time: somebody wants it to stop now
const HURRY_S: f64 = 1.5;
const MOST: usize = 40; // windows that are remembered

/// What Windows tells about a mouse or a keyboard. The mark is what its sender has put on it.
#[derive(Clone, Copy, Debug)]
pub enum Input {
    Mouse { buttons: u32, mark: u32 },
    Key { key: u16, up: bool, mark: u32 },
}

#[derive(Default)]
struct Noticed {
    used: Vec<(Window, f64)>, // the last click, wheel turn or key in each window, the newest at the end
    typed: Option<f64>,       // the last key
    escape: Escape,
}

#[derive(Default)]
struct Escape {
    went_down: f64, // the last time, also when Windows repeats it
    is_held: bool,
    due: Option<f64>, // when it has been held long enough
    presses: VecDeque<f64>,
}

impl Escape {
    /// True when somebody is hammering on it.
    fn hears(&mut self, down: bool, now: f64) -> bool {
        if down {
            let before = std::mem::replace(&mut self.went_down, now);
            // Windows repeats a key while it is held. A release that never came is forgotten after a while: a password
            // window of Windows may have been open in between.
            if self.is_held && now - before < 1.0 {
                return false;
            }
        }
        (self.is_held, self.due) = (down, down.then_some(now + HOLD_S));
        if !down {
            return false;
        }
        self.presses.push_back(now);
        if self.presses.len() > HURRY {
            self.presses.pop_front();
        }
        self.presses.len() == HURRY && now - self.presses[0] < HURRY_S
    }
}

/// Knows which window the person used when, and calls on_escape() when Escape is held.
pub struct HumanWatch {
    on: Arc<dyn Computer>,
    on_escape: Tells,
    noticed: Mutex<Noticed>,
    /// The number of the thread that listens. 0 when Windows does not let it.
    thread: OnceLock<u32>,
}

impl HumanWatch {
    /// It listens from now on.
    pub fn new(on_escape: Tells) -> Arc<HumanWatch> {
        let watch = Arc::new(HumanWatch::on(crate::sys::this_computer(), on_escape));
        let its = Arc::downgrade(&watch);
        let (tell, ready) = std::sync::mpsc::channel();
        let work = move || crate::sys::listen(tell, |input| its.upgrade().map(|watch| watch.hears(input)));
        let _ = std::thread::Builder::new().name("lightsuit-takeover".into()).spawn(work);
        let _ = watch.thread.set(ready.recv().unwrap_or(0));
        watch
    }

    pub(crate) fn on(on: Arc<dyn Computer>, on_escape: Tells) -> HumanWatch {
        HumanWatch { on, on_escape, noticed: Default::default(), thread: OnceLock::new() }
    }

    fn noticed(&self) -> MutexGuard<'_, Noticed> {
        self.noticed.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    /// Without ears it cannot know what the person does. So they are always busy then, and no AI gets in their way.
    fn is_deaf(&self) -> bool {
        self.thread.get() == Some(&0)
    }

    /// The window the person used last, and how many seconds ago that was.
    pub fn last_used(&self) -> (Window, f64) {
        let last = self.noticed().used.last().copied();
        match last {
            _ if self.is_deaf() => (self.on.desk().root_window(self.on.desk().front_window()), 0.0),
            Some((window, when)) => (window, self.on.desk().now() - when),
            None => (Window::NONE, f64::INFINITY),
        }
    }

    /// Seconds since the person last clicked or typed in this window or its dialogs.
    pub fn since_used(&self, window: Window) -> f64 {
        if self.is_deaf() {
            return 0.0;
        }
        let root = self.on.desk().root_window(window);
        let used = self.noticed().used.iter().find(|(other, _)| *other == root).map(|(_, when)| *when);
        used.map_or(f64::INFINITY, |when| self.on.desk().now() - when)
    }

    pub fn since_typed(&self) -> f64 {
        if self.is_deaf() {
            return 0.0;
        }
        let typed = self.noticed().typed;
        typed.map_or(f64::INFINITY, |when| self.on.desk().now() - when)
    }

    pub fn stop(&self) {
        if let Some(thread) = self.thread.get() {
            crate::sys::end_thread(*thread);
        }
    }

    /// Something that the person or somebody else did, or nothing. Returns in how many seconds it wants to be asked again.
    pub(crate) fn hears(&self, input: Option<Input>) -> Option<f64> {
        let desk = self.on.desk();
        let mut stop = false;
        match input {
            Some(Input::Mouse { buttons, mark }) if buttons != 0 && !NOT_THEIRS.contains(&mark) => {
                let (x, y) = self.on.pointer();
                self.uses(desk.under(x, y));
            }
            Some(Input::Key { key, up, mark }) if !NOT_THEIRS.contains(&mark) => {
                stop = key == ESCAPE && self.noticed().escape.hears(!up, desk.now());
                if !up {
                    self.noticed().typed = Some(desk.now());
                    self.uses(desk.front());
                }
            }
            _ => {}
        }
        let wait = {
            let escape = &mut self.noticed().escape;
            stop |= escape.due.take_if(|due| *due <= desk.now()).is_some();
            escape.due.map(|due| due - desk.now())
        };
        if stop {
            (self.on_escape)();
        }
        wait
    }

    fn uses(&self, window: Window) {
        let desk = self.on.desk();
        let window = desk.root_window(window);
        if desk.is_ours(window) {
            return; // an answer on Lightsuit's bar is not work in another app
        }
        let used = &mut self.noticed().used;
        used.retain(|(other, _)| *other != window);
        used.push((window, desk.now()));
        if used.len() > MOST {
            used.remove(0);
        }
    }
}

impl Drop for HumanWatch {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Person for HumanWatch {
    fn last_used(&self) -> (Window, f64) {
        self.last_used()
    }
    fn since_used(&self, window: Window) -> f64 {
        self.since_used(window)
    }
    fn since_typed(&self) -> f64 {
        self.since_typed()
    }
}
