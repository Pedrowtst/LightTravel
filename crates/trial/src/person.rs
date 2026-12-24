// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Sits at this computer and answers the bar with the real mouse. LightTravel has no other way to be allowed anything, and
//! nothing in it knows that this is a trial.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::thread::{self, sleep};
use std::time::{Duration, Instant};

use windows::Win32::UI::Input::KeyboardAndMouse::*;

use crate::controls::{Kind, controls_of};
use crate::desktop::{Area, Window, move_pointer, pointer, top_windows, use_the_keyboard, use_the_mouse};
use crate::patience::locked;
use crate::witness::Witness;

pub struct Person {
    witness: Arc<Witness>,
    /// What they press, the first of these that is there.
    yes: Mutex<&'static [&'static str]>,
    /// Then somebody else answers the bar.
    is_away: AtomicBool,
    answers: AtomicUsize,
    /// They have only one.
    hand: Mutex<()>,
}

impl Person {
    pub fn sit_down(witness: &Arc<Witness>) -> Arc<Person> {
        let (is_away, answers, hand) = Default::default();
        let yes = Mutex::new(&["Allow for this task", "Allow"][..]);
        let person = Arc::new(Person { witness: witness.clone(), yes, is_away, answers, hand });
        let own = person.clone();
        thread::spawn(move || own.answer());
        person
    }

    pub fn presses(&self, yes: &'static [&'static str]) {
        *locked(&self.yes) = yes;
    }

    pub fn goes_away(&self, away: bool) {
        self.is_away.store(away, SeqCst);
    }

    /// How often they have allowed something.
    pub fn answers(&self) -> usize {
        self.answers.load(SeqCst)
    }

    fn answer(&self) {
        let (mut seen, mut known) = (None, String::new());
        loop {
            sleep(Duration::from_millis(200));
            if self.is_away.load(SeqCst) {
                continue;
            }
            let bars = top_windows().into_iter().filter(|window| window.is_ours());
            let there: Vec<_> = bars.flat_map(controls_of).filter(|control| control.kind == Kind::Button).collect();
            let names = there.iter().map(|button| &*button.name).collect::<Vec<_>>().join(" | ");
            if known != names {
                self.witness
                    .note(format!("to press in the bar: {}", if names.is_empty() { "nothing" } else { &names }));
                known = names;
            }
            let yes = *locked(&self.yes);
            let Some(button) = yes.iter().find_map(|name| there.iter().find(|button| button.name == *name)) else {
                seen = None;
                continue;
            };
            // Nobody reads faster, and the bar would not believe it.
            if seen.get_or_insert_with(Instant::now).elapsed() >= Duration::from_millis(600) {
                self.witness.note(format!("the person clicks “{}”", button.name));
                self.click(button.area);
                self.answers.fetch_add(1, SeqCst);
                seen = None;
            }
        }
    }

    /// Clicks into the middle of it, and goes back to where the mouse was.
    pub fn click(&self, area: Area) {
        let _hand = locked(&self.hand);
        let before = pointer();
        move_pointer(area.middle());
        use_the_mouse(MOUSEEVENTF_LEFTDOWN);
        use_the_mouse(MOUSEEVENTF_LEFTUP);
        sleep(Duration::from_millis(500)); // nobody's hand is gone sooner, and LightTravel looks at where it was
        move_pointer(before);
    }

    pub fn turns_to(&self, window: Window) {
        self.witness.note("the person clicks into their letter");
        self.click(window.frame());
    }

    pub fn press(&self, keys: &[VIRTUAL_KEY]) {
        for key in keys {
            for how in [KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP] {
                use_the_keyboard(*key, how);
                sleep(Duration::from_millis(30));
            }
        }
    }
}
