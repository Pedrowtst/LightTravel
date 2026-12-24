// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! A small language for the reflexes that an AI writes itself. It reads like Python, which they all know.
//!
//! Every word is carried out in here, and there is no word for a file, the internet, another window or anything
//! inside LightTravel. What does not exist cannot be reached, whatever the text says. A script cannot run away either:
//! it has only so many steps until it has to look at the screen again, and all that it keeps has a limit.
//!
//! The host gives its own words to a script with [`World`], and things that a script can ask for their parts with
//! [`Thing`]. All values of a script belong to one thread, which needs a stack of 2 MB, as Rust gives it to a new one.
#![forbid(unsafe_code)]

mod chance;
mod compare;
mod compile;
mod fault;
mod heap;
mod methods;
mod near;
mod number;
mod parse;
mod run;
mod script;
mod table;
mod text;
mod token;
mod tree;
mod value;
mod walk;
mod words;

pub use fault::Fault;
pub use run::{STEPS, Steps};
pub use script::{End, Run, Script};
pub use table::Map;
pub use text::{briefly, in_words};
pub use value::{Deque, Dict, List, Module, Set, Thing, Value};
pub use words::{Args, numbers_in};

/// What a script can see and do besides the language itself.
pub trait World {
    /// Whether the script has to end now. It is asked every 1,024 steps and after each large piece of work, so this
    /// is the place to look at the clock. An error ends the script, too, and says why.
    fn over(&mut self) -> Result<bool, Fault>;

    /// Carries out one of the host's words, by the number that it got from [`Value::word`]. After a look at the
    /// screen, steps.rest() lets the script begin to count anew.
    fn call(&mut self, word: usize, args: Args, steps: &mut Steps) -> Result<Value, Fault>;
}
