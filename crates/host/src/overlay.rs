// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The bar, from the side of the rest of Lightsuit. ScreenOverlay in Python. It runs on a thread of this process.
//!
//! Without it nobody can see or stop what an AI does. So whenever it goes away, for whatever reason, nothing more may
//! happen, and Lightsuit ends.

use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, Once, OnceLock, Weak};
use std::time::Duration;
use std::{panic, process, thread};

use lightsuit_bar::Options;
use lightsuit_bar::talk::{Command, Event, Kind};
use lightsuit_settings::log;

use crate::locked;

const HANGS: Duration = Duration::from_secs(90); // after this long, a bar that is still not there never comes
const GOODBYE: Duration = Duration::from_secs(10); // for everything else to end by itself, once the bar has gone
const LAST: Duration = Duration::from_millis(2500); // for the bar to end when it is told to

pub type Hears = Box<dyn Fn(&Event) + Send + Sync>;
type Ear = Arc<dyn Fn(&Event) + Send + Sync>;
/// lightsuit_bar::run(), or what stands in for it in a test.
type Runs = fn(Options, Receiver<Command>, Sender<Event>) -> Result<(), String>;

pub struct Overlay {
    commands: Mutex<Sender<Command>>,
    /// Where the light is.
    cursor: Mutex<Option<(f64, f64)>>,
    assistant: AtomicBool,
    line: Arc<Line>,
    ended: Mutex<Receiver<()>>,
}

/// What the threads of the bar share with the rest.
#[derive(Default)]
struct Line {
    /// It was there once, so that somebody may rely on it.
    opened: AtomicBool,
    gone: AtomicBool,
    /// It has been told to end.
    stopping: AtomicBool,
    stops: Mutex<Vec<Arc<AtomicBool>>>,
    ears: Mutex<Ears>,
    /// What makes sure that Lightsuit ends without a bar. A test must not end that way.
    end: OnceLock<fn()>,
}

/// Whatever still runs a while after the bar has gone does not know that nobody sees it.
fn end_soon() {
    thread::spawn(|| {
        thread::sleep(GOODBYE);
        lightsuit_hands::let_go(); // no key stays down after it
        process::exit(1);
    });
}

#[derive(Default)]
struct Ears {
    hear: Vec<Ear>,
    /// What the person did before anybody listened. Nobody shall have to press Quit twice.
    early: Vec<Event>,
}

/// The threads that the bar starts for itself, as far as they have a name.
const ITS_THREADS: &[&str] = &["lightsuit-commands", "lightsuit-desktop", "lightsuit-tray"];
static LINES: Mutex<Vec<Weak<Line>>> = Mutex::new(vec![]);

/// A panic ends only its thread. In the bar that may be the one that makes the pictures, and then nobody would see any
/// more what an AI does. So a panic anywhere in there ends all of it.
fn mind_panics() {
    let before = panic::take_hook();
    panic::set_hook(Box::new(move |why| {
        before(why);
        let named = thread::current().name().is_some_and(|name| ITS_THREADS.contains(&name));
        if named || why.location().is_some_and(|at| is_of_the_bar(at.file())) {
            locked(&LINES).iter().filter_map(Weak::upgrade).for_each(|line| line.lost_meanwhile());
        }
    }));
}

fn is_of_the_bar(file: &str) -> bool {
    file.replace('\\', "/").contains("crates/bar/")
}

/// On each thread without which there is no bar. However such a thread ends, even by a panic, this notices.
struct Watched(Arc<Line>);

impl Drop for Watched {
    fn drop(&mut self) {
        self.0.lost();
    }
}

impl Line {
    /// First of all the hands stop, before anybody hears of it.
    fn halt(&self) {
        self.gone.store(true, SeqCst);
        locked(&self.stops).iter().for_each(|flag| flag.store(true, SeqCst));
    }

    /// The same as lost(), for a thread that may hold something which others need for their end.
    fn lost_meanwhile(self: &Arc<Self>) {
        self.halt();
        let line = self.clone();
        thread::spawn(move || line.lost());
    }

    fn lost(self: &Arc<Self>) {
        self.halt();
        if !self.opened.load(SeqCst) || self.stopping.swap(true, SeqCst) {
            return;
        }
        log::note("The bar has gone, so Lightsuit ends.");
        self.end.get().copied().unwrap_or(end_soon)();
        self.say(&Event::Close);
    }

    fn say(&self, event: &Event) {
        let hear = {
            let mut ears = locked(&self.ears);
            if ears.hear.is_empty() {
                ears.early.push(event.clone());
            }
            ears.hear.clone()
        };
        hear.iter().for_each(|hears| hears(event));
    }
}

fn run_the_bar(options: Options, commands: Receiver<Command>, events: Sender<Event>) -> Result<(), String> {
    let say = move |event| _ = events.send(event);
    lightsuit_bar::run(options, commands.into_iter(), say).map_err(|why| why.to_string())
}

impl Overlay {
    /// Waits until the bar is there, however long this computer takes. It is started once more if it ends before that.
    ///
    /// calm: start without taking the keyboard from what the person does.
    /// Whoever keeps a log has to begin with it before.
    pub fn open(assistant: bool, calm: bool) -> Result<Arc<Overlay>, String> {
        static ONCE: Once = Once::new();
        ONCE.call_once(mind_panics);
        Overlay::open_with(Options { guest: !assistant, calm, ..Options::default() }, run_the_bar)
    }

    pub(crate) fn open_with(options: Options, run: Runs) -> Result<Arc<Overlay>, String> {
        let first = Overlay::launch(options, run);
        match first {
            Err((why, true)) => {
                log::note(&format!("The bar {why}, so it is started once more."));
                Overlay::launch(options, run)
            }
            other => other,
        }
        .map_err(|(why, _)| format!("The bar {why}."))
    }

    /// The error says why, and whether it is worth another try.
    fn launch(options: Options, run: Runs) -> Result<Arc<Overlay>, (String, bool)> {
        let (commands, orders) = channel();
        let (events, said) = channel::<Event>();
        let (end, ended) = channel();
        let line = Arc::new(Line::default());
        locked(&LINES).push(Arc::downgrade(&line));
        let its = Watched(line.clone());
        let bar = move || {
            let _end = end; // goes last, so whoever waits for the end finds the bar gone
            let _its = its;
            if let Err(why) = run(options, orders, events) {
                log::note(&format!("The bar has ended: {why}"));
            }
        };
        let started = thread::Builder::new().name("lightsuit-bar".into()).stack_size(4 << 20).spawn(bar);
        started.map_err(|why| (format!("did not start: {why}"), false))?;
        let early = loop {
            match said.recv_timeout(HANGS) {
                Ok(Event::Ready { .. }) => break Ok(()),
                Ok(event) => line.say(&event),
                Err(RecvTimeoutError::Disconnected) => break Err(("ended before it was there".into(), true)),
                Err(RecvTimeoutError::Timeout) => {
                    break Err((format!("was not there after {} s", HANGS.as_secs()), false));
                }
            }
        };
        early?;
        line.opened.store(true, SeqCst);
        if line.gone.load(SeqCst) {
            line.lost(); // in the very moment when it was there
        }
        let its = Watched(line.clone());
        let hears = move || said.into_iter().for_each(|event| its.0.say(&event));
        let ears = thread::Builder::new().name("lightsuit-events".into()).spawn(hears);
        ears.map_err(|why| (format!("cannot be heard: {why}"), false))?;
        Ok(Arc::new(Overlay {
            commands: Mutex::new(commands),
            cursor: Mutex::default(),
            assistant: AtomicBool::new(!options.guest),
            line,
            ended: Mutex::new(ended),
        }))
    }

    pub fn send(&self, command: Command) {
        match &command {
            Command::Rest => *locked(&self.cursor) = None, // the light flows back into the bar
            Command::Assistant => self.assistant.store(true, SeqCst),
            _ => {}
        }
        let heard = locked(&self.commands).send(command);
        if heard.is_err() {
            self.line.lost_meanwhile(); // whoever took the commands for the bar has gone
        }
    }

    /// Another part of Lightsuit that wants to know what the person pressed. It comes on a thread of its own, one after
    /// the other, so whoever listens must not keep it for long: the next one may be Stop.
    pub fn listen(&self, hears: Hears) {
        let hears: Ear = hears.into();
        let early = {
            let mut ears = locked(&self.line.ears);
            ears.hear.push(hears.clone());
            std::mem::take(&mut ears.early)
        };
        early.iter().for_each(|event| hears(event));
    }

    /// Sends the light to a place in pixels. Returns how long that takes. With a size, glass wraps what is there.
    pub fn act(&self, at: Option<(f64, f64)>, (w, h): (f64, f64), press: bool, kind: Kind) -> f64 {
        let mut glide = 0.12; // from the bar, or into a caret whose place is not known
        if let Some((x, y)) = at {
            let before = locked(&self.cursor).replace((x, y));
            if let Some(before) = before {
                glide = 0.045 + 0.075 * ((x - before.0).hypot(y - before.1) / 1100.0).min(1.0);
            }
        }
        let (x, y) = at.unzip();
        self.send(Command::Act { kind, x, y, w, h, press, glide });
        glide
    }

    /// Whether the person can talk to it. Else it only shows other AIs at work.
    pub fn is_assistant(&self) -> bool {
        self.assistant.load(SeqCst)
    }

    pub fn is_there(&self) -> bool {
        !self.line.gone.load(SeqCst)
    }

    /// Raises this flag at the moment when the bar goes away.
    pub(crate) fn stops(&self, flag: Arc<AtomicBool>) {
        locked(&self.line.stops).push(flag.clone());
        if !self.is_there() {
            flag.store(true, SeqCst);
        }
    }

    /// Ends everything, as if the person had chosen Quit.
    pub fn close(&self) {
        self.line.say(&Event::Close);
    }

    pub fn stop(&self) {
        self.line.stopping.store(true, SeqCst);
        self.send(Command::Quit);
        let _ = locked(&self.ended).recv_timeout(LAST);
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::time::Instant;

    const CALM: Options = Options { guest: true, calm: true, unseen: false, undrawn: false };

    fn there(events: &Sender<Event>) {
        events.send(Event::Ready { screen_w: 1920, screen_h: 1080, dpr: 1.0 }).unwrap();
    }

    /// Until something is as it should be, and no longer than anybody would wait.
    fn soon(is: impl Fn() -> bool) -> bool {
        let end = Instant::now() + Duration::from_secs(5);
        while !is() && Instant::now() < end {
            thread::sleep(Duration::from_millis(1));
        }
        is()
    }

    #[test]
    fn it_waits_for_a_slow_bar_and_tries_once_more() {
        static STARTS: AtomicUsize = AtomicUsize::new(0);
        fn slow(_: Options, commands: Receiver<Command>, events: Sender<Event>) -> Result<(), String> {
            if STARTS.fetch_add(1, SeqCst) == 0 {
                return Err("the graphics card is busy".into());
            }
            thread::sleep(Duration::from_millis(100));
            there(&events);
            commands.into_iter().take_while(|command| *command != Command::Quit).for_each(drop);
            Ok(())
        }
        let bar = Overlay::open_with(CALM, slow).unwrap();
        assert!(bar.is_there() && !bar.is_assistant());
        bar.send(Command::Assistant);
        assert!(bar.is_assistant());
        bar.stop();
        assert!(!bar.is_there());
    }

    #[test]
    fn one_that_never_comes_is_said() {
        fn broken(_: Options, _: Receiver<Command>, _: Sender<Event>) -> Result<(), String> {
            panic!("no fonts");
        }
        assert_eq!(Overlay::open_with(CALM, broken).err().unwrap(), "The bar ended before it was there.");
    }

    /// In a process of its own, because the rule is for all of one.
    #[test]
    #[ignore = "a_panic_anywhere_in_the_bar_ends_all_of_it() starts this one"]
    fn a_panic_beside_the_bar() {
        fn blind(_: Options, commands: Receiver<Command>, events: Sender<Event>) -> Result<(), String> {
            there(&events);
            for command in commands {
                match command {
                    Command::Quit => break,
                    // Such as the one that makes the pictures. The bar goes on without it, and takes every command.
                    Command::Rest => _ = thread::Builder::new().name(ITS_THREADS[1].into()).spawn(|| panic!("no card")),
                    _ => {}
                }
            }
            Ok(())
        }
        mind_panics();
        let (bar, stop, (tell, told)) = (Overlay::open_with(CALM, blind).unwrap(), Arc::default(), channel());
        bar.stops(Arc::clone(&stop));
        bar.listen(Box::new(move |event| _ = tell.send(event.clone())));
        assert!(thread::spawn(|| panic!("in a program of an AI")).join().is_err());
        assert!(bar.is_there(), "that is no reason to end");
        bar.send(Command::Rest);
        assert_eq!(told.recv_timeout(Duration::from_secs(20)), Ok(Event::Close));
        assert!(stop.load(SeqCst) && !bar.is_there());
    }

    #[test]
    fn a_panic_anywhere_in_the_bar_ends_all_of_it() {
        assert!(is_of_the_bar(r"crates\bar\src\show.rs") && !is_of_the_bar("crates/host/src/desk.rs"));
        let name = "overlay::tests::a_panic_beside_the_bar";
        let done =
            process::Command::new(std::env::current_exe().unwrap()).args(["--ignored", "--exact", name]).output();
        let said = String::from_utf8_lossy(&done.unwrap().stdout).into_owned();
        assert!(said.contains("1 passed"), "{said}");
    }

    #[test]
    fn a_bar_that_hears_nothing_any_more_has_gone() {
        fn deaf(_: Options, commands: Receiver<Command>, events: Sender<Event>) -> Result<(), String> {
            there(&events);
            drop(commands);
            thread::sleep(Duration::from_secs(1)); // it is still there, and shows something old
            Ok(())
        }
        let bar = Overlay::open_with(CALM, deaf).unwrap();
        let _ = bar.line.end.set(|| ()); // and not the tests
        assert!(soon(|| {
            bar.send(Command::Rest);
            !bar.is_there()
        }));
    }

    #[test]
    fn whatever_was_pressed_before_somebody_listened_is_not_lost() {
        fn quick(_: Options, commands: Receiver<Command>, events: Sender<Event>) -> Result<(), String> {
            there(&events);
            events.send(Event::DriveStop).unwrap();
            commands.into_iter().take_while(|command| *command != Command::Quit).for_each(drop);
            Ok(())
        }
        let bar = Overlay::open_with(CALM, quick).unwrap();
        assert!(soon(|| !locked(&bar.line.ears).early.is_empty()));
        let (heard, all) = (Arc::new(AtomicUsize::new(0)), Arc::new(Mutex::new(vec![])));
        let (count, list) = (heard.clone(), all.clone());
        bar.listen(Box::new(move |event| {
            locked(&list).push(event.clone());
            count.fetch_add(1, SeqCst);
        }));
        assert_eq!(*locked(&all), [Event::DriveStop]);
        bar.close();
        assert!(soon(|| heard.load(SeqCst) == 2));
        assert_eq!(locked(&all)[1], Event::Close);
    }

    #[test]
    fn the_light_takes_as_long_as_it_has_to_go() {
        fn quick(_: Options, commands: Receiver<Command>, events: Sender<Event>) -> Result<(), String> {
            there(&events);
            commands.into_iter().take_while(|command| *command != Command::Quit).for_each(drop);
            Ok(())
        }
        let bar = Overlay::open_with(CALM, quick).unwrap();
        let go = |at| (bar.act(at, (0.0, 0.0), false, Kind::Point) * 1000.0).round();
        let ways = [Some((100.0, 100.0)), Some((100.0, 100.0)), None, Some((540.0, 100.0)), Some((9999.0, 9.0))];
        assert_eq!(ways.map(go), [120.0, 45.0, 120.0, 75.0, 120.0]);
        bar.send(Command::Rest);
        assert_eq!(go(Some((9999.0, 9.0))), 120.0, "it comes from the bar again");
    }
}
