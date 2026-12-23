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
mod real;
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

use agent::{Agent, News};

/// Until the person closes it. early: what the person did while Lightsuit was still starting.
///
/// What it has to say about itself goes to the standard error output, which the app leads into its log.
pub fn talk(settings: &Settings, overlay: Arc<Overlay>, desk: Arc<Desk>, early: Vec<Event>) -> Result<(), String> {
    if settings.gemini_key.is_empty() {
        let page = "https://aistudio.google.com/apikey";
        return Err(format!(
            "GEMINI_API_KEY is missing. Get a free Google AI Studio key at {page} and put it in .env."
        ));
    }
    let around = real::around(settings, overlay.clone(), desk.clone());
    let agent = Agent::new(around, settings, live::GOOGLE, grounder::GOOGLE, Box::new(device::open));
    let (door, back_door) = (agent.door(), agent.door());
    overlay.listen(Box::new(move |event| drop(door.send(News::Bar(event.clone())))));
    desk.on_escape(Box::new(move || drop(back_door.send(News::Escaped))));
    agent.run(early);
    Ok(())
}
