// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! A made-up computer. Its windows follow the rules of real ones, and it draws a picture of each. The hands only write
//! down what they are asked to do.

use std::collections::{HashSet, VecDeque};
use std::mem;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::thread::{self, JoinHandle};
use std::time::Instant;

use lighttravel_bar::talk::{self, Answer, Command, Drive, Event, Kind};
use lighttravel_eyes::{Control, Item, Shot, Unseen};
use lighttravel_hands::{No, Opened, Step, Way};
use lighttravel_judge::{Apart, Choice, Judge, Map as Ruler, Trouble};
use lighttravel_policy::{is_letter, names_a_terminal};
use lighttravel_reflex::program::Played;
use lighttravel_reflex::{Act, Find, Limits as Bounds, Refused, Run};
use lighttravel_script::{Map, Script};
use lighttravel_sight::{Image, Picture};
use lighttravel_windows::{Area, Listed, Window};
use serde_json::{Value, json};

use crate::desk::{LIMITS, Limits, Session};
use crate::parts::{Bar, Body, Eye, Eyes, Parts, Reflexes, Rule, Sight, Start, Windows};
use crate::{Audit, Desk, Halt, locked};

pub const WIDTH: i32 = 640;
pub const HEIGHT: i32 = 360;
const HURRY: u32 = 20; // so much faster goes the time in here
const SHELL: [&str; 8] = [
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "NotifyIconOverflowWindow",
    "TopLevelWindowForOverflowXamlIsland",
    "XamlExplorerHostIslandWindow",
    "Windows.UI.Core.CoreWindow",
];

pub fn area(left: i32, top: i32, right: i32, bottom: i32) -> Area {
    Area { left, top, right, bottom }
}

/// A window in it.
#[derive(Clone, Debug)]
pub struct Pane {
    pub id: isize,
    pub title: String,
    pub area: Area,
    pub program: u32,
    pub owner: isize,
    /// "window", "menu", "own frame", "click-through" or "ghost"
    pub look: String,
    pub kind: String,
    pub app: String,
    pub shade: u8,
    pub enabled: bool,
    pub minimized: bool,
    pub on_top: bool,
    /// By name, with their places inside of it.
    pub controls: Vec<(String, (i32, i32))>,
    /// It shows them, but does not tell their names yet.
    pub silent: bool,
    /// What the text recognition finds: a text with its place and its size.
    pub words: Vec<(String, [i32; 4])>,
}

impl Pane {
    pub fn new(id: isize, title: &str, area: Area, program: u32) -> Pane {
        Pane {
            id,
            title: title.into(),
            area,
            program,
            owner: 0,
            look: "window".into(),
            kind: "App".into(),
            app: "app".into(),
            shade: 90,
            enabled: true,
            minimized: false,
            on_top: false,
            controls: vec![],
            silent: false,
            words: vec![],
        }
    }

    pub fn with(mut self, controls: &[(&str, i32, i32)]) -> Pane {
        self.controls = controls.iter().map(|(name, x, y)| (name.to_string(), (*x, *y))).collect();
        self
    }

    fn holds(&self, x: f64, y: f64) -> bool {
        !self.minimized && self.area.holds(x, y)
    }

    fn is_solid(&self) -> bool {
        !["click-through", "ghost"].contains(&self.look.as_str())
    }

    fn is_ours(&self) -> bool {
        ["LightTravel", "LightTravel Canvas"].contains(&self.title.trim()) && self.kind.starts_with("Qt")
    }

    fn takes_clicks(&self) -> bool {
        !self.minimized && self.look != "click-through" && !self.is_ours()
    }

    fn stands_alone(&self) -> bool {
        self.look == "window" || self.look != "menu" && self.owner == 0 && !self.title.trim().is_empty()
    }

    fn hides(&self) -> bool {
        let see_through = self.look == "click-through" || self.look == "menu" && !SHELL.contains(&self.kind.as_str());
        !self.minimized && !see_through
    }
}

/// The windows from front to back, and what Windows says about the person.
#[derive(Default)]
pub struct Desktop {
    pub panes: Vec<Pane>,
    pub front: isize,
    /// 1: the computer is locked. 2 to 4: they play or watch something. 5: they can be spoken to.
    pub notices: i32,
    /// Where windows were before they stepped aside, and what was in front of them.
    aside: Vec<(isize, Area, isize)>,
}

fn uncovered(area: Area, screen: Area, solid: &[Area]) -> i64 {
    let mut parts = vec![Area {
        left: area.left.max(screen.left),
        top: area.top.max(screen.top),
        right: area.right.min(screen.right),
        bottom: area.bottom.min(screen.bottom),
    }];
    let full = |a: &Area| a.left < a.right && a.top < a.bottom;
    parts.retain(full);
    for s in solid {
        let mut rest = vec![];
        for p in parts {
            let (x1, y1) = (p.left.max(s.left), p.top.max(s.top));
            let (x2, y2) = (p.right.min(s.right), p.bottom.min(s.bottom));
            if x1 >= x2 || y1 >= y2 {
                rest.push(p);
                continue;
            }
            let around = [
                Area { bottom: y1, ..p },
                Area { top: y2, ..p },
                Area { left: p.left, top: y1, right: x1, bottom: y2 },
                Area { left: x2, top: y1, right: p.right, bottom: y2 },
            ];
            rest.extend(around.into_iter().filter(full));
        }
        parts = rest;
    }
    parts.iter().map(|p| i64::from(p.width()) * i64::from(p.height())).sum()
}

const SCREEN: Area = Area { left: 0, top: 0, right: WIDTH, bottom: HEIGHT };

impl Desktop {
    pub fn find(&self, id: isize) -> Option<&Pane> {
        self.panes.iter().find(|p| p.id == id)
    }

    pub fn pane(&mut self, id: isize) -> &mut Pane {
        self.panes.iter_mut().find(|p| p.id == id).unwrap()
    }

    pub fn raise(&mut self, id: isize) {
        self.panes.sort_by_key(|p| (!p.on_top, p.id != id));
        self.front = id;
    }

    pub fn open(&mut self, pane: Pane) {
        self.front = pane.id;
        self.panes.insert(0, pane);
    }

    pub fn close(&mut self, id: isize) {
        self.panes.retain(|p| p.id != id);
        self.front = self.panes.first().map_or(0, |p| p.id);
    }

    fn root(&self, mut id: isize) -> isize {
        while let Some(p) = self.find(id).filter(|p| p.owner != 0) {
            id = p.owner;
        }
        id
    }

    fn own(&self, id: isize) -> isize {
        if self.find(id).is_none_or(Pane::stands_alone) { id } else { self.root(id) }
    }

    fn open_ones(&self) -> impl Iterator<Item = &Pane> {
        let skipped = |title: &str| {
            let title = title.trim().to_lowercase();
            let shell = "program manager,windows input experience,default ime,msctfime ui,windows shell experience host,search,start";
            title.is_empty() || shell.split(',').any(|other| other == title)
        };
        self.panes.iter().filter(move |p| p.stands_alone() && !skipped(&p.title) && !p.is_ours())
    }

    fn hit(&self, x: f64, y: f64) -> isize {
        let (x, y) = (x.trunc(), y.trunc());
        self.panes.iter().find(|p| p.is_solid() && p.holds(x, y)).map_or(0, |p| p.id)
    }

    fn at(&self, x: f64, y: f64) -> isize {
        let hit = self.hit(x, y);
        if self.find(hit).is_some_and(Pane::takes_clicks) {
            return hit;
        }
        self.showing().iter().find(|(_, area)| area.holds(x, y)).map_or(0, |(id, _)| *id)
    }

    fn showing(&self) -> Vec<(isize, Area)> {
        let mut found: Vec<(isize, Area)> = vec![];
        for p in self.panes.iter().filter(|p| p.takes_clicks()) {
            let a = p.area;
            let xs = [a.left + 3, (a.left + a.right).div_euclid(2), a.right - 4];
            let ys = [a.top + 3, (a.top + a.bottom).div_euclid(2), a.bottom - 4];
            let spots = xs.iter().flat_map(|x| ys.iter().map(move |y| (f64::from(*x), f64::from(*y))));
            let mut free = spots.filter(|(x, y)| !found.iter().any(|(_, other)| other.holds(*x, *y)));
            if free.any(|(x, y)| self.hit(x, y) == p.id) {
                found.push((p.id, a));
            }
        }
        found
    }

    /// The window itself, or the menu, list or dialog it has open at that place.
    fn part_at(&self, id: isize, x: f64, y: f64) -> isize {
        let Some(at) = self.panes.iter().position(|p| p.id == id) else { return id };
        let mut part = id;
        for above in self.panes[..at].iter().rev() {
            let same = above.program == self.panes[at].program && above.area.holds(x, y) && above.takes_clicks();
            let kind = above.kind.to_lowercase();
            if same
                && !(above.stands_alone() && self.root(above.id) != self.root(id))
                && !kind.contains("tooltip")
                && !kind.contains("shadow")
            {
                part = above.id;
            }
        }
        part
    }

    fn is_visible_at(&self, id: isize, x: f64, y: f64) -> bool {
        SCREEN.holds(x, y) && [id, self.part_at(id, x, y)].contains(&self.at(x, y))
    }

    fn share(&self, id: isize) -> f64 {
        let Some(at) = self.panes.iter().position(|p| p.id == id) else { return 0.0 };
        let solid: Vec<_> = self.panes[..at].iter().rev().filter(|p| p.hides()).map(|p| p.area).collect();
        let area = self.panes[at].area;
        let size = i64::from(area.width()) * i64::from(area.height());
        uncovered(area, SCREEN, &solid) as f64 / size.max(1) as f64
    }

    fn why_unseen(&self, id: isize) -> &'static str {
        match self.find(id) {
            None => "was closed",
            Some(p) if p.minimized => "is minimized",
            Some(_) => "",
        }
    }

    // --- pictures

    fn picture(&self, panes: &[&Pane], area: Area) -> Shot {
        static COUNT: AtomicU64 = AtomicU64::new(1);
        let (wide, high) = (area.width() as usize, area.height() as usize);
        let mut pixels = vec![20u8; wide * high * 4];
        // From the end when it is less than nothing. The recorded stories were drawn like that.
        let side = |at: i32, all: usize| (if at < 0 { at + all as i32 } else { at }).clamp(0, all as i32) as usize;
        let mut fill = |left: i32, top: i32, right: i32, bottom: i32, shade: u8| {
            let (left, right) = (side(left, wide), side(right, wide));
            for y in side(top, high)..side(bottom, high) {
                pixels[(y * wide + left.min(right)) * 4..(y * wide + right) * 4].fill(shade);
            }
        };
        for p in panes.iter().rev().filter(|p| !p.minimized && p.is_solid()) {
            let (x, y) = (p.area.left - area.left, p.area.top - area.top);
            fill(x.max(0), y.max(0), p.area.right - area.left, p.area.bottom - area.top, p.shade);
            for (n, (_, (cx, cy))) in p.controls.iter().enumerate() {
                fill(x + cx - 14, y + cy - 6, x + cx + 14, y + cy + 6, 150 + 7 * n as u8);
            }
        }
        if let [.., p] = panes
            && p.area == area
            && !pixels.is_empty()
        {
            pixels[3] = p.id as u8; // the byte that does not count says whose picture it is
        }
        let image = Arc::new(Image::new(pixels, wide, high));
        Shot { image, left: area.left, top: area.top, number: COUNT.fetch_add(1, SeqCst), at: 0.0 }
    }

    fn screen(&self) -> Shot {
        let mut shot = self.picture(&self.panes.iter().collect::<Vec<_>>(), SCREEN);
        if let Some(last) = self.panes.last()
            && last.area == SCREEN
        {
            // No single window has words in a picture of all of them.
            let mut pixels: Vec<u8> = shot.view().all().flatten().copied().collect();
            pixels[3] = 20;
            shot.image = Arc::new(Image::new(pixels, WIDTH as usize, HEIGHT as usize));
        }
        shot
    }

    pub fn window(&self, id: isize) -> Result<Shot, Unseen> {
        let why = self.why_unseen(id);
        let Some(p) = self.find(id).filter(|_| why.is_empty()) else {
            let hint = " Use focus to bring it back, or call look with window \"screen\" to see everything.";
            return Err(Unseen { text: format!("“{id}” {why}."), hint: hint.into() });
        };
        // Its open menus are in the picture, too.
        let menus = self.panes.iter().filter(|m| m.look == "menu" && m.program == p.program);
        Ok(self.picture(&menus.chain([p]).collect::<Vec<_>>(), p.area))
    }
}

/// What the hands were asked to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Did {
    Click(isize, (i32, i32), String, u32),
    HoldButton(isize, (i32, i32), f64),
    Write(isize, String),
    Press(isize, Vec<String>),
    Tap(isize, Vec<String>),
    HoldFor(isize, Vec<String>, f64),
    Scroll(isize, (i32, i32), String, i32),
    Drag(isize, (i32, i32), isize, (i32, i32)),
    Draw(isize, Vec<(i32, i32)>),
    /// A tab, which is what the eyes do.
    Choose(isize, String),
}

type Happens = Box<dyn FnMut(&mut Desktop, &Did) -> Result<Way, No> + Send>;
type Opens = Box<dyn FnMut(&mut Desktop, &str) -> Opened + Send>;
type Chooses = Box<dyn FnMut(&mut Desktop, &str) -> &'static str + Send>;
type Reacts = Box<dyn FnMut(&mut dyn FnMut(i32, i32, Option<&Item>) -> Result<bool, Refused>) -> Run + Send>;
type Plays = Box<dyn FnMut(&Script, &mut Map, &AtomicBool) -> Played + Send>;

/// What the person does with a question.
pub enum Does {
    Say(Answer),
    Pause,
    Stop,
}

/// What a test can change while it runs.
#[derive(Default)]
pub struct Said {
    pub did: Vec<Did>,
    pub commands: Vec<Command>,
    /// What the person answers, one after the other. Without an answer they do not even look.
    pub answers: VecDeque<Does>,
    pub asked: Vec<(String, String)>,
    pub pages: Vec<String>,
    /// What each reflex and each program began with.
    pub given: Vec<Value>,
    pub last_used: (isize, f64),
    pub since_used: f64,
    pub busy_elsewhere: bool,
    pub is_busy: bool,
    pub readings: usize,
    pub kept: usize,
    /// Pages in tabs of the windows of browsers.
    pub tabs: Vec<(isize, Vec<String>)>,
    /// What the browser is called that they use.
    pub browser: String,
}

/// This computer, made up.
pub struct Fake {
    pub desktop: Arc<Mutex<Desktop>>,
    pub said: Mutex<Said>,
    pub happens: Mutex<Option<Happens>>,
    /// And right after that, before the hands are done. Nothing is held then.
    pub then: Mutex<Vec<Box<dyn FnOnce() + Send>>>,
    pub opens: Mutex<Option<Opens>>,
    pub chooses: Mutex<Option<Chooses>>,
    pub reacts: Mutex<Option<Reacts>>,
    pub plays: Mutex<Option<Plays>>,
    /// Before each picture of a window.
    pub blinks: Mutex<Option<Box<dyn FnMut(&mut Desktop) + Send>>>,
    pub desk: Mutex<Weak<Desk>>,
    pub gone: AtomicBool,
    pub assistant: AtomicBool,
    pub flags: Mutex<Vec<Arc<AtomicBool>>>,
    /// What keys_in() and powers() say in a recorded story.
    pub known: Mutex<Option<(Vec<String>, String)>>,
    pub loose: AtomicU32,
    pub threads: Mutex<Vec<JoinHandle<()>>>,
    pub hurry: AtomicU32,
    start: Instant,
}

struct Watching(Arc<Mutex<Desktop>>, isize, Weak<Fake>);

impl Eye for Watching {
    fn grab(&self) -> Result<Shot, Unseen> {
        let fake = self.2.upgrade().unwrap();
        let mut desktop = locked(&self.0);
        if self.1 == 0 {
            return Ok(Shot { at: fake.now(), ..desktop.screen() });
        }
        if let Some(blink) = &mut *locked(&fake.blinks) {
            blink(&mut desktop);
        }
        Ok(Shot { at: fake.now(), ..desktop.window(self.1)? })
    }
    fn wake(&self, action: &mut dyn FnMut() -> bool) -> bool {
        action()
    }
}

impl Fake {
    pub fn new(panes: Vec<Pane>) -> Arc<Fake> {
        let front = panes.first().map_or(0, |p| p.id);
        let desktop = Desktop { panes, front, notices: 5, aside: vec![] };
        let said = Said { last_used: (0, 999.0), since_used: 999.0, ..Said::default() };
        Arc::new(Fake {
            desktop: Arc::new(Mutex::new(desktop)),
            said: Mutex::new(said),
            happens: Mutex::default(),
            then: Mutex::default(),
            opens: Mutex::default(),
            chooses: Mutex::default(),
            reacts: Mutex::default(),
            plays: Mutex::default(),
            blinks: Mutex::default(),
            desk: Mutex::default(),
            gone: AtomicBool::new(false),
            assistant: AtomicBool::new(false),
            flags: Mutex::default(),
            known: Mutex::default(),
            loose: AtomicU32::new(0),
            threads: Mutex::default(),
            hurry: AtomicU32::new(HURRY),
            start: Instant::now(),
        })
    }

    pub fn desk(self: &Arc<Fake>, judge: bool, limits: Limits) -> Arc<Desk> {
        let parts = Parts {
            bar: self.clone(),
            windows: self.clone(),
            eyes: Arc::new(Eyeing(self.clone())),
            body: self.clone(),
            reflexes: self.clone(),
            judge: judge.then(|| Arc::new(Gemini) as Arc<dyn Judge>),
        };
        let desk = Desk::new(parts, Arc::default(), Arc::new(Audit::at(&PathBuf::from(":memory:"))), None, limits);
        *locked(&self.desk) = Arc::downgrade(&desk);
        desk
    }

    pub fn now(&self) -> f64 {
        100.0 + self.start.elapsed().as_secs_f64() * f64::from(self.hurry.load(SeqCst))
    }

    pub fn windows(&self) -> MutexGuard<'_, Desktop> {
        locked(&self.desktop)
    }

    pub fn said(&self) -> MutexGuard<'_, Said> {
        locked(&self.said)
    }

    pub fn did(&self) -> Vec<Did> {
        self.said().did.clone()
    }

    /// The window and the place of every click, as seen from inside of the window.
    pub fn clicked(&self) -> Vec<(isize, i32, i32)> {
        let (did, desktop) = (self.did(), self.windows());
        let inside = |did: &Did| match did {
            Did::Click(window, (x, y), ..) => {
                let area = desktop.find(*window)?.area;
                Some((*window, x - area.left, y - area.top))
            }
            _ => None,
        };
        did.iter().filter_map(inside).collect()
    }

    /// What the bar has been told about the AI at work.
    pub fn drives(&self) -> Vec<Drive> {
        let drive = |command: &Command| if let Command::Drive(drive) = command { Some(drive.clone()) } else { None };
        self.said().commands.iter().filter_map(drive).collect()
    }

    fn act(&self, did: Did) -> Result<Way, No> {
        self.said().did.push(did.clone());
        let done = match &mut *locked(&self.happens) {
            Some(happens) => happens(&mut self.windows(), &did),
            None => Ok(Way::Message),
        };
        let then = mem::take(&mut *locked(&self.then));
        then.into_iter().for_each(|one| one());
        done
    }

    pub fn lose_the_bar(&self) {
        self.gone.store(true, SeqCst);
        locked(&self.flags).iter().for_each(|flag| flag.store(true, SeqCst));
    }
}

impl Bar for Fake {
    fn send(&self, command: Command) {
        let mut said = self.said();
        let mut answered = None;
        if let Command::Drive(drive) = &command
            && !drive.question.is_empty()
        {
            said.asked.push((drive.question.clone(), drive.detail.clone()));
            answered = said.answers.pop_front().map(|does| (does, drive.id.clone()));
        }
        said.commands.push(command);
        drop(said);
        let desk = locked(&self.desk).upgrade();
        match (answered, desk) {
            (Some((Does::Say(answer), id)), Some(desk)) => desk.on_event(&Event::DriveAnswer { id, answer }),
            (Some((Does::Stop, _)), Some(desk)) => desk.on_event(&Event::DriveStop),
            (Some((Does::Pause, _)), Some(desk)) => {
                locked(&self.threads).push(thread::spawn(move || desk.escaped())); // which shows something, too
            }
            _ => {}
        }
    }
    fn act(&self, at: Option<(f64, f64)>, (w, h): (f64, f64), press: bool, kind: Kind) -> f64 {
        let (x, y) = at.unzip();
        Bar::send(self, Command::Act { kind, x, y, w, h, press, glide: 0.0 });
        0.0
    }
    fn is_there(&self) -> bool {
        !self.gone.load(SeqCst)
    }
    fn stops(&self, flag: Arc<AtomicBool>) {
        locked(&self.flags).push(flag);
    }
    fn is_assistant(&self) -> bool {
        self.assistant.load(SeqCst)
    }
}

fn all(ids: impl IntoIterator<Item = isize>) -> Vec<Window> {
    ids.into_iter().map(Window).collect()
}

impl Windows for Fake {
    fn list_top_windows(&self) -> Vec<Listed> {
        let desktop = self.windows();
        let large = |p: &&Pane| p.minimized || p.area.width() >= 60 && p.area.height() >= 40;
        let listed = |p: &Pane| Listed {
            window: Window(p.id),
            title: p.title.trim().into(),
            app: p.app.clone(),
            focused: p.id == desktop.front,
            minimized: p.minimized,
            maximized: false,
            area: p.area,
        };
        desktop.open_ones().filter(|p| p.look != "menu" && p.owner == 0).filter(large).map(listed).collect()
    }
    fn open_windows(&self) -> Vec<Window> {
        all(self.windows().open_ones().map(|p| p.id))
    }
    fn showing(&self) -> Vec<(Window, Area)> {
        self.windows().showing().into_iter().map(|(id, area)| (Window(id), area)).collect()
    }
    fn front_window(&self) -> Window {
        Window(self.windows().front)
    }
    fn front_app(&self) -> Window {
        let desktop = self.windows();
        let front = desktop.own(desktop.front);
        match desktop.find(front) {
            Some(p) if p.is_ours() => desktop.open_ones().next().map_or(Window::NONE, |p| Window(p.id)),
            _ if front == 0 => desktop.open_ones().next().map_or(Window::NONE, |p| Window(p.id)),
            _ => Window(front),
        }
    }
    fn root_window(&self, window: Window) -> Window {
        Window(self.windows().root(window.0))
    }
    fn own_window(&self, window: Window) -> Window {
        Window(self.windows().own(window.0))
    }
    fn dialog_of(&self, window: Window, now: &[Window], new: &[Window]) -> Window {
        let desktop = self.windows();
        let enabled = |id: isize| desktop.find(id).is_some_and(|p| p.enabled);
        let (root, waits) = (desktop.root(window.0), desktop.find(window.0).is_some_and(|p| !p.enabled));
        let mut mine = if waits { now } else { new }.iter().filter(|w| **w != window && desktop.root(w.0) == root);
        mine.find(|w| enabled(w.0)).copied().unwrap_or_default()
    }
    fn window_at(&self, x: f64, y: f64) -> Window {
        Window(self.windows().at(x, y))
    }
    fn is_visible_at(&self, window: Window, x: f64, y: f64) -> bool {
        self.windows().is_visible_at(window.0, x, y)
    }
    fn visible_share(&self, window: Window) -> f64 {
        self.windows().share(window.0)
    }
    fn title_of(&self, window: Window) -> String {
        self.windows().find(window.0).map_or(String::new(), |p| p.title.trim().into())
    }
    fn frame_of(&self, window: Window) -> Area {
        self.windows().find(window.0).map_or(Area::default(), |p| p.area)
    }
    fn program_of(&self, window: Window) -> u32 {
        self.windows().find(window.0).map_or(0, |p| p.program)
    }
    fn family_of(&self, process: u32) -> HashSet<u32> {
        [process].into()
    }
    fn why_unseen(&self, window: Window) -> String {
        self.windows().why_unseen(window.0).into()
    }
    fn is_open(&self, window: Window) -> bool {
        window.is_some() && self.windows().why_unseen(window.0).is_empty()
    }
    fn is_shell(&self, window: Window) -> bool {
        self.windows().find(window.0).is_some_and(|p| SHELL.contains(&p.kind.as_str()))
    }
    fn is_start_menu(&self, window: Window) -> bool {
        self.windows().find(window.0).is_some_and(|p| p.kind == "Windows.UI.Core.CoreWindow")
    }
    fn is_terminal(&self, window: Window, by_title: bool) -> bool {
        let desktop = self.windows();
        let consoles = ["ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS", "VirtualConsoleClass"];
        let none = Pane::new(0, "", Area::default(), 0);
        let (p, title) = (desktop.find(window.0).unwrap_or(&none), |p: &Pane| p.title.trim().to_owned());
        !window.is_some()
            || consoles.contains(&p.kind.as_str())
            || ["Run", "Executar"].contains(&title(p).as_str())
            || window.0 != 0 && p.id != 0 && names_a_terminal(&p.app)
            || by_title && names_a_terminal(&title(p))
    }
    fn is_locked(&self) -> bool {
        self.windows().notices == 1
    }
    fn taskbar(&self) -> Window {
        self.windows().panes.iter().find(|p| p.kind == "Shell_TrayWnd").map_or(Window::NONE, |p| Window(p.id))
    }
    fn in_full_screen(&self, but: &HashSet<u32>) -> bool {
        let desktop = self.windows();
        let Some(front) = desktop.find(desktop.root(desktop.front)) else { return false };
        let a = front.area;
        let fills = a.left <= 0 && a.top <= 0 && a.right >= WIDTH && a.bottom >= HEIGHT;
        !but.contains(&front.program) && !front.is_ours() && fills && (2..=4).contains(&desktop.notices)
    }
    fn raise_window(&self, window: Window) {
        self.windows().raise(window.0);
    }
    fn show_window(&self, window: Window, behind: Window) {
        let mut desktop = self.windows();
        desktop.pane(window.0).minimized = false;
        if behind.is_some() {
            let at = desktop.panes.iter().position(|p| p.id == window.0).unwrap();
            let pane = desktop.panes.remove(at);
            let to = desktop.panes.iter().position(|p| p.id == behind.0).map_or(0, |at| at + 1);
            desktop.panes.insert(to, pane);
        }
    }
}

/// The eyes hold the computer, because each thing that they look at has to find it again.
struct Eyeing(Arc<Fake>);

/// As _norm() does it for the letters that the tests use.
pub fn norm(text: &str) -> String {
    let plain = |c: char| match c.to_lowercase().next().unwrap_or(c) {
        'á' | 'à' | 'ã' | 'â' | 'ä' => 'a',
        'é' | 'ê' => 'e',
        'í' => 'i',
        'ó' | 'õ' | 'ô' | 'ö' => 'o',
        'ú' | 'ü' => 'u',
        'ç' => 'c',
        c => c,
    };
    let words: String = text.chars().map(plain).map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' }).collect();
    words.split(' ').filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ")
}

impl Eyes for Eyeing {
    fn now(&self) -> f64 {
        self.0.now()
    }
    fn look_at(&self, window: Window) -> Result<Arc<dyn Eye>, Unseen> {
        Ok(Arc::new(Watching(self.0.desktop.clone(), window.0, Arc::downgrade(&self.0))))
    }
    fn screen(&self) -> Arc<dyn Eye> {
        Arc::new(Watching(self.0.desktop.clone(), 0, Arc::downgrade(&self.0)))
    }
    fn settled(&self, eye: &dyn Eye, _: &Shot, _: f64, answers: &dyn Fn() -> bool) -> Result<Shot, Unseen> {
        self.0.loose.fetch_add(u32::from(!answers()), SeqCst);
        eye.grab()
    }
    fn controls(&self, window: Window) -> Vec<Control> {
        self.0.said().readings += 1;
        let desktop = self.0.windows();
        let Some(p) = desktop.find(window.0).filter(|p| !p.silent) else { return vec![] };
        let control = |(name, (x, y)): &(String, (i32, i32))| Control {
            kind: "button",
            name: name.clone(),
            area: area(p.area.left + x - 14, p.area.top + y - 6, p.area.left + x + 14, p.area.top + y + 6),
        };
        p.controls.iter().map(control).collect()
    }
    /// The names of the taskbar are the ones that its maker gave them.
    fn with_ids(&self, window: Window) -> Vec<(String, Control)> {
        self.controls(window).into_iter().map(|control| (control.name.clone(), control)).collect()
    }
    fn read(&self, picture: Picture) -> Vec<Item> {
        let desktop = self.0.windows();
        let whose = picture.rows().next().and_then(|row| row.first()).map_or(0, |pixel| pixel[3]);
        let Some(p) = desktop.panes.iter().find(|p| p.id as u8 == whose) else { return vec![] };
        let item = |(text, [x, y, w, h]): &(String, [i32; 4])| Item {
            kind: "text".into(),
            text: text.clone(),
            left: (*x).into(),
            top: (*y).into(),
            width: (*w).into(),
            height: (*h).into(),
            words: vec![],
        };
        p.words.iter().map(item).collect()
    }
    fn tabs(&self, window: Window) -> Vec<String> {
        self.0.said().tabs.iter().find(|(id, _)| *id == window.0).map_or(vec![], |(_, tabs)| tabs.clone())
    }
    fn choose(&self, window: Window, tab: &str) -> String {
        self.0.said().did.push(Did::Choose(window.0, tab.into()));
        match &mut *locked(&self.0.chooses) {
            Some(chooses) => chooses(&mut self.0.windows(), tab).into(),
            None => String::new(),
        }
    }
    fn meant(&self, title: &str, names: &[String]) -> Option<usize> {
        let wanted = title.trim().to_lowercase();
        let fits: [fn(&str, &str) -> bool; 3] = [|a, b| a == b, |a, b| a.starts_with(b), |a, b| a.contains(b)];
        let find = |fits: fn(&str, &str) -> bool| names.iter().position(|name| fits(&name.to_lowercase(), &wanted));
        if wanted.is_empty() { None } else { fits.into_iter().find_map(find) }
    }
    fn norm(&self, text: &str) -> String {
        norm(text)
    }
    fn small(&self, shot: &Shot, most_wide: usize) -> Image {
        let (wide, high) = (shot.width(), shot.height());
        if wide <= most_wide {
            return Image::of(shot.view());
        }
        let new = ((high as f64 * (most_wide as f64 / wide as f64)) as usize).max(1);
        let pixel = |x: usize, y: usize| shot.view().row(y * high / new)[x * wide / most_wide];
        Image::new((0..new).flat_map(|y| (0..most_wide).flat_map(move |x| pixel(x, y))).collect(), most_wide, new)
    }
    fn in_square(&self, _: &Shot, side: usize) -> Image {
        Image::new(vec![128; side * side * 4], side, side)
    }
    fn side_by_side(&self, pictures: &[Picture], width: usize) -> Image {
        let (wide, high) = (pictures[0].width, pictures[0].height);
        let high = if wide > width { (high as f64 * (width as f64 / wide as f64)) as usize } else { high };
        let wide = pictures.len() * (wide.min(width) + 8) - 8;
        Image::new(vec![0; wide * high * 4], wide, high)
    }
    fn jpeg(&self, picture: Picture, quality: u8) -> Vec<u8> {
        vec![quality; picture.width * picture.height * usize::from(quality) / 1000]
    }
    fn base64(&self, data: &[u8]) -> String {
        format!("{} bytes", data.len())
    }
}

impl Body for Fake {
    fn browser_name(&self) -> String {
        self.said().browser.clone()
    }
    fn set_home(&self, _: &HashSet<u32>) {}
    fn click(&self, window: Window, at: (i32, i32), button: &str, count: u32) -> Result<Way, No> {
        Fake::act(self, Did::Click(window.0, at, button.into(), count))
    }
    fn hold_button(&self, window: Window, at: (i32, i32), seconds: f64) -> Result<Way, No> {
        Fake::act(self, Did::HoldButton(window.0, at, seconds))
    }
    fn write(&self, window: Window, text: &str) -> Result<Way, No> {
        Fake::act(self, Did::Write(window.0, text.into()))
    }
    fn press(&self, window: Window, keys: &[String]) -> Result<Way, No> {
        Fake::act(self, Did::Press(window.0, keys.into()))
    }
    fn tap(&self, window: Window, keys: &[String]) -> Result<Way, No> {
        Fake::act(self, Did::Tap(window.0, keys.into()))
    }
    fn hold_for(&self, window: Window, keys: &[String], seconds: f64) -> Result<(), No> {
        Fake::act(self, Did::HoldFor(window.0, keys.into(), seconds)).map(drop)
    }
    fn let_go(&self, window: Window) {
        self.said().did.push(Did::Press(window.0, vec![]));
    }
    fn scroll(&self, window: Window, at: (i32, i32), direction: &str, amount: i32) -> Result<Way, No> {
        Fake::act(self, Did::Scroll(window.0, at, direction.into(), amount))
    }
    fn drag(&self, window: Window, from: (i32, i32), onto: Window, to: (i32, i32)) -> Result<Way, No> {
        Fake::act(self, Did::Drag(window.0, from, onto.0, to))
    }
    fn draw(&self, window: Window, way: &[Step], seen: &mut dyn FnMut(i32, i32)) -> Result<Way, No> {
        way.iter().for_each(|(x, y, _)| seen(*x, *y));
        Fake::act(self, Did::Draw(window.0, way.iter().map(|(x, y, _)| (*x, *y)).collect()))
    }
    /// Only straight on.
    fn way_along(&self, points: &[(f64, f64)], _: bool) -> Vec<Step> {
        let round = |side: f64| side.round_ties_even() as i32;
        let mut way = vec![(round(points[0].0), round(points[0].1), 0.0)];
        for both in points.windows(2) {
            let ((ax, ay), (bx, by)) = (both[0], both[1]);
            let steps = (((bx - ax).hypot(by - ay) / 30.0).ceil() as usize).max(1);
            way.extend((1..=steps).map(|n| {
                let t = n as f64 / steps as f64;
                (round(ax + (bx - ax) * t), round(ay + (by - ay) * t), 0.0)
            }));
        }
        way
    }
    fn open_app(&self, target: &str) -> Opened {
        match &mut *locked(&self.opens) {
            Some(opens) => opens(&mut self.windows(), target),
            None => Opened::default(),
        }
    }
    fn open_page(&self, address: &str) {
        self.said().pages.push(address.into());
    }
    fn is_their_turn(&self, _: Window) -> bool {
        false
    }
    fn must_wait(&self) -> bool {
        false
    }
    fn wait_turn(&self, _: Window) -> Result<(), No> {
        Ok(())
    }
    fn busy_elsewhere(&self, _: Window) -> bool {
        self.said().busy_elsewhere
    }
    fn last_used(&self) -> (Window, f64) {
        let (window, ago) = self.said().last_used;
        (Window(window), ago)
    }
    fn since_used(&self, _: Window) -> f64 {
        self.said().since_used
    }
    fn stop_watching(&self) {}
    fn rescue(&self) {}
    fn answers(&self, _: Window) -> bool {
        !self.said().is_busy
    }
    fn caret_of(&self, _: Window) -> Option<(i32, i32)> {
        None
    }
    /// A page that nobody can see sleeps, so a line of it stays in sight. There is only this one screen.
    fn keep(&self, window: Window) -> Result<bool, Unseen> {
        self.said().kept += 1;
        let mut desktop = self.windows();
        let sleeps = desktop.find(window.0).is_some_and(|p| p.kind.starts_with("Chrome_"));
        if !sleeps || desktop.share(window.0) > 0.0 {
            return Ok(false);
        }
        let at = desktop.panes.iter().position(|p| p.id == window.0).unwrap();
        let mut pane = desktop.panes.remove(at);
        let (cover, wide, high) = (desktop.panes[at - 1].id, pane.area.width(), pane.area.height());
        desktop.aside.push((pane.id, pane.area, cover));
        pane.area = area(2 - wide, HEIGHT - 2, 2, HEIGHT - 2 + high);
        desktop.panes.insert(0, pane);
        Ok(true)
    }
    fn back(&self, window: Window, front: bool) {
        let mut desktop = self.windows();
        let (back, stay): (Vec<_>, Vec<_>) =
            std::mem::take(&mut desktop.aside).into_iter().partition(|(id, ..)| !window.is_some() || *id == window.0);
        desktop.aside = stay;
        for (id, area, cover) in back {
            let Some(at) = desktop.panes.iter().position(|p| p.id == id) else { continue };
            let mut pane = desktop.panes.remove(at);
            pane.area = area;
            let behind = desktop.panes.iter().position(|p| p.id == cover).filter(|_| !front);
            desktop.panes.insert(behind.map_or(0, |at| at + 1), pane);
        }
    }
}

struct Gemini;

impl Judge for Gemini {
    fn name(&self) -> &str {
        "Gemini"
    }
    fn warm(&self) {}
    fn pick(&self, _: &str, _: &str, _: &[String]) -> Result<Choice, Trouble> {
        unreachable!()
    }
    fn pairs(&self, _: &str, _: &str, _: &[String], _: &Apart) -> Result<Choice, Trouble> {
        unreachable!()
    }
    fn find(&self, _: &str, _: &Ruler) -> Result<Choice, Trouble> {
        unreachable!()
    }
    fn answer(&self, _: &str, _: &[String], _: &Ruler) -> Result<Choice, Trouble> {
        unreachable!()
    }
}

impl Reflexes for Fake {
    fn on_sight(&self, sight: Sight, find: Find, act: Act, limits: Bounds) -> Result<Run, Unseen> {
        let (now, (left, top, right, bottom)) = (sight.eye.grab()?, sight.part);
        let thing = find(now.view().part(left, top, right, bottom), &mut vec![], 0.0).map(|thing| thing.spot);
        self.said().given.push(json!(["sight", sight.part, limits.times, limits.seconds, thing]));
        Ok(locked(&self.reacts).as_mut().map_or(Run::default(), |reacts| reacts(act)))
    }
    fn by_rule(&self, sight: Sight, rule: &Rule, act: Act, limits: Bounds) -> Result<Run, Unseen> {
        let by = if rule.see { "pictures" } else { "words" };
        let Rule { text, guess, pairs, .. } = rule;
        self.said().given.push(json!([by, sight.part, limits.times, limits.seconds, text, guess, pairs]));
        Ok(locked(&self.reacts).as_mut().map_or(Run::default(), |reacts| reacts(act)))
    }
    fn play(&self, script: &Script, memory: &mut Map, start: Start) -> Result<Played, Unseen> {
        let Start { window, scale, origin, seconds, judge, sight, part, shown, .. } = &start;
        let mut keys = start.keys.clone();
        keys.sort();
        let thinks = judge.is_some();
        let given = json!(["program", window.0, scale, origin, keys, seconds, thinks, sight.part, part, shown]);
        self.said().given.push(given);
        Ok(locked(&self.plays).as_mut().map_or(Played::default(), |plays| plays(script, memory, start.stop)))
    }
    /// Those that stand in it as texts, but only the keys that the tests use.
    fn keys_in(&self, script: &Script) -> Vec<String> {
        if let Some((keys, _)) = &*locked(&self.known) {
            return keys.clone();
        }
        let known = ["left", "right", "up", "down", "space", "enter", "delete"];
        let is_key =
            |text: &&String| known.contains(&text.as_str()) || text.chars().count() == 1 && text.chars().all(is_letter);
        script.texts.iter().filter(is_key).cloned().collect()
    }
    fn powers(&self, script: &Script) -> String {
        if let Some((_, powers)) = &*locked(&self.known) {
            return powers.clone();
        }
        let (keys, clicks) = (self.keys_in(script), script.names.iter().any(|name| &**name == "click"));
        let keys: Vec<_> = keys.iter().map(|key| crate::asked::capitalized(key)).collect();
        match (keys.is_empty(), clicks) {
            (true, true) => "It can click.".into(),
            (true, false) => "It only looks.".into(),
            (false, _) => format!("It can press {}.", keys.join(", ")),
        }
    }
}

/// A desk on a made-up desktop: a form in front, and a chat behind it on the right.
pub struct Stage {
    pub fake: Arc<Fake>,
    pub desk: Arc<Desk>,
    pub session: Session,
}

pub const FORM: [(&str, i32, i32); 3] = [("Save", 30, 18), ("Send", 80, 18), ("Name", 50, 48)];

impl Stage {
    pub fn new() -> Stage {
        Stage::with(false, |_| ())
    }

    pub fn with(judge: bool, change: impl FnOnce(&mut Limits)) -> Stage {
        let form = Pane { app: "form".into(), ..Pane::new(1, "Form", area(100, 60, 400, 260), 1).with(&FORM) };
        let chat = Pane::new(2, "Chat", area(300, 40, 620, 300), 2).with(&[("Reply", 280, 200)]);
        let chat = Pane { shade: 60, app: "chat".into(), ..chat };
        let mut limits = Limits { soon: 60.0, plan: 9999.0, ..LIMITS };
        change(&mut limits);
        let fake = Fake::new(vec![form, chat]);
        let (desk, session) = (fake.desk(judge, limits), Session::new("Claude", HashSet::new()));
        session.allow();
        Stage { fake, desk, session }
    }

    pub fn call(&self, tool: &str, args: Value) -> Result<Vec<Value>, String> {
        self.desk.call(&self.session, tool, &args).map_err(|Halt(text)| text)
    }

    /// What the AI reads, whether it went well or not.
    pub fn say(&self, tool: &str, args: Value) -> String {
        self.call(tool, args).map_or_else(|text| text, |content| content[0]["text"].as_str().unwrap().into())
    }

    pub fn act(&self, steps: Value) -> String {
        self.say("act", serde_json::json!({"steps": steps}))
    }

    pub fn answer(&self, answers: &[Answer]) {
        self.fake.said().answers.extend(answers.iter().map(|answer| Does::Say(*answer)));
    }

    /// Something that happens each time when the hands do something.
    pub fn when(&self, mut happens: impl FnMut(&mut Desktop, &Did) + Send + 'static) {
        *locked(&self.fake.happens) = Some(Box::new(move |desktop, did| {
            happens(desktop, did);
            Ok(Way::Message)
        }));
    }

    /// What the bar has been asked to draw last.
    pub fn drawn(&self) -> Vec<talk::Item> {
        let items =
            |command: &Command| if let Command::Draw { items, .. } = command { Some(items.clone()) } else { None };
        self.fake.said().commands.iter().rev().find_map(items).unwrap_or_default()
    }
}

/// What a program leaves, for a test that only wants to change a little of it.
pub fn played(change: impl FnOnce(&mut Played)) -> Played {
    let mut played = Played::default();
    change(&mut played);
    played
}
