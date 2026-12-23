// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Holds a tool that works on a thread of its own. Once it is cut, the tool goes no further than to its next wait.

use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// Why a tool did not come to an end.
#[derive(Debug, PartialEq)]
pub enum Stop {
    /// Nobody waits for it any more.
    Cut,
    /// Something that should not have happened, by the name that Python has for it. That is all the model gets to know.
    Fault(&'static str),
}

#[derive(Default)]
pub struct Leash {
    state: Mutex<(bool, Option<bool>)>, // whether it is cut, and what the person has answered
    rang: Condvar,
}

/// Also after a panic of somebody else.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Leash {
    pub fn cut(&self) {
        lock(&self.state).0 = true;
        self.rang.notify_all();
    }

    pub fn check(&self) -> Result<(), Stop> {
        if lock(&self.state).0 { Err(Stop::Cut) } else { Ok(()) }
    }

    /// Does something short that nobody may see any more once it is cut.
    pub fn show<T>(&self, what: impl FnOnce() -> T) -> Result<T, Stop> {
        let state = lock(&self.state); // cut() waits for it
        if state.0 { Err(Stop::Cut) } else { Ok(what()) }
    }

    /// Whether the person has said yes. Nothing when they say nothing for so long.
    pub fn answer_within(&self, seconds: f64) -> Result<Option<bool>, Stop> {
        let end = Instant::now() + Duration::from_secs_f64(seconds.max(0.0));
        let mut state = lock(&self.state);
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match *state {
                (true, _) => return Err(Stop::Cut),
                (_, None) if !left.is_zero() => {}
                (_, answer) => return Ok(answer),
            }
            state = self.rang.wait_timeout(state, left).unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    pub fn answer(&self, yes: bool) {
        lock(&self.state).1.get_or_insert(yes);
        self.rang.notify_all();
    }

    pub fn rest(&self, seconds: f64) -> Result<(), Stop> {
        let end = Instant::now() + Duration::from_secs_f64(seconds.max(0.0));
        let mut state = lock(&self.state);
        while !state.0 && Instant::now() < end {
            let left = end.saturating_duration_since(Instant::now());
            state = self.rang.wait_timeout(state, left).unwrap_or_else(PoisonError::into_inner).0;
        }
        if state.0 { Err(Stop::Cut) } else { Ok(()) }
    }

    /// Does something that cannot be stopped on another thread, and waits no longer than that for what comes of it.
    pub fn within<T: Send + 'static>(
        &self,
        seconds: f64,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<Option<T>, Stop> {
        let (tell, told) = channel();
        thread::spawn(move || tell.send(work()));
        let end = Instant::now() + Duration::from_secs_f64(seconds);
        loop {
            self.check()?;
            let left = end.saturating_duration_since(Instant::now());
            match told.recv_timeout(left.min(Duration::from_millis(50))) {
                Ok(result) => return Ok(Some(result)),
                Err(RecvTimeoutError::Timeout) if !left.is_zero() => {}
                Err(_) => return Ok(None),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn a_wait_ends_when_it_is_cut_and_not_before() {
        let (leash, start) = (Arc::new(Leash::default()), Instant::now());
        assert_eq!(leash.rest(0.02), Ok(()));
        assert!(start.elapsed() >= Duration::from_millis(20));
        let other = leash.clone();
        let cutter = thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            other.cut();
        });
        assert_eq!(leash.answer_within(60.0), Err(Stop::Cut));
        assert_eq!((leash.rest(60.0), leash.check()), (Err(Stop::Cut), Err(Stop::Cut)));
        assert_eq!(leash.within(60.0, || thread::sleep(Duration::from_secs(60))), Err(Stop::Cut));
        cutter.join().unwrap();
    }

    #[test]
    fn an_answer_counts_once() {
        let leash = Leash::default();
        assert_eq!(leash.answer_within(0.01), Ok(None));
        leash.answer(false);
        leash.answer(true);
        assert_eq!(leash.answer_within(60.0), Ok(Some(false)));
        assert_eq!(leash.within(60.0, || 7), Ok(Some(7)));
        assert_eq!(leash.within(0.01, || thread::sleep(Duration::from_secs(1))), Ok(None));
    }
}
