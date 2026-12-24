// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What the hands do, and their manners.
//!
//! A click goes straight to the window it is meant for. The person keeps their pointer, their keyboard
//! and their front window, so both can work at the same time. There are three ways, and what the app
//! is built with decides, because trying one after another could press a button twice:
//!
//! - as a message: browsers and everything built on them, Qt, and classic Windows controls
//! - on the control itself, through UI Automation: the apps of Windows 10 and 11, and WPF
//! - with the real mouse or keyboard, borrowed for an instant: all others

use std::cell::Cell;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

use lighttravel_eyes::Reader;
use lighttravel_windows::Window;

use crate::computer::{Button, Computer, Finally, Later, open, unreachable};
use crate::input::TAP_S;
use crate::messages::*;
use crate::{Asks, HumanWatch, No, Step, Way};

const PAUSE_S: f64 = 0.8; // this long without a click or key, the person is between two things
const LATE_S: f64 = 0.15; // after a longer wait, what the AI has seen may no longer be there
const REST_S: f64 = 0.4; // this long without moving, the person's mouse may be borrowed for a drag
const BUSY_S: f64 = 10.0; // this long after their last click or key, they still work in that window
const TYPING_S: f64 = 3.0; // this long after a key, nothing may come between the person and what they type in
const PATIENCE_S: f64 = 20.0; // how long to wait for the person before telling the AI
const FORWARD_S: f64 = 3.0; // how long a window may take to come forward, as both apps have a part in it
const SETTLES_S: f64 = 0.1; // until Windows gives the wheel to a window that has just come forward: 0.03 were enough
const HELD_S: f64 = 0.5; // when a key that stays down begins to repeat,
const AGAIN_S: f64 = 0.034; // and how often
const APART_S: f64 = 0.025; // between two presses of one key, or they would look like a single long one
const TURNED_S: f64 = 0.1; // until an app has surely heard that its window is no longer in front
const PICTURE_S: f64 = 0.017; // most apps take in one place of the mouse for each picture they draw
const CROSSINGS: usize = 4; // times that a drawing goes on after the person has moved their mouse through it

const WINDOWS_KEYS: [u16; 2] = [0x5B, 0x5C];
const ENTER: u16 = 0x0D;
const TAB: u16 = 0x09;
const PIECE: usize = 500; // letters, between two looks at whether the person has stopped it

const BUSY: &str = "The person is typing or holding a mouse button. Try again in a moment.";
const MOVING: &str = "A drag needs the real mouse, and the person is moving it.";
const CROSSING: &str = "The person is moving their mouse across that place. Try again in a moment.";
const HOLDING: &str = "The person is holding down a key.";
const CARRIED: &str = "A line of places draws or slides, but here it picked something up to carry it away, so \
                       LightTravel put it back. Use drag with a target and to for that.";
const LATE: &str = "The person was busy for a moment, so look again.";
const NOT_IN_FRONT: &str = "Windows did not let that window come to the front.";

/// What the hands have to know about the person.
pub trait Person: Send + Sync {
    /// The window they used last, and how many seconds ago that was.
    fn last_used(&self) -> (Window, f64);
    fn since_used(&self, window: Window) -> f64;
    fn since_typed(&self) -> f64;
}

/// Controls that are used without a mouse, through the interface for screen readers.
///
/// An error means that nobody knows whether it was done: the app was asked to, and has not answered. The AI is told that,
/// and nothing else is tried, because a button that is pressed twice can send a letter twice.
pub trait Controls: Send + Sync {
    /// Which kind of control it was, "field" if a click would only have put the caret there, or nothing if this place
    /// needs a real mouse. With heard, that includes the boxes that change without telling an app that waits for the click.
    fn press(&self, window: Window, x: i32, y: i32, double: bool, heard: bool) -> Result<String, String>;
    /// Adds text to the field there. False when it has to be typed.
    fn write(&self, window: Window, x: i32, y: i32, text: &str) -> Result<bool, String>;
}

impl Controls for Reader {
    fn press(&self, window: Window, x: i32, y: i32, double: bool, heard: bool) -> Result<String, String> {
        self.press(window, x, y, double, heard)
    }
    fn write(&self, window: Window, x: i32, y: i32, text: &str) -> Result<bool, String> {
        self.write(window, x, y, text)
    }
}

/// How to wait for the person: soon() or wait().
type Waits = fn(&Hands, &mut dyn FnMut() -> bool, &str) -> Result<(), No>;

/// A key that stays down.
#[derive(Clone, Copy)]
struct Held {
    key: u16,
    focus: Window, // the control that got it as a message, or NONE for a real key
    window: Window,
    due: f64,      // when it repeats
    is_lost: bool, // its app may have let go of it
}

#[derive(Default)]
struct State {
    field: Option<(Window, i32, i32)>, // clicked, and filled without focus
    down: Vec<Held>,                   // what hold() keeps down,
    in_front: bool,                    // and whether its window was in front a moment ago
    up: Option<Later>,                 // brings up what tap() has pressed
    tapped: u16,                       // which key that was,
    again: Arc<Mutex<f64>>,            // and when it may be pressed again
    rested: Option<((i32, i32), f64)>, // where their mouse was put back after a drawing, and since when it had rested there
}

/// The AI's own mouse and keyboard, beside the person's. From any thread, but one action at a time.
pub struct Hands {
    on: Arc<dyn Computer>,
    watch: Arc<dyn Person>,
    controls: Arc<dyn Controls>,
    stopped: Arc<dyn Fn() -> bool + Send + Sync>,
    home: Mutex<HashSet<u32>>,
    wanted: AtomicBool,
    state: Mutex<State>,
}

/// down, up, second down, and what is held.
fn messages_for(button: Button) -> (u32, u32, u32, usize) {
    match button {
        Button::Left => (0x201, 0x202, 0x203, 1),
        Button::Right => (0x204, 0x205, 0x206, 2),
        Button::Middle => (0x207, 0x208, 0x209, 0x10),
    }
}

impl Hands {
    /// The reader is the one of the eyes, or whatever else can use controls.
    pub fn new(watch: Arc<HumanWatch>, reader: Arc<impl Controls + 'static>, stopped: Asks) -> Hands {
        Hands::on(crate::sys::this_computer(), watch, reader, stopped)
    }

    pub(crate) fn on(
        on: Arc<dyn Computer>,
        watch: Arc<dyn Person>,
        controls: Arc<dyn Controls>,
        stopped: Asks,
    ) -> Hands {
        let (home, wanted, state) = Default::default();
        Hands { on, watch, controls, stopped: stopped.into(), home, wanted, state }
    }

    /// The person has asked LightTravel itself for what comes now, so they want to see it.
    pub fn is_wanted(&self, wanted: bool) {
        self.wanted.store(wanted, SeqCst);
    }

    /// The processes of the app that the AI lives in.
    pub fn set_home(&self, home: HashSet<u32>) {
        *open(&self.home) = home;
    }

    /// Clicks a place on the screen that belongs to this window, even when it is covered.
    pub fn click(&self, window: Window, x: i32, y: i32, button: &str, count: u32) -> Result<Way, No> {
        let mut state = open(&self.state);
        state.field = None;
        self.permit(&[window])?;
        self.go_on()?;
        let button = match button {
            "left" => Button::Left,
            "right" => Button::Right,
            "middle" => Button::Middle,
            _ => return Err(unreachable(format!("There is no mouse button called {button}."))),
        };
        let window = self.on.desk().part_at(window, x as f64, y as f64);
        let inner = self.on.inner(window, (x, y));
        if self.on.takes_messages(inner)
            && let Some((x, y)) = self.on.place_in(inner, (x, y))
        {
            let (down, up, again, held) = messages_for(button);
            let again = if self.on.knows_double_clicks(inner) { again } else { down };
            let place = pair(x, y);
            self.own_keys(inner, Self::soon)?;
            self.on.as_if_held(inner, &[], false, &*self.stopped, || {
                self.on.tell(inner, MOVE, 0, place)?;
                for i in 0..count {
                    self.go_on()?;
                    self.on.tell(inner, if i % 2 == 1 { again } else { down }, held, place)?;
                    self.on.tell_surely(inner, up, 0, place);
                }
                Ok(())
            })?;
            return Ok(Way::Message);
        }
        self.go_on()?;
        if button == Button::Left {
            let done = self.controls.press(window, x, y, count > 1, true).map_err(No::Unreachable)?;
            if done == "field" {
                state.field = Some((window, x, y));
            }
            if !done.is_empty() {
                return Ok(Way::Control);
            }
        }
        let tried = Cell::new(false);
        let clicked = self.borrow(window, (x, y), || {
            tried.set(true);
            self.on.real_click((x, y), button, count)
        });
        match clicked {
            Ok(()) => Ok(Way::Real),
            // Most apps notice a box that is ticked without a click, too.
            Err(No::Unreachable(why)) if !tried.get() && button == Button::Left && count <= 1 && !(self.stopped)() => {
                let kind = self.controls.press(window, x, y, false, false).map_err(No::Unreachable)?;
                if kind.is_empty() { Err(No::Unreachable(why)) } else { Ok(Way::Changed) }
            }
            Err(no) => Err(no),
        }
    }

    /// Types where the keyboard is inside this window.
    pub fn write(&self, window: Window, text: &str) -> Result<Way, No> {
        let mut state = open(&self.state);
        self.permit(&[window])?;
        self.go_on()?;
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let field = state.field.filter(|(there, ..)| *there == window);
        if let Some((window, x, y)) = field
            && self.controls.write(window, x, y, &text).map_err(No::Unreachable)?
        {
            return Ok(Way::Control);
        }
        let focus = if field.is_some() { Window::NONE } else { self.on.typing_in(window) };
        let class = self.on.desk().class_of(focus);
        // These two put a character together from two halves, such as an emoji, only while in front.
        let halves = class.starts_with("Qt") || class.starts_with("Mozilla");
        let halves = halves && text.chars().any(|letter| letter.len_utf16() > 1);
        if focus.is_some() && self.on.takes_messages(focus) && !halves {
            self.write_as_messages(focus, &text)?;
            return Ok(Way::Message);
        }
        self.in_front(window, || {
            if let Some((_, x, y)) = field {
                // The click that did not need to happen until now.
                self.need(window, (x, y))?;
                self.go_on()?;
                self.on.real_click((x, y), Button::Left, 1)?;
                self.on.desk().sleep(0.05);
                state.field = None;
            }
            self.on.real_text(&text, || self.still_in_front(window))
        })?;
        Ok(Way::Real)
    }

    fn write_as_messages(&self, focus: Window, text: &str) -> Result<(), No> {
        for line in text.split_inclusive('\n') {
            for part in line.split_inclusive('\t') {
                let letters = part.trim_end_matches(['\n', '\t']);
                if !letters.is_empty() {
                    self.own_keys(focus, Self::wait)?;
                    self.on.remind(focus)?;
                    let units: Vec<u16> = letters.encode_utf16().collect();
                    self.on.as_if_held(focus, &[], false, &*self.stopped, || {
                        for (i, piece) in units.chunks(PIECE).enumerate() {
                            if i > 0 {
                                self.on.remind(focus)?; // they may have turned away meanwhile
                            }
                            for unit in piece {
                                self.go_on()?;
                                self.on.tell(focus, CHAR, *unit as usize, 1)?;
                            }
                            // Windows keeps only 10,000 of them for an app, and refuses more.
                            self.on.worked_off(focus, piece.len(), &*self.stopped)?;
                        }
                        self.on.taken(focus, 0, &*self.stopped)
                    })?;
                }
                for key in part[letters.len()..].chars().map(|c| if c == '\n' { ENTER } else { TAB }) {
                    self.own_keys(focus, Self::wait)?;
                    self.on.remind(focus)?;
                    self.on.tap(focus, key, &[], &*self.stopped)?;
                }
            }
        }
        Ok(())
    }

    /// Presses a key, or a shortcut.
    pub fn press(&self, window: Window, keys: &[String]) -> Result<Way, No> {
        let mut state = open(&self.state);
        let way = self.strike(&mut state, window, keys)?;
        self.until_up(&mut state, 0);
        Ok(way)
    }

    /// The same, but goes on while a single key is still down. It comes up by itself.
    pub fn tap(&self, window: Window, keys: &[String]) -> Result<Way, No> {
        self.strike(&mut open(&self.state), window, keys)
    }

    fn strike(&self, state: &mut State, window: Window, keys: &[String]) -> Result<Way, No> {
        self.permit(&[window])?;
        let codes = self.on.key_codes(keys).map_err(No::Unreachable)?;
        let Some((&key, held)) = codes.split_last() else { return Err(unreachable("Say which key.")) };
        self.until_up(state, key);
        let focus = self.on.typing_in(window);
        let quiet = !MODIFIERS.contains(&key) && held.iter().all(|code| side_of(*code).is_some());
        if quiet && focus.is_some() && self.on.takes_messages(focus) {
            self.own_keys(focus, Self::wait)?;
            self.on.remind(focus)?;
            if held.is_empty() {
                self.strike_one(state, focus, key)?;
            } else {
                self.on.tap(focus, key, held, &*self.stopped)?;
            }
            return Ok(Way::Message);
        }
        if codes.iter().any(|code| WINDOWS_KEYS.contains(code)) {
            // These talk to Windows, whichever window is in front.
            self.wait(&mut || self.is_free(window), BUSY)?;
            self.go_on()?;
            self.on.real_hotkey(&codes)?;
            return Ok(Way::Real);
        }
        if quiet && held.is_empty() && self.on.desk().front_window() == window {
            self.wait(&mut || self.is_free(window), BUSY)?;
            // The person may have turned to another window meanwhile, and that one must not get it.
            if self.on.desk().front_window() == window {
                self.strike_one(state, Window::NONE, key)?; // nothing is to be given back
                return Ok(Way::Real);
            }
        }
        self.in_front(window, || self.on.real_hotkey(&codes))?;
        Ok(Way::Real)
    }

    /// Down now, and up a moment later.
    ///
    /// Many games do not listen for keys. Once for each picture they ask which ones are down, and
    /// a key that goes down and up between two pictures does not exist for them.
    fn strike_one(&self, state: &mut State, focus: Window, key: u16) -> Result<(), No> {
        if state.down.iter().any(|held| held.key == key) {
            return Ok(());
        }
        self.on.hold_down(focus, key, Does::Down, &*self.stopped)?;
        let (on, stopped, again) = (self.on.clone(), self.stopped.clone(), state.again.clone());
        let lift = move || {
            let _ = on.let_go(focus, key, &*stopped);
            *open(&again) = on.desk().now() + APART_S;
        };
        state.tapped = key;
        state.up = Some(self.on.later(TAP_S, Box::new(lift)));
        Ok(())
    }

    /// Waits until the last key is up, and if this is the same one, a moment longer.
    fn until_up(&self, state: &mut State, key: u16) {
        if let Some(wait) = state.up.take() {
            wait();
        }
        if key != 0 && key == state.tapped {
            let again = *open(&state.again);
            self.on.desk().sleep((again - self.on.desk().now()).max(0.0));
        }
    }

    /// Keeps exactly these keys down in that window, until the next call. None lets go of all.
    pub fn hold(&self, window: Window, keys: &[String]) -> Result<(), No> {
        self.hold_only(&mut open(&self.state), window, keys)
    }

    fn hold_only(&self, state: &mut State, window: Window, keys: &[String]) -> Result<(), No> {
        let mut wanted = vec![];
        if !keys.is_empty() {
            wanted = self.on.key_codes(keys).map_err(No::Unreachable)?;
        }
        state.down.retain(|held| {
            let stays = wanted.contains(&held.key);
            if !stays {
                let _ = self.on.let_go(held.focus, held.key, &*self.stopped);
            }
            stays
        });
        let mut new: Vec<u16> = vec![];
        for key in wanted {
            if !new.contains(&key) && !state.down.iter().any(|held| held.key == key) {
                new.push(key);
            }
        }
        if new.is_empty() {
            return Ok(());
        }
        self.permit(&[window])?;
        self.go_on()?;
        if new.contains(&state.tapped) {
            self.until_up(state, state.tapped);
        }
        let desk = self.on.desk();
        let focus = self.on.typing_in(window);
        let focus = if focus.is_some() && self.on.takes_messages(focus) { focus } else { Window::NONE };
        state.in_front = desk.front_window() == window;
        if focus.is_some() {
            self.own_keys(focus, Self::wait)?;
            self.on.remind(focus)?;
        } else if desk.front_window() != window {
            return Err(unreachable(format!(
                "“{}” only takes real keys, so its window has to be in front. Use focus first.",
                desk.title_of(window)
            )));
        }
        for key in new {
            self.on.hold_down(focus, key, Does::Down, &*self.stopped)?;
            state.down.push(Held { key, focus, window, due: desk.now() + HELD_S, is_lost: false });
        }
        Ok(())
    }

    /// Repeats what is held down, as a keyboard does. Real keys only while their window is in front. After a stop, it lets
    /// go of everything.
    pub fn keep(&self) -> Result<(), No> {
        self.keep_down(&mut open(&self.state))
    }

    fn keep_down(&self, state: &mut State) -> Result<(), No> {
        if state.down.is_empty() {
            return Ok(());
        }
        if (self.stopped)() {
            return self.hold_only(state, Window::NONE, &[]);
        }
        let desk = self.on.desk();
        let (now, front) = (desk.now(), desk.front_window());
        let in_front = state.down.iter().any(|held| held.window == front);
        let turned_away = std::mem::replace(&mut state.in_front, in_front) && !in_front;
        for i in 0..state.down.len() {
            let Held { key, focus, window, due, is_lost } = state.down[i];
            if !focus.is_some() && desk.front_window() != window {
                self.hold_only(state, window, &[])?;
                return Err(unreachable(format!(
                    "“{}” only takes real keys, and it is no longer in front.",
                    desk.title_of(window)
                )));
            }
            if turned_away && focus.is_some() {
                // Many games let go of all keys then, and take no notice of one that is repeated.
                (state.down[i].due, state.down[i].is_lost) = (now + TURNED_S, true);
            } else if now >= due {
                (state.down[i].due, state.down[i].is_lost) = (now + AGAIN_S, false);
                if is_lost {
                    self.on.let_go(focus, key, &*self.stopped)?; // or Chrome takes the next one for a repeated one
                    self.on.remind(focus)?;
                }
                let does = if is_lost { Does::Down } else { Does::Again };
                self.on.hold_down(focus, key, does, &*self.stopped)?;
            }
        }
        Ok(())
    }

    pub fn hold_for(&self, window: Window, keys: &[String], seconds: f64) -> Result<(), No> {
        let mut state = open(&self.state);
        let end = self.on.desk().now() + seconds;
        let done = self.hold_only(&mut state, window, keys).and_then(|()| {
            while self.on.desk().now() < end && !(self.stopped)() {
                self.keep_down(&mut state)?;
                self.on.desk().sleep(0.004);
            }
            Ok(())
        });
        self.hold_only(&mut state, window, &[]).and(done)
    }

    /// The left button down at one place for a while: a long press, or a game that waits for it.
    pub fn hold_button(&self, window: Window, x: i32, y: i32, seconds: f64) -> Result<Way, No> {
        let still = (seconds / 0.03).ceil().max(2.0);
        let mut way = vec![(x, y, seconds / still); still as usize + 1];
        way[0].2 = 0.0;
        self.draw(window, &way, &mut |_, _| ())
    }

    /// The AI's own mouse to a place, without a click. The person's stays where it is.
    pub fn go(&self, window: Window, x: i32, y: i32) -> Result<Way, No> {
        let _turn = open(&self.state);
        self.permit(&[window])?;
        self.go_on()?;
        let inner = self.on.inner(self.on.desk().part_at(window, x as f64, y as f64), (x, y));
        match self.on.place_in(inner, (x, y)).filter(|_| self.on.takes_messages(inner)) {
            Some((x, y)) => self.on.tell(inner, MOVE, 0, pair(x, y)).map(|()| Way::Message),
            None => Err(unreachable("That app only follows the real mouse, which stays with the person.")),
        }
    }

    /// Along a way of places on the screen with the button down: to draw, to slide, to swipe.
    ///
    /// Crossed means that the person's mouse came in between, so the line may have a stray part.
    pub fn draw(&self, window: Window, way: &[Step], seen: &mut dyn FnMut(i32, i32)) -> Result<Way, No> {
        self.draw_all(window, &[way], seen, false)
    }

    /// Several lines, one after the other. When the person moves their mouse through the drawing, it waits until that rests, and
    /// then goes on where it was.
    pub fn sketch(&self, window: Window, lines: &[Vec<Step>], seen: &mut dyn FnMut(i32, i32)) -> Result<Way, No> {
        self.draw_all(window, &lines.iter().map(Vec::as_slice).collect::<Vec<_>>(), seen, true)
    }

    fn draw_all(
        &self,
        window: Window,
        lines: &[&[Step]],
        seen: &mut dyn FnMut(i32, i32),
        goes_on: bool,
    ) -> Result<Way, No> {
        let mut state = open(&self.state);
        self.permit(&[window])?;
        self.go_on()?;
        let start = lines.first().and_then(|way| way.first()).filter(|_| lines.iter().all(|way| !way.is_empty()));
        let Some(&(x, y, _)) = start else { return Err(unreachable("Say where.")) };
        let on = &*self.on;
        let part = on.desk().part_at(window, x as f64, y as f64);
        let inner = on.inner(part, (x, y));
        if !on.takes_messages(inner) || on.place_in(inner, (x, y)).is_none() {
            let (mut lines, frame) = (lines.to_vec(), on.desk().frame_of(part));
            for time in 0..if goes_on { CROSSINGS } else { 1 } {
                let at = (lines[0][0].0, lines[0][0].1);
                self.need(part, at)?;
                let mut rests = self.at_rest_since(state.rested.take().filter(|_| goes_on));
                match time {
                    0 => self.soon_after(REST_S, &mut rests, MOVING)?,
                    // A part of it is there already, so now it is worth waiting for them.
                    _ if self.wait(&mut rests, MOVING).is_err() => break,
                    _ if on.desk().frame_of(part) != frame => break,
                    _ => {}
                }
                let crossed = self.borrow(part, at, || on.real_draw(&lines, &*self.stopped, true))?;
                let Some((line, place)) = crossed else {
                    state.rested = Some((on.pointer(), on.desk().now() - REST_S));
                    return Ok(Way::Real);
                };
                lines.drain(..line);
                lines[0] = &lines[0][place.saturating_sub(1)..];
            }
            self.go_on()?;
            return Ok(Way::Crossed);
        }
        let place = |x: i32, y: i32| {
            let (x, y) = on.inside_of(inner, (x, y));
            pair(x, y)
        };
        // Whether the person's mouse is over this app, which then hears of it, too.
        let is_there = |spot: (i32, i32)| on.thread(on.desk().under(spot.0, spot.1)) == on.thread(inner);
        let (down, up, _, held) = messages_for(Button::Left);
        let mut resting = self.at_rest();
        self.soon_after(REST_S, &mut || !is_there(on.pointer()) || resting(), CROSSING)?;
        self.own_keys(inner, Self::soon)?;
        let (mut theirs, mut crossed) = (on.pointer(), false);
        let carried = Cell::new(false);
        on.as_if_held(inner, &[], true, &*self.stopped, || {
            for (number, way) in lines.iter().enumerate().take_while(|_| !carried.get()) {
                let (x, y) = (way[0].0, way[0].1);
                // Joining an app makes Windows tell it once more where the person's mouse is. That has to
                // be over before the button is down, or the line would begin with a jump to there and back. With
                // one round less, 4 of 600 lines in Chrome and Edge did, although the mouse rested elsewhere.
                let rounds = if number > 0 { 1 } else { 2 };
                for _ in 0..if is_there(theirs) { rounds + 1 } else { rounds } {
                    on.tell(inner, MOVE, 0, place(x, y))?;
                    on.taken(inner, 5, &*self.stopped)?;
                }
                self.go_on()?;
                on.believe(&[], true);
                on.tell(inner, down, held, place(x, y))?;
                let at = Cell::new((x, y));
                let _up = Finally(|| {
                    // An app may begin to carry only at the last of the places. One that is so busy that it begins
                    // after the button is up drops nothing: browsers end it themselves then.
                    let _ = on.taken(inner, way.len(), &*self.stopped);
                    carried.set(on.put_back(inner) || carried.get());
                    on.believe(&[], false); // first, because some apps look here whether it was the last button
                    on.tell_surely(inner, up, 0, place(at.get().0, at.get().1));
                });
                for (x, y, pause) in &way[1..] {
                    at.set((*x, *y));
                    on.desk().sleep(*pause);
                    carried.set(!(self.stopped)() && on.carries(inner).is_some());
                    if carried.get() || (self.stopped)() {
                        break;
                    }
                    on.tell(inner, MOVE, held, place(*x, *y))?;
                    let now = on.pointer();
                    if now != theirs {
                        theirs = now;
                        crossed = crossed || is_there(now);
                    }
                    seen(*x, *y);
                }
                on.desk().sleep(PICTURE_S);
            }
            on.taken(inner, 0, &*self.stopped)
        })?;
        if carried.get() {
            return Err(unreachable(CARRIED));
        }
        Ok(if crossed { Way::Crossed } else { Way::Message })
    }

    pub fn scroll(&self, window: Window, x: i32, y: i32, direction: &str, amount: i32) -> Result<Way, No> {
        let _turn = open(&self.state);
        self.permit(&[window])?;
        self.go_on()?;
        let (sideways, sign) = match direction {
            "up" => (false, 1),
            "down" => (false, -1),
            "right" => (true, 1),
            "left" => (true, -1),
            _ => return Err(unreachable(format!("Unknown scroll direction: {direction}"))),
        };
        let window = self.on.desk().part_at(window, x as f64, y as f64);
        let inner = self.on.inner(window, (x, y));
        if self.on.takes_messages(inner) {
            let turn = pair(0, 120 * amount * sign) as usize;
            self.own_keys(inner, Self::soon)?;
            // With ctrl, turning the wheel would zoom.
            self.on.as_if_held(inner, &[], false, &*self.stopped, || {
                self.on.tell(inner, if sideways { WHEEL_SIDEWAYS } else { WHEEL }, turn, pair(x, y))
            })?;
            return Ok(Way::Message);
        }
        if !self.shows(window, (x, y)) {
            self.need(window, (x, y))?;
            self.on.desk().sleep(SETTLES_S); // before that, nobody gets it
        }
        let hold_nothing = &mut || !self.on.holding(&BUTTONS) && !self.on.holding(&SHIFTS);
        self.wait(hold_nothing, "The person is holding down a mouse button or a key.")?;
        self.still_shows(window, (x, y))?;
        self.go_on()?;
        self.on.real_scroll((x, y), sideways, sign * amount.clamp(1, 30))?;
        Ok(Way::Real)
    }

    /// Always real: Windows drops things at the real pointer, wherever a message says.
    pub fn drag(&self, window: Window, from: (i32, i32), onto: Window, to: (i32, i32)) -> Result<Way, No> {
        let _turn = open(&self.state);
        self.permit(&[window, onto])?;
        self.go_on()?;
        let mut resting = self.at_rest();
        self.need(onto, to)?;
        self.soon_after(REST_S, &mut resting, MOVING)?;
        self.borrow(window, from, || {
            // The window has come forward for this, and may lie over the other one now.
            if self.shows(onto, to) { self.on.real_drag(from, to) } else { Err(self.is_behind(onto, to)) }
        })?;
        Ok(Way::Real)
    }

    // --- manners ----------------------------------------------------------------------------

    /// Tells whether the person has left their mouse alone for a moment.
    fn at_rest(&self) -> impl FnMut() -> bool {
        self.at_rest_since(None)
    }

    /// before: where it was the last time, and since when. As long as it has not left that place, it rests since then.
    fn at_rest_since(&self, before: Option<((i32, i32), f64)>) -> impl FnMut() -> bool {
        let now = (self.on.pointer(), self.on.desk().now());
        let (mut seen, mut since) = before.filter(|(at, _)| *at == now.0).unwrap_or(now);
        move || {
            let now = self.on.pointer();
            if now != seen {
                (seen, since) = (now, self.on.desk().now());
            }
            self.on.desk().now() - since > REST_S
        }
    }

    /// An AI must never be able to press Allow, whatever it is made to ask for.
    fn permit(&self, windows: &[Window]) -> Result<(), No> {
        if windows.iter().any(|window| self.on.desk().is_ours(*window)) {
            return Err(unreachable("LightTravel's own window is for the person alone."));
        }
        Ok(())
    }

    fn go_on(&self) -> Result<(), No> {
        go_on(&*self.stopped)
    }

    /// Windows of one app share what is held down, so there the person has to let go first.
    fn own_keys(&self, window: Window, wait: Waits) -> Result<(), No> {
        if self.on.thread(self.on.desk().front_window()) == self.on.thread(window) {
            wait(self, &mut || !self.on.holding(&SHIFTS), HOLDING)?;
        }
        Ok(())
    }

    /// Whether the person is clicking or typing in this very window, or dragging in it.
    pub fn is_their_turn(&self, window: Window) -> bool {
        let (used, _) = self.watch.last_used();
        self.watch.since_used(window) < PAUSE_S
            || (used == self.on.desk().root_window(window) && self.on.holding(&BUTTONS))
    }

    /// Whether the real mouse cannot be borrowed at this moment.
    pub fn must_wait(&self) -> bool {
        self.on.holding(&BUTTONS) || self.on.holding(&SHIFTS) || self.watch.since_typed() < PAUSE_S
    }

    /// Takes turns inside one window. In any other, the person is not in the way.
    pub fn wait_turn(&self, window: Window) -> Result<(), No> {
        let otherwise = "The person is using that window right now. Try again in a moment.";
        self.wait(&mut || !self.is_their_turn(window), otherwise)
    }

    /// Whether the person is at work in another window, or watches something full screen.
    ///
    /// Someone who has just asked an AI for something waits in its window, and wants to see it. Someone who has asked
    /// LightTravel itself does so wherever they are, and nobody would ask them to make room for what they want.
    pub fn busy_elsewhere(&self, window: Window) -> bool {
        if self.wanted.load(SeqCst) {
            return self.must_wait();
        }
        let desk = self.on.desk();
        let ((used, ago), mine) = (self.watch.last_used(), desk.root_window(window));
        let mut home = open(&self.home).clone();
        if used.is_some() && used != mine {
            let long = if home.contains(&desk.program_of(used)) { TYPING_S } else { BUSY_S };
            if ago < long {
                return true;
            }
        }
        home.insert(desk.program_of(mine));
        desk.in_full_screen(&home)
    }

    /// Waits before a click, but not so long that the place could be a different one by then.
    fn soon(&self, ready: &mut dyn FnMut() -> bool, otherwise: &str) -> Result<(), No> {
        self.soon_after(0.0, ready, otherwise)
    }

    fn soon_after(&self, usual: f64, ready: &mut dyn FnMut() -> bool, otherwise: &str) -> Result<(), No> {
        let began = self.on.desk().now();
        self.wait(ready, otherwise)?;
        if self.on.desk().now() - began > usual + LATE_S {
            return Err(No::Late(LATE.into()));
        }
        Ok(())
    }

    fn wait(&self, ready: &mut dyn FnMut() -> bool, otherwise: &str) -> Result<(), No> {
        let end = self.on.desk().now() + PATIENCE_S;
        while !ready() {
            self.go_on()?;
            if self.on.desk().now() > end {
                return Err(unreachable(otherwise));
            }
            self.on.desk().sleep(0.004);
        }
        Ok(())
    }

    /// Whether the real mouse would reach this window there.
    fn shows(&self, window: Window, (x, y): (i32, i32)) -> bool {
        let desk = self.on.desk();
        desk.main_window(desk.under(x, y)) == window && desk.on_screen(x as f64, y as f64)
    }

    /// The person may have moved another window there while LightTravel waited for them.
    fn still_shows(&self, window: Window, at: (i32, i32)) -> Result<(), No> {
        if self.shows(window, at) { Ok(()) } else { Err(No::Late(LATE.into())) }
    }

    fn is_behind(&self, window: Window, (x, y): (i32, i32)) -> No {
        let desk = self.on.desk();
        let name = desk.title_of(desk.window_at(x as f64, y as f64));
        let name = if name.is_empty() { "another window".into() } else { format!("“{name}”") };
        let way = match self.wanted.load(SeqCst) {
            true => "Move that one away or minimize it, and go on.",
            false => "Ask the person to make room for it.",
        };
        unreachable(format!(
            "“{}” is behind {name} there, and it only takes a real mouse. {way}",
            desk.title_of(window)
        ))
    }

    /// The real mouse can only reach what shows. LightTravel's bar steps aside by itself.
    fn need(&self, window: Window, at: (i32, i32)) -> Result<(), No> {
        let desk = self.on.desk();
        let (mut end, mut raised, place) = (desk.now() + 0.4, None, desk.frame_of(window));
        while !self.shows(window, at) {
            if desk.frame_of(window) != place {
                return Err(No::Late("That window has just moved, so look again.".into()));
            }
            self.go_on()?;
            let now = desk.now();
            if now > end {
                return Err(self.is_behind(window, at));
            }
            if desk.window_at(at.0 as f64, at.1 as f64) != window
                && raised.is_none_or(|at| now - at > 0.3)
                && !self.busy_elsewhere(window)
            {
                if raised.is_none() {
                    end = now + FORWARD_S;
                }
                desk.raise_window(window); // once more if another one comes forward at the same time
                raised = Some(desk.now());
            }
            desk.sleep(0.01);
        }
        Ok(())
    }

    /// The real mouse for an instant. A click brings its window forward, so undo that.
    fn borrow<T>(&self, window: Window, at: (i32, i32), act: impl FnOnce() -> Result<T, No>) -> Result<T, No> {
        let desk = self.on.desk();
        self.need(window, at)?;
        self.soon(&mut || self.is_free(window), BUSY)?;
        self.still_shows(window, at)?;
        self.go_on()?;
        let theirs = desk.front_window();
        let done = act();
        if theirs != window {
            let end = desk.now() + 0.08;
            while desk.front_window() == theirs && desk.now() < end {
                desk.sleep(0.002);
            }
            self.give_back(theirs, window);
        }
        done
    }

    /// The real keyboard for an instant: it always types into the front window.
    fn in_front<T>(&self, window: Window, act: impl FnOnce() -> Result<T, No>) -> Result<T, No> {
        let desk = self.on.desk();
        self.wait(&mut || self.is_free(window), BUSY)?;
        self.go_on()?;
        let theirs = desk.front_window();
        if theirs != window {
            desk.come_forward(window);
            let end = desk.now() + 0.3;
            while desk.front_window() != window {
                if desk.now() > end {
                    return Err(unreachable(NOT_IN_FRONT));
                }
                desk.sleep(0.002);
            }
        }
        let focus = self.on.typing_in(window);
        let act = || self.still_in_front(window).and_then(|()| act());
        let done = if focus.is_some() && self.on.takes_messages(focus) {
            self.on.until_read(focus, &*self.stopped, act)
        } else {
            act()
        };
        if theirs != window {
            self.give_back(theirs, window);
        }
        done
    }

    /// The person may turn to another window at any moment, and that one must not get what is meant for this one.
    fn still_in_front(&self, window: Window) -> Result<(), No> {
        self.go_on()?;
        if self.on.desk().front_window() == window { Ok(()) } else { Err(unreachable(NOT_IN_FRONT)) }
    }

    /// Whether this is a gap between two things the person does with mouse and keyboard.
    fn is_free(&self, window: Window) -> bool {
        !self.on.holding(&BUTTONS)
            && !self.on.holding(&SHIFTS)
            && (self.on.desk().front_window() == window || !self.must_wait())
    }

    /// Unless they have turned to a third window in this instant. Then that one is what they want to see.
    fn give_back(&self, theirs: Window, window: Window) {
        let desk = self.on.desk();
        if theirs.is_some() && self.busy_elsewhere(window) {
            desk.sleep(0.03); // the app finishes with what it got first
            if self.watch.last_used().0 != desk.root_window(desk.front_window()) {
                desk.raise_window(theirs);
            }
        }
    }
}

impl Drop for Hands {
    /// No key stays down, also when nobody has let go of it.
    fn drop(&mut self) {
        let mut state = open(&self.state);
        self.until_up(&mut state, 0);
        let _ = self.hold_only(&mut state, Window::NONE, &[]);
    }
}
