// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Waiting for others, and why something has come to nothing.

use std::error::Error;
use std::fmt;
use std::sync::{Mutex, MutexGuard};
use std::thread::sleep;
use std::time::{Duration, Instant};

/// For what usually comes within a second or two. A slow computer is no fault.
pub const PATIENCE: Duration = Duration::from_secs(90);

#[derive(Debug)]
pub enum Trouble {
    /// The person does not want this, or not any more.
    No(String),
    /// Something did not come, or made no sense.
    Lost(String),
}

pub type Done<T = ()> = Result<T, Trouble>;

pub fn lost<T>(why: impl Into<String>) -> Done<T> {
    Err(Trouble::Lost(why.into()))
}

impl fmt::Display for Trouble {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (Trouble::No(why) | Trouble::Lost(why)) = self;
        out.write_str(why)
    }
}

impl<E: Error> From<E> for Trouble {
    fn from(why: E) -> Trouble {
        Trouble::Lost(why.to_string())
    }
}

/// Waits until it is there.
pub fn until<T>(what: &str, patience: Duration, mut there: impl FnMut() -> Option<T>) -> Done<T> {
    let end = Instant::now() + patience;
    loop {
        if let Some(found) = there() {
            return Ok(found);
        }
        if Instant::now() > end {
            return lost(format!("not within {} seconds: {what}", patience.as_secs()));
        }
        sleep(Duration::from_millis(100));
    }
}

pub fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|broken| broken.into_inner())
}
