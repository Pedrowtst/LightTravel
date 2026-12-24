// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The real mouse and keyboard, for the apps that accept nothing else, and the names of keys.
//!
//! What is sent to Windows in one go is never mixed with the person's own input. So the pointer goes there, clicks and is
//! back in one piece, and the hand on the mouse notices nothing.

use std::cell::Cell;

use lighttravel_windows::quoted;

use crate::computer::{Button, Computer, Event, Finally, unreachable};
use crate::{No, Step};

pub const TAP_S: f64 = 0.04; // how long a key stays down: two pictures at least, as some apps ask once for each
const PICTURE_S: f64 = 0.017; // most apps take in one place of the mouse for each picture they draw
const GLIDES: i32 = 3; // so many pictures long it goes from the end of one line to the next

/// What keys are called. Some have several names.
const NAMES: [(&str, u16); 59] = [
    ("backspace bs back", 0x08),
    ("tab", 0x09),
    ("enter return", 0x0D),
    ("shift", 0x10),
    ("ctrl control", 0x11),
    ("alt menu", 0x12),
    ("pause", 0x13),
    ("capslock", 0x14),
    ("esc escape", 0x1B),
    ("space spacebar", 0x20),
    ("pageup pgup", 0x21),
    ("pagedown pgdn", 0x22),
    ("end", 0x23),
    ("home", 0x24),
    ("left arrowleft leftarrow", 0x25),
    ("up arrowup uparrow", 0x26),
    ("right arrowright rightarrow", 0x27),
    ("down arrowdown downarrow", 0x28),
    ("printscreen prtsc", 0x2C),
    ("insert ins", 0x2D),
    ("delete del", 0x2E),
    ("win lwin super meta cmd windows", 0x5B),
    ("rwin", 0x5C),
    ("apps", 0x5D),
    ("f1", 0x70),
    ("f2", 0x71),
    ("f3", 0x72),
    ("f4", 0x73),
    ("f5", 0x74),
    ("f6", 0x75),
    ("f7", 0x76),
    ("f8", 0x77),
    ("f9", 0x78),
    ("f10", 0x79),
    ("f11", 0x7A),
    ("f12", 0x7B),
    ("lshift", 0xA0),
    ("rshift", 0xA1),
    ("lctrl", 0xA2),
    ("rctrl", 0xA3),
    ("lalt", 0xA4),
    ("ralt", 0xA5),
    ("volumemute", 0xAD),
    ("volumedown", 0xAE),
    ("volumeup", 0xAF),
    ("medianext", 0xB0),
    ("mediaprev", 0xB1),
    ("mediaplaypause", 0xB3),
    (";", 0xBA),
    ("+ = plus", 0xBB),
    (",", 0xBC),
    ("- minus", 0xBD),
    (".", 0xBE),
    ("/", 0xBF),
    ("`", 0xC0),
    ("[", 0xDB),
    ("\\", 0xDC),
    ("]", 0xDD),
    ("'", 0xDE),
];

/// Keys that stand twice on the keyboard, and these are the ones that came later.
pub const EXTENDED: [u16; 13] = [0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x2D, 0x2E, 0x5B, 0x5C, 0x5D];

fn key(key: u16, down: bool) -> Event {
    Event::Key { key, down }
}

impl dyn Computer + '_ {
    /// The numbers of Windows for names such as ctrl, enter or s.
    pub fn key_codes(&self, keys: &[String]) -> Result<Vec<u16>, String> {
        let unknown = |name: &str| format!("There is no key called {}.", quoted(name));
        if keys.is_empty() {
            return Err(unknown(""));
        }
        keys.iter().map(|name| self.key_code(name).ok_or_else(|| unknown(name))).collect()
    }

    fn key_code(&self, name: &str) -> Option<u16> {
        let name = name.trim().to_lowercase();
        if let Some((_, key)) = NAMES.iter().find(|(names, _)| names.split(' ').any(|other| other == name)) {
            return Some(*key);
        }
        let mut letters = name.chars();
        match (letters.next()?, letters.next()) {
            (letter @ ('a'..='z' | '0'..='9'), None) => Some(letter.to_ascii_uppercase() as u16),
            (letter, None) => self.key_for(u16::try_from(letter as u32).ok()?),
            _ => None,
        }
    }

    /// When Windows takes only a part of it, whatever went down comes up again, and the pointer goes home.
    pub fn real(&self, events: &[Event]) -> Result<(), No> {
        let taken = self.send(events);
        if taken == events.len() {
            return Ok(());
        }
        let mut undo = vec![];
        events[..taken].iter().for_each(|event| event.keep_book(&mut undo));
        undo.extend(events.last().filter(|last| matches!(last, Event::Mouse { button: None, .. })));
        self.bring_up(undo);
        Err(unreachable("Windows did not accept all input events."))
    }

    /// While Windows asks for a password or the screen is locked, it takes no input at all. A button or a key that is down
    /// at that moment would stay down for the person, so this goes on until it is up.
    pub fn bring_up(&self, mut events: Vec<Event>) {
        self.insist(0.05, move |on| {
            events.drain(..on.send(&events).min(events.len()));
            events.is_empty()
        });
    }

    /// Now, or as soon as it is possible.
    pub fn insist(&self, wait: f64, mut is_done: impl FnMut(&dyn Computer) -> bool + Send + 'static) {
        if !is_done(self) {
            let same = self.same();
            let _ = self.later(wait, Box::new(move || same.insist((2.0 * wait).min(1.0), is_done)));
        }
    }

    /// A real click, with the pointer back in its place before anyone can see it leave.
    pub fn real_click(&self, at: (i32, i32), button: Button, count: u32) -> Result<(), No> {
        let home = self.pointer();
        let mut events = vec![Event::pointer(at)];
        for _ in 0..count.clamp(1, 3) {
            events.extend([Event::button(at, button, true), Event::button(at, button, false)]);
        }
        events.push(Event::pointer(home));
        self.real(&events)
    }

    /// The real mouse along one line after the other with its left button down, and from each to the next with the button up.
    /// Each place comes after so many seconds. It goes home when all of them are done.
    ///
    /// When the person has moved it meanwhile, it is theirs, so polite lines end there: in which line that was, and at which of
    /// its places. One that carries something goes on, because that would fall down in between.
    pub fn real_draw(
        &self,
        lines: &[&[Step]],
        stopped: &dyn Fn() -> bool,
        polite: bool,
    ) -> Result<Option<(usize, usize)>, No> {
        let (home, at) = (self.pointer(), Cell::new((0, 0)));
        for (number, way) in lines.iter().enumerate() {
            let start = (way[0].0, way[0].1);
            let from = at.get();
            for part in 1..=if number > 0 { GLIDES } else { 0 } {
                self.desk().sleep(PICTURE_S);
                let ends = stopped();
                if ends || polite && !self.is_at(at.get()) {
                    self.bring_up(vec![Event::pointer(home)]);
                    return Ok(Some((number, 0)).filter(|_| !ends));
                }
                if part < GLIDES {
                    let side = |a: i32, b: i32| a + (b - a) * part / GLIDES;
                    at.set((side(from.0, start.0), side(from.1, start.1)));
                    self.real(&[Event::pointer(at.get())])?;
                }
            }
            at.set(start);
            self.real(&[Event::pointer(start), Event::button(start, Button::Left, true)])?;
            let goes_home = Cell::new(true);
            let _up = Finally(|| {
                let home = goes_home.get().then_some(Event::pointer(home));
                self.bring_up([Event::button(at.get(), Button::Left, false)].into_iter().chain(home).collect());
            });
            let mut ends = number + 1 == lines.len();
            for (i, (x, y, pause)) in way.iter().enumerate().skip(1) {
                self.desk().sleep(*pause);
                if stopped() {
                    ends = true;
                    break;
                }
                if polite && !self.is_at(at.get()) {
                    return Ok(Some((number, i)));
                }
                at.set((*x, *y));
                self.real(&[Event::pointer(at.get())])?;
            }
            self.desk().sleep(0.03); // apps look where the pointer rests before they accept a drop
            if ends {
                break;
            }
            goes_home.set(false);
        }
        Ok(None)
    }

    /// Whether the pointer is still where it was put. Windows rounds, and stops at an edge.
    fn is_at(&self, (x, y): (i32, i32)) -> bool {
        let now = self.pointer();
        (now.0 - x).abs() + (now.1 - y).abs() < 12
    }

    /// A real drag. It needs the pointer for its whole way, then gives it back.
    pub fn real_drag(&self, from: (i32, i32), to: (i32, i32)) -> Result<(), No> {
        const STEPS: i32 = 16;
        let part = |a: i32, b: i32, i: i32| (a as f64 + ((b - a) * i) as f64 / STEPS as f64).round_ties_even() as i32;
        let place = |i| (part(from.0, to.0, i), part(from.1, to.1, i), 0.18 / STEPS as f64);
        self.real_draw(&[&(0..=STEPS).map(place).collect::<Vec<Step>>()], &|| false, false).map(drop)
    }

    /// So many real clicks of the wheel at a place, with the pointer back in its own.
    pub fn real_scroll(&self, at: (i32, i32), sideways: bool, clicks: i32) -> Result<(), No> {
        let wheel = Event::Wheel { sideways, turn: 120 * clicks };
        self.real(&[Event::pointer(at), wheel, Event::pointer(self.pointer())])
    }

    /// Real key presses, all released again.
    pub fn real_hotkey(&self, codes: &[u16]) -> Result<(), No> {
        self.real(&codes.iter().map(|code| key(*code, true)).collect::<Vec<_>>())?;
        let _up = Finally(|| self.bring_up(codes.iter().rev().map(|code| key(*code, false)).collect()));
        self.desk().sleep(TAP_S);
        Ok(())
    }

    /// One real key, down and up.
    pub fn real_tap(&self, code: u16) -> Result<(), No> {
        self.real(&[key(code, true), key(code, false)])
    }

    /// Real typing of any character, in one piece, so the person's own letters stay out of it.
    pub fn real_text(&self, text: &str, may: impl Fn() -> Result<(), No>) -> Result<(), No> {
        let mut events = vec![];
        for letter in text.chars() {
            match letter {
                '\n' => events.extend([key(0x0D, true), key(0x0D, false)]),
                '\t' => events.extend([key(0x09, true), key(0x09, false)]),
                _ => events.extend(
                    letter
                        .encode_utf16(&mut [0; 2])
                        .iter()
                        .flat_map(|unit| [true, false].map(|down| Event::Letter { unit: *unit, down })),
                ),
            }
        }
        for some in events.chunks(4000) {
            may()?;
            self.real(some)?; // Windows refuses endless lists
        }
        Ok(())
    }
}
