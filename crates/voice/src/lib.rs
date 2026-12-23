// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The assistant that the person talks to: Gemini Live hears, sees the screen, and works on it. From live_agent.py,
//! tools.py, dialogue.py, media.py, grounder.py and objects.py.

mod agent;
mod around;
#[cfg(test)]
mod as_in_python;
mod asked;
mod device;
mod dialogue;
mod grounder;
mod leash;
mod line;
mod live;
mod marks;
mod objects;
mod offers;
mod screen;
#[cfg(test)]
#[path = "../../web/tests/server/mod.rs"]
mod server;
mod sound;
#[cfg(test)]
mod stand_ins;
#[cfg(test)]
mod stories;
#[cfg(test)]
mod test_desktop;
mod tools;
mod words;

use std::sync::Arc;

use lightsuit_bar::talk::Event;
use lightsuit_host::{Desk, Overlay};
use lightsuit_settings::Settings;

/// Until the person closes it. early: what the person did while Lightsuit was still starting.
pub fn talk(_settings: &Settings, _overlay: Arc<Overlay>, _desk: Arc<Desk>, _early: Vec<Event>) -> Result<(), String> {
    todo!()
}
