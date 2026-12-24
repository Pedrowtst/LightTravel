// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! When a screen has reacted to an action and stands still again. Whoever has the screen takes the pictures.

use crate::picture::{Picture, differ, thumbnail};

const SETTLED_DIFF: f64 = 0.002; // two looks this similar mean the screen stopped moving
const BUSY_S: f64 = 5.0; // how long to wait for an app that does not answer
const SLOW_S: f64 = 0.03; // an answer that takes longer than this comes from an app that is busy

/// All times are seconds of one clock.
pub struct Settling {
    before: Vec<f32>,
    seen: Vec<f32>,
    seen_id: u64,
    start: f64,
    still_from: f64,
    end: f64,
    limit: f64,
}

impl Settling {
    /// since: the picture from before the action, with its number. Equal numbers always mean equal pixels.
    pub fn new(since: Picture, id: u64, limit: f64, now: f64) -> Self {
        let before = thumbnail(since);
        Settling { seen: before.clone(), before, seen_id: id, start: now, still_from: now, end: now + limit, limit }
    }

    /// Whether the app answers, when it was asked, and when that was known.
    ///
    /// An app that is busy, with saving for example, stands still as well. So that only counts from when it answers.
    pub fn answered(&mut self, answers: bool, asked: f64, now: f64) {
        if !answers {
            self.end = self.end.max((asked + self.limit).min(self.start + BUSY_S));
        }
        if now - asked > SLOW_S {
            self.still_from = now;
        }
    }

    /// The newest picture, after answered(). True when nobody has to wait any longer.
    pub fn saw(&mut self, picture: Picture, id: u64, now: f64) -> bool {
        if id != self.seen_id {
            let look = thumbnail(picture);
            if differ(&look, &self.seen) >= SETTLED_DIFF {
                self.still_from = now;
            }
            (self.seen, self.seen_id) = (look, id);
        }
        let reacted = differ(&self.seen, &self.before) >= SETTLED_DIFF;
        let patience = if reacted { 0.14 } else { 0.34 }; // some apps need a moment to respond
        now >= self.end || now - self.still_from >= patience
    }
}
