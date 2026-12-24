// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! LightTravel as one program: the bar, the host, the assistant, the installer and the command line. It is a library, so
//! that its tests can make other versions of it.

mod cli;
mod connect;
mod credit;
mod demo;
mod door;
#[path = "../../connector/src/json.rs"]
#[allow(dead_code)] // the connector needs more of it
#[rustfmt::skip] // it belongs to the connector
mod json;
mod open;
mod pairs;
mod sys;
mod table;
#[cfg(test)]
mod tests;
mod toml;
mod update;
mod zip;

use std::fmt;

use lighttravel_bar::talk::Command;
use lighttravel_host::Overlay;

pub use cli::main;

/// For the tests that make small releases.
pub fn fingerprint(data: &[u8]) -> String {
    sys::fingerprint(data).unwrap_or_default()
}

/// Why nothing has changed, in words for the person.
#[derive(Clone, Debug, PartialEq)]
struct Trouble(String);

impl Trouble {
    fn new(text: &str) -> Trouble {
        Trouble(text.into())
    }
}

impl fmt::Display for Trouble {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(&self.0)
    }
}

/// Says a line, wherever it is that the person reads.
type Tell<'a> = &'a dyn Fn(&str);

/// Where the person sees what happens. In the tests, it only writes down what it was told.
trait Bar: Send + Sync {
    fn send(&self, command: Command);
}

impl Bar for Overlay {
    fn send(&self, command: Command) {
        Overlay::send(self, command);
    }
}
