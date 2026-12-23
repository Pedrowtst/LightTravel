// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Keeps the window an AI works in awake while the person's own windows cover it. From awake.py.
//!
//! A browser puts a page to sleep once nobody can see any of it: it stops drawing, and clicks can get
//! lost. So do the many apps that are built like one. Such a window steps aside to a corner of the
//! screen, where a dot of it still shows, and goes back to its place as soon as it can. The person's
//! own windows are never touched.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;

use lightsuit_eyes::Unseen;
use lightsuit_windows::{Area, Desktop, NOT_ON_TOP, ON_TOP, Window, uncovered};

use crate::Tells;
use crate::computer::Computer;

pub const DOT: i32 = 2; // pixels of the window that stay on the screen, across and down
const NOTE: &str = "Lightsuit place"; // kept on the window itself, for when Lightsuit ends without a goodbye
const HALF: i64 = 1 << 20; // places left of the main screen or above it are negative

#[derive(Clone, Copy)]
struct Moved {
    place: (i32, i32), // where its outline was
    area: Area,        // what could be seen of it there
    behind: Window,    // the ordinary window that was right in front of it, if any
    there: (i32, i32), // where it is now
}

#[derive(Default)]
struct State {
    moved: Vec<(Window, Moved)>,
    sleepers: HashMap<(Window, u32), bool>,
    is_watched: bool,
}

struct Keeper {
    on: Arc<dyn Computer>,
    changed: Tells,
    home: Mutex<HashSet<u32>>, // the AI's own app may fill the screen
    state: Mutex<State>,
}

/// Works from any thread. changed() is called after a window has moved.
pub struct Awake(Arc<Keeper>);

fn open<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|broken| broken.into_inner())
}

impl Awake {
    pub fn new(changed: Tells) -> Awake {
        Awake::on(crate::sys::this_computer(), changed)
    }

    pub(crate) fn on(on: Arc<dyn Computer>, changed: Tells) -> Awake {
        Awake(Arc::new(Keeper { on, changed, home: Default::default(), state: Default::default() }))
    }

    pub fn set_home(&self, home: HashSet<u32>) {
        *open(&self.0.home) = home;
    }

    /// Call this before looking at a window or clicking in it. True when it just woke up.
    pub fn keep(&self, window: Window) -> Result<bool, Unseen> {
        let keeper = &self.0;
        let desk = keeper.on.desk();
        {
            let mut state = open(&keeper.state);
            for other in
                state.moved.iter().map(|(other, _)| *other).filter(|other| *other != window).collect::<Vec<_>>()
            {
                keeper.bring_back(&mut state, other, false);
            }
            if !keeper.sleeps(&mut state, window) || desk.visible_share(window) > 0.0 {
                return Ok(false);
            }
            if desk.in_full_screen(&open(&keeper.home)) {
                let text = format!(
                    "“{}” sleeps while the person uses something in full screen, such as a game or a film. \
                     Wait until they are done, or ask them.",
                    desk.title_of(window)
                );
                return Err(Unseen { text, hint: String::new() });
            }
            if !state.is_watched {
                // Without somebody who brings it back, it stays where it is.
                let its = keeper.clone();
                let watch = thread::Builder::new().name("lightsuit-awake".into()).spawn(move || its.watch());
                if watch.is_err() {
                    return Ok(false);
                }
                state.is_watched = true;
            }
            keeper.step_aside(&mut state, window);
        }
        (keeper.changed)();
        Ok(true)
    }

    /// Puts one window back in its place, or all of them for NONE. With front, the person wants it.
    pub fn back(&self, window: Window, front: bool) {
        let mut state = open(&self.0.state);
        let all: Vec<Window> = state.moved.iter().map(|(one, _)| *one).collect();
        for one in all.into_iter().filter(|one| *one == window || !window.is_some()) {
            self.0.bring_back(&mut state, one, front);
        }
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        self.back(Window::NONE, false);
    }
}

impl Keeper {
    fn bring_back(&self, state: &mut State, window: Window, front: bool) {
        if let Some(i) = state.moved.iter().position(|(one, _)| *one == window) {
            let (_, was) = state.moved.remove(i);
            put_back(self.on.desk(), window, was.place, was.there, was.behind, front);
        }
    }

    /// What the windows of browsers and their kin are called.
    fn sleeps(&self, state: &mut State, window: Window) -> bool {
        let desk = self.on.desk();
        *state.sleepers.entry((window, desk.program_of(window))).or_insert_with(|| {
            let all = std::iter::once(window).chain(desk.parts_of(window));
            all.map(|part| desk.class_of(part))
                .any(|class| class.starts_with("Chrome_") || class.starts_with("Mozilla"))
        })
    }

    fn step_aside(&self, state: &mut State, window: Window) {
        let desk = self.on.desk();
        let i = state.moved.iter().position(|(one, _)| *one == window).unwrap_or_else(|| {
            let place = desk.outline_of(window).corner();
            desk.write_note(window, NOTE, (place.0 as i64 + HALF) << 24 | (place.1 as i64 + HALF));
            let (area, behind) = (desk.frame_of(window), desk.nearest_cover(window));
            state.moved.push((window, Moved { place, area, behind, there: place }));
            state.moved.len() - 1
        });
        let (there, behind) = corner(desk, window);
        state.moved[i].1.there = there;
        desk.place_window(window, Some(there), ON_TOP);
        if behind != ON_TOP {
            desk.place_window(window, None, behind); // it stays in front of all ordinary windows
        }
    }

    fn watch(&self) {
        for beat in 1.. {
            self.on.desk().sleep(0.03);
            if self.look(beat) {
                return;
            }
        }
    }

    /// Brings windows back as soon as the person wants them, or could see them in their place. True when none is left.
    fn look(&self, beat: u32) -> bool {
        let desk = self.on.desk();
        let (changed, over) = {
            let mut state = open(&self.state);
            let before = state.moved.clone();
            for (window, was) in &before {
                if desk.front_window() == *window || !desk.is_open(*window) {
                    self.bring_back(&mut state, *window, true);
                } else if beat % 8 == 0 && (desk.in_full_screen(&open(&self.home)) || would_show(desk, *window, was)) {
                    self.bring_back(&mut state, *window, false);
                }
            }
            state.is_watched = !state.moved.is_empty();
            (state.moved.len() != before.len(), state.moved.is_empty())
        };
        if changed {
            (self.changed)();
        }
        over
    }
}

fn would_show(desk: &dyn Desktop, window: Window, was: &Moved) -> bool {
    let behind = still_open(desk, was.behind);
    let mut solid: Vec<Area> =
        desk.covers(behind.or(window)).into_iter().filter(|(one, _)| *one != window).map(|(_, area)| area).collect();
    if behind.is_some() {
        solid.push(desk.frame_of(behind));
    }
    desk.screens().iter().any(|(screen, _)| uncovered(was.area, *screen, &solid) > 0)
}

/// Puts back what a Lightsuit that ended without a goodbye has left in a corner.
pub fn rescue_on(desk: &dyn Desktop) {
    for window in desk.top_windows() {
        let note = desk.note_on(window, NOTE);
        if note != 0 {
            let place = (((note >> 24) - HALF) as i32, ((note & 0xFF_FFFF) - HALF) as i32);
            put_back(desk, window, place, desk.spot_of(window), desk.front_window(), false);
        }
    }
}

/// The window that was right in front of ours, or the front one when that is gone.
fn still_open(desk: &dyn Desktop, behind: Window) -> Window {
    if behind.is_some() && !desk.is_open(behind) { desk.front_window() } else { behind }
}

fn put_back(desk: &dyn Desktop, window: Window, place: (i32, i32), there: (i32, i32), behind: Window, front: bool) {
    let (why, now) = (desk.why_unseen(window), desk.spot_of(window));
    if why == "was closed" {
        return;
    }
    desk.place_window(window, None, NOT_ON_TOP); // an ordinary window again, still in the corner
    if why == "is minimized" {
        desk.move_minimized(window, place.0 - there.0, place.1 - there.1);
    } else {
        let behind = if front { Window::NONE } else { still_open(desk, behind) };
        let behind = if behind == window { Window::NONE } else { behind };
        // Somebody may have moved it in the meantime. Then it stays where they want it.
        desk.place_window(window, (now == there).then_some(place), behind);
    }
    desk.write_note(window, NOTE, 0);
}

/// Where as little of a window as possible shows, but not nothing, and what to put it behind.
///
/// The lower corners come first, because people throw their mouse into the upper ones, and the
/// left one before the right one, because of the scroll bars there.
fn corner(desk: &dyn Desktop, window: Window) -> ((i32, i32), Window) {
    let ((x, y), area) = (desk.outline_of(window).corner(), desk.frame_of(window));
    let (width, height) = (area.width(), area.height());
    let mut everywhere = desk.screens();
    everywhere.sort_by_key(|(screen, _)| -uncovered(area, *screen, &[])); // its own first
    for behind in [desk.taskbar(), ON_TOP].into_iter().filter(|window| window.is_some()) {
        let mut solid = vec![];
        if behind != ON_TOP {
            solid.push(desk.frame_of(behind));
            solid.extend(desk.covers(behind).into_iter().filter(|(one, _)| *one != window).map(|(_, area)| area));
        }
        let mut best = None;
        for (_, room) in &everywhere {
            for to_y in [room.bottom - DOT, room.top + DOT - height] {
                for to_x in [room.left + DOT - width, room.right - DOT] {
                    let there = Area::new(to_x, to_y, to_x + width, to_y + height);
                    let shows: i64 = everywhere.iter().map(|(screen, _)| uncovered(there, *screen, &solid)).sum();
                    if shows > 0 && best.is_none_or(|(least, _)| shows < least) {
                        best = Some((shows, (x + to_x - area.left, y + to_y - area.top)));
                    }
                }
            }
        }
        if let Some((_, there)) = best {
            return (there, behind);
        }
    }
    ((x, y), ON_TOP) // no screen at all
}
