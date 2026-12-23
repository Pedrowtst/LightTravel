// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Opens Lightsuit: the bar, the host for all AI apps, and the assistant as soon as there is a key for it. What shortcuts
//! start, and what an update starts again.

use std::fs::{self, OpenOptions};
use std::net::TcpListener;
use std::panic::{self, AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::{env, io, thread};

use lightsuit_bar::talk::{Command, Event, News};
use lightsuit_host::{Desk, Host, More, Overlay};
use lightsuit_settings::{Settings, limit_memory, log, place};

use crate::connect::{Connections, Places, Press};
use crate::update::{Installed, Updates};
use crate::{Bar, door, sys};

const EXAMPLE: &str = include_str!("../../../.env.example");
const LOG: &str = "lightsuit-gui.log";

/// updated: right after an update, so it does not get in the way of what the person does.
pub fn open(version: &'static str, settings: Settings, updated: bool) -> u8 {
    sys::name_this_app();
    let logs = settings.data.join("logs");
    let _ = fs::create_dir_all(&logs).and_then(|()| env::set_current_dir(&settings.data));
    let Some(held) = door::hold(door::door(), version) else { return 0 };
    log::begin(&settings.data, LOG);
    panic::set_hook(Box::new(|why| log::note(&without_the_key(&why.to_string()))));
    if let Ok(file) = OpenOptions::new().append(true).create(true).open(logs.join(LOG)) {
        sys::speak_into(file); // the assistant tells there what it does
    }
    limit_memory();
    let done = catch_unwind(AssertUnwindSafe(|| run(version, settings, held, updated)));
    let Err(why) = done.unwrap_or_else(|_| Err("it fell over, as said above".into())) else { return 0 };
    log::note(&without_the_key(&format!("Lightsuit {version} has stopped: {why}")));
    sys::warn(&format!(
        "Lightsuit has stopped. Please open it again.\n\nIf that does not help, the end of this file says why:\n{}",
        logs.join(LOG).display()
    ));
    1
}

/// Keys that the person has given us must not get into a file that may be sent to somebody.
fn without_the_key(text: &str) -> String {
    let settings = Settings::load();
    let keys = [settings.gemini_key, settings.quick_key].into_iter().filter(|key| !key.is_empty());
    keys.fold(text.to_string(), |text, key| text.replace(&key, "(the key)"))
}

fn run(version: &'static str, settings: Settings, held: TcpListener, updated: bool) -> Result<(), String> {
    // The bar can be used before everything else is there.
    let overlay = Overlay::open(!settings.gemini_key.is_empty(), updated)?;
    overlay.send(Command::Status { state: "READY".into(), detail: String::new() });
    let events = listen(&overlay);
    let host = Host::open(overlay.clone(), &settings, true)?;
    let more = Extras::new(&host, &overlay, &settings, version, Some(|| !Settings::load().gemini_key.is_empty()));
    host.add(more.clone());
    let mut early: Vec<Event> = events.try_iter().collect();
    for event in &early {
        more.on_event(event); // the host did not listen yet
    }
    // Opening Lightsuit again, or its keys, brings the bar that is already there.
    let (bar, links, leaving) = (overlay.clone(), more.links.clone(), overlay.clone());
    let on_wake = move || if bar.is_assistant() { bar.send(Command::Focus) } else { links.open(Press::Open, "") };
    door::mind(held, version, on_wake, move || leaving.close());
    let body = Real { overlay: overlay.clone(), links: more.links.clone(), desk: host.desk() };
    let done = session(&body, settings, version, updated, events, &mut early);
    drop(host);
    overlay.stop();
    done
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

/// What the session does with the rest of Lightsuit. The tests have a made-up one.
trait Body {
    fn show(&self, command: Command);
    fn open_apps(&self, note: &str);
    fn settings(&self) -> Settings;
    /// Until the person closes it.
    fn talk(&self, settings: &Settings, early: Vec<Event>) -> Result<(), String>;
    /// Does this for each event that comes from now on, while the person talks.
    fn while_talking(&self, events: Receiver<Event>, folder: &Path);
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
        Settings::load()
    }
    fn talk(&self, settings: &Settings, early: Vec<Event>) -> Result<(), String> {
        lightsuit_voice::talk(settings, self.overlay.clone(), self.desk.clone(), early)
    }
    fn while_talking(&self, events: Receiver<Event>, folder: &Path) {
        let (links, folder) = (self.links.clone(), folder.to_path_buf());
        thread::spawn(move || {
            for event in events {
                if let Event::Key { value } = event {
                    let note = "Saved. Quit Lightsuit and open it again to use the new key.";
                    let note = save_key(&folder, &value).map_or_else(|why| why, |()| note.into());
                    links.open(Press::Open, &note);
                }
            }
        });
    }
}

fn session(
    body: &dyn Body,
    mut settings: Settings,
    version: &str,
    updated: bool,
    events: Receiver<Event>,
    early: &mut Vec<Event>,
) -> Result<(), String> {
    if updated {
        body.show(Command::News { state: News::Done, version: version.into(), note: String::new() });
    }
    if early.contains(&Event::Close) {
        return Ok(());
    }
    if settings.gemini_key.is_empty() {
        // Every AI app can use Lightsuit without a key. The person can add one anyway.
        if !updated {
            body.open_apps("");
        }
        loop {
            match events.recv() {
                Ok(Event::Key { value }) => {
                    save_key(&settings.data, &value)?;
                    break;
                }
                Ok(Event::Close) | Err(_) => return Ok(()),
                Ok(event) => early.push(event),
            }
        }
        settings = body.settings();
        body.show(Command::Assistant);
    }
    early.extend(events.try_iter());
    body.while_talking(events, &settings.data);
    body.talk(&settings, std::mem::take(early))
}

/// Into the file with the settings, which it makes when there is none yet.
fn save_key(folder: &Path, key: &str) -> Result<(), String> {
    let file = folder.join(".env");
    let text = match fs::read_to_string(&file) {
        Err(why) if why.kind() == io::ErrorKind::NotFound => EXAMPLE.into(),
        other => other.map_err(|why| format!("The key could not be saved: {why}"))?,
    };
    let (name, mut lines) = ("GEMINI_API_KEY=", text.lines().map(str::to_string).collect::<Vec<_>>());
    if lines.iter().all(|line| !line.starts_with(name)) {
        lines.push(name.into());
    }
    lines.iter_mut().filter(|line| line.starts_with(name)).for_each(|line| *line = format!("{name}{key}"));
    fs::write(file, lines.join("\r\n") + "\r\n").map_err(|why| format!("The key could not be saved: {why}"))?;
    sys::remember("GEMINI_API_KEY", key); // it counts more than the file
    Ok(())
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

/// The names of the AI apps that start this copy of Lightsuit.
pub fn connected() -> Vec<String> {
    let apps = Places::here().apps().into_iter();
    apps.filter(|app| app.is_connected()).map(|app| app.name.to_string()).collect()
}

/// The small host, which runs when an AI needs the desktop and Lightsuit is not open. The connector starts it.
pub fn serve(version: &'static str) -> u8 {
    let served = lightsuit_host::serve(|host, overlay, settings| Extras::new(host, overlay, settings, version, None));
    u8::from(served.is_err())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::tests::Folder;

    /// Writes down what is asked of it, and takes the settings from a folder.
    struct Made {
        folder: Folder,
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
            let text = fs::read_to_string(self.folder.join(".env")).unwrap_or_default();
            Settings { data: self.folder.to_path_buf(), ..Settings::read(&text, |_| None) }
        }
        fn talk(&self, settings: &Settings, early: Vec<Event>) -> Result<(), String> {
            self.say(format!("talk with {} after {early:?}", settings.gemini_key));
            Ok(())
        }
        fn while_talking(&self, _: Receiver<Event>, _: &Path) {}
    }

    fn told(updated: bool, early: &[Event], events: &[Event]) -> (Vec<String>, Folder) {
        let made = Made { folder: Folder::new(), told: RefCell::default() };
        let (tell, hears) = channel();
        events.iter().for_each(|event| tell.send(event.clone()).unwrap());
        session(&made, made.settings(), "1.1", updated, hears, &mut early.to_vec()).unwrap();
        (made.told.into_inner(), made.folder)
    }

    const KEY: &str = "made-up-for-this-test";

    #[test]
    fn it_waits_and_quits_when_asked() {
        assert_eq!(told(false, &[], &[Event::DriveStop, Event::Close]).0, ["apps "]);
        assert_eq!(told(false, &[Event::Close], &[]).0, Vec::<String>::new());
    }

    #[test]
    fn a_key_turns_it_into_someone_to_talk_to() {
        let events = [Event::DriveStop, Event::Key { value: KEY.into() }, Event::DriveResume];
        let (told, folder) = told(false, &[Event::ToggleMic], &events);
        let early = "[ToggleMic, DriveStop, DriveResume]";
        assert_eq!(told, ["apps ", "Assistant", &format!("talk with {KEY} after {early}")]);
        let text = fs::read_to_string(folder.join(".env")).unwrap();
        assert_eq!(
            text,
            EXAMPLE.replace("GEMINI_API_KEY=\n", &format!("GEMINI_API_KEY={KEY}\n")).replace('\n', "\r\n")
        );
    }

    #[test]
    fn after_an_update_it_comes_back_without_getting_in_the_way() {
        assert_eq!(told(true, &[], &[Event::Close]).0, ["updated to 1.1"]);
    }

    #[test]
    fn a_new_key_takes_the_place_of_the_old_one_and_of_nothing_else() {
        let folder = Folder::new();
        for (before, after) in [
            ("A=1\nGEMINI_API_KEY=old # mine\nB=2", "A=1\r\nGEMINI_API_KEY=new\r\nB=2\r\n"),
            ("A=1", "A=1\r\nGEMINI_API_KEY=new\r\n"),
            (
                "# GEMINI_API_KEY=x\r\nMY_GEMINI_API_KEY=y\r\n",
                "# GEMINI_API_KEY=x\r\nMY_GEMINI_API_KEY=y\r\nGEMINI_API_KEY=new\r\n",
            ),
            ("", "GEMINI_API_KEY=new\r\n"),
        ] {
            let file = folder.put(".env", before);
            save_key(&folder, "new").unwrap();
            assert_eq!(fs::read_to_string(file).unwrap(), after);
        }
    }

    #[test]
    fn a_log_never_holds_the_key() {
        sys::remember("LIGHTSUIT_QUICK_KEY", "another-made-up-one");
        let said = without_the_key("no answer for another-made-up-one, and again another-made-up-one");
        assert_eq!(said, "no answer for (the key), and again (the key)");
    }
}
