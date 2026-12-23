// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Pictures of the screen for the model: as few as possible, and each as soon as the screen stands still again.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use lightsuit_eyes::{Shot, now};
use lightsuit_settings::Settings;
use lightsuit_sight::{differ, edge_density, thumbnail};

use crate::around::Eyes;
use crate::leash::lock;
use crate::marks::Frame;

const LOOK_S: f64 = 0.05; // between looks at the screen once a picture may be sent
const STILL_S: f64 = 0.25; // and while nothing moves, because every look at the whole screen costs a few milliseconds
const MAX_SETTLE_S: f64 = 0.3; // send anyway when it keeps moving, as in a video
const SETTLED_DIFF: f64 = 0.002; // two looks this similar mean the screen stopped moving

/// Decides which pictures are worth sending.
struct Choice {
    most_wide: usize,
    quality: u8,
    active_s: f64,
    idle_s: f64,
    least_change: f64,
    sent: Option<Vec<f32>>,
    seen: Option<(u64, Vec<f32>)>,
    moving_since: Option<f64>,
    sent_at: f64,
    is_still: bool,
}

fn difference(a: &[f32], b: Option<&Vec<f32>>) -> f64 {
    b.map_or(1.0, |b| differ(a, b))
}

fn frame(eyes: &dyn Eyes, shot: Shot, most_wide: usize, quality: u8) -> Frame {
    let small = shot.small(most_wide);
    let (jpeg, density) = (eyes.jpeg(small.view(), quality), edge_density(small.view(), most_wide));
    Frame { jpeg, width: small.width, height: small.height, density, shot }
}

impl Choice {
    fn new(settings: &Settings) -> Choice {
        Choice {
            most_wide: settings.stream_width,
            quality: settings.jpeg_quality,
            active_s: 1.0 / settings.active_fps.max(0.1),
            idle_s: 1.0 / settings.idle_fps.max(0.05),
            least_change: settings.frame_diff,
            sent: None,
            seen: None,
            moving_since: None,
            sent_at: f64::NEG_INFINITY,
            is_still: false,
        }
    }

    fn due_at(&self) -> f64 {
        self.sent_at + self.active_s.min(self.idle_s)
    }

    /// The next picture to send, if there is one now.
    fn look(&mut self, eyes: &dyn Eyes, now: f64, force: bool) -> Option<Frame> {
        if !force && now < self.due_at() {
            return None;
        }
        let shot = eyes.grab().ok()?;
        let before = self.seen.take();
        let step = match before {
            Some((number, seen)) if number == shot.number => {
                self.seen = Some((number, seen));
                0.0
            }
            before => {
                let seen = thumbnail(shot.view());
                let step = difference(&seen, before.map(|(_, before)| before).as_ref());
                self.seen = Some((shot.number, seen));
                step
            }
        };
        let seen = &self.seen.as_ref()?.1;
        let changed = difference(seen, self.sent.as_ref());
        let seen = seen.clone();
        self.is_still = step < SETTLED_DIFF && changed < self.least_change;
        if !force && !self.is_worth_it(changed, step, now) {
            return None;
        }
        (self.sent, self.sent_at, self.moving_since) = (Some(seen), now, None);
        Some(frame(eyes, shot, self.most_wide, self.quality))
    }

    /// Spends the pictures on a settled screen, not on a menu that is half open.
    ///
    /// changed: how far it is from the last picture that was sent. step: from the last look.
    fn is_worth_it(&mut self, changed: f64, step: f64, now: f64) -> bool {
        let elapsed = now - self.sent_at;
        if elapsed >= self.idle_s {
            return true;
        }
        if changed < self.least_change || elapsed < self.active_s {
            self.moving_since = None;
            return false;
        }
        step < SETTLED_DIFF || now - *self.moving_since.get_or_insert(now) >= MAX_SETTLE_S
    }
}

/// Watches the screen on a thread of its own.
pub struct Streamer {
    eyes: Arc<dyn Eyes>,
    settings: Settings,
    asleep: AtomicBool,
    over: AtomicBool,
    wanted: Mutex<bool>, // somebody needs a picture right now
    rang: Condvar,
}

impl Streamer {
    /// It sleeps until somebody wakes it.
    pub fn new(eyes: Arc<dyn Eyes>, settings: &Settings, asleep: bool) -> Arc<Streamer> {
        let (over, wanted, rang) = Default::default();
        Arc::new(Streamer { eyes, settings: settings.clone(), asleep: asleep.into(), over, wanted, rang })
    }

    pub fn start(self: &Arc<Streamer>, send: impl Fn(Frame) + Send + 'static) {
        let streamer = self.clone();
        thread::spawn(move || {
            let (mut choice, mut first) = (Choice::new(&streamer.settings), true);
            while !streamer.over.load(Ordering::Acquire) {
                let force = std::mem::take(&mut *lock(&streamer.wanted)) || first;
                first = false;
                if streamer.is_asleep() {
                    streamer.rest(0.25);
                    continue;
                }
                if let Some(frame) = choice.look(streamer.eyes.as_ref(), now(), force) {
                    send(frame);
                }
                // Rest until another picture may be sent, then look often.
                let least = if choice.is_still { STILL_S } else { LOOK_S };
                streamer.rest((choice.due_at() - now()).clamp(least, STILL_S));
            }
        });
    }

    fn rest(&self, seconds: f64) {
        let end = Instant::now() + Duration::from_secs_f64(seconds);
        let mut wanted = lock(&self.wanted);
        while !*wanted && Instant::now() < end && !self.over.load(Ordering::Acquire) {
            let left = end.saturating_duration_since(Instant::now());
            wanted = self.rang.wait_timeout(wanted, left).unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    pub fn look_now(&self) {
        *lock(&self.wanted) = true;
        self.rang.notify_all();
    }

    pub fn is_asleep(&self) -> bool {
        self.asleep.load(Ordering::Acquire)
    }

    pub fn sleep(&self, asleep: bool) {
        self.asleep.store(asleep, Ordering::Release);
    }

    pub fn end(&self) {
        self.over.store(true, Ordering::Release);
        self.rang.notify_all();
    }

    /// One look for a drawing that somebody has asked for by name. It never leaves this computer.
    pub fn single(&self) -> Result<Frame, String> {
        let shot = self.eyes.grab()?;
        Ok(frame(self.eyes.as_ref(), shot, self.settings.stream_width.max(2560), self.settings.jpeg_quality))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stand_ins::{Desk, shaded, window};
    use crate::stories::settings;

    /// Looks at a scripted screen every 50 ms. Returns when each picture was sent and its number, and how many looks there
    /// were at the screen itself.
    fn play(shots: Vec<Shot>) -> (Vec<(f64, u64)>, usize) {
        let (count, mut choice) = (shots.len(), Choice::new(&settings()));
        let all = [vec![window(0, 0)], shots].concat();
        let last = all.last().unwrap().clone();
        let desk = Desk { shots: Mutex::new([all, vec![last]].concat()), ..Default::default() };
        assert!(choice.look(&desk, 98.0, true).is_some());
        let (left, mut sent) = (lock(&desk.shots).len(), vec![]);
        for i in 0..count {
            let before = lock(&desk.shots).len();
            let now = 100.0 + i as f64 * 0.05;
            if let Some(frame) = choice.look(&desk, now, false) {
                sent.push((((now - 100.0) * 100.0).round() / 100.0, frame.shot.number));
            }
            if lock(&desk.shots).len() == before && before > 1 {
                lock(&desk.shots).remove(0); // the screen goes on, also while nobody looks
            }
        }
        (sent, left)
    }

    #[test]
    fn sends_the_settled_window_not_the_animation() {
        let opening = [20, 60, 100, 140].iter().enumerate().map(|(i, wide)| window(*wide, i as u64 + 1));
        let shots = opening.chain((0..15).map(|_| window(160, 9))).collect();
        assert_eq!(play(shots).0, [(0.25, 9)]);
    }

    #[test]
    fn sends_a_screen_that_never_settles() {
        let video = (0..12).map(|i| shaded(150, i + 1, 80 + 25 * (i % 7) as u8)).collect();
        let (sent, _) = play(video);
        assert_eq!(sent.len(), 1);
        assert!((sent[0].0 - 0.3).abs() <= 0.051, "{sent:?}");
    }

    #[test]
    fn does_not_capture_before_a_frame_is_due() {
        let (mut choice, desk) = (Choice::new(&settings()), Desk::default());
        *lock(&desk.shots) = (0..30).map(|i| window(160, i)).collect();
        assert!(choice.look(&desk, 98.0, true).is_some());
        let sent = (0..20).filter(|i| choice.look(&desk, 98.1 + f64::from(*i) * 0.04, false).is_some()).count();
        assert_eq!((sent, lock(&desk.shots).len()), (0, 29), "one look, and then none for a second");
    }

    #[test]
    fn it_looks_less_often_while_nothing_moves() {
        let (mut choice, desk) = (Choice::new(&settings()), Desk::default());
        *lock(&desk.shots) = vec![window(160, 1), window(160, 2), window(160, 2), window(40, 3)];
        let mut is_still = |now, force| {
            let _ = choice.look(&desk, now, force);
            choice.is_still
        };
        assert!(!is_still(98.0, true));
        assert!(is_still(99.1, false) && is_still(99.4, false));
        assert!(!is_still(99.7, false), "something has moved, so it looks closely again");
    }

    #[test]
    fn standby_never_captures() {
        let desk = Arc::new(Desk::default());
        *lock(&desk.shots) = (0..9).map(|i| window(160, i)).collect();
        let (streamer, (sends, sent)) = (Streamer::new(desk.clone(), &settings(), true), std::sync::mpsc::channel());
        streamer.start(move |frame| {
            let _ = sends.send(frame.shot.number);
        });
        streamer.look_now();
        assert!(sent.recv_timeout(Duration::from_millis(400)).is_err());
        assert_eq!(lock(&desk.shots).len(), 9);
        streamer.sleep(false);
        streamer.look_now();
        assert_eq!(sent.recv_timeout(Duration::from_secs(20)), Ok(0), "and it wakes at once");
        streamer.end();
    }
}
