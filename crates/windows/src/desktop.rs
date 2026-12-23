// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The logic of win_control.py: which window is which, what covers what, and what is never to be touched.

use std::collections::HashSet;

use serde_json::{Value, json};

use crate::names::{is_space, names_terminal, quoted};
use crate::{Area, Listed, NOT_ON_TOP, ON_TOP, Window};

const CAPTION: u32 = 0x00C0_0000;
const TOPMOST: u32 = 0x8;
const TRANSPARENT: u32 = 0x20;
const TOOL: u32 = 0x80;

const NOBODY_THERE: i32 = 1;
const FULL_SCREEN: [i32; 3] = [2, 3, 4]; // an app, a game, a presentation
const CONSOLES: [&str; 3] = ["ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS", "VirtualConsoleClass"];
const APP: &str = "Windows.UI.Core.CoreWindow"; // in a window that Windows frames, or the Start menu by itself
const TASKBAR: &str = "Shell_TrayWnd";
/// The desktop, the taskbar and the Start menu: places to click, not windows to work in.
const SHELL: [&str; 8] = [
    "Progman",
    "WorkerW",
    TASKBAR,
    "Shell_SecondaryTrayWnd",
    "NotifyIconOverflowWindow",
    "TopLevelWindowForOverflowXamlIsland",
    "XamlExplorerHostIslandWindow",
    APP,
];
const STARTERS: [&str; 5] = ["explorer.exe", "svchost.exe", "services.exe", "winlogon.exe", "sihost.exe"];
const MENU: &str = "#32768";
const NOT_WINDOWS: [&str; 7] = [
    "program manager",
    "windows input experience",
    "default ime",
    "msctfime ui",
    "windows shell experience host",
    "search",
    "start",
];

/// How a window shows, with the numbers of Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Show {
    Maximized = 3,
    WithoutActivation = 4,
    Minimized = 6,
    Restored = 9,
}

/// What only Windows can tell or do. Nothing here waits for the program that a window belongs to, because that one may
/// hang. Whatever is asked about a window that has gone is answered with nothing.
pub trait Desktop: Send + Sync {
    /// Every window that is not inside another one, front to back.
    fn stack(&self) -> Vec<Window>;
    /// GetWindow with GW_OWNER.
    fn owner(&self, window: Window) -> Window;
    /// GetAncestor with GA_ROOT.
    fn holder(&self, window: Window) -> Window;
    /// GetAncestor with GA_ROOTOWNER.
    fn root(&self, window: Window) -> Window;
    /// What a click there lands in, also when it is only a part of a window.
    fn under(&self, x: i32, y: i32) -> Window;
    /// The first window of this kind, inside another one or, for NONE, on the desktop.
    fn find(&self, inside: Window, class: &str) -> Window;
    fn parts(&self, window: Window) -> Vec<Window>;
    fn front(&self) -> Window;
    fn set_front(&self, window: Window) -> bool;
    /// A mouse event in which nothing moves and nothing is pressed.
    fn send_nothing(&self);

    fn exists(&self, window: Window) -> bool;
    fn is_visible(&self, window: Window) -> bool;
    fn is_minimized(&self, window: Window) -> bool;
    fn is_maximized(&self, window: Window) -> bool;
    fn is_enabled(&self, window: Window) -> bool;
    /// On another desktop, or an app that sleeps.
    fn is_cloaked(&self, window: Window) -> bool;
    fn is_hung(&self, window: Window) -> bool;
    /// Whether it is painted so that what is behind it shines through.
    fn shines_through(&self, window: Window) -> bool;
    fn style(&self, window: Window) -> u32;
    fn extra_style(&self, window: Window) -> u32;
    fn text(&self, window: Window) -> String;
    fn class(&self, window: Window) -> String;
    fn outline(&self, window: Window) -> Area;
    /// Without the invisible border, if Windows tells.
    fn frame(&self, window: Window) -> Option<Area>;

    fn show(&self, window: Window, how: Show);
    /// SetWindowPos, without a new size.
    fn place(&self, window: Window, spot: Option<(i32, i32)>, behind: Window);
    /// Where it is while it is neither minimized nor maximized, and whether it fills the screen when it comes back.
    fn normal(&self, window: Window) -> (Area, bool);
    /// For a window that is minimized, and stays so.
    fn set_normal(&self, window: Window, area: Area);
    fn close(&self, window: Window);
    fn set_note(&self, window: Window, name: &str, note: i64);
    fn note(&self, window: Window, name: &str) -> i64;

    fn program(&self, window: Window) -> u32;
    /// The name of its file in small letters, without what comes after the dot.
    fn app(&self, program: u32) -> String;
    /// All of them: the number, that of the one that started it, and the name of its file.
    fn programs(&self) -> Vec<(u32, u32, String)>;
    /// Each screen, and the room that the taskbar leaves on it.
    fn all_screens(&self) -> Vec<(Area, Area)>;
    /// What Windows itself asks before it shows a notice to the person.
    fn notices(&self) -> i32;

    /// In seconds, from any beginning.
    fn now(&self) -> f64;
    fn sleep(&self, seconds: f64);
}

/// Menus and lists that may not say whose they are. Those of Qt never do.
fn may_hide_its_owner(class: &str) -> bool {
    [MENU, "ComboLBox"].contains(&class) || class.starts_with("Qt") && class.contains("QWindowPopup")
}

impl dyn Desktop + '_ {
    /// Windows lets only that program do it that the last input came from, so one goes first in which nothing moves and
    /// nothing is pressed.
    pub fn come_forward(&self, window: Window) -> bool {
        if self.is_minimized(window) {
            self.bring_back(window, Show::Restored);
        }
        self.front() == window || {
            self.send_nothing();
            self.set_front(window)
        }
    }

    /// When an app that runs as administrator is in front, no other one may come forward. The window then at least lies
    /// above all the others, where a click finds it.
    pub fn raise_window(&self, window: Window) {
        let always_on_top = self.extra_style(window) & TOPMOST != 0;
        if !self.come_forward(window) && !always_on_top {
            self.place_window(window, None, ON_TOP);
            self.place_window(window, None, NOT_ON_TOP);
        }
    }

    pub fn show_window(&self, window: Window, behind: Window) {
        if behind.is_some() {
            self.bring_back(window, Show::WithoutActivation);
            self.place_window(window, None, behind);
        } else {
            self.bring_back(window, Show::Restored);
        }
    }

    /// An app does this by itself, when it comes to it. One that hangs does not, and must not hold up the rest.
    fn bring_back(&self, window: Window, how: Show) {
        self.show(window, how);
        let end = self.now() + 5.0;
        while self.is_minimized(window) && !self.is_hung(window) && self.now() < end {
            self.sleep(0.002);
        }
    }

    pub fn list_top_windows(&self) -> Vec<Listed> {
        let (front, mut found) = (self.front_window(), vec![]);
        for window in self.open_windows() {
            let (minimized, area) = (self.is_minimized(window), self.outline(window));
            let tiny = !minimized && (area.width() < 60 || area.height() < 40);
            if tiny || self.extra_style(window) & TOOL != 0 || self.owner(window).is_some() {
                continue;
            }
            found.push(Listed {
                window,
                title: self.title_of(window),
                app: self.app(self.program(window)),
                focused: window == front,
                minimized,
                maximized: self.is_maximized(window),
                area,
            });
        }
        found
    }

    pub fn title_of(&self, window: Window) -> String {
        self.text(window).trim_matches(is_space).to_owned()
    }

    pub fn class_of(&self, window: Window) -> String {
        self.class(window)
    }

    /// An AI must never be able to press Allow. The bar in Rust has classes that begin like those of the one in Python.
    /// The menus of both do not say whose they are, but a program that has the bar has no windows for anybody else.
    pub fn is_ours(&self, window: Window) -> bool {
        let class = self.class(window);
        self.is_named_ours(window, &class)
            || ((class == MENU || class.starts_with("Qt")) && {
                let program = self.program(window);
                let mut others = self.stack().into_iter().filter(|other| self.program(*other) == program);
                others.any(|other| self.is_named_ours(other, &self.class(other)))
            })
    }

    fn is_named_ours(&self, window: Window, class: &str) -> bool {
        match self.title_of(window).as_str() {
            "Lightsuit" | "Lightsuit Canvas" => class.starts_with("Qt"),
            "Lightsuit glass" => class.eq_ignore_ascii_case("STATIC"),
            _ => false,
        }
    }

    pub fn program_of(&self, window: Window) -> u32 {
        self.program(window)
    }

    pub fn family_of(&self, mut process: u32) -> HashSet<u32> {
        let (all, mut family) = (self.programs(), HashSet::new());
        while let Some((_, parent, name)) = all.iter().find(|one| one.0 == process) {
            if STARTERS.contains(&name.to_lowercase().as_str()) || !family.insert(process) {
                break;
            }
            process = *parent;
        }
        family
    }

    pub fn main_window(&self, window: Window) -> Window {
        self.holder(window).or(window)
    }

    pub fn root_window(&self, window: Window) -> Window {
        self.root(window).or(window)
    }

    pub fn front_window(&self) -> Window {
        self.main_window(self.front())
    }

    pub fn front_app(&self) -> Window {
        let front = self.own_window(self.front_window());
        if front.is_some() && !self.is_ours(front) {
            return front;
        }
        self.open_windows().first().copied().unwrap_or_default()
    }

    pub fn dialog_of(&self, window: Window, now: &[Window], new: &[Window]) -> Window {
        let (root, waits) = (self.root_window(window), !self.is_enabled(window));
        let is_it = |w: &Window| *w != window && self.root_window(*w) == root && self.is_enabled(*w);
        if waits { now } else { new }.iter().copied().find(is_it).unwrap_or_default()
    }

    pub fn outline_of(&self, window: Window) -> Area {
        self.outline(window)
    }

    pub fn frame_of(&self, window: Window) -> Area {
        self.frame(window).unwrap_or_else(|| self.outline(window))
    }

    pub fn app_inside(&self, window: Window) -> Window {
        self.find(window, APP)
    }

    pub fn why_unseen(&self, window: Window) -> String {
        let minimized = self.is_minimized(window);
        if !self.exists(window) || !(self.is_visible(window) || minimized) {
            "was closed"
        } else if minimized {
            "is minimized"
        } else if self.is_cloaked(window) {
            "is on another desktop"
        } else {
            ""
        }
        .into()
    }

    pub fn stands_alone(&self, window: Window) -> bool {
        // Some apps draw their title bar themselves. Those are in the taskbar all the same.
        let in_taskbar = || self.extra_style(window) & TOOL == 0;
        self.style(window) & CAPTION == CAPTION
            || (in_taskbar() && !self.owner(window).is_some() && !self.title_of(window).is_empty())
    }

    pub fn own_window(&self, window: Window) -> Window {
        if !window.is_some() || self.stands_alone(window) { window } else { self.root_window(window) }
    }

    pub fn is_shell(&self, window: Window) -> bool {
        SHELL.contains(&self.class(window).as_str())
    }

    pub fn is_start_menu(&self, window: Window) -> bool {
        self.class(window) == APP
    }

    pub fn is_terminal(&self, window: Window, by_title: bool) -> bool {
        if !window.is_some() || CONSOLES.contains(&self.class(window).as_str()) {
            return true;
        }
        let title = self.title_of(window);
        ["Run", "Executar"].contains(&title.as_str())
            || names_terminal(&self.app(self.program(window)))
            || (by_title && names_terminal(&title))
    }

    fn takes_clicks(&self, window: Window) -> bool {
        self.is_visible(window)
            && !self.is_minimized(window)
            && self.extra_style(window) & TRANSPARENT == 0
            && !self.is_cloaked(window)
            && !self.is_ours(window)
    }

    /// Whether a click at this place could be meant for this window. Others may cover it.
    fn shows(&self, window: Window, x: f64, y: f64) -> bool {
        self.outline(window).holds(x, y) && self.takes_clicks(window)
    }

    pub fn window_at(&self, x: f64, y: f64) -> Window {
        let window = self.main_window(self.under(x as i32, y as i32));
        if window.is_some() && self.takes_clicks(window) {
            return window;
        }
        self.showing().into_iter().find(|(_, area)| area.holds(x, y)).map_or(Window::NONE, |(window, _)| window)
    }

    /// The windows in front of this one, nearest first.
    fn above(&self, window: Window) -> impl Iterator<Item = Window> {
        let mut all = self.stack();
        all.truncate(all.iter().position(|w| *w == window).unwrap_or(0));
        all.into_iter().rev()
    }

    pub fn part_at(&self, window: Window, x: f64, y: f64) -> Window {
        let (program, mut part) = (self.program(window), window);
        for above in self.above(window) {
            if self.program(above) != program || !self.shows(above, x, y) {
                continue;
            }
            if self.stands_alone(above) && self.root_window(above) != self.root_window(window) {
                continue; // the same app, but a window the person may be working in
            }
            if self.can_be_clicked(above) {
                part = above;
            }
        }
        part
    }

    /// Tips and shadows are windows, too. The menus of Qt have a shadow in their name, and are menus all the same.
    fn can_be_clicked(&self, window: Window) -> bool {
        let class = self.class(window).to_lowercase();
        !class.contains("tooltip") && (class.starts_with("qt") || !class.contains("shadow"))
    }

    pub fn menus_of(&self, window: Window) -> Vec<Window> {
        let (program, root) = (self.program(window), self.root_window(window));
        let is_one = |above: &Window| {
            self.program(*above) == program
                && self.takes_clicks(*above)
                && !self.stands_alone(*above)
                && (self.root_window(*above) == root || may_hide_its_owner(&self.class(*above)))
                && self.can_be_clicked(*above)
        };
        self.above(window).filter(is_one).collect()
    }

    pub fn is_visible_at(&self, window: Window, x: f64, y: f64) -> bool {
        self.on_screen(x, y) && {
            let there = self.window_at(x, y);
            there == window || there == self.part_at(window, x, y)
        }
    }

    pub fn showing(&self) -> Vec<(Window, Area)> {
        let mut found: Vec<(Window, Area)> = vec![];
        for window in self.stack().into_iter().filter(|window| self.takes_clicks(*window)) {
            let area = self.frame_of(window);
            let middle = |a: i32, b: i32| (a + b).div_euclid(2);
            let across = [area.left + 3, middle(area.left, area.right), area.right - 4];
            let down = [area.top + 3, middle(area.top, area.bottom), area.bottom - 4];
            let mut spots = across.iter().flat_map(|x| down.iter().map(move |y| (*x, *y)));
            // Some programs lay an invisible window over everything. Clicks fall through it.
            let shows = spots.any(|(x, y)| {
                !found.iter().any(|(_, other)| other.holds(x as f64, y as f64))
                    && self.main_window(self.under(x, y)) == window
            });
            if shows {
                found.push((window, area));
            }
        }
        found
    }

    pub fn is_open(&self, window: Window) -> bool {
        window.is_some() && self.why_unseen(window).is_empty()
    }

    pub fn parts_of(&self, window: Window) -> Vec<Window> {
        self.parts(window)
    }

    pub fn screens(&self) -> Vec<(Area, Area)> {
        self.all_screens()
    }

    pub fn on_screen(&self, x: f64, y: f64) -> bool {
        self.all_screens().iter().any(|(screen, _)| screen.holds(x, y))
    }

    pub fn is_locked(&self) -> bool {
        self.notices() == NOBODY_THERE
    }

    pub fn in_full_screen(&self, but: &HashSet<u32>) -> bool {
        let front = self.root_window(self.front_window());
        if !front.is_some() || but.contains(&self.program(front)) || self.is_ours(front) {
            return false;
        }
        let f = self.frame_of(front);
        let fills = |s: &Area| f.left <= s.left && f.top <= s.top && f.right >= s.right && f.bottom >= s.bottom;
        self.all_screens().iter().any(|(screen, _)| fills(screen)) && FULL_SCREEN.contains(&self.notices())
    }

    /// Whether a window hides what is behind it, the way a browser judges that.
    fn is_solid(&self, window: Window) -> bool {
        if !self.is_visible(window) || self.is_minimized(window) || self.is_cloaked(window) {
            return false;
        }
        let style = self.extra_style(window);
        style & TRANSPARENT == 0 && (style & TOOL == 0 || self.is_shell(window)) && !self.shines_through(window)
    }

    pub fn covers(&self, window: Window) -> Vec<(Window, Area)> {
        self.above(window).filter(|above| self.is_solid(*above)).map(|above| (above, self.frame_of(above))).collect()
    }

    pub fn nearest_cover(&self, window: Window) -> Window {
        let is_ordinary = |w: &Window| self.is_solid(*w) && self.extra_style(*w) & TOPMOST == 0;
        self.above(window).find(is_ordinary).unwrap_or_default()
    }

    pub fn visible_share(&self, window: Window) -> f64 {
        let area = self.frame_of(window);
        let solid: Vec<Area> = self.covers(window).into_iter().map(|(_, area)| area).collect();
        let size = area.width() as i64 * area.height() as i64;
        let seen: i64 = self.all_screens().iter().map(|(screen, _)| uncovered(area, *screen, &solid)).sum();
        seen as f64 / size.max(1) as f64
    }

    pub fn place_window(&self, window: Window, spot: Option<(i32, i32)>, behind: Window) {
        self.place(window, spot, behind);
        let end = self.now() + 0.2; // an app that hangs must not hold up the rest
        while spot.is_some_and(|spot| self.outline(window).corner() != spot) && self.now() < end {
            self.sleep(0.002);
        }
    }

    pub fn spot_of(&self, window: Window) -> (i32, i32) {
        if self.is_minimized(window) { self.normal(window).0 } else { self.outline(window) }.corner()
    }

    pub fn move_minimized(&self, window: Window, dx: i32, dy: i32) {
        let (area, will_fill_the_screen) = self.normal(window);
        if !will_fill_the_screen {
            self.set_normal(window, area.moved(dx, dy));
        }
    }

    pub fn write_note(&self, window: Window, name: &str, note: i64) {
        self.set_note(window, name, note);
    }

    pub fn note_on(&self, window: Window, name: &str) -> i64 {
        self.note(window, name)
    }

    pub fn taskbar(&self) -> Window {
        let bar = self.find(Window::NONE, TASKBAR);
        if bar.is_some() && self.extra_style(bar) & TOPMOST != 0 { bar } else { Window::NONE }
    }

    pub fn top_windows(&self) -> Vec<Window> {
        self.stack()
    }

    pub fn open_windows(&self) -> Vec<Window> {
        let is_one = |window: &Window| {
            self.is_visible(*window)
                && self.stands_alone(*window)
                && !self.is_cloaked(*window)
                && {
                    let title = self.title_of(*window).to_lowercase();
                    !title.is_empty() && !NOT_WINDOWS.contains(&title.as_str())
                }
                && !self.is_ours(*window)
        };
        self.stack().into_iter().filter(is_one).collect()
    }

    pub fn window_control(&self, action: &str, window_title: Option<&str>) -> Value {
        let act = action.trim_matches(is_space).to_lowercase();
        let windows = self.list_top_windows();
        if act == "minimize_all" {
            let open: Vec<_> = windows.iter().filter(|w| !w.minimized).collect();
            open.iter().for_each(|w| self.show(w.window, Show::Minimized));
            return json!({"ok": true, "action": act, "minimized_count": open.len()});
        }
        let target = match window_title.filter(|title| !title.is_empty()) {
            Some(title) => {
                let needle = title.trim_matches(is_space).to_lowercase();
                let means = |w: &&Listed| w.title.to_lowercase().contains(&needle) || w.app.contains(&needle);
                let first = windows.iter().find(means);
                let to_the_front = ["focus", "restore", "maximize"].contains(&act.as_str());
                let seen = || windows.iter().filter(means).find(|w| !w.minimized);
                if to_the_front { first } else { seen().or(first) }
            }
            None => {
                let seen = |w: &&Listed| !w.minimized;
                windows.iter().filter(seen).find(|w| w.focused).or_else(|| windows.iter().find(seen))
            }
        };
        let Some(target) = target else {
            let title = window_title.map_or("None".into(), quoted);
            return json!({"ok": false, "error": format!("No matching window found (title={title}).")});
        };
        if act != "minimize" && names_terminal(&format!("{} {}", target.app, target.title)) {
            return json!({"ok": false, "denied": true});
        }
        match act.as_str() {
            "minimize" => self.show(target.window, Show::Minimized),
            "maximize" => {
                self.bring_back(target.window, Show::Maximized);
                self.raise_window(target.window);
            }
            "restore" => {
                self.bring_back(target.window, Show::Restored);
                self.raise_window(target.window);
            }
            "focus" => self.raise_window(target.window),
            "close" => self.close(target.window),
            _ => return json!({"ok": false, "error": format!("Unknown window action: {action}")}),
        }
        let r = target.area;
        json!({
            "ok": true,
            "action": act,
            "window": target.title,
            "app": target.app,
            "rect": {"x": r.left, "y": r.top, "w": r.width(), "h": r.height()},
        })
    }
}

/// How many pixels of an area show on a screen, with these solid areas in front of it.
pub fn uncovered(area: Area, screen: Area, solid: &[Area]) -> i64 {
    let both = |a: &Area, b: &Area| {
        let both = Area::new(a.left.max(b.left), a.top.max(b.top), a.right.min(b.right), a.bottom.min(b.bottom));
        (both.left < both.right && both.top < both.bottom).then_some(both)
    };
    let mut parts: Vec<Area> = both(&area, &screen).into_iter().collect();
    for solid in solid {
        let mut rest = vec![];
        for p in parts {
            let Some(gone) = both(&p, solid) else {
                rest.push(p);
                continue;
            };
            let around = [
                Area { bottom: gone.top, ..p },
                Area { top: gone.bottom, ..p },
                Area::new(p.left, gone.top, gone.left, gone.bottom),
                Area::new(gone.right, gone.top, p.right, gone.bottom),
            ];
            rest.extend(around.into_iter().filter(|a| a.left < a.right && a.top < a.bottom));
        }
        parts = rest;
    }
    parts.iter().map(|p| p.width() as i64 * p.height() as i64).sum()
}
