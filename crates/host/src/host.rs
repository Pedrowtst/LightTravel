// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The one process that owns the desktop, the bar and the rules, for every AI app.
//!
//! Apps never touch the desktop themselves. Each starts a small connector that talks to this host over a named pipe. Both
//! ends prove that they know a key that only this user can read.
//!
//! The host lives in the Lightsuit app. When an AI needs the desktop and the app is not open, a small host starts on its
//! own, and leaves again when it is idle or when the app opens.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, OnceLock, Weak};
use std::thread;
use std::time::{Duration, Instant};

use lightsuit_bar::talk::Event;
use lightsuit_eyes as eyes;
use lightsuit_hands::{self as hands, Awake, Hands, HumanWatch};
use lightsuit_settings::{PAGE, Settings, feedback_page, limit_memory, log};
use serde_json::{Value, json};
use windows::Win32::Foundation::ERROR_ACCESS_DENIED;

use crate::asked::{first, text};
use crate::desk::{LIMITS, Session, Ticket};
use crate::parts::{Computer, Parts};
use crate::sys::{Door, Pipe, count_in_pixels, is};
use crate::{Audit, Desk, Halt, Overlay, line, locked};

const IDLE: Duration = Duration::from_secs(180); // after the last app is gone
const LARGEST: usize = 4_000_000; // bytes of a message
const AGAIN: Duration = Duration::from_millis(300); // between two looks whether the small host has left
const ANOTHER: &str = "Another Lightsuit host is already running.";

/// What the app adds to a host: connecting AI apps, and updating. The host knows nothing about either.
pub trait More: Send + Sync {
    /// What the person pressed. It must not keep the bar waiting.
    fn on_event(&self, event: &Event);
    /// With something the person waits for, such as half an update.
    fn is_busy(&self) -> bool;
    /// The names of the AI apps that start this copy of Lightsuit, for a report.
    fn connected(&self) -> Vec<String>;
    /// Lightsuit ends.
    fn close(&self) {}
}

/// What the threads of the host share.
struct Inside {
    desk: Arc<Desk>,
    settings: Settings,
    name: String,
    key: Vec<u8>,
    stay: bool,
    idle: Duration,
    more: Mutex<Option<Arc<dyn More>>>,
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    done: bool,
    leaving: bool,
    apps: usize,
    /// Since when there is no app.
    idle: Option<Instant>,
    door: Option<Arc<Door>>,
    pipes: Vec<Weak<Pipe>>,
}

/// An app that is connected. However its thread ends, its AI stops then, and nobody waits for that app any more.
struct Guest(Arc<Inside>, Session);

impl Drop for Guest {
    fn drop(&mut self) {
        self.0.desk.leave(&self.1);
        self.0.count(-1);
    }
}

/// Everything that AI apps need, behind a bar that is on the screen already. desktop() in Python.
pub struct Host(Arc<Inside>);

impl Host {
    /// stay: this is the app, which takes over from a small host and never leaves by itself.
    pub fn open(overlay: Arc<Overlay>, settings: &Settings, stay: bool) -> Result<Host, String> {
        count_in_pixels();
        let key = line::host_key(&settings.data).map_err(|no| format!("The key could not be read: {no}"))?;
        // What the hands and the person's own hands tell the desk, which needs both of them first.
        let desk: Arc<OnceLock<Weak<Desk>>> = Arc::default();
        let tell = |what: fn(&Desk)| {
            let desk = desk.clone();
            move || _ = desk.get().and_then(Weak::upgrade).map(|desk| what(&desk))
        };
        let (watch, reader) = (HumanWatch::new(Box::new(tell(Desk::escaped))), Arc::new(eyes::Reader::new()));
        let stop = Arc::<std::sync::atomic::AtomicBool>::default();
        let (flag, bar) = (stop.clone(), overlay.clone());
        let stopped = move || flag.load(std::sync::atomic::Ordering::SeqCst) || !bar.is_there();
        let computer = Arc::new(Computer {
            hands: Hands::new(watch.clone(), reader.clone(), Box::new(stopped)),
            watch,
            awake: Awake::new(Box::new(tell(Desk::refresh))),
            reader,
            screen: Arc::new(eyes::Screen::new()),
        });
        thread::spawn(eyes::prepare);
        let parts = Parts {
            bar: overlay.clone(),
            windows: computer.clone(),
            eyes: computer.clone(),
            body: computer.clone(),
            reflexes: computer.clone(),
            judge: lightsuit_judge::judge_of(settings),
        };
        let made = Desk::new(parts, stop, Arc::new(Audit::open(settings)), Some(computer), LIMITS);
        let _ = desk.set(Arc::downgrade(&made));
        let host = Host::with(made, settings, line::name(), key, stay, IDLE);
        host.begin()?;
        let inside = host.0.clone();
        overlay.listen(Box::new(move |event| inside.on_event(event)));
        Ok(host)
    }

    pub(crate) fn with(
        desk: Arc<Desk>,
        settings: &Settings,
        name: String,
        key: Vec<u8>,
        stay: bool,
        idle: Duration,
    ) -> Host {
        Host(Arc::new(Inside {
            desk,
            settings: settings.clone(),
            name,
            key,
            stay,
            idle,
            more: Mutex::default(),
            state: Mutex::default(),
            changed: Condvar::new(),
        }))
    }

    /// Starts to serve: the app as soon as the small host has finished and left, and that one at once or not at all.
    pub(crate) fn begin(&self) -> Result<(), String> {
        let inside = self.0.clone();
        if !inside.stay {
            return inside
                .serve()
                .map_err(|no| if is(&no, ERROR_ACCESS_DENIED) { ANOTHER.into() } else { no.message() });
        }
        thread::spawn(move || {
            while !locked(&inside.state).done {
                match inside.clone().serve() {
                    Ok(()) => return,
                    Err(no) if is(&no, ERROR_ACCESS_DENIED) => line::ask_to_leave(&inside.name, &inside.key),
                    Err(no) => log::note(&format!("AI apps cannot reach Lightsuit yet: {no}")),
                }
                thread::sleep(AGAIN);
            }
        });
        Ok(())
    }

    pub fn desk(&self) -> Arc<Desk> {
        self.0.desk.clone()
    }

    #[cfg(test)]
    pub fn hear(&self, event: &Event) {
        self.0.on_event(event);
    }

    /// What else the bar and the tray offer.
    pub fn add(&self, more: Arc<dyn More>) {
        *locked(&self.0.more) = Some(more);
    }

    /// Until the person closes it, or a small host has nothing to do any more.
    pub fn wait(&self) {
        let inside = &self.0;
        let mut state = locked(&inside.state);
        while !state.done {
            let left = state.idle.map(|since| (since + inside.idle).saturating_duration_since(Instant::now()));
            state = match left {
                Some(Duration::ZERO) => {
                    drop(state);
                    let busy = locked(&inside.more).as_ref().is_some_and(|more| more.is_busy());
                    let mut state = locked(&inside.state);
                    match busy {
                        true => state.idle = state.idle.map(|_| Instant::now()),
                        false => state.done |= state.apps == 0,
                    }
                    state
                }
                Some(left) => inside.changed.wait_timeout(state, left).unwrap_or_else(|broken| broken.into_inner()).0,
                None => inside.changed.wait(state).unwrap_or_else(|broken| broken.into_inner()),
            };
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let inside = &self.0;
        inside.end();
        if let Some(more) = &*locked(&inside.more) {
            more.close();
        }
        inside.desk.close();
        let (door, pipes) = {
            let mut state = locked(&inside.state);
            (state.door.take(), std::mem::take(&mut state.pipes))
        };
        door.iter().for_each(|door| door.close());
        pipes.iter().filter_map(Weak::upgrade).for_each(|pipe| pipe.close());
        inside.desk.parts.body.stop_watching();
        inside.desk.audit.end(&inside.desk.record, "completed");
        hands::let_go(); // whatever does not hear that this is the end, no key stays down after it
    }
}

impl Inside {
    fn end(&self) {
        locked(&self.state).done = true;
        self.changed.notify_all();
    }

    fn on_event(self: &Arc<Self>, event: &Event) {
        match event {
            Event::UpdatePage => self.open_page(|_| format!("{PAGE}/releases/latest")),
            Event::KeyPage => self.open_page(|_| "https://aistudio.google.com/apikey".into()),
            Event::FeedbackPage => self.open_page(|inside| {
                let more = locked(&inside.more).clone();
                feedback_page(&inside.settings, &more.map_or(vec![], |more| more.connected()))
            }),
            Event::Close => {
                // Without the bar nobody can see or stop what happens, so nothing may happen.
                self.desk.close();
                self.end();
            }
            event => {
                self.desk.on_event(event);
                let more = locked(&self.more).clone();
                if let Some(more) = more {
                    more.on_event(event);
                }
            }
        }
    }

    /// That takes a moment, and the next thing that the person presses may be Stop.
    fn open_page(self: &Arc<Self>, address: fn(&Inside) -> String) {
        let inside = self.clone();
        thread::spawn(move || inside.desk.parts.body.open_page(&address(&inside)));
    }

    /// Opens the door for apps. Access is denied when another host already has it open.
    fn serve(self: Arc<Self>) -> windows::core::Result<()> {
        let door = Arc::new(Door::open(&self.name)?);
        self.desk.parts.body.rescue(); // nobody else moves windows now
        {
            let mut state = locked(&self.state);
            state.door = Some(door.clone());
            state.idle = (!self.stay).then(Instant::now);
            if state.done {
                return Ok(()); // it has ended while it was still waiting for this
            }
        }
        self.changed.notify_all();
        thread::Builder::new().name("lightsuit-host".into()).spawn(move || {
            while !door.is_closed() {
                match door.accept() {
                    Ok(pipe) => {
                        let inside = self.clone();
                        thread::spawn(move || inside.talk(pipe));
                    }
                    Err(_) if door.is_closed() => return,
                    Err(no) => {
                        log::note(&format!("Refused a connection: {no}"));
                        thread::sleep(Duration::from_millis(50));
                    }
                }
            }
        })?;
        Ok(())
    }

    /// With one app, for as long as it stays.
    fn talk(self: Arc<Self>, pipe: Arc<Pipe>) {
        // A stranger who says nothing keeps only this thread waiting.
        let known = line::ask(&pipe, &self.key).and_then(|known| Ok(known && line::answer(&pipe, &self.key)?));
        match known {
            Ok(true) => {}
            Ok(false) => return log::note("Refused a connection: it does not know the key."),
            Err(no) => return log::note(&format!("Refused a connection: {no}")),
        }
        let Some(hello) = read(&pipe) else { return };
        if !text(&hello, "leave").is_empty() {
            return self.leave();
        }
        let who = Some(text(&hello, "who")).filter(|who| !who.is_empty()).unwrap_or("An AI app".into());
        let session = Session::new(&first(&who, 40), self.desk.parts.windows.family_of(pipe.program()));
        if !self.arrive(&pipe) {
            return;
        }
        let _guest = Guest(self.clone(), session.clone());
        let calls: Arc<Mutex<HashMap<String, Arc<Ticket>>>> = Arc::default();
        while let Some(message) = read(&pipe) {
            if let Some(key) = message.get("cancel") {
                let ticket = locked(&calls).remove(&key.to_string());
                if let Some(ticket) = ticket {
                    self.desk.cancel(&session, &ticket);
                }
                continue;
            }
            let Some(key) = message.get("id").cloned() else { break };
            let ticket = Arc::new(Ticket::default());
            locked(&calls).insert(key.to_string(), ticket.clone());
            let (inside, session, pipe, calls) = (self.clone(), session.clone(), pipe.clone(), calls.clone());
            let work = move || {
                let reply = inside.run(&session, &message, &ticket);
                locked(&calls).remove(&key.to_string());
                if !ticket.is_cancelled() {
                    let _ = pipe.send(&reply_to(key, reply));
                }
            };
            // An AI can write a program that calls itself again and again, so there is more room than usual.
            if thread::Builder::new().name("lightsuit-call".into()).stack_size(4 << 20).spawn(work).is_err() {
                break;
            }
        }
        // The app has gone, so nobody wants to know any more what became of its calls.
        let left: Vec<_> = locked(&calls).drain().collect();
        left.iter().for_each(|(_, ticket)| self.desk.cancel(&session, ticket));
    }

    fn run(&self, session: &Session, message: &Value, ticket: &Ticket) -> Result<Vec<Value>, Halt> {
        let none = json!({});
        let args = message.get("args").filter(|args| lightsuit_policy::is_something(args)).unwrap_or(&none);
        let tool = message.get("tool").map_or("None".into(), lightsuit_policy::said);
        self.desk.call_with(session, &tool, args, ticket)
    }

    /// False when Lightsuit is about to end.
    fn arrive(&self, pipe: &Arc<Pipe>) -> bool {
        let mut state = locked(&self.state);
        if state.done {
            return false;
        }
        state.pipes.retain(|pipe| pipe.strong_count() > 0);
        state.pipes.push(Arc::downgrade(pipe));
        drop(state);
        self.count(1);
        true
    }

    fn count(&self, change: isize) {
        let mut state = locked(&self.state);
        state.apps = state.apps.saturating_add_signed(change);
        state.idle = (state.apps == 0 && !self.stay).then(Instant::now);
        self.changed.notify_all();
    }

    /// The app has opened and wants to be the host. A small one goes as soon as the work in progress is done.
    fn leave(self: Arc<Self>) {
        if self.stay || std::mem::replace(&mut locked(&self.state).leaving, true) {
            return;
        }
        thread::spawn(move || {
            while !locked(&self.state).done {
                if let Ok(turn) = self.desk.turn("Lightsuit") {
                    self.end();
                    std::mem::forget(turn); // nothing else begins here any more
                }
            }
        });
    }
}

/// The next message, or nothing when the app has gone or says something that makes no sense.
fn read(pipe: &Pipe) -> Option<Value> {
    let message = pipe.receive(LARGEST).ok()?;
    serde_json::from_slice(&line::with_whole_letters(&message)).ok().filter(Value::is_object)
}

fn reply_to(key: Value, reply: Result<Vec<Value>, Halt>) -> Vec<u8> {
    let (content, is_error) = match reply {
        Ok(content) => (content, false),
        Err(Halt(text)) => (vec![crate::seeing::say(text)], true),
    };
    json!({"id": key, "content": content, "isError": is_error}).to_string().into_bytes()
}

/// What runs when an AI needs the desktop and the app is not open. serve() in Python.
///
/// add: what the app brings to it, such as updates.
pub fn serve(add: impl FnOnce(&Host, &Arc<Overlay>, &Settings) -> Arc<dyn More>) -> Result<(), String> {
    let settings = Settings::load();
    log::begin(&settings.data, "host.log");
    limit_memory();
    let served = Overlay::open(false, false).and_then(|overlay| {
        let host = Host::open(overlay.clone(), &settings, false)?;
        host.add(add(&host, &overlay, &settings));
        host.wait();
        drop(host);
        overlay.stop();
        Ok(())
    });
    served.or_else(|why| match why == ANOTHER {
        true => {
            log::note(&why); // whoever started this one finds the other
            Ok(())
        }
        false => {
            log::note(&format!("The host stopped: {why}"));
            Err(why)
        }
    })
}
