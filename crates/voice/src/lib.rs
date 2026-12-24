// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! LightTravel's own assistant, which the person talks or writes to. It uses the same desk as every AI app, and the same tools.

mod agent;
mod around;
mod device;
mod errands;
mod line;
mod live;
mod real;
#[cfg(test)]
#[path = "../../web/tests/server/mod.rs"]
mod server;
mod sound;
mod speech;
#[cfg(test)]
mod tests;
/// What AI apps read of LightTravel as well. It lies with the program that they start.
#[path = "../../connector/src/texts.rs"]
#[allow(dead_code)]
mod texts;
mod turn;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lighttravel_bar::talk::Event;
use lighttravel_host::{Desk, Overlay};
use lighttravel_settings::Settings;

use agent::{Agent, News};

/// Until the person closes it. early: what the person did while LightTravel was still starting.
pub fn talk(settings: &Settings, overlay: Arc<Overlay>, desk: Arc<Desk>, early: Vec<Event>) {
    let around = real::around(settings, overlay.clone(), desk.clone());
    let agent = Agent::new(around, settings, real::outside());
    let (door, back_door) = (Mutex::new(agent.door()), Mutex::new(agent.door()));
    overlay.listen(Box::new(move |event| drop(lock(&door).send(News::Bar(event.clone())))));
    desk.on_escape(Box::new(move || drop(lock(&back_door).send(News::Escaped))));
    agent.run(early);
}

/// Also after a panic of somebody else.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
