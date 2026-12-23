// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The one process that owns the desktop, the bar and the rules, for every AI app. From desk.py, host.py, audit.py and
//! the part of overlay.py that talks to the bar.

mod acting;
mod asked;
mod audit;
mod desk;
mod host;
mod line;
mod overlay;
mod parts;
mod reacting;
mod seeing;
mod sqlite;
mod sys;
#[cfg(test)]
mod tests;

use std::sync::{Mutex, MutexGuard};

pub use audit::Audit;
pub use desk::{Desk, Session, Turn};
pub use host::{Host, More, serve};
pub use overlay::{Hears, Overlay};

/// Ends a call. The text tells the AI what happened and what to do next.
#[derive(Clone, Debug, PartialEq)]
pub struct Halt(pub String);

/// Also after a panic of whoever held it. Nothing in here is left half done by one.
fn locked<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|broken| broken.into_inner())
}
