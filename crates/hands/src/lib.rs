// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The AI's own mouse and keyboard, beside the person's. Every number of milliseconds in here was measured in real
//! programs, so change none without measuring again.
//!
//! All that talks to Windows is in sys.rs, behind the traits in computer.rs and open.rs. The tests go through everything
//! else with a computer that is made up.

mod awake;
mod computer;
#[cfg(test)]
mod fake;
mod hands;
mod input;
mod messages;
mod open;
#[cfg_attr(not(windows), path = "elsewhere.rs")]
mod sys;
#[cfg(test)]
mod tests;
mod watch;
mod way;

pub use awake::Awake;
pub use hands::{Controls, Hands};
pub use lighttravel_windows::MARKER;
pub use open::{Opened, address, full_name};
pub use watch::HumanWatch;
pub use way::{way_along, way_through};

use lighttravel_windows::Window;

/// Which way an action took.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Message,
    Control,
    Real,
    /// A box was ticked without the click its app may be waiting for.
    Changed,
    /// The person's mouse came in between.
    Crossed,
}

/// Why it was not possible. The text tells the AI.
#[derive(Clone, Debug, PartialEq)]
pub enum No {
    Unreachable(String),
    /// The hands had to wait for the person, so make sure of the place and try again.
    Late(String),
}

impl std::fmt::Display for No {
    fn fmt(&self, to: &mut std::fmt::Formatter) -> std::fmt::Result {
        let (No::Unreachable(text) | No::Late(text)) = self;
        to.write_str(text)
    }
}

impl std::error::Error for No {}

/// A place on the way of a drawing, with the seconds before it.
pub type Step = (i32, i32, f64);
pub type Asks = Box<dyn Fn() -> bool + Send + Sync>;
pub type Tells = Box<dyn Fn() + Send + Sync>;

/// Whether an app is ready for more.
pub fn answers(window: Window, seconds: f64) -> bool {
    sys::this_computer().answers(window, seconds)
}

/// Where text will go on the screen, for the apps that tell Windows.
pub fn caret_of(window: Window) -> Option<(i32, i32)> {
    sys::this_computer().caret_of(window)
}

/// The numbers of Windows for the names of keys. The error is the text for the AI.
pub fn key_codes(keys: &[String]) -> Result<Vec<u16>, String> {
    sys::this_computer().key_codes(keys)
}

/// Brings up every real key and button that is down because of LightTravel. This happens by itself when the hands are dropped
/// and in a panic. Whoever ends the program without that has to call it before.
pub fn let_go() {
    sys::let_go();
}

/// Puts back what a LightTravel that ended without a goodbye has left in a corner.
pub fn rescue() {
    awake::rescue_on(sys::this_computer().desk());
}

pub fn open_app_or_url(query: &str, own_window: bool) -> Opened {
    let query = query.to_owned();
    sys::beside(move |shell| shell.open(&query, own_window))
}

/// The page of something that most people use in their browser, unless it is installed here.
pub fn site(name: &str) -> Option<String> {
    let name = name.to_owned();
    sys::beside(move |shell| shell.site(&name))
}

/// What the browser is called that opens pages by itself.
pub fn browser_name() -> String {
    sys::beside(|shell| shell.browser_name())
}

pub fn open_page(address: &str, own_window: bool) -> bool {
    let address = address.to_owned();
    sys::beside(move |shell| shell.open_page(&address, own_window))
}
