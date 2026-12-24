// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Opens LightTravel: the bar, the host for all AI apps, and the assistant as soon as there is a key for it. What shortcuts
//! start, and what an update starts again.

use std::fs;
use std::net::TcpListener;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::{env, thread};

use lighttravel_bar::talk::{Command, Event, News};
use lighttravel_host::{Desk, Host, More, Overlay};
use lighttravel_settings::{Settings, keys, limit_memory, log, place};

use crate::connect::{Connections, Places, Press};
use crate::update::{Installed, Updates};
use crate::{Bar, door, sys};

const LOG: &str = "lighttravel.log";

/// updated: right after an update, so it does not get in the way of what the person does.
pub fn open(version: &'static str, settings: Settings, updated: bool) -> u8 {
    sys::name_this_app();
    let _ = fs::create_dir_all(&settings.data).and_then(|()| env::set_current_dir(&settings.data));
    let Some(held) = door::hold(door::door(), version) else { return 0 };
    log::begin(&settings.data, LOG);
    limit_memory();
    let file = settings.data.join("logs").join(LOG);
    let done = catch_unwind(AssertUnwindSafe(|| run(version, settings, held, updated)));
    let Err(why) = done.unwrap_or_else(|_| Err("it fell over, as said above".into())) else { return 0 };
    log::note(&format!("LightTravel {version} has stopped: {why}"));
    sys::warn(&format!(
        "LightTravel has stopped. Please open it again.\n\nIf that does not help, the end of this file says why:\n{}",
        file.display()
    ));
    1
}

fn run(version: &'static str, settings: Settings, held: TcpListener, updated: bool) -> Result<(), String> {
    // The bar can be used before everything else is there.
    let overlay = Overlay::open(settings.has_a_key(), updated)?;
    overlay.send(Command::Status { state: "READY".into(), detail: String::new() });
    let events = listen(&overlay);
    let host = Host::open(overlay.clone(), &settings, true)?;
    let more = Extras::new(&host, &overlay, &settings, version, Some(|| Settings::load().has_a_key()));
    host.add(more.clone());
    let mut early: Vec<Event> = events.try_iter().collect();
    for event in &early {
        more.on_event(event); // the host did not listen yet
    }
    // Opening LightTravel again, or its keys, brings the bar that is already there.
    let (bar, links, leaving) = (overlay.clone(), more.links.clone(), overlay.clone());
    let on_wake = move || if bar.is_assistant() { bar.send(Command::Focus) } else { links.open(Press::Open, "") };
    door::mind(held, version, on_wake, move || leaving.close());
    let body = Real { overlay: overlay.clone(), links: more.links.clone(), desk: host.desk() };
    session(&body, settings, version, updated, events, &mut early);
    drop(host);
    overlay.stop();
    Ok(())
}

/// Everything that the bar says, from its very first moment on.
fn listen(overlay: &Overlay) -> Receiver<Event> {
    let (tell, events) = channel();
    let tell = Mutex::new(tell);
    overlay.listen(Box::new(move |event| {
        let _ = tell.lock().unwrap_or_else(PoisonError::into_inner).send(event.clone());
    }));
    events
}

/// What the session does with the rest of LightTravel. The tests have a made-up one.
trait Body {
    fn show(&self, command: Command);
    fn open_apps(&self, note: &str);
    fn settings(&self) -> Settings;
    /// The error is for the person.
    fn save_key(&self, key: &str) -> Result<(), String>;
    /// Until the person closes it.
    fn talk(&self, settings: &Settings, early: Vec<Event>);
    /// Hears every event that comes from now on, while the person talks.
    fn while_talking(&self, events: Receiver<Event>);
}

struct Real {
    overlay: Arc<Overlay>,
    links: Arc<Connections>,
    desk: Arc<Desk>,
}

impl Body for Real {
    fn show(&self, command: Command) {
        self.overlay.send(command);
    }
    fn open_apps(&self, note: &str) {
        self.links.open(Press::Open, note);
    }
    fn settings(&self) -> Settings {
        Settings::load() // which also keeps a new key out of the log
    }
    fn save_key(&self, key: &str) -> Result<(), String> {
        save_key(key)
    }
    fn talk(&self, settings: &Settings, early: Vec<Event>) {
        lighttravel_voice::talk(settings, self.overlay.clone(), self.desk.clone(), early);
    }
    fn while_talking(&self, events: Receiver<Event>) {
        let links = self.links.clone();
        thread::spawn(move || {
            for event in events {
                if let Event::Key { value } = event {
                    // The assistant hears it as well, and uses it from now on. What decides for the reflexes of AI apps is
                    // made only once.
                    let is_google = keys::service_of(&value) == Some(keys::GEMINI);
                    let more =
                        if is_google { " For AI apps it counts once you have opened LightTravel again." } else { "" };
                    let note = save_key(&value).map_or_else(|why| why, |()| format!("Your key is saved.{more}"));
                    links.open(Press::Open, &note);
                }
            }
        });
    }
}

/// Into the Credential Manager of Windows. How a key begins says whose it is.
fn save_key(key: &str) -> Result<(), String> {
    let service = keys::service_of(key).ok_or("That is no key. Copy all of it, and nothing else.")?;
    log::keep_out(key);
    keys::save(service, key).map_err(|why| format!("The key could not be saved: {why}"))
}

fn session(
    body: &dyn Body,
    mut settings: Settings,
    version: &str,
    updated: bool,
    events: Receiver<Event>,
    early: &mut Vec<Event>,
) {
    if updated {
        body.show(Command::News { state: News::Done, version: version.into(), note: String::new() });
    }
    if early.contains(&Event::Close) {
        return;
    }
    if !settings.has_a_key() {
        // Every AI app can use LightTravel without a key. The person can add one anyway.
        if !updated {
            body.open_apps("");
        }
        loop {
            match events.recv() {
                Ok(Event::Key { value }) => match body.save_key(&value) {
                    Ok(()) => break,
                    Err(why) => body.open_apps(&why),
                },
                Ok(Event::Close) | Err(_) => return,
                Ok(Event::UserText { .. }) => {} // that was for an AI app, which has got it from the host
                Ok(event) => early.push(event),
            }
        }
        settings = body.settings();
        body.show(Command::Assistant);
    }
    early.extend(events.try_iter());
    body.while_talking(events);
    body.talk(&settings, std::mem::take(early));
}

/// What the app adds to a host: connecting AI apps, and updating.
struct Extras {
    links: Arc<Connections>,
    updates: Arc<Updates>,
}

impl Extras {
    fn new(
        host: &Host,
        overlay: &Arc<Overlay>,
        settings: &Settings,
        version: &str,
        has_voice: Option<fn() -> bool>,
    ) -> Arc<Extras> {
        let (bar, desk): (Arc<dyn Bar>, _) = (overlay.clone(), host.desk());
        let way = Box::new(Installed(place::home()));
        let idle = Box::new(move || !desk.is_at_work());
        let updates = Updates::new(bar.clone(), way, place::data(), version, place::is_installed(), idle);
        if settings.updates && place::is_installed() {
            updates.watch();
        }
        Arc::new(Extras { links: Connections::new(bar, has_voice), updates })
    }
}

impl More for Extras {
    fn on_event(&self, event: &Event) {
        self.links.on_event(event);
        self.updates.on_event(event);
    }
    fn is_busy(&self) -> bool {
        self.updates.is_busy()
    }
    fn connected(&self) -> Vec<String> {
        connected()
    }
    fn close(&self) {
        self.updates.close();
    }
}

/// The names of the AI apps that start this copy of LightTravel.
pub fn connected() -> Vec<String> {
    let apps = Places::here().apps().into_iter();
    apps.filter(|app| app.is_connected()).map(|app| app.name.to_string()).collect()
}

/// The small host, which runs when an AI needs the desktop and LightTravel is not open. The connector starts it.
pub fn serve(version: &'static str) -> u8 {
    let served = lighttravel_host::serve(|host, overlay, settings| Extras::new(host, overlay, settings, version, None));
    u8::from(served.is_err())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    /// Writes down what is asked of it, and keeps a key only here.
    #[derive(Default)]
    struct Made {
        key: RefCell<String>,
        told: RefCell<Vec<String>>,
    }

    impl Made {
        fn say(&self, text: String) {
            self.told.borrow_mut().push(text);
        }
    }

    impl Body for Made {
        fn show(&self, command: Command) {
            self.say(match command {
                Command::News { state: News::Done, version, .. } => format!("updated to {version}"),
                other => format!("{other:?}"),
            });
        }
        fn open_apps(&self, note: &str) {
            self.say(format!("apps {note}"));
        }
        fn settings(&self) -> Settings {
            Settings { claude_key: self.key.borrow().clone(), ..Settings::default() }
        }
        fn save_key(&self, key: &str) -> Result<(), String> {
            keys::service_of(key).ok_or("no key")?;
            *self.key.borrow_mut() = key.into();
            Ok(())
        }
        fn talk(&self, settings: &Settings, early: Vec<Event>) {
            self.say(format!("talk with {} after {early:?}", settings.claude_key));
        }
        fn while_talking(&self, _: Receiver<Event>) {}
    }

    fn told(updated: bool, early: &[Event], events: &[Event]) -> Vec<String> {
        let made = Made::default();
        let (tell, hears) = channel();
        events.iter().for_each(|event| tell.send(event.clone()).unwrap());
        session(&made, made.settings(), "1.1", updated, hears, &mut early.to_vec());
        made.told.into_inner()
    }

    #[test]
    fn it_waits_and_quits_when_asked() {
        assert_eq!(told(false, &[], &[Event::DriveStop, Event::Close]), ["apps "]);
        assert_eq!(told(false, &[Event::Close], &[]), Vec::<String>::new());
    }

    #[test]
    fn a_key_turns_it_into_someone_to_talk_to() {
        let key = "sk-ant-made-up-for-this-test";
        let events = [
            Event::DriveStop,
            Event::Key { value: "oops".into() },
            Event::Key { value: key.into() },
            Event::DriveResume,
        ];
        let told = told(false, &[Event::ToggleMic], &events);
        let early = "[ToggleMic, DriveStop, DriveResume]";
        assert_eq!(told, ["apps ", "apps no key", "Assistant", &format!("talk with {key} after {early}")]);
    }

    #[test]
    fn after_an_update_it_comes_back_without_getting_in_the_way() {
        assert_eq!(told(true, &[], &[Event::Close]), ["updated to 1.1"]);
    }
}
