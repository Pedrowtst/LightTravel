// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The loop that keeps it all together: what arrives, what follows from it, and the next picture.
//!
//! While nothing moves and nothing changes behind the glass, it sleeps. Nothing is drawn then.

use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

use windows::Win32::Foundation::{E_UNEXPECTED, RECT, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct3D11::D3D11_BIND_RENDER_TARGET;
use windows::Win32::System::Threading::{INFINITE, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::{MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, QS_ALLINPUT};
use windows::core::Result;

use crate::access::Access;
use crate::area::Rect;
use crate::bar::{Bar, Control, Input, SYMBOL, View, Wish};
use crate::desktop::in_full_screen;
use crate::field::Go;
use crate::glass::{picture_of, target, texture};
use crate::ink::Ink;
use crate::nest::Nest;
use crate::screen::{Bell, Screen, Seen, count_in_pixels};
use crate::stage::Act;
use crate::surface::{Scene, Studio, Surface};
use crate::talk::{Command, Drive, Event, State};
use crate::text::Fonts;
use crate::tray::Tray;
use crate::window::{self, Windows};
use crate::{Options, paint, times};

const LOOK: f64 = 0.4; // seconds between two looks for something in full screen
const PROBE: f64 = 0.2; // and between two looks at how bright the desktop is
const SETTLE: f64 = 0.12; // after the last picture comes one more, with whatever has changed meanwhile
const FIRST_IMAGE: f64 = 0.2; // how long to wait for an image of the desktop
const AGAIN: f64 = 1.0; // after the graphics card was lost, and twice as long each time that it is not back
const LATER: f64 = 10.0; // but never longer
const FIRST_STEP: f64 = 1.0 / 144.0; // of a motion that starts from rest
const TRIES: u32 = 3; // before it gives up at the very beginning
const NEST: f64 = 20.0; // between two looks for its place on the taskbar
const FAREWELL: f64 = 0.8; // so long it may take to fly there when LightTravel ends

/// What reaches the bar from other threads.
#[derive(Debug, PartialEq)]
pub enum Word {
    /// From the rest of LightTravel.
    Hear(Command),
    /// The person has chosen something that only the rest of LightTravel can do.
    Say(Event),
    /// The person wants to end LightTravel.
    Close,
    /// From a screen reader: a button, the control that shall have the keyboard, and a text for the field.
    Press(Control),
    Point(Control),
    Write(String),
}

#[derive(Clone)]
pub struct Mail {
    words: Arc<Mutex<VecDeque<Word>>>,
    bell: Bell,
}

impl Mail {
    pub fn new() -> Result<Mail> {
        Ok(Mail { words: Default::default(), bell: Bell::new()? })
    }

    pub fn send(&self, word: Word) {
        self.words.lock().unwrap_or_else(|broken| broken.into_inner()).push_back(word);
        self.bell.ring();
    }

    fn take(&self) -> VecDeque<Word> {
        std::mem::take(&mut self.words.lock().unwrap_or_else(|broken| broken.into_inner()))
    }
}

/// What the rest of LightTravel says, as far as it needs no window.
pub fn hear(command: Command, bar: &mut Bar, ink: &mut Ink) {
    match command {
        Command::Status { state, detail } => bar.set_status(&state, &detail),
        Command::MicState { active } => bar.set_mic(active),
        Command::AudioLevel { level } => bar.set_level(level),
        Command::Talks { on } => bar.set_talks(on),
        Command::Focus => bar.take_keyboard(),
        Command::AssistantChunk { text } => ink.append_answer(&text, bar.whole().moved(bar.place), &mut bar.stage),
        Command::AssistantDone => ink.finish_answer(),
        Command::ClearAnswer => ink.clear_answer(&mut bar.stage),
        Command::ApprovalRequest { id, summary, detail } => bar.show_question(id, summary, detail),
        Command::ApprovalClear { id } => bar.clear_approval(&id),
        Command::Act { kind, x, y, w, h, press, glide } if !bar.quiet => {
            bar.stage.act(&Act { kind, x, y, w, h, press, glide });
            if let (Some(x), Some(y)) = (x, y) {
                let k = bar.stage.scale;
                let (w, h) = (w.max(40.0) / k, h.max(30.0) / k);
                bar.avoid(Rect::new((x / k - w / 2.0) as i32, (y / k - h / 2.0) as i32, w as i32, h as i32));
            }
        }
        Command::Rest => bar.stage.cursor.go_home(),
        Command::Drive(drive) => bar.set_drive(drive),
        Command::Apps { apps, note } => bar.show_apps(apps, note),
        Command::News { state, version, note } => bar.show_news(state, &version, &note),
        Command::Assistant => {
            bar.assistant = true;
            bar.take_keyboard();
        }
        Command::Listens { who } => bar.set_listens(who),
        Command::Draw { items, seconds, replace } => {
            ink.draw(&items, seconds, replace, bar.whole().moved(bar.place), &mut bar.stage);
        }
        Command::ClearAnnotations => ink.clear(&mut bar.stage),
        Command::Density { map } => ink.room.load(&map),
        Command::Act { .. } | Command::Quit => {}
    }
}

/// What draws. Making it takes a moment, so that happens on another thread.
enum Graphics {
    Made(Box<Surface>),
    InTheMaking(Receiver<Result<Studio>>),
    Lost(f64), // until then
    Nothing,   // and nobody misses it, in a test of everything else
}

/// When to go on.
enum Next {
    Over,
    Picture,
    At(f64),
}

pub struct Show<'a> {
    bar: Bar,
    ink: Ink,
    windows: Windows,
    access: Access,
    graphics: Graphics,
    tray: Tray,
    nest: Nest,
    nest_at: f64, // when to ask again where that is
    screen: Screen,
    mail: Mail,
    say: &'a dyn Fn(Event),
    start: Instant,
    leaves: Option<f64>,      // it is told to end, and has until then to fly home
    failed: u32,              // times in a row that there was no graphics card
    wants_keyboard: bool,     // as soon as there is something to see
    menu: Option<(f64, f64)>, // the person wants it there
    end: Option<Result<()>>,

    stale: bool,  // the picture on the screen is not right any more
    moving: bool, // and it changes by itself
    our_turn: bool,
    showing: bool,
    asked_for_desk: f64,
    stepped: f64,
    settle: f64,
    look: f64,
    pictures: u64,
    probe: Probe,
}

/// Finds out how bright the desktop is behind the words.
#[derive(Default)]
struct Probe {
    wanted: bool,
    asked: bool,
    at: f64,
}

impl<'a> Show<'a> {
    pub fn new(options: Options, mail: Mail, say: &'a dyn Fn(Event)) -> Result<Show<'a>> {
        let (screen, assistant) = (Screen::main(), !options.guest);
        // It takes longest, so it starts first.
        let graphics = if options.undrawn { Graphics::Nothing } else { make(screen, mail.bell, assistant) };
        let fonts = Rc::new(Fonts::new()?);
        times::done("fonts");
        let windows = Windows::new(&screen)?;
        let access = Access::new(windows.bar, mail.clone());
        window::set_reader(access.whole());
        let mut show = Show {
            bar: Bar::new(fonts.clone(), screen.units(), screen.scale, assistant),
            ink: Ink::new(fonts, screen.units()),
            windows,
            access,
            graphics,
            tray: Tray::open(mail.clone(), assistant),
            nest: Nest::default(),
            nest_at: 0.0,
            leaves: None,
            screen,
            mail,
            say,
            start: Instant::now(),
            failed: 0,
            wants_keyboard: false,
            menu: None,
            end: None,
            stale: true,
            moving: false,
            our_turn: false,
            showing: false,
            asked_for_desk: f64::INFINITY,
            stepped: 0.0,
            settle: f64::INFINITY,
            look: 0.0,
            pictures: 0,
            probe: Probe::default(),
        };
        times::done("windows, and the first look of the bar");
        let from = if options.calm { None } else { window::mouse() }; // somebody has just opened it there
        show.bar.stage.symbol.sets_off(from.unwrap_or(show.below()));
        if assistant && !options.calm {
            show.bar.take_keyboard();
        }
        Ok(show)
    }

    /// In the middle of the lower edge, as long as nobody knows a better place.
    fn below(&self) -> (f64, f64) {
        (self.screen.width as f64 / 2.0, self.screen.height as f64 - 20.0 * self.screen.scale)
    }

    /// Where the symbol flies when the person closes it. That can change, so it asks now and then while it is on the screen.
    fn find_nest(&mut self) {
        self.bar.stage.nest = self.nest.place().unwrap_or(self.below());
        if self.bar.now >= self.nest_at && self.tray.window().is_some() {
            self.nest_at = self.bar.now + NEST;
            self.nest.look(self.tray.window());
        }
    }

    pub fn run(mut self) -> Result<()> {
        // It can listen from now on. What it is told meanwhile shows as soon as there is glass.
        let units = self.screen.units();
        (self.say)(Event::Ready { screen_w: units.w, screen_h: units.h, dpr: self.screen.scale });
        times::done("ready");
        loop {
            match self.turn() {
                Next::Over => {}
                Next::Picture => self.wait(f64::INFINITY, true),
                Next::At(when) => self.wait(when, false),
            }
            if let Some(at) = self.menu.take() {
                self.ask_menu(at);
            }
            if let Some(end) = self.end.take() {
                times::pictures();
                return end;
            }
        }
    }

    fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }

    /// Everything that is due right now.
    fn turn(&mut self) -> Next {
        let now = self.now();
        (self.bar.now, self.ink.now) = (now, now);
        self.find_nest();
        self.look_around(false);
        for input in window::read() {
            let look = |bar: &Bar| (bar.under, bar.view, bar.place, bar.shown.len(), bar.selecting);
            let (before, only_a_move) = (look(&self.bar), matches!(input, Input::Move(_) | Input::Leave));
            self.bar.input(input);
            self.stale |= !only_a_move || self.bar.selecting || before != look(&self.bar);
            self.grant();
        }
        for word in self.mail.take() {
            self.look_around(true);
            self.stale = true;
            if word == Word::Hear(Command::Assistant) {
                self.tray.becomes_assistant();
            }
            match word {
                Word::Hear(Command::Quit) => {
                    self.leaves = Some(now + FAREWELL);
                    self.bar.leave();
                    self.ink.clear(&mut self.bar.stage);
                }
                Word::Hear(command) => {
                    if command == Command::Focus {
                        self.bar.stage.called = window::mouse(); // where they have clicked
                    }
                    hear(command, &mut self.bar, &mut self.ink);
                }
                Word::Say(event) => (self.say)(event),
                Word::Close => self.bar.quit(),
                Word::Press(control) => self.bar.press_for_them(control),
                Word::Point(control) => self.bar.point_at(control),
                Word::Write(text) => self.bar.write(&text),
            }
            self.grant();
        }
        self.follow_display();
        self.stale |= now >= self.bar.due().min(self.ink.due());
        self.bar.tick();
        self.ink.tick(&mut self.bar.stage);
        self.ink.hang_on(self.bar.whole().moved(self.bar.place), &mut self.bar.stage);
        self.grant();
        self.place();
        if self.stale {
            self.tell_readers();
        }
        self.get_graphics();
        let next = if self.end.is_some() { Next::Over } else { self.draw() };
        // Whatever cannot be seen needs no goodbye.
        if self.leaves.is_some_and(|at| now >= at || !self.showing) && self.end.is_none() {
            self.end = Some(Ok(()));
            return Next::Over;
        }
        next
    }

    /// What the bar wants to happen outside of it.
    fn grant(&mut self) {
        for wish in std::mem::take(&mut self.bar.wishes) {
            match wish {
                Wish::Say(event) => {
                    if event == Event::StopAction {
                        self.ink.clear_answer(&mut self.bar.stage);
                    }
                    (self.say)(event);
                }
                Wish::Activate => {
                    self.wants_keyboard = true;
                    self.place();
                }
                Wish::GiveBack => {
                    self.wants_keyboard = false;
                    self.windows.give_back();
                }
                Wish::Copy(text) => _ = window::set_clipboard(self.windows.bar, &text),
                Wish::Paste => {
                    if let Some(text) = window::clipboard(self.windows.bar) {
                        self.bar.input(Input::Paste(text));
                    }
                }
                Wish::Menu(at) => self.menu = Some(at),
            }
        }
    }

    /// The menu of the text field. Windows only comes back from it when it is closed, so everything
    /// else goes on from inside of it.
    fn ask_menu(&mut self, at: (f64, f64)) {
        let field = &self.bar.field;
        let (some, all) = (!field.selected().is_empty(), !field.is_empty());
        let can = [field.can_undo(), some && !field.secret, some && !field.secret, true, some, all];
        let (window, scale) = (self.windows.bar, self.screen.scale);
        let chosen = window::ask_menu(window, at, scale, can, &mut || !matches!(self.turn(), Next::Over));
        match chosen {
            Some(0) => self.bar.field.undo(),
            Some(1) => self.bar.cut(),
            Some(2) => self.bar.copy(),
            Some(3) => self.bar.wishes.push(Wish::Paste),
            Some(4) => self.bar.field.erase(Go::Right, &self.bar.fonts),
            Some(5) => self.bar.field.select_all(),
            _ => return,
        }
        self.bar.written();
        self.stale = true;
        self.grant();
    }

    // --- the desktop around it ------------------------------------------------------

    /// Whether it matters what the person does in full screen.
    fn cares(&self) -> bool {
        self.bar.has_something() || !self.ink.marks.is_empty()
    }

    fn look_around(&mut self, somebody_speaks: bool) {
        let now = self.bar.now;
        if now < self.look || !(somebody_speaks || self.cares()) {
            return;
        }
        self.look = now + LOOK;
        let quiet = in_full_screen(&self.bar.drive.programs, self.windows.bar);
        if quiet != self.bar.quiet {
            self.bar.set_quiet(quiet);
            self.stale = true;
        }
    }

    fn follow_display(&mut self) {
        if !window::display_changed() || Screen::main() == self.screen {
            return;
        }
        self.screen = Screen::main();
        let units = self.screen.units();
        self.windows.follow(&self.screen);
        self.bar.follow(units, self.screen.scale);
        self.ink.follow(units, &mut self.bar.stage);
        self.lose(self.bar.now);
    }

    /// Nobody can press, write into or read out what is not to be seen yet.
    fn is_there(&self) -> bool {
        self.showing && self.bar.view != View::Hidden
    }

    fn set_showing(&mut self, showing: bool) {
        if std::mem::replace(&mut self.showing, showing) != showing {
            self.place();
            self.tell_readers();
        }
    }

    fn tell_readers(&self) {
        self.access.tell(&self.bar, self.is_there());
    }

    /// The window that takes the mouse and the keyboard lies exactly where the bar is.
    fn place(&mut self) {
        let (bar, k, there) = (&self.bar, self.screen.scale, self.is_there());
        let parts = |bar: &Bar| -> Vec<(RECT, i32)> {
            let corner = bar.corner().map(|corner| (corner, corner.h / 2));
            [Some((bar.bar, (bar.bar.h / 2).min(24))), Some((bar.symbol(), SYMBOL / 2)), corner]
                .into_iter()
                .flatten()
                .map(|(area, round)| (pixels(area.moved(bar.place), k), (round as f64 * k) as i32))
                .collect()
        };
        self.windows.mold(if there { parts(bar) } else { vec![] });
        if there && std::mem::take(&mut self.wants_keyboard) {
            self.windows.activate();
        }
        self.windows.tell(bar.typing_area().map(|area| area.area()), bar.pointer());
        let writes = bar.active && bar.focus == Some(Control::Field);
        self.windows.place_caret(paint::caret_on_screen(bar).filter(|_| writes));
    }

    // --- the picture ----------------------------------------------------------------

    /// The graphics card is gone or does not come. Its driver may be busy with itself.
    fn lose_card(&mut self) {
        self.failed += 1;
        let pause = AGAIN * 2f64.powi(self.failed as i32 - 1);
        self.lose(self.bar.now + pause.min(LATER));
    }

    fn lose(&mut self, until: f64) {
        self.windows.show_glass(false);
        if !matches!(self.graphics, Graphics::Nothing) {
            self.graphics = Graphics::Lost(until);
        }
        (self.showing, self.our_turn, self.asked_for_desk) = (false, false, f64::INFINITY);
    }

    /// Gets what draws, or gets it back.
    fn get_graphics(&mut self) {
        let now = self.bar.now;
        let made = match &self.graphics {
            Graphics::Lost(until) if now >= *until => {
                self.graphics = make(self.screen, self.mail.bell, !self.is_empty());
                return;
            }
            Graphics::InTheMaking(work) => match work.try_recv() {
                Ok(made) => made,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Err(E_UNEXPECTED.into()),
            },
            _ => return,
        };
        match made.and_then(|studio| Surface::over(self.windows.glass, studio)) {
            Ok(mut surface) => {
                times::done("surface over the screen");
                if !self.windows.hidden_from_capture {
                    surface.studio.watch = None;
                }
                self.graphics = Graphics::Made(Box::new(surface));
                self.stale = true;
            }
            Err(why) => {
                eprintln!("LightTravel cannot draw: {why}");
                self.lose_card();
                if self.failed >= TRIES && self.pictures == 0 {
                    self.end = Some(Err(why)); // what nobody can see must not happen
                }
            }
        }
    }

    /// Whether there is nothing on the screen, or will not be any more.
    fn is_empty(&self) -> bool {
        self.bar.view == View::Hidden && self.ink.marks.is_empty() && self.bar.stage.is_empty()
    }

    /// Draws if there is a reason to, and says when to come back.
    fn draw(&mut self) -> Next {
        self.read_brightness();
        let now = self.bar.now;
        let empty = self.is_empty();
        if empty && self.moving {
            // Nobody can see how the rest of it comes to rest.
            self.moving = (0..999).all(|_| self.bar.stage.step(1.0 / 60.0));
            self.stale = true;
        }
        let look = if self.cares() { self.look } else { f64::INFINITY };
        if matches!(self.graphics, Graphics::Nothing) {
            return self.pretend(look);
        }
        let blink = paint::next_blink(&self.bar, self.stepped); // after the last picture
        let surface = match &mut self.graphics {
            Graphics::Made(surface) => surface,
            Graphics::Lost(until) => return Next::At(*until),
            _ => return Next::At(look), // it rings when it is made
        };
        let watch = surface.studio.watch.as_ref();
        if !self.showing {
            if let Some(watch) = watch {
                watch.want(!empty); // a game is faster while nobody watches the desktop
            }
            if empty {
                (self.stale, self.failed, self.asked_for_desk) = (false, 0, f64::INFINITY);
                surface.studio.get_light_ready();
                return Next::At(look.min(self.bar.due()));
            }
            self.asked_for_desk = self.asked_for_desk.min(now);
            let patience = self.asked_for_desk + FIRST_IMAGE;
            if watch.is_some_and(|watch| !watch.ready()) && now < patience {
                return Next::At(patience); // it rings
            }
        }
        let seen = watch.map_or(Seen::Nothing, |watch| watch.seen());
        let animates = self.moving || self.bar.fading() || self.ink.moving();
        let reason = self.stale || animates || !self.showing || seen == Seen::Something;
        if !(reason || now >= blink.min(self.settle)) {
            let probe = match self.probe {
                Probe { asked: true, .. } => now + 0.01,
                Probe { wanted: true, at, .. } => at,
                _ => f64::INFINITY,
            };
            let leaves = self.leaves.unwrap_or(f64::INFINITY);
            let due = [self.settle, blink, self.bar.due(), self.ink.due(), look, probe, leaves];
            return Next::At(due.into_iter().fold(f64::INFINITY, f64::min));
        }
        // Safe: the surface keeps this handle open.
        self.our_turn = self.our_turn || unsafe { WaitForSingleObject(surface.turn(), 0) } == WAIT_OBJECT_0;
        if !self.our_turn {
            return Next::Picture;
        }
        self.settle = if reason { now + SETTLE } else { f64::INFINITY };
        if !self.showing {
            self.bar.appears();
        }
        let dt = if self.moving { (now - self.stepped).min(1.0 / 30.0) } else { FIRST_STEP };
        self.stepped = now;
        self.moving = self.bar.stage.step(dt);
        self.ink.tick(&mut self.bar.stage);
        let fresh = seen != Seen::Nothing;
        if let (Some(watch), true) = (watch, fresh) {
            watch.take(|desktop| surface.studio.glass.set_desk(desktop));
        }
        self.probe.wanted |= fresh || self.moving;
        if self.probe.wanted && !self.probe.asked && now >= self.probe.at {
            surface.studio.glass.ask_brightness();
            (self.probe.wanted, self.probe.asked) = (false, true);
        }

        let begun = Instant::now();
        let (bar, ink, k) = (&self.bar, &self.ink, self.screen.scale);
        let stage = &bar.stage;
        let mut words = vec![pixels(paint::reach(bar), k)];
        for m in &ink.marks {
            let around = |a: crate::area::Area| Rect::new(a.x as i32, a.y as i32, a.w as i32 + 1, a.h as i32 + 1);
            words.push(pixels(around(m.rect.grown(24.0)), k));
            words.extend(m.note.map(|note| pixels(around(note.grown(24.0)), k)));
        }
        let scene =
            Scene { shapes: stage.shapes(), light: stage.light(), stone: stage.stone(), words, slow: stage.ambient() };
        let drawn = surface.show(&scene, |pen| {
            paint::notes(pen, ink, stage);
            paint::bar(pen, bar);
        });
        let (glass, changed) = match drawn {
            Ok(drawn) => drawn,
            Err(why) => {
                eprintln!("LightTravel has lost the graphics card: {why}");
                self.lose_card();
                return Next::At(now); // which tells when to go on
            }
        };
        if let Some(watch) = &surface.studio.watch {
            watch.drew(&glass, changed);
        }
        if self.pictures == 0 {
            times::done("first picture");
        }
        times::picture(begun);
        surface.studio.get_light_ready();
        let over = stage.is_empty() && bar.view == View::Hidden && ink.marks.is_empty() && !self.moving;
        self.windows.show_glass(!over);
        (self.stale, self.our_turn) = (false, changed.is_none());
        (self.pictures, self.failed) = (self.pictures + 1, 0);
        self.set_showing(!over);
        Next::At(now) // straight on, because time has passed meanwhile
    }

    /// Everything that comes with a picture, but no picture. The glass is at once where it comes to rest.
    fn pretend(&mut self, look: f64) -> Next {
        if self.stale {
            (0..999).all(|_| self.bar.stage.step(1.0 / 60.0));
        }
        let there = !self.is_empty();
        if there && !self.showing {
            self.bar.appears();
        }
        self.windows.show_glass(there);
        self.set_showing(there);
        self.stale = false;
        Next::At(look.min(self.bar.due()).min(self.ink.due()))
    }

    /// Dark words on a bright desktop, and the other way round.
    fn read_brightness(&mut self) {
        let Graphics::Made(surface) = &self.graphics else { return };
        let (glass, now) = (&surface.studio.glass, self.bar.now);
        if self.probe.asked {
            if let Some(brightness) = glass.brightness() {
                (self.probe.asked, self.probe.at) = (false, now + PROBE);
                self.stale |= self.bar.stage.tone(|shape| brightness.behind(shape));
                self.bar.light = self.bar.stage.bar.light;
            }
        } else if self.probe.wanted && now >= self.probe.at && !self.moving {
            glass.ask_brightness();
            unsafe { surface.studio.card.context.Flush() };
            (self.probe.wanted, self.probe.asked) = (false, true);
        }
    }

    // --- rest -----------------------------------------------------------------------

    fn wait(&mut self, until: f64, picture: bool) {
        let left = (until - self.now()).max(0.0);
        let milliseconds = if left.is_finite() { (left * 1000.0).ceil() as u32 } else { INFINITE };
        let mut handles = vec![self.mail.bell.handle()];
        if let (true, Graphics::Made(surface)) = (picture, &self.graphics) {
            handles.push(surface.turn());
        }
        // Safe: both handles stay open.
        let woken =
            unsafe { MsgWaitForMultipleObjectsEx(Some(&handles), milliseconds, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
        self.our_turn |= handles.len() == 2 && woken.0 == WAIT_OBJECT_0.0 + 1; // it comes only once
    }
}

/// Starts making what draws, on a thread of its own.
fn make(screen: Screen, bell: Bell, wanted: bool) -> Graphics {
    let (give, get) = channel();
    thread::spawn(move || {
        count_in_pixels();
        let made = Studio::on(screen, bell, wanted);
        if let Ok(studio) = &made {
            let _ = rehearse(studio);
            times::done("rehearsal");
        }
        let _ = give.send(made); // nobody waits for it any more when the screen has changed again
        bell.ring();
    });
    Graphics::InTheMaking(get)
}

/// Draws a card once where nobody sees it. Much in a driver only happens when it is first used, and
/// else it would hold up the first card that an AI needs.
fn rehearse(studio: &Studio) -> Result<()> {
    let (screen, card) = (&studio.screen, &studio.card);
    let mut bar = Bar::new(Rc::new(Fonts::new()?), screen.units(), screen.scale, false);
    let (question, detail) = ("Let Claude use this computer?".to_owned(), "It can see your screen.".to_owned());
    bar.set_drive(Drive { state: State::Review, question, detail, ..Default::default() });
    bar.now += 0.05; // the words are still appearing
    (0..60).for_each(|_| _ = bar.stage.step(1.0 / 60.0));
    let kind = picture_of(screen.width as u32, 200, D3D11_BIND_RENDER_TARGET.0 as u32); // enough of the card
    let page = texture(&card.device, &kind)?;
    let stage = &bar.stage;
    studio.glass.set_desk(&page);
    studio.glass.draw(
        &target(&card.device, &page)?,
        &studio.glass.groups(&stage.shapes(), &stage.stone()),
        stage.light(),
    );
    studio.pen.take(&page)?;
    studio.pen.draw(|pen| paint::bar(pen, &bar))
}

fn pixels(r: Rect, k: f64) -> RECT {
    let whole = |units: i32| (units as f64 * k).round() as i32;
    RECT { left: whole(r.x), top: whole(r.y), right: whole(r.x + r.w), bottom: whole(r.y + r.h) }
}
