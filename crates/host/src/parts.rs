// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What the desk needs from the rest of LightTravel, as small traits. Behind them is this computer, and in the tests a
//! made-up one.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use lighttravel_bar::talk::{Command, Kind};
use lighttravel_eyes::{self as eyes, Control, Item, Looks, Part, Reader, Screen, Shot, Unseen, WindowScreen};
use lighttravel_hands::{self as hands, Awake, Hands, HumanWatch, No, Opened, Step, Way};
use lighttravel_judge::Judge;
use lighttravel_reflex::program::{self, Played};
use lighttravel_reflex::{self as reflex, Act, Find, Limits, Run, Theirs};
use lighttravel_script::{Map, Script};
use lighttravel_sight::{Image, Picture};
use lighttravel_windows::{Area, Listed, Window};

use crate::Overlay;

pub struct Parts {
    pub bar: Arc<dyn Bar>,
    pub windows: Arc<dyn Windows>,
    pub eyes: Arc<dyn Eyes>,
    pub body: Arc<dyn Body>,
    pub reflexes: Arc<dyn Reflexes>,
    /// Decides fast when a rule has to be applied.
    pub judge: Option<Arc<dyn Judge>>,
}

/// What the person sees of an AI at work.
pub trait Bar: Send + Sync {
    fn send(&self, command: Command);
    /// Sends the light to a place in pixels. Returns how long that takes.
    fn act(&self, at: Option<(f64, f64)>, size: (f64, f64), press: bool, kind: Kind) -> f64;
    /// Without a bar nobody can see or stop what happens.
    fn is_there(&self) -> bool;
    /// Raises this flag at the moment when the bar goes away.
    fn stops(&self, flag: Arc<AtomicBool>);
    /// LightTravel's own assistant is there, and hears what the person says on the bar.
    fn is_assistant(&self) -> bool;
}

impl Bar for Overlay {
    fn send(&self, command: Command) {
        self.send(command)
    }
    fn act(&self, at: Option<(f64, f64)>, size: (f64, f64), press: bool, kind: Kind) -> f64 {
        self.act(at, size, press, kind)
    }
    fn is_there(&self) -> bool {
        self.is_there()
    }
    fn stops(&self, flag: Arc<AtomicBool>) {
        self.stops(flag)
    }
    fn is_assistant(&self) -> bool {
        self.is_assistant()
    }
}

/// A window that somebody looks at, or the whole screen.
pub trait Eye: Send + Sync {
    fn grab(&self) -> Result<Shot, Unseen>;
    /// Does what wakes the window, and says whether it had to.
    fn wake(&self, _action: &mut dyn FnMut() -> bool) -> bool {
        false
    }
    fn close(&self) {}
    fn window(&self) -> Option<&WindowScreen> {
        None
    }
}

impl Eye for WindowScreen {
    fn grab(&self) -> Result<Shot, Unseen> {
        self.grab()
    }
    fn wake(&self, action: &mut dyn FnMut() -> bool) -> bool {
        self.wake(action)
    }
    fn close(&self) {
        self.close()
    }
    fn window(&self) -> Option<&WindowScreen> {
        Some(self)
    }
}

impl Eye for Screen {
    fn grab(&self) -> Result<Shot, Unseen> {
        self.grab()
    }
}

struct Looking<'a>(&'a dyn Eye);

impl Looks for Looking<'_> {
    fn grab(&self) -> Result<Shot, Unseen> {
        self.0.grab()
    }
}

macro_rules! windows {
    ($(fn $name:ident($($arg:ident: $kind:ty),*) $(-> $gives:ty)?;)*) => {
        /// What is where on the desktop, by the names that it has in lighttravel_windows.
        pub trait Windows: Send + Sync {
            $(fn $name(&self, $($arg: $kind),*) $(-> $gives)?;)*
        }
        impl Windows for Computer {
            $(fn $name(&self, $($arg: $kind),*) $(-> $gives)? { lighttravel_windows::$name($($arg),*) })*
        }
    };
}

windows! {
    fn list_top_windows() -> Vec<Listed>;
    fn open_windows() -> Vec<Window>;
    fn showing() -> Vec<(Window, Area)>;
    fn front_window() -> Window;
    fn front_app() -> Window;
    fn root_window(window: Window) -> Window;
    fn own_window(window: Window) -> Window;
    fn dialog_of(window: Window, now: &[Window], new: &[Window]) -> Window;
    fn window_at(x: f64, y: f64) -> Window;
    fn is_visible_at(window: Window, x: f64, y: f64) -> bool;
    fn visible_share(window: Window) -> f64;
    fn title_of(window: Window) -> String;
    fn frame_of(window: Window) -> Area;
    fn program_of(window: Window) -> u32;
    fn family_of(process: u32) -> HashSet<u32>;
    fn why_unseen(window: Window) -> String;
    fn is_open(window: Window) -> bool;
    fn is_shell(window: Window) -> bool;
    fn is_start_menu(window: Window) -> bool;
    fn is_terminal(window: Window, by_title: bool) -> bool;
    fn is_locked() -> bool;
    fn taskbar() -> Window;
    fn in_full_screen(but: &HashSet<u32>) -> bool;
    fn raise_window(window: Window);
    fn show_window(window: Window, behind: Window);
}

/// Pictures, and what is in them.
pub trait Eyes: Send + Sync {
    /// Seconds, on the clock of the pictures.
    fn now(&self) -> f64;
    fn look_at(&self, window: Window) -> Result<Arc<dyn Eye>, Unseen>;
    fn screen(&self) -> Arc<dyn Eye>;
    fn settled(&self, eye: &dyn Eye, since: &Shot, limit: f64, answers: &dyn Fn() -> bool) -> Result<Shot, Unseen>;
    fn controls(&self, window: Window) -> Vec<Control>;
    /// Its buttons with the names that its maker gave them, which are the same in every language.
    fn with_ids(&self, _window: Window) -> Vec<(String, Control)> {
        vec![]
    }
    fn read(&self, picture: Picture) -> Vec<Item>;
    fn tabs(&self, window: Window) -> Vec<String>;
    /// "turned", or "there" when it showed already.
    fn choose(&self, window: Window, tab: &str) -> String;
    fn meant(&self, title: &str, names: &[String]) -> Option<usize>;
    fn norm(&self, text: &str) -> String;
    fn small(&self, shot: &Shot, most_wide: usize) -> Image;
    fn in_square(&self, shot: &Shot, side: usize) -> Image;
    fn side_by_side(&self, pictures: &[Picture], width: usize) -> Image;
    fn jpeg(&self, picture: Picture, quality: u8) -> Vec<u8>;
    fn base64(&self, data: &[u8]) -> String;
}

/// The AI's hands, and what they know about those of the person.
pub trait Body: Send + Sync {
    fn set_home(&self, home: &HashSet<u32>);
    fn click(&self, window: Window, at: (i32, i32), button: &str, count: u32) -> Result<Way, No>;
    fn hold_button(&self, window: Window, at: (i32, i32), seconds: f64) -> Result<Way, No>;
    fn write(&self, window: Window, text: &str) -> Result<Way, No>;
    fn press(&self, window: Window, keys: &[String]) -> Result<Way, No>;
    fn tap(&self, window: Window, keys: &[String]) -> Result<Way, No>;
    fn hold_for(&self, window: Window, keys: &[String], seconds: f64) -> Result<(), No>;
    fn let_go(&self, window: Window);
    fn scroll(&self, window: Window, at: (i32, i32), direction: &str, amount: i32) -> Result<Way, No>;
    fn drag(&self, window: Window, from: (i32, i32), onto: Window, to: (i32, i32)) -> Result<Way, No>;
    fn draw(&self, window: Window, way: &[Step], seen: &mut dyn FnMut(i32, i32)) -> Result<Way, No>;
    /// Several lines, one after the other.
    fn sketch(&self, window: Window, lines: &[Vec<Step>], seen: &mut dyn FnMut(i32, i32)) -> Result<Way, No> {
        lines.iter().try_fold(Way::Message, |_, way| self.draw(window, way, seen))
    }
    fn way_along(&self, points: &[(f64, f64)], curve: bool) -> Vec<Step>;
    /// The person has asked LightTravel itself for what comes now, and wants to see it.
    fn is_wanted(&self, _wanted: bool) {}
    fn open_app(&self, target: &str) -> Opened;
    /// For the person, who has asked for it on the bar.
    fn open_page(&self, address: &str);
    /// The page of something that most people use in their browser, unless it is installed here.
    fn site(&self, _name: &str) -> Option<String> {
        None
    }
    /// What the browser is called that opens pages by itself.
    fn browser_name(&self) -> String {
        String::new()
    }

    fn is_their_turn(&self, window: Window) -> bool;
    fn must_wait(&self) -> bool;
    fn wait_turn(&self, window: Window) -> Result<(), No>;
    fn busy_elsewhere(&self, window: Window) -> bool;
    /// The window the person used last, and how many seconds ago that was.
    fn last_used(&self) -> (Window, f64);
    fn since_used(&self, window: Window) -> f64;
    fn stop_watching(&self);
    /// Puts back what a LightTravel that ended without a goodbye has left in a corner.
    fn rescue(&self);

    /// Whether the app of a window is ready for more.
    fn answers(&self, window: Window) -> bool;
    fn caret_of(&self, window: Window) -> Option<(i32, i32)>;
    /// Keeps a window awake that others cover. True when it just woke up.
    fn keep(&self, window: Window) -> Result<bool, Unseen>;
    /// Puts one window back, or all of them for NONE.
    fn back(&self, window: Window, front: bool);
}

/// The window that a reflex works in, the part of it that counts, and whether it is the person's turn there.
pub struct Sight<'a> {
    pub eye: &'a dyn Eye,
    pub part: Part,
    pub theirs: Theirs<'a>,
}

/// What a quick model decides by.
pub struct Rule<'a> {
    pub judge: &'a Arc<dyn Judge>,
    pub text: &'a str,
    /// It gets pictures, and not words.
    pub see: bool,
    pub pairs: bool,
    pub guess: bool,
}

/// What a program of an AI begins with, as in lighttravel_reflex::program::Start.
pub struct Start<'a> {
    pub sight: Sight<'a>,
    pub window: Window,
    pub last: Arc<Image>,
    pub scale: f64,
    pub origin: (i32, i32),
    pub keys: Vec<String>,
    pub seconds: f64,
    pub stop: &'a AtomicBool,
    pub judge: Option<Arc<dyn Judge>>,
    pub touch: &'a mut dyn FnMut(i32, i32, (f64, f64)),
    pub part: Option<Part>,
    pub shown: (usize, usize),
}

/// What goes on by itself until time is up.
pub trait Reflexes: Send + Sync {
    fn on_sight(&self, sight: Sight, find: Find, act: Act, limits: Limits) -> Result<Run, Unseen>;
    fn by_rule(&self, sight: Sight, rule: &Rule, act: Act, limits: Limits) -> Result<Run, Unseen>;
    fn play(&self, script: &Script, memory: &mut Map, start: Start) -> Result<Played, Unseen>;
    fn keys_in(&self, script: &Script) -> Vec<String>;
    fn powers(&self, script: &Script) -> String;
}

/// This computer itself.
pub struct Computer {
    pub hands: Hands,
    pub watch: Arc<HumanWatch>,
    pub awake: Awake,
    pub reader: Arc<Reader>,
    pub screen: Arc<Screen>,
}

impl Eyes for Computer {
    fn now(&self) -> f64 {
        eyes::now()
    }
    fn look_at(&self, window: Window) -> Result<Arc<dyn Eye>, Unseen> {
        Ok(Arc::new(WindowScreen::new(window)?))
    }
    fn screen(&self) -> Arc<dyn Eye> {
        self.screen.clone()
    }
    fn settled(&self, eye: &dyn Eye, since: &Shot, limit: f64, answers: &dyn Fn() -> bool) -> Result<Shot, Unseen> {
        eyes::settled(&Looking(eye), since, limit, answers)
    }
    fn controls(&self, window: Window) -> Vec<Control> {
        self.reader.controls(window, Duration::from_millis(500))
    }
    fn with_ids(&self, window: Window) -> Vec<(String, Control)> {
        self.reader.with_ids(window)
    }
    fn read(&self, picture: Picture) -> Vec<Item> {
        match eyes::read_labels(picture) {
            Ok(rows) => eyes::phrases(&rows, picture),
            Err(why) => {
                lighttravel_settings::log::note(&format!("Windows did not read a picture: {why}"));
                vec![]
            }
        }
    }
    fn tabs(&self, window: Window) -> Vec<String> {
        self.reader.tabs(window).unwrap_or_default()
    }
    fn choose(&self, window: Window, tab: &str) -> String {
        self.reader.choose(window, tab).unwrap_or_default()
    }
    fn meant(&self, title: &str, names: &[String]) -> Option<usize> {
        eyes::meant(title, names)
    }
    fn norm(&self, text: &str) -> String {
        eyes::norm(text)
    }
    fn small(&self, shot: &Shot, most_wide: usize) -> Image {
        shot.small(most_wide)
    }
    fn in_square(&self, shot: &Shot, side: usize) -> Image {
        shot.in_square(side)
    }
    fn side_by_side(&self, pictures: &[Picture], width: usize) -> Image {
        eyes::side_by_side(pictures, width, 8)
    }
    fn jpeg(&self, picture: Picture, quality: u8) -> Vec<u8> {
        eyes::jpeg(picture, quality)
    }
    fn base64(&self, data: &[u8]) -> String {
        eyes::base64(data)
    }
}

impl Body for Computer {
    fn set_home(&self, home: &HashSet<u32>) {
        self.hands.set_home(home.clone());
        self.awake.set_home(home.clone());
    }
    fn click(&self, window: Window, (x, y): (i32, i32), button: &str, count: u32) -> Result<Way, No> {
        self.hands.click(window, x, y, button, count)
    }
    fn hold_button(&self, window: Window, (x, y): (i32, i32), seconds: f64) -> Result<Way, No> {
        self.hands.hold_button(window, x, y, seconds)
    }
    fn write(&self, window: Window, text: &str) -> Result<Way, No> {
        self.hands.write(window, text)
    }
    fn press(&self, window: Window, keys: &[String]) -> Result<Way, No> {
        self.hands.press(window, keys)
    }
    fn tap(&self, window: Window, keys: &[String]) -> Result<Way, No> {
        self.hands.tap(window, keys)
    }
    fn hold_for(&self, window: Window, keys: &[String], seconds: f64) -> Result<(), No> {
        self.hands.hold_for(window, keys, seconds)
    }
    fn let_go(&self, window: Window) {
        let _ = self.hands.hold(window, &[]);
    }
    fn scroll(&self, window: Window, (x, y): (i32, i32), direction: &str, amount: i32) -> Result<Way, No> {
        self.hands.scroll(window, x, y, direction, amount)
    }
    fn drag(&self, window: Window, from: (i32, i32), onto: Window, to: (i32, i32)) -> Result<Way, No> {
        self.hands.drag(window, from, onto, to)
    }
    fn draw(&self, window: Window, way: &[Step], seen: &mut dyn FnMut(i32, i32)) -> Result<Way, No> {
        self.hands.draw(window, way, seen)
    }
    fn sketch(&self, window: Window, lines: &[Vec<Step>], seen: &mut dyn FnMut(i32, i32)) -> Result<Way, No> {
        self.hands.sketch(window, lines, seen)
    }
    fn is_wanted(&self, wanted: bool) {
        self.hands.is_wanted(wanted);
    }
    fn way_along(&self, points: &[(f64, f64)], curve: bool) -> Vec<Step> {
        hands::way_along(points, curve)
    }
    fn open_app(&self, target: &str) -> Opened {
        hands::open_app_or_url(target, true)
    }
    fn site(&self, name: &str) -> Option<String> {
        hands::site(name)
    }
    fn browser_name(&self) -> String {
        hands::browser_name()
    }
    fn open_page(&self, address: &str) {
        hands::open_page(address, false);
    }
    fn is_their_turn(&self, window: Window) -> bool {
        self.hands.is_their_turn(window)
    }
    fn must_wait(&self) -> bool {
        self.hands.must_wait()
    }
    fn wait_turn(&self, window: Window) -> Result<(), No> {
        self.hands.wait_turn(window)
    }
    fn busy_elsewhere(&self, window: Window) -> bool {
        self.hands.busy_elsewhere(window)
    }
    fn last_used(&self) -> (Window, f64) {
        self.watch.last_used()
    }
    fn since_used(&self, window: Window) -> f64 {
        self.watch.since_used(window)
    }
    fn stop_watching(&self) {
        self.watch.stop()
    }
    fn rescue(&self) {
        hands::rescue()
    }
    fn answers(&self, window: Window) -> bool {
        hands::answers(window, 0.1)
    }
    fn caret_of(&self, window: Window) -> Option<(i32, i32)> {
        hands::caret_of(window)
    }
    fn keep(&self, window: Window) -> Result<bool, Unseen> {
        self.awake.keep(window)
    }
    fn back(&self, window: Window, front: bool) {
        self.awake.back(window, front)
    }
}

fn reflex_eye(sight: Sight) -> Result<reflex::Eye, Unseen> {
    let gone = || Unseen { text: "A reflex needs a window.".into(), hint: String::new() };
    reflex::Eye::new(sight.eye.window().ok_or_else(gone)?, sight.part, sight.theirs)
}

impl Reflexes for Computer {
    fn on_sight(&self, sight: Sight, find: Find, act: Act, limits: Limits) -> Result<Run, Unseen> {
        Ok(reflex::on_sight(&mut reflex_eye(sight)?, find, act, limits))
    }
    fn by_rule(&self, sight: Sight, rule: &Rule, act: Act, limits: Limits) -> Result<Run, Unseen> {
        let eye = &mut reflex_eye(sight)?;
        Ok(match rule.see {
            true => reflex::by_look(eye, rule.judge, rule.text, rule.guess, act, limits),
            false => reflex::by_rule(eye, rule.judge, rule.text, rule.pairs, rule.guess, act, limits),
        })
    }
    fn play(&self, script: &Script, memory: &mut Map, start: Start) -> Result<Played, Unseen> {
        let start = program::Start {
            eye: reflex_eye(start.sight)?,
            hands: &self.hands,
            window: start.window,
            last: start.last,
            scale: start.scale,
            origin: start.origin,
            keys: start.keys,
            seconds: start.seconds,
            stop: start.stop,
            judge: start.judge,
            touch: start.touch,
            part: start.part,
            shown: start.shown,
        };
        Ok(program::play(script, memory, start))
    }
    fn keys_in(&self, script: &Script) -> Vec<String> {
        program::keys_in(script)
    }
    fn powers(&self, script: &Script) -> String {
        program::powers(script)
    }
}
