// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Keeps the window an AI works in awake while the person's own windows cover it. From awake.py.
//!
//! A browser puts a page to sleep once nobody can see any of it: it stops drawing, and clicks can get
//! lost. So do the many apps that are built like one. Such a window steps aside to a corner of the
//! screen, where a dot of it still shows, and goes back to its place as soon as it can. The person's
//! own windows are never touched.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::thread;

use lightsuit_eyes::Unseen;
use lightsuit_windows::{Area, Desktop, NOT_ON_TOP, ON_TOP, Window, uncovered};

use crate::Tells;
use crate::computer::{Computer, open};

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
                // Beyond the edge of the screen nobody can see it, and keep() would only fetch it again. Python does that
                // ten times a second, and a picture of a window that is just moving can go wrong.
                let wanted = desk.front_window() == *window && is_on_a_screen(desk, was.area);
                if wanted || !desk.is_open(*window) {
                    self.bring_back(&mut state, *window, true);
                } else if beat.is_multiple_of(8)
                    && (desk.in_full_screen(&open(&self.home)) || would_show(desk, *window, was))
                {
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

fn is_on_a_screen(desk: &dyn Desktop, area: Area) -> bool {
    desk.screens().iter().any(|(screen, _)| uncovered(area, *screen, &[]) > 0)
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

#[cfg(test)]
mod tests {
    use lightsuit_windows::fake::{HEIGHT, Look, Made, Pane, WIDTH};

    use super::*;
    use crate::fake::Fake;

    const HOME: (i32, i32, i32, i32) = (100, 60, 400, 260);
    const WIDE: (i32, i32, i32, i32) = (0, 0, WIDTH, HEIGHT);
    const CORNER: (i32, i32) = (DOT - 300, HEIGHT - 20 - DOT); // its upper left one, while a dot of it shows

    fn area((left, top, right, bottom): (i32, i32, i32, i32)) -> Area {
        Area { left, top, right, bottom }
    }

    /// A page behind a letter, and the taskbar in front of both.
    struct Covered {
        made: Arc<Made>,
        awake: Awake,
        news: Arc<Mutex<Vec<Area>>>,
    }

    impl Covered {
        fn new() -> Covered {
            let bar = Pane::new(8, "", (0, HEIGHT - 20, WIDTH, HEIGHT));
            let bar = Pane { program: 8, look: Look::Menu, kind: "Shell_TrayWnd", on_top: true, ..bar };
            let letter = Pane { program: 2, ..Pane::new(2, "Letter", WIDE) };
            let page = Pane { kind: "Chrome_WidgetWin_1", ..Pane::new(1, "Page", HOME) };
            let fake = Fake::new([bar, letter, page]);
            fake.made.with(|desk| desk.front = 2);
            let news: Arc<Mutex<Vec<Area>>> = Arc::default();
            let (made, tells) = (fake.made.clone(), news.clone());
            let made_too = made.clone();
            let awake = Awake::on(fake, Box::new(move || tells.lock().unwrap().push(made_too.pane(1).area)));
            Covered { made, awake, news }
        }

        /// Without a thread of its own. The tests look instead.
        fn keep(&self, window: isize) -> Result<bool, Unseen> {
            open(&self.awake.0.state).is_watched = true;
            self.awake.keep(Window(window))
        }

        fn page(&self) -> Pane {
            self.made.pane(1)
        }

        /// Waits as the thread does, until the page is there.
        #[track_caller]
        fn until_it_is_at(&self, place: (i32, i32, i32, i32)) {
            for beat in 1..100 {
                self.awake.0.look(beat);
                if self.page().area == area(place) {
                    return;
                }
            }
            panic!("it never came to {place:?}, and is at {:?}", self.page().area);
        }
    }

    #[test]
    fn a_dot_of_it_stays_in_sight() {
        let it = Covered::new();
        assert_eq!(it.keep(1), Ok(true));
        assert_eq!(it.page().area.corner(), CORNER);
        assert_eq!(it.made.order(), [8, 1, 2], "in front of all but the taskbar");
        let desk: &dyn Desktop = &*it.made;
        assert_eq!(desk.visible_share(Window(1)), (DOT * DOT) as f64 / (300 * 200) as f64);
        assert_eq!((it.made.front(), it.made.pane(2).area), (2, area(WIDE)), "theirs is as it was");
        assert_eq!(it.keep(1), Ok(false), "it is awake now");
        it.awake.back(Window::NONE, false);
        assert_eq!((it.page().area, it.made.order()), (area(HOME), vec![8, 2, 1]));
        assert!(!it.page().on_top && it.page().notes.is_empty());
    }

    #[test]
    fn a_window_in_sight_stays_where_it_is() {
        let it = Covered::new();
        it.made.change(2, |letter| letter.area.right = 398); // the page reaches two pixels further
        assert_eq!(it.keep(1), Ok(false));
        assert_eq!(it.page().area, area(HOME));
    }

    #[test]
    fn other_apps_go_on_anyway() {
        let it = Covered::new();
        it.made.change(1, |page| page.kind = "Notepad");
        assert_eq!(it.keep(1), Ok(false));
        it.made.change(1, |page| (page.program, page.inside) = (7, "Chrome_WidgetWin_0")); // another app, with a browser inside
        assert_eq!(it.keep(1), Ok(true));
    }

    #[test]
    fn it_comes_back_when_the_person_wants_it() {
        let it = Covered::new();
        it.keep(1).unwrap();
        it.made.raise(1); // from the taskbar
        it.until_it_is_at(HOME);
        assert_eq!((it.made.front(), it.made.order()), (1, vec![8, 1, 2]));
        assert!(!it.page().on_top);
    }

    #[test]
    fn beyond_the_edge_of_the_screen_nobody_wants_it() {
        let (it, beyond) = (Covered::new(), (WIDTH + 200, 60, WIDTH + 500, 260));
        it.made.change(1, |page| page.area = area(beyond));
        it.made.raise(1);
        assert_eq!(it.keep(1), Ok(true));
        (1..100).for_each(|beat| _ = it.awake.0.look(beat));
        assert_eq!(it.page().area.corner(), CORNER, "or it goes back and forth for as long as it is in front");
        assert_eq!(it.keep(1), Ok(false));
        it.awake.back(Window::NONE, false);
        assert_eq!(it.page().area, area(beyond));
    }

    #[test]
    fn it_comes_back_when_its_place_can_be_seen() {
        let it = Covered::new();
        it.keep(1).unwrap();
        it.made.change(2, |letter| letter.area.right = 300);
        it.until_it_is_at(HOME);
        assert_eq!((it.made.front(), it.made.order()), (2, vec![8, 2, 1]));
        assert_eq!(it.news.lock().unwrap().len(), 2, "the bar heard about both");
    }

    #[test]
    fn it_comes_back_for_a_game() {
        let it = Covered::new();
        it.keep(1).unwrap();
        it.made.with(|desk| desk.notices = 2);
        it.until_it_is_at(HOME);
        let no = it.keep(1).unwrap_err();
        assert!(no.text.starts_with("“Page” sleeps while") && no.hint.is_empty(), "{no:?}");
        assert_eq!(it.page().area, area(HOME));
        it.awake.set_home(HashSet::from([2])); // it is the AI's own app that fills the screen
        assert_eq!(it.keep(1), Ok(true));
    }

    #[test]
    fn it_comes_back_when_the_ai_goes_elsewhere() {
        let it = Covered::new();
        it.keep(1).unwrap();
        assert_eq!(it.keep(2), Ok(false));
        assert_eq!(it.page().area, area(HOME));
    }

    #[test]
    fn another_window_can_come_over_the_dot() {
        let it = Covered::new();
        it.keep(1).unwrap();
        let film = Pane { program: 6, on_top: true, ..Pane::new(6, "Film", (0, 200, 200, HEIGHT)) };
        it.made.with(|desk| desk.panes.insert(0, film));
        assert_eq!(it.keep(1), Ok(true));
        assert_eq!(it.page().area.left, WIDTH - DOT, "so it takes the next free corner");
        it.awake.back(Window::NONE, false);
        assert_eq!(it.page().area, area(HOME));
    }

    #[test]
    fn what_happened_to_it_meanwhile_counts() {
        let (it, elsewhere) = (Covered::new(), (10, 10, 310, 210));
        it.keep(1).unwrap();
        it.made.change(1, |page| page.area = area(elsewhere)); // the person dragged it out
        it.awake.back(Window::NONE, false);
        assert_eq!(it.page().area, area(elsewhere));
        it.keep(1).unwrap();
        it.made.change(1, |page| page.minimized = true);
        it.until_it_is_at(elsewhere); // there it is when it opens again
        assert!(!it.page().on_top);
        it.made.change(1, |page| page.minimized = false);
        it.keep(1).unwrap();
        it.made.shut(1);
        it.awake.back(Window::NONE, false);
    }

    #[test]
    fn a_window_that_only_something_on_top_covers_goes_back_to_the_front() {
        let it = Covered::new();
        it.made.change(2, |letter| letter.on_top = true);
        it.made.open(Pane { program: 3, ..Pane::new(3, "Notes", (0, 0, 90, 50)) });
        it.made.with(|desk| desk.panes.sort_by_key(|pane| (!pane.on_top, pane.id != 1)));
        assert_eq!(it.keep(1), Ok(true));
        it.awake.back(Window::NONE, false);
        assert_eq!((&it.made.order()[2..], it.page().area), (&[1, 3][..], area(HOME)));
    }

    #[test]
    fn it_never_lands_on_another_screen() {
        let it = Covered::new();
        let on_the_left = area((-WIDTH, 0, 0, HEIGHT));
        it.made.with(|desk| desk.screens.push((on_the_left, on_the_left)));
        it.keep(1).unwrap();
        assert_eq!(it.page().area.left, WIDTH - DOT, "the right corner is free");
    }

    #[test]
    fn a_menu_in_front_hides_nothing() {
        let it = Covered::new();
        it.made.change(2, |letter| letter.area.right = 399);
        it.made.open(Pane { program: 2, look: Look::Menu, ..Pane::new(5, "", (50, 50, 420, 280)) });
        assert_eq!(it.keep(1), Ok(false));
    }

    #[test]
    fn it_finds_back_after_a_crash() {
        let it = Covered::new();
        for minimized in [false, true] {
            it.keep(1).unwrap();
            open(&it.awake.0.state).moved.clear(); // Lightsuit is gone
            it.made.change(1, |page| page.minimized = minimized);
            rescue_on(&*it.made);
            assert_eq!((it.page().area, it.page().on_top), (area(HOME), false));
            assert!(it.page().notes.is_empty());
            it.made.change(1, |page| page.minimized = false);
        }
        rescue_on(&*it.made);
        assert_eq!(it.page().area, area(HOME), "and only once");
    }

    #[test]
    fn it_goes_back_with_the_last_one_who_needs_it() {
        let it = Covered::new();
        it.keep(1).unwrap();
        let (made, home) = (it.made.clone(), area(HOME));
        drop(it);
        assert_eq!(made.pane(1).area, home);
    }
}
