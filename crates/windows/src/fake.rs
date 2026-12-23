// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! A made-up desktop. It answers what Windows would, so that tests run through the real logic. Its time only passes
//! while somebody waits for it, so nothing depends on how fast the computer is. From tests/fake_windows.py.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::{Area, Desktop, NOT_ON_TOP, ON_TOP, Show, Window};

pub const WIDTH: i32 = 640;
pub const HEIGHT: i32 = 360;
pub const BEGAN: f64 = 1000.0; // seconds that this computer has been on
pub const INSIDE: isize = 1 << 20; // the number of a window plus this is the one inside it

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Look {
    #[default]
    Window,
    Menu,
    /// It paints its title bar itself.
    OwnFrame,
    ClickThrough,
    /// It lies there, but nobody can see or click it.
    Ghost,
}

/// One made-up window.
#[derive(Clone, Debug, Default)]
pub struct Pane {
    pub id: isize,
    pub title: &'static str,
    pub area: Area,
    pub program: u32,
    pub owner: isize,
    pub look: Look,
    pub kind: &'static str,
    pub app: &'static str,
    pub disabled: bool,
    pub minimized: bool,
    /// Of all windows that are not.
    pub on_top: bool,
    /// What the window inside it is called.
    pub inside: &'static str,
    /// What Lightsuit has left on it.
    pub notes: HashMap<String, i64>,
}

impl Pane {
    pub fn new(id: isize, title: &'static str, area: (i32, i32, i32, i32)) -> Pane {
        let (left, top, right, bottom) = area;
        let area = Area { left, top, right, bottom };
        Pane { id, title, area, program: 1, kind: "App", app: "app", ..Default::default() }
    }

    pub fn titled(self, title: &'static str) -> Pane {
        Pane { title, ..self }
    }
}

pub struct State {
    /// From front to back.
    pub panes: Vec<Pane>,
    pub front: isize,
    /// And the room on each of them.
    pub screens: Vec<(Area, Area)>,
    /// An app that runs as administrator is in front.
    pub is_closed_off: bool,
    /// Windows would show them.
    pub notices: i32,
    pub programs: Vec<(u32, u32, String)>,
    /// Which window was in front each time that an input did nothing.
    pub nothings: Vec<isize>,
    now: f64,
    later: Vec<(f64, Box<dyn FnOnce() + Send>)>,
}

impl State {
    fn index(&self, id: isize) -> Option<usize> {
        let id = if id > INSIDE { id - INSIDE } else { id };
        self.panes.iter().position(|pane| pane.id == id)
    }
}

pub struct Made(Mutex<State>);

impl Made {
    pub fn new(panes: impl IntoIterator<Item = Pane>) -> Arc<Made> {
        let panes: Vec<Pane> = panes.into_iter().collect();
        let front = panes.first().map_or(0, |pane| pane.id);
        Arc::new(Made(Mutex::new(State {
            panes,
            front,
            screens: vec![(Area::new(0, 0, WIDTH, HEIGHT), Area::new(0, 0, WIDTH, HEIGHT - 20))],
            is_closed_off: false,
            notices: 5,
            programs: vec![],
            nothings: vec![],
            now: BEGAN,
            later: vec![],
        })))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    /// To look at everything or to change it.
    pub fn with<T>(&self, use_: impl FnOnce(&mut State) -> T) -> T {
        use_(&mut self.state())
    }

    /// As it is now. A window that is not there has nothing.
    pub fn pane(&self, id: isize) -> Pane {
        let state = self.state();
        state.index(id).map_or_else(Pane::default, |i| state.panes[i].clone())
    }

    pub fn change(&self, id: isize, how: impl FnOnce(&mut Pane)) {
        let mut state = self.state();
        if let Some(i) = state.index(id) {
            how(&mut state.panes[i]);
        }
    }

    pub fn front(&self) -> isize {
        self.state().front
    }

    pub fn raise(&self, id: isize) {
        let mut state = self.state();
        state.panes.sort_by_key(|pane| (!pane.on_top, pane.id != id));
        state.front = id;
    }

    pub fn open(&self, pane: Pane) {
        let mut state = self.state();
        state.front = pane.id;
        state.panes.insert(0, pane);
    }

    pub fn shut(&self, id: isize) {
        let mut state = self.state();
        state.panes.retain(|pane| pane.id != id);
        state.front = state.panes.first().map_or(0, |pane| pane.id);
    }

    /// Their numbers, from front to back.
    pub fn order(&self) -> Vec<isize> {
        self.state().panes.iter().map(|pane| pane.id).collect()
    }

    /// Something that happens by itself after so many seconds.
    pub fn later(&self, seconds: f64, what: impl FnOnce() + Send + 'static) {
        let mut state = self.state();
        let when = state.now + seconds;
        state.later.push((when, Box::new(what)));
    }
}

fn shown(pane: &Pane) -> bool {
    !matches!(pane.look, Look::ClickThrough | Look::Ghost) && !pane.minimized
}

impl Desktop for Made {
    fn stack(&self) -> Vec<Window> {
        self.order().into_iter().map(Window).collect()
    }
    fn owner(&self, window: Window) -> Window {
        Window(self.pane(window.0).owner)
    }
    fn holder(&self, window: Window) -> Window {
        if window.0 > INSIDE { Window(window.0 - INSIDE) } else { window }
    }
    fn root(&self, window: Window) -> Window {
        let mut window = self.holder(window);
        while self.owner(window).is_some() {
            window = self.owner(window);
        }
        window
    }
    fn under(&self, x: i32, y: i32) -> Window {
        let state = self.state();
        let there = |pane: &&Pane| shown(pane) && pane.area.holds(x as f64, y as f64);
        Window(state.panes.iter().find(there).map_or(0, |pane| pane.id))
    }
    fn find(&self, inside: Window, class: &str) -> Window {
        let state = self.state();
        let found = state.panes.iter().find(|pane| !inside.is_some() && pane.kind == class);
        Window(found.map_or(0, |pane| pane.id))
    }
    fn parts(&self, window: Window) -> Vec<Window> {
        if self.pane(window.0).inside.is_empty() { vec![] } else { vec![Window(window.0 + INSIDE)] }
    }
    fn front(&self) -> Window {
        Window(self.front())
    }
    fn set_front(&self, window: Window) -> bool {
        let can = !self.state().is_closed_off;
        if can {
            self.raise(window.0);
        }
        can
    }
    fn send_nothing(&self) {
        let mut state = self.state();
        let front = state.front;
        state.nothings.push(front);
    }

    fn exists(&self, window: Window) -> bool {
        self.pane(window.0).id != 0
    }
    fn is_visible(&self, window: Window) -> bool {
        self.exists(window)
    }
    fn is_minimized(&self, window: Window) -> bool {
        self.pane(window.0).minimized
    }
    fn is_maximized(&self, _window: Window) -> bool {
        false
    }
    fn is_enabled(&self, window: Window) -> bool {
        !self.pane(window.0).disabled
    }
    fn is_cloaked(&self, _window: Window) -> bool {
        false
    }
    fn is_hung(&self, _window: Window) -> bool {
        false
    }
    fn shines_through(&self, _window: Window) -> bool {
        false
    }
    fn style(&self, window: Window) -> u32 {
        if self.pane(window.0).look == Look::Window { 0x00C0_0000 } else { 0 }
    }
    fn extra_style(&self, window: Window) -> u32 {
        let pane = self.pane(window.0);
        let look = match pane.look {
            Look::ClickThrough => 0x20,
            Look::Menu => 0x80,
            _ => 0,
        };
        look | if pane.on_top { 0x8 } else { 0 }
    }
    fn text(&self, window: Window) -> String {
        self.pane(window.0).title.into()
    }
    fn class(&self, window: Window) -> String {
        let pane = self.pane(window.0);
        if window.0 > INSIDE { pane.inside } else { pane.kind }.into()
    }
    fn outline(&self, window: Window) -> Area {
        self.pane(window.0).area
    }
    fn frame(&self, _window: Window) -> Option<Area> {
        None
    }

    fn show(&self, window: Window, how: Show) {
        self.change(window.0, |pane| pane.minimized = how == Show::Minimized);
    }
    fn place(&self, window: Window, spot: Option<(i32, i32)>, behind: Window) {
        let mut state = self.state();
        let Some(i) = state.index(window.0) else { return };
        let mut pane = state.panes.remove(i);
        if let Some((x, y)) = spot {
            pane.area = pane.area.moved(x - pane.area.left, y - pane.area.top);
        }
        if behind == ON_TOP || behind == NOT_ON_TOP {
            pane.on_top = behind == ON_TOP;
        }
        let mut at = if pane.on_top { 0 } else { state.panes.iter().filter(|other| other.on_top).count() };
        if behind.0 > 0
            && let Some(before) = state.index(behind.0)
        {
            at = before + 1;
            pane.on_top &= state.panes[before].on_top;
        }
        state.panes.insert(at, pane);
    }
    fn normal(&self, window: Window) -> (Area, bool) {
        (self.pane(window.0).area, false)
    }
    fn set_normal(&self, window: Window, area: Area) {
        self.change(window.0, |pane| pane.area = area);
    }
    fn close(&self, window: Window) {
        self.shut(window.0);
    }
    fn set_note(&self, window: Window, name: &str, note: i64) {
        self.change(window.0, |pane| {
            pane.notes.insert(name.into(), note);
            pane.notes.retain(|_, note| *note != 0);
        });
    }
    fn note(&self, window: Window, name: &str) -> i64 {
        self.pane(window.0).notes.get(name).copied().unwrap_or(0)
    }

    fn program(&self, window: Window) -> u32 {
        self.pane(window.0).program
    }
    fn app(&self, program: u32) -> String {
        let state = self.state();
        state.panes.iter().find(|pane| pane.program == program).map_or("", |pane| pane.app).into()
    }
    fn programs(&self) -> Vec<(u32, u32, String)> {
        self.state().programs.clone()
    }
    fn all_screens(&self) -> Vec<(Area, Area)> {
        self.state().screens.clone()
    }
    fn notices(&self) -> i32 {
        self.state().notices
    }

    fn now(&self) -> f64 {
        self.state().now
    }
    /// Whatever happens in the meantime happens now, in the right order.
    fn sleep(&self, seconds: f64) {
        let end = self.now() + seconds.max(0.0);
        loop {
            let mut state = self.state();
            let next = (0..state.later.len()).min_by(|a, b| state.later[*a].0.total_cmp(&state.later[*b].0));
            let Some(i) = next.filter(|i| state.later[*i].0 <= end) else {
                state.now = end;
                return;
            };
            let (when, what) = state.later.remove(i);
            state.now = state.now.max(when);
            drop(state);
            what();
        }
    }
}
