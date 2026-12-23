// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Writes down which window is in front from when on, and what else happens. It explains what went wrong.

use std::sync::{Arc, Mutex};
use std::thread::{self, sleep};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::desktop::{front_window, name_of};
use crate::patience::locked;

const IN_FRONT: &str = "in front: ";

#[derive(Default)]
pub struct Witness(Mutex<Vec<(f64, String)>>);

/// In seconds, as the pages count them, too.
pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64()
}

impl Witness {
    pub fn come() -> Arc<Witness> {
        let witness = Arc::new(Witness::default());
        let own = witness.clone();
        thread::spawn(move || own.watch());
        witness
    }

    fn watch(&self) {
        let mut before = None;
        loop {
            let front = front_window();
            if before != Some(front) {
                before = Some(front);
                self.note(format!("{IN_FRONT}{}", name_of(front)));
            }
            sleep(Duration::from_millis(5));
        }
    }

    pub fn note(&self, what: impl Into<String>) {
        self.add([(now(), what.into())]);
    }

    /// What somebody else has noticed, and when.
    pub fn add(&self, noticed: impl IntoIterator<Item = (f64, String)>) {
        locked(&self.0).extend(noticed);
    }

    /// Everything since then, and which window was in front already.
    pub fn tell(&self, since: f64) {
        println!("       What happened, with the seconds since this part began:");
        let mut noticed = locked(&self.0).clone();
        noticed.sort_by(|a, b| a.0.total_cmp(&b.0));
        let begins = noticed.partition_point(|(at, _)| *at < since);
        let before = noticed[..begins].iter().rposition(|(_, what)| what.starts_with(IN_FRONT));
        for (at, what) in before.map(|at| &noticed[at]).into_iter().chain(&noticed[begins..]) {
            println!("       {:7.2}  {what}", at - since);
        }
    }
}
