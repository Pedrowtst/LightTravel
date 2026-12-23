// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Drawings on the screen: where they belong, found by the words that Windows reads in the newest picture. From vision.py.

use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use lightsuit_eyes::{Shot, labels_of, now};
use lightsuit_policy::is_something;
use serde_json::{Value, json};

use crate::around::{Eyes, Rows};
use crate::leash::{Stop, lock};

const READING: Duration = Duration::from_millis(650); // after that the model finds the place itself

/// A picture of the screen as the model gets it, and the one it was made from.
pub struct Frame {
    pub jpeg: Vec<u8>,
    pub width: usize,
    pub height: usize,
    pub at: f64,
    pub density: Vec<u8>,
    pub shot: Shot,
}

#[derive(Default)]
struct Reading {
    rows: Mutex<Option<Arc<Rows>>>,
    done: Condvar,
}

/// The newest picture, and its words once somebody has asked for them.
type Newest = (Arc<Frame>, Option<Arc<Reading>>);

/// The words in the newest picture. They are read once, however many targets a request has.
pub struct Labels {
    eyes: Arc<dyn Eyes>,
    newest: Mutex<Option<Newest>>,
}

impl Labels {
    pub fn new(eyes: Arc<dyn Eyes>) -> Labels {
        Labels { eyes, newest: Mutex::default() }
    }

    pub fn update(&self, frame: Option<Arc<Frame>>) {
        *lock(&self.newest) = frame.map(|frame| (frame, None));
    }

    pub fn frame(&self) -> Option<Arc<Frame>> {
        lock(&self.newest).as_ref().map(|(frame, _)| frame.clone())
    }

    pub fn is_fresh(&self) -> bool {
        self.frame().is_some_and(|frame| now() - frame.at <= 5.0)
    }

    pub fn rows(&self) -> Arc<Rows> {
        if !self.is_fresh() {
            return Arc::default();
        }
        let reading = match &mut *lock(&self.newest) {
            None => return Arc::default(),
            Some((_, Some(reading))) => reading.clone(),
            Some((frame, reading)) => {
                let (frame, eyes, new) = (frame.clone(), self.eyes.clone(), Arc::<Reading>::default());
                let theirs = new.clone();
                thread::spawn(move || {
                    let rows = eyes.read(&frame.shot);
                    *lock(&theirs.rows) = Some(Arc::new(rows));
                    theirs.done.notify_all();
                });
                reading.insert(new).clone()
            }
        };
        let (end, mut rows) = (Instant::now() + READING, lock(&reading.rows));
        while rows.is_none() && Instant::now() < end {
            let left = end.saturating_duration_since(Instant::now());
            rows = reading.done.wait_timeout(rows, left).unwrap_or_else(PoisonError::into_inner).0;
        }
        rows.clone().unwrap_or_default()
    }

    /// Moves each mark to the words that it names. Nothing at all when it is not clear where one belongs.
    pub fn snap(&self, items: &Value, require_all: bool) -> Result<Vec<Value>, Stop> {
        let items = items.as_array().ok_or(Stop::Fault("TypeError"))?;
        let rows = if items.iter().any(|item| is_something(&item["target"])) { self.rows() } else { Arc::default() };
        let mut marks = vec![];
        for item in items {
            let mut mark = item.clone();
            let target = item["target"].as_str().unwrap_or_default();
            let shape = || item["shape"].as_str().ok_or(Stop::Fault("KeyError"));
            match (&labels_of(&rows, target)[..], self.frame()) {
                ([label], Some(frame)) => {
                    let room = if shape()? == "circle" { 1.0 } else { 0.38 };
                    let beside = room * label.h * frame.height as f64 / frame.width as f64;
                    mark["x"] = json!(label.x);
                    mark["y"] = json!(label.y);
                    mark["w"] = json!((label.w + 2.0 * beside).clamp(24.0, 1000.0));
                    mark["h"] = json!((label.h * (1.0 + room * 1.35)).min(1000.0));
                }
                (found, _) => {
                    let nowhere = item.get("x").is_none() || item.get("y").is_none();
                    let unclear = (require_all && !target.is_empty()) || found.len() > 1 || nowhere;
                    if unclear && !["line", "arrow"].contains(&shape()?) {
                        return Ok(vec![]);
                    }
                }
            }
            marks.push(mark);
        }
        Ok(marks)
    }
}
