// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The quick models that decide while a reflex runs. From judge.py, where the way to ask was found by measuring.

use std::collections::BTreeSet;
use std::sync::Arc;

use lightsuit_settings::Settings;
use lightsuit_sight::Picture;

/// What to click, in order: single things, or the two halves of a match. Often nothing.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub clicks: Vec<Vec<String>>,
    pub sure: f64,
    pub rival: String,
    /// Where, from a model that can point: left, top, width and height in pixels of the picture.
    pub area: Option<(f64, f64, f64, f64)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    /// The provider asks for a pause of so many seconds.
    Busy(f64),
    /// What went wrong, in one word.
    NoAnswer(String),
}

/// A picture with a ruler around it, so that a model can name a place in it, such as C7.
pub struct Map {}

impl Map {
    pub fn new(_picture: Picture) -> Map {
        todo!()
    }
    /// Photo in Python: without a ruler, for a question about all of it.
    pub fn photo(_picture: Picture) -> Map {
        todo!()
    }
    /// Left, top, width and height of a field, in pixels of the picture.
    pub fn field(&self, _name: &str) -> (f64, f64, f64, f64) {
        todo!()
    }
}

pub type Apart = BTreeSet<BTreeSet<String>>;

pub trait Judge: Send + Sync {
    /// How the person knows it.
    fn name(&self) -> &str;
    fn warm(&self);
    fn pick(&self, rule: &str, screen: &str, options: &[String]) -> Result<Choice, Trouble>;
    /// match() in Python: everything that belongs together, except what turned out not to.
    fn pairs(&self, rule: &str, screen: &str, options: &[String], apart: &Apart) -> Result<Choice, Trouble>;
    fn find(&self, rule: &str, view: &Map) -> Result<Choice, Trouble>;
    fn answer(&self, question: &str, options: &[String], view: &Map) -> Result<Choice, Trouble>;
}

/// The quick model from the settings, or nothing when there is not one yet.
pub fn judge_of(_settings: &Settings) -> Option<Arc<dyn Judge>> {
    todo!()
}
