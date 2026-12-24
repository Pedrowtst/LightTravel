// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What is where inside of a window, and clicks and keys as messages.

use std::cell::Cell;

use lighttravel_windows::Window;

use crate::No;
use crate::computer::{Computer, DENIED, Event, Finally, Keyboard, TIMED_OUT, unreachable};
use crate::input::EXTENDED;

const STUCK_S: f64 = 15.0; // how long an app may be too busy to answer, as many are while they start

pub const ACTIVATE: u32 = 0x6;
pub const MOVE: u32 = 0x200;
pub const WHEEL: u32 = 0x20A;
pub const WHEEL_SIDEWAYS: u32 = 0x20E;
pub const KEY_DOWN: u32 = 0x100;
pub const KEY_UP: u32 = 0x101;
pub const CHAR: u32 = 0x102;

pub const LEFT: u16 = 0x01;
pub const BUTTONS: [u16; 5] = [LEFT, 0x02, 0x04, 0x05, 0x06];
const SHIFT: u16 = 0x10;
const CTRL: u16 = 0x11;
pub const SHIFTS: [u16; 5] = [SHIFT, CTRL, 0x12, 0x5B, 0x5C];
pub const MODIFIERS: [u16; 11] = [SHIFT, CTRL, 0x12, 0x5B, 0x5C, 0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5];
const ESCAPE: u16 = 0x1B;
pub const NO_KEY: u16 = 0xE8; // a number that Windows has given to no key, so it means nothing to any app
const CARRIES: &str = "CLIPBRDWNDCLASS"; // the window of Windows that has the mouse while something is carried

pub type Stopped<'a> = &'a (dyn Fn() -> bool + 'a);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    Down,
    /// It was down already, as when somebody holds it.
    Again,
    Up,
}

/// Shift and ctrl, and their left keys.
pub fn side_of(key: u16) -> Option<u16> {
    match key {
        SHIFT => Some(0xA0),
        CTRL => Some(0xA2),
        _ => None,
    }
}

/// A place, or a turn of the wheel, as a message carries it.
pub fn pair(low: i32, high: i32) -> isize {
    ((high as u16 as u32) << 16 | low as u16 as u32) as isize
}

/// Browsers and everything built like one, and Qt: one window for all its controls, keyboard included.
fn is_one_piece(class: &str) -> bool {
    let qt = class.strip_prefix("Qt").and_then(|rest| rest.chars().next());
    class.starts_with("Chrome_") || class.starts_with("Mozilla") || qt.is_some_and(|c| c.is_ascii_digit())
}

fn is_editor(class: &str) -> bool {
    let class = class.to_ascii_lowercase();
    class == "edit" || class.contains("richedit") || class.contains("scintilla")
}

fn takes_messages(class: &str) -> bool {
    const KINDS: [&str; 4] = ["WindowsForms10.", "RichEdit", "RICHEDIT", "Scintilla"];
    // The last one is the game of "lighttravel pairs", which is built like them. As a window of Qt, it took messages, too.
    const CLASSIC: [&str; 9] = [
        "#32770",
        "Button",
        "Edit",
        "Static",
        "ListBox",
        "ComboBox",
        "ComboLBox",
        "ToolbarWindow32",
        "LightTravelPairs",
    ];
    let common = |begins: &str, ends: &str| {
        let name = class.strip_prefix(begins).and_then(|rest| rest.strip_suffix(ends));
        name.is_some_and(|name| !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_'))
    };
    is_one_piece(class)
        || KINDS.iter().any(|kind| class.starts_with(kind))
        || CLASSIC.contains(&class)
        || common("Sys", "32")
        || common("msctls_", "")
}

const GONE: &str = "That window is gone or does not respond.";
const BUSY: &str = "That app does not respond right now.";

/// Nothing is clicked or typed after a stop. So this is asked right before each time.
pub fn go_on(stopped: Stopped) -> Result<(), No> {
    if stopped() { Err(unreachable("The person stopped this.")) } else { Ok(()) }
}

impl dyn Computer + '_ {
    // --- what is where ---------------------------------------------------------------------

    /// Where keys go inside this window's program, also while it is not in front.
    pub fn keyboard_of(&self, window: Window) -> Keyboard {
        self.keyboard(self.thread(window))
    }

    pub fn caret_of(&self, window: Window) -> Option<(i32, i32)> {
        let (control, place) = self.keyboard_of(window).caret?;
        Some(self.outside_of(control, (place.left, (place.top + place.bottom).div_euclid(2))))
    }

    /// The control that has this window's keyboard, or NONE when only the front window has one.
    pub fn typing_in(&self, window: Window) -> Window {
        let (desk, focus) = (self.desk(), self.keyboard_of(window).focus);
        let main = desk.main_window(focus);
        // An open menu or list counts as part of the window. Another window of the same program, which
        // may be the one the person types in, stands alone.
        if focus.is_some() && (main == window || !desk.stands_alone(main)) {
            return focus;
        }
        if is_one_piece(&desk.class_of(window)) {
            return window;
        }
        let area = desk.frame_of(window);
        let middle = |a: i32, b: i32| (a + b).div_euclid(2);
        let middle = self.inner(window, (middle(area.left, area.right), middle(area.top, area.bottom)));
        if is_editor(&desk.class_of(middle)) { middle } else { Window::NONE }
    }

    pub fn takes_messages(&self, window: Window) -> bool {
        let desk = self.desk();
        // The controls of Tk only borrow the names of the classic ones.
        takes_messages(&desk.class_of(window)) && !desk.class_of(desk.main_window(window)).starts_with("Tk")
    }

    /// The control at a place inside a window, even when other windows cover it.
    pub fn inner(&self, mut window: Window, at: (i32, i32)) -> Window {
        loop {
            let child = self.child_at(window, at.0, at.1);
            if !child.is_some() || child == window {
                return window;
            }
            window = child;
        }
    }

    /// The place in the window's own coordinates, unless it is on its frame.
    pub fn place_in(&self, window: Window, at: (i32, i32)) -> Option<(i32, i32)> {
        let ((x, y), (width, height)) = (self.inside_of(window, at), self.room(window));
        ((0..width).contains(&x) && (0..height).contains(&y)).then_some((x, y))
    }

    // --- messages --------------------------------------------------------------------------

    pub fn tell(&self, window: Window, message: u32, what: usize, place: isize) -> Result<(), No> {
        self.post(window, message, what, place).map_err(|why| match why {
            DENIED => unreachable("That app runs as administrator, and LightTravel does not."),
            _ => unreachable(GONE),
        })
    }

    /// A button or a key that went down as a message comes up again, whatever happens. The window may have gone, and then
    /// it holds nothing.
    pub fn tell_surely(&self, window: Window, message: u32, what: usize, place: isize) {
        self.insist(0.05, move |on| on.post(window, message, what, place).is_ok() || !on.desk().exists(window));
    }

    /// Waits until the app has worked off so many messages. It answers between two of them.
    pub fn worked_off(&self, window: Window, messages: usize, stopped: Stopped) -> Result<(), No> {
        self.answered(window, messages, 0, stopped)
    }

    /// The same, and a moment longer, for what comes of them.
    pub fn taken(&self, window: Window, messages: usize, stopped: Stopped) -> Result<(), No> {
        self.answered(window, messages, 4, stopped)
    }

    /// However busy an app is, it is not given up while it answers now and then.
    fn answered(&self, window: Window, messages: usize, more: usize, stopped: Stopped) -> Result<(), No> {
        let end = self.desk().now() + STUCK_S;
        for i in 0..messages + more {
            while let Err(why) = self.ask(window, 0.5) {
                if why != TIMED_OUT {
                    return Err(unreachable(GONE));
                }
                go_on(stopped)?;
                if self.desk().now() > end {
                    return Err(unreachable(BUSY));
                }
            }
            if i >= messages {
                self.desk().sleep(0.004);
            }
        }
        Ok(())
    }

    /// Whether an app is ready for more. While it saves or calculates it is not, and draws nothing either.
    pub fn answers(&self, window: Window, seconds: f64) -> bool {
        self.ask(window, seconds) != Err(TIMED_OUT)
    }

    /// The number that comes with a key: where it is on the keyboard, and what it did before.
    fn about(&self, key: u16, does: Does) -> isize {
        let place = 1 | (self.scan_code(key) as isize) << 16 | (EXTENDED.contains(&key) as isize) << 24;
        place | ((does != Does::Down) as isize) << 30 | ((does == Does::Up) as isize) << 31
    }

    fn key(&self, window: Window, key: u16, does: Does) -> Result<(), No> {
        let message = if does == Does::Up { KEY_UP } else { KEY_DOWN };
        self.tell(window, message, key as usize, self.about(key, does))
    }

    fn key_up(&self, window: Window, key: u16) {
        self.tell_surely(window, KEY_UP, key as usize, self.about(key, Does::Up));
    }

    /// One key press as a message.
    pub fn tap(&self, window: Window, key: u16, held: &[u16], stopped: Stopped) -> Result<(), No> {
        self.as_if_held(window, held, false, stopped, || {
            go_on(stopped)?;
            self.key(window, key, Does::Down)?;
            {
                let _up = Finally(|| self.key_up(window, key));
                if !held.is_empty() {
                    self.taken(window, 0, stopped)?;
                }
            }
            self.taken(window, 0, stopped)
        })
    }

    /// A key goes down or stays down: as a message, or on the real keyboard when there is no control for it. After an
    /// error it is up again.
    pub fn hold_down(&self, focus: Window, key: u16, does: Does, stopped: Stopped) -> Result<(), No> {
        if !focus.is_some() {
            go_on(stopped)?;
            return self.real(&[Event::Key { key, down: true }]);
        }
        let went_down = Cell::new(false);
        // With the person's shift down, a game would hear of a W and not of a w.
        let done = self.as_if_held(focus, &[], false, stopped, || {
            go_on(stopped)?;
            self.key(focus, key, does)?;
            went_down.set(true);
            Ok(())
        });
        if done.is_err() && went_down.get() {
            self.key_up(focus, key);
        }
        done
    }

    /// When it cannot come up at once, there is an error, and it comes up as soon as it can.
    pub fn let_go(&self, focus: Window, key: u16, stopped: Stopped) -> Result<(), No> {
        if !focus.is_some() {
            self.bring_up(vec![Event::Key { key, down: false }]);
            return Ok(());
        }
        let came_up = Cell::new(false);
        let done = self.as_if_held(focus, &[], false, stopped, || {
            self.key(focus, key, Does::Up)?;
            came_up.set(true);
            Ok(())
        });
        if !came_up.get() && self.desk().exists(focus) {
            self.key_up(focus, key);
        }
        done
    }

    /// Lets a browser go on taking keys when the person has turned to another window.
    ///
    /// Chrome, and all that is built on it, drops every key from then on, without a word. A click in its page ends that,
    /// and so does being told that it is active. The windows of one browser share the keyboard, so while the person writes
    /// in another one of them, nothing is said.
    pub fn remind(&self, window: Window) -> Result<(), No> {
        let (main, front) = (self.desk().main_window(window), self.desk().front_window());
        let forgets = main != front && self.desk().class_of(main).starts_with("Chrome_");
        if forgets && self.thread(main) != self.thread(front) { self.tell(main, ACTIVATE, 1, 0) } else { Ok(()) }
    }

    // --- what is held down -------------------------------------------------------------------

    /// Whether the person holds one of these: a mouse button, or a key that would change what a click means.
    pub fn holding(&self, keys: &[u16]) -> bool {
        keys.iter().any(|key| self.is_down(*key))
    }

    /// Lets one app believe that of shift, ctrl, alt and the Windows keys only these are down.
    ///
    /// The person may be holding one for another app, to run in a game or for a capital letter.
    /// Here it would turn a click or a key into a different one. Whoever draws goes on to say when the
    /// mouse button is down, for the apps that ask Windows about it.
    pub fn as_if_held<T>(
        &self,
        window: Window,
        keys: &[u16],
        draws: bool,
        stopped: Stopped,
        act: impl FnOnce() -> Result<T, No>,
    ) -> Result<T, No> {
        if keys.is_empty() && !draws && !self.holding(&SHIFTS) {
            return act();
        }
        let thread = self.thread(window);
        if !self.join(thread, true) {
            return Err(unreachable("That app does not take keys from LightTravel."));
        }
        let _truth = Finally(|| {
            // What is true by now, because the person may have let go meanwhile.
            let held: Vec<u16> = MODIFIERS.into_iter().filter(|key| self.is_down(*key)).collect();
            self.believe(&held, draws && self.is_down(LEFT));
            self.join(thread, false);
        });
        let sides = keys.iter().filter_map(|key| side_of(*key));
        self.believe(&keys.iter().copied().chain(sides).collect::<Vec<_>>(), false);
        let done = act()?;
        self.taken(window, 5, stopped)?;
        Ok(done)
    }

    /// Real keys, and then stays until the app has read them.
    ///
    /// Messages overtake real keys, however late they are sent. So a Tab as a message would arrive
    /// before the end of what was typed, and the rest would end up in the next field.
    pub fn until_read<T>(
        &self,
        window: Window,
        stopped: Stopped,
        act: impl FnOnce() -> Result<T, No>,
    ) -> Result<T, No> {
        let thread = self.thread(window);
        if !self.join(thread, true) {
            return act();
        }
        let _apart = Finally(|| _ = self.join(thread, false));
        let before = self.is_on(NO_KEY); // it changes when the app reads that key
        let done = act()?;
        go_on(stopped)?;
        self.real_tap(NO_KEY)?;
        let end = self.desk().now() + STUCK_S;
        while self.is_on(NO_KEY) == before && self.desk().exists(window) {
            go_on(stopped)?;
            if self.desk().now() > end {
                return Err(unreachable(BUSY));
            }
            self.desk().sleep(0.002);
        }
        Ok(done)
    }

    /// Sets the modifiers in the key table that this thread shares with the app it has joined.
    pub fn believe(&self, held: &[u16], button: bool) {
        let mut table = self.table();
        for key in MODIFIERS {
            table[key as usize] = if held.contains(&key) { 0x80 } else { 0 };
        }
        table[LEFT as usize] = if button { 0x80 } else { 0 };
        self.set_table(&table);
    }

    // --- what is carried -----------------------------------------------------------------------

    /// The window that Windows uses while an app lets something be carried or moved by the mouse, or NONE.
    ///
    /// What is carried would land wherever the person has their pointer.
    pub fn carries(&self, window: Window) -> Window {
        let about = self.keyboard_of(window);
        if let Some(moved) = about.moved {
            return moved.or(window);
        }
        let carries = about.capture.is_some() && self.desk().class_of(about.capture) == CARRIES;
        if carries { about.capture } else { Window::NONE }
    }

    /// Ends that with Escape, before the button comes up. True when there was something to put back.
    pub fn put_back(&self, window: Window) -> bool {
        let (end, mut carried) = (self.desk().now() + 1.0, false);
        loop {
            let carrier = self.carries(window);
            if !carrier.is_some() || self.desk().now() >= end {
                return carried;
            }
            carried = true;
            let _ = self.key(carrier, ESCAPE, Does::Down);
            self.key_up(carrier, ESCAPE);
            self.desk().sleep(0.03);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_way_a_program_is_built_decides() {
        let expected: serde_json::Value = serde_json::from_str(include_str!("../tests/expected/classes.json")).unwrap();
        for (class, [messages, one_piece, editor]) in
            expected.as_object().unwrap().iter().map(|(class, is)| (class, [0, 1, 2].map(|i| is[i].as_bool().unwrap())))
        {
            assert_eq!(
                [takes_messages(class), is_one_piece(class), is_editor(class)],
                [messages, one_piece, editor],
                "{class}"
            );
        }
        assert!(takes_messages("LightTravelPairs") && !takes_messages("LightTravelDraws"));
    }
}
