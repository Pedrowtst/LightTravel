// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! How LightTravel's own assistant opens something: as a person does it, where they can watch. The light goes to the
//! taskbar, to the search box or to a new tab, clicks there, and types letter by letter.
//!
//! What the search has found is read from its picture, because Windows tells no other program what is in there.

use std::collections::HashMap;

use lighttravel_bar::talk::Kind;
use lighttravel_eyes::{Control, Item, Shot};
use lighttravel_hands as hands;
use lighttravel_policy::names_a_terminal;
use lighttravel_settings::log::note;
use lighttravel_sight::Picture;
use lighttravel_windows::{Area, Listed, Window};

use crate::acting::BROWSERS;
use crate::asked::Done;
use crate::desk::Job;

const LETTER_S: f64 = 0.014; // so fast it types,
const TEXT_S: (f64, f64) = (0.1, 1.8); // but a whole text takes at least and at most this long
const STROKE_S: f64 = 0.03; // from one bunch of letters to the next
const PANEL_S: f64 = 1.8; // for the search to open,
const READY_S: f64 = 0.1; // to take letters,
const FOUND_S: f64 = 2.0; // to find something,
const GOES_S: f64 = 0.8; // and to go away once that was clicked
const CLICKS: usize = 3; // on each of them. One that comes while something still moves does nothing
const HIDES_S: f64 = 0.4; // for a window to go, after a click on its button in the taskbar
const TAB_S: f64 = 0.2; // for a new tab to take them
/// What people call the browser that they use.
const THE_BROWSER: [&str; 8] =
    ["browser", "the browser", "my browser", "web browser", "internet", "navegador", "o navegador", "navegador web"];

/// When which part of it was done, for the log. People wait for all of it, so somebody has to know what takes long.
struct Times {
    began: f64,
    parts: Vec<String>,
}

impl Times {
    fn at(&mut self, now: f64, what: &str) {
        self.parts.push(format!("{what} {:.1} s", now - self.began));
    }
}

impl Job<'_> {
    /// Nothing when it cannot be done by hand: there is no taskbar, or the search does not know it. Then somebody has to
    /// open it who knows more names.
    pub fn open_by_hand(&mut self, target: &str) -> Done<Option<String>> {
        let name = self.their_browser(target).unwrap_or_else(|| hands::full_name(target));
        if let Some(address) = hands::address(&name).or_else(|| self.desk.parts.body.site(&name)) {
            return self.browse(&address);
        }
        if let Some(window) = self.window_of(&name) {
            self.bring(window)?;
            self.start_in(window)?;
            return Ok(Some(" (it was open already)".into()));
        }
        let eyes = self.desk.parts.eyes.clone();
        let (bar, titles, began) = (self.desk.parts.windows.taskbar(), self.titles(), eyes.now());
        let mut times = Times { began, parts: vec![] };
        let marks = eyes.with_ids(bar);
        times.at(eyes.now(), "the taskbar was read after");
        let wanted = eyes.norm(&name);
        let is_its =
            |(id, button): &&(String, Control)| id.starts_with("Appid: ") && fits(&eyes.norm(&button.name), &wanted);
        if let Some((_, button)) = marks.iter().find(is_its) {
            let front = self.desk.parts.windows.front_window();
            self.touch(bar, button.area)?;
            if self.hides(front, &titles)? {
                self.bring(front)?;
                self.start_in(front)?;
                return Ok(Some(" (it was open already)".into()));
            }
        } else {
            let field = ["SearchButton", "StartButton"].iter().find_map(|id| marks.iter().find(|(its, _)| its == id));
            let Some((_, field)) = field else { return Ok(None) };
            if !self.search(bar, field.area, &name, &mut times)? {
                times.at(eyes.now(), "and that was nothing after");
                note(&format!("Opening by hand: {}.", times.parts.join(", ")));
                return Ok(None);
            }
        }
        times.at(eyes.now(), "it was clicked after");
        let window = self.await_opened(&titles, &name, began)?;
        times.at(eyes.now(), if window.is_some() { "its window came after" } else { "and there was no window after" });
        self.start_in(window)?;
        times.at(eyes.now(), "and stood still after");
        note(&format!("Opening by hand: {}.", times.parts.join(", ")));
        Ok(Some(String::new()))
    }

    /// The browser that they use, when that is all that they have said.
    pub fn their_browser(&self, target: &str) -> Option<String> {
        let parts = &self.desk.parts;
        let is_meant = THE_BROWSER.contains(&parts.eyes.norm(target).as_str());
        is_meant.then(|| parts.body.browser_name()).filter(|name| !name.is_empty())
    }

    /// Whether a click in the taskbar has hidden the window that was in front, because the button was its own.
    fn hides(&mut self, front: Window, titles: &HashMap<Window, String>) -> Done<bool> {
        let hidden = self.until(HIDES_S, |job| {
            let is_hidden = |w: &Listed| w.window == front && w.minimized;
            let is_gone = job.desk.parts.windows.list_top_windows().iter().any(is_hidden);
            (is_gone || job.opened(titles).is_some()).then_some(is_gone)
        })?;
        Ok(hidden == Some(true))
    }

    /// Types so that somebody can follow it with their eyes.
    pub fn type_out(&mut self, window: Window, text: &str) -> Done<()> {
        let letters: Vec<char> = text.chars().collect();
        let seconds = (letters.len() as f64 * LETTER_S).clamp(TEXT_S.0, TEXT_S.1);
        let bunch = letters.len().div_ceil((seconds / STROKE_S).ceil() as usize).max(1);
        let began = self.desk.parts.eyes.now();
        for (i, some) in letters.chunks(bunch).enumerate() {
            let some: String = some.iter().collect();
            self.with_hands(|hands| hands.write(window, &some))?;
            let next = began + (i + 1) as f64 * STROKE_S;
            self.desk.pause(next - self.desk.parts.eyes.now())?;
        }
        Ok(())
    }

    /// The window of an app that is open already. A page about painting is not Paint.
    fn window_of(&self, name: &str) -> Option<Window> {
        let (parts, wanted) = (&self.desk.parts, self.desk.parts.eyes.norm(name));
        let is_its = |w: &Listed| {
            let title = parts.eyes.norm(&w.title);
            title == wanted || parts.eyes.norm(&w.app) == wanted || title.ends_with(&format!(" {wanted}"))
        };
        let open = parts.windows.list_top_windows();
        open.into_iter().find(|w| !wanted.is_empty() && is_its(w)).map(|w| w.window)
    }

    /// Brings a window forward. The light shows where its button is, but does not click it, because a click there can also
    /// hide the window, or show a list of several.
    fn bring(&mut self, window: Window) -> Done<()> {
        let (windows, eyes) = (self.desk.parts.windows.clone(), self.desk.parts.eyes.clone());
        if windows.front_window() == window {
            return Ok(());
        }
        let listed = windows.list_top_windows().into_iter().find(|w| w.window == window);
        let app = listed.as_ref().map_or(String::new(), |w| eyes.norm(&w.app).replace(' ', ""));
        let is_its = |(id, _): &&(String, Control)| {
            id.starts_with("Appid: ") && !app.is_empty() && eyes.norm(id).replace(' ', "").contains(&app)
        };
        if let Some((_, button)) = eyes.with_ids(windows.taskbar()).iter().find(is_its) {
            let (at, size) = place_of(button.area);
            self.desk.pause(self.desk.parts.bar.act(Some((at.0.into(), at.1.into())), size, true, Kind::Point))?;
        }
        if listed.is_some_and(|w| w.minimized) {
            windows.show_window(window, Window::NONE);
        }
        windows.raise_window(window);
        Ok(())
    }

    /// The light goes there, and clicks.
    fn touch(&mut self, window: Window, area: Area) -> Done<()> {
        self.light_up(area)?;
        self.with_hands(|hands| hands.click(window, place_of(area).0, "left", 1))?;
        Ok(())
    }

    fn light_up(&mut self, area: Area) -> Done<()> {
        let (at, size) = place_of(area);
        let seconds = self.desk.parts.bar.act(Some((at.0.into(), at.1.into())), size, true, Kind::Point);
        self.desk.pause(seconds)
    }

    /// Writes the name into the search box of Windows, and clicks what it finds. False when that is nothing.
    fn search(&mut self, bar: Window, field: Area, name: &str, times: &mut Times) -> Done<bool> {
        let (windows, eyes) = (self.desk.parts.windows.clone(), self.desk.parts.eyes.clone());
        let is_open = |_: &Self| Some(windows.front_window()).filter(|window| windows.is_start_menu(*window));
        let mut open = is_open(self);
        if let Some(panel) = open {
            // Then another click on its box would close it, and there may be words in it.
            self.with_hands(|hands| hands.press(panel, &["ctrl".into(), "a".into()]))?;
        }
        for _ in 0..CLICKS {
            if open.is_none() {
                self.light_up(field)?;
                open = is_open(self); // a slow computer may have needed so long, and another click would close it again
            }
            if open.is_none() {
                self.with_hands(|hands| hands.click(bar, place_of(field).0, "left", 1))?;
                open = self.until(PANEL_S, is_open)?;
            }
        }
        let Some(panel) = open else { return Ok(false) };
        times.at(eyes.now(), "the search was open after");
        self.desk.pause(READY_S)?;
        self.type_out(panel, name)?;
        times.at(eyes.now(), "the name was typed after");
        for _ in 0..CLICKS {
            let Some((found, shot)) = self.until(FOUND_S, |job| job.found_in(panel, name))? else { break };
            times.at(eyes.now(), "found after");
            self.light_up(found)?;
            // While the light was on its way, the list may have grown. Then something else stands there now.
            let now = eyes.screen().grab()?;
            if !part_of(&shot, found).rows().eq(part_of(&now, found).rows()) {
                continue;
            }
            self.with_hands(|hands| hands.click(panel, place_of(found).0, "left", 1))?;
            if self.until(GOES_S, |_| (windows.front_window() != panel).then_some(()))?.is_some() {
                return Ok(true);
            }
        }
        for _ in 0..2 {
            // The first one only empties the box.
            if windows.front_window() == panel {
                self.with_hands(|hands| hands.press(panel, &["escape".into()]))?;
                self.desk.pause(READY_S)?;
            }
        }
        Ok(false)
    }

    /// Where the best match stands on the screen, once it shows and is what was meant, and the picture that says so.
    fn found_in(&self, panel: Window, name: &str) -> Option<(Area, Shot)> {
        let parts = &self.desk.parts;
        let shot = parts.eyes.screen().grab().ok()?;
        let (left, top, right, bottom) = sides_in(&shot, parts.windows.frame_of(panel));
        if left >= right || top >= bottom {
            return None;
        }
        let items = parts.eyes.read(shot.view().part(left, top, right, bottom));
        let item = best_match(&items, (right - left) as f64, &parts.eyes.norm(name), |text| parts.eyes.norm(text))?;
        let (x, y) = (left as i32 + shot.left + item.left as i32, top as i32 + shot.top + item.top as i32);
        Some((Area { left: x, top: y, right: x + item.width as i32, bottom: y + item.height as i32 }, shot))
    }

    /// In a new tab of the browser that they use, or in a new window when none is open.
    fn browse(&mut self, address: &str) -> Done<Option<String>> {
        let windows = self.desk.parts.windows.clone();
        let open = windows.list_top_windows().into_iter().find(|w| BROWSERS.contains(&w.app.as_str()));
        let (window, begins) = if let Some(browser) = open {
            self.bring(browser.window)?;
            (browser.window, "t")
        } else {
            let name = self.desk.parts.body.browser_name();
            if name.is_empty() || self.open_by_hand(&name)?.is_none() {
                return Ok(None);
            }
            (self.session.window(), "l")
        };
        self.with_hands(|hands| hands.press(window, &["ctrl".into(), begins.into()]))?;
        self.desk.pause(TAB_S)?;
        let (parts, before) = (&self.desk.parts, windows.title_of(window));
        // The bar for the address is the field at the very top.
        let controls = parts.eyes.controls(window);
        if let Some(field) = controls.iter().filter(|c| c.kind == "field").min_by_key(|c| c.area.top) {
            let middle = (field.area.top + field.area.bottom) / 2;
            parts.bar.act(Some(((field.area.left + 40).into(), middle.into())), (0.0, 0.0), false, Kind::Type);
        }
        self.type_out(window, address)?;
        self.with_hands(|hands| hands.press(window, &["enter".into()]))?;
        self.until(self.desk.limits.open, |_| (windows.title_of(window) != before).then_some(()))?;
        self.start_in(window)?;
        Ok(Some(String::new()))
    }

    /// Looks again and again until something is there, or for so many seconds.
    fn until<T>(&mut self, seconds: f64, ready: impl Fn(&Self) -> Option<T>) -> Done<Option<T>> {
        let end = self.desk.parts.eyes.now() + seconds;
        loop {
            if let Some(ready) = ready(self) {
                return Ok(Some(ready));
            }
            if self.desk.parts.eyes.now() >= end {
                return Ok(None);
            }
            self.desk.pause(STROKE_S)?;
        }
    }
}

/// Where a part of the screen is in a picture of it.
fn sides_in(shot: &Shot, area: Area) -> (usize, usize, usize, usize) {
    let inside = |side: i32, most: usize| side.clamp(0, most as i32) as usize;
    let (left, right) = (inside(area.left - shot.left, shot.width()), inside(area.right - shot.left, shot.width()));
    let (top, bottom) = (inside(area.top - shot.top, shot.height()), inside(area.bottom - shot.top, shot.height()));
    (left, top, right, bottom)
}

fn part_of(shot: &Shot, area: Area) -> Picture<'_> {
    let (left, top, right, bottom) = sides_in(shot, area);
    shot.view().part(left, top, right.max(left), bottom.max(top))
}

/// The middle of it and its size.
fn place_of(area: Area) -> ((i32, i32), (f64, f64)) {
    let middle = ((area.left + area.right).div_euclid(2), (area.top + area.bottom).div_euclid(2));
    (middle, (area.width().into(), area.height().into()))
}

/// Whether a name on the screen is the one that was meant: “Google Chrome - 1 running window” is Chrome, and Calculator
/// is calc. Both without capitals and signs.
fn fits(text: &str, wanted: &str) -> bool {
    let (words, few) = (text.split(' ').count(), wanted.split(' ').count());
    if wanted.is_empty() || text.is_empty() || words > few + 4 {
        return false;
    }
    let is_part = format!(" {text} ").contains(&format!(" {wanted} "));
    let is_short = few == 1 && wanted.len() >= 3 && text.starts_with(wanted);
    is_part || is_short || (words == 1 && text.len() >= 4 && wanted.ends_with(text)) // mspaint
}

/// Whether a program is called like that for short, as taskmgr is Task Manager and powerpnt is PowerPoint. Only for what the
/// search of Windows has found for just that word.
fn is_short_for(text: &str, wanted: &str) -> bool {
    let whole = text.replace(' ', "");
    let mut letters = whole.chars();
    wanted.len() >= 5
        && !wanted.contains(' ')
        && whole.starts_with(|first: char| wanted.starts_with(first))
        && wanted.chars().all(|letter| letters.any(|other| other == letter))
}

/// The first thing that the search has found, if it fits. Above it stands “Best match”, and below it what it is.
///
/// Further up are the tabs, such as Apps and Settings, and those are no apps. What it would look for in the web instead
/// says so in the line below it.
fn best_match<'a>(items: &'a [Item], width: f64, wanted: &str, norm: impl Fn(&str) -> String) -> Option<&'a Item> {
    let middle = |item: &Item| item.top + item.height / 2.0;
    let mut sorted: Vec<_> = items.iter().filter(|item| !norm(&item.text).is_empty()).collect();
    sorted.sort_by(|a, b| middle(a).total_cmp(&middle(b)));
    let mut rows: Vec<Vec<&Item>> = vec![];
    for item in sorted {
        let beside =
            |row: &&mut Vec<&Item>| (middle(row[0]) - middle(item)).abs() < 0.6 * row[0].height.max(item.height);
        match rows.last_mut().filter(beside) {
            Some(row) => row.push(item),
            None => rows.push(vec![item]),
        }
    }
    let tabs = rows.iter().position(|row| row.len() >= 4)?;
    let left = |row: &Vec<&'a Item>| {
        let near = row.iter().copied().filter(|item| item.left < 0.45 * width);
        near.min_by(|a, b| a.left.total_cmp(&b.left))
    };
    let mut column = rows[tabs + 1..].iter().filter_map(left);
    let (_title, name) = (column.next()?, column.next()?);
    let is_web = column.next().is_some_and(|below| norm(&below.text).split(' ').any(|word| word == "web"));
    let text = norm(&name.text);
    let is_meant = fits(&text, wanted) || is_short_for(&text, wanted);
    (is_meant && !is_web && !names_a_terminal(&name.text)).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::fake::norm;

    fn item(text: &str, left: f64, top: f64) -> Item {
        let (kind, words) = ("text".into(), vec![]);
        Item { kind, text: text.into(), left, top, width: 9.0 * text.len() as f64, height: 16.0, words }
    }

    /// As it stands in the panel of Windows 11, which is 800 wide.
    fn panel(rows: &[(&str, f64, f64)]) -> Vec<Item> {
        let tabs = [("All", 95.0), ("Apps", 138.0), ("Documents", 198.0), ("Settings", 297.0), ("Folders", 376.0)];
        let tabs = tabs.iter().map(|(text, left)| item(text, *left, 44.0));
        tabs.chain(rows.iter().map(|(text, left, top)| item(text, *left, *top))).collect()
    }

    #[test]
    fn the_best_match_is_found_and_nothing_else() {
        let found = |rows: &[(&str, f64, f64)], wanted: &str| {
            best_match(&panel(rows), 800.0, &norm(wanted), norm).map(|item| (item.text.clone(), item.top))
        };
        let calculator = [
            ("Best match", 48.0, 93.0),
            ("Calculator", 82.0, 136.0),
            ("System", 82.0, 157.0),
            ("Calculator", 526.0, 198.0),
            ("Open", 432.0, 290.0),
        ];
        assert_eq!(found(&calculator, "calc"), Some(("Calculator".into(), 136.0)));
        assert_eq!(found(&calculator, "Settings"), None, "that is only a tab");
        assert_eq!(found(&[("No results found for 'zzqqxx'", 70.0, 98.0)], "zzqqxx"), None);
        let web = [("Best match", 48.0, 93.0), ("paint online", 82.0, 136.0), ("See web results", 82.0, 157.0)];
        assert_eq!(found(&web, "paint"), None);
        let paint = [("Melhor correspondência", 48.0, 93.0), ("Paint", 82.0, 136.0), ("Aplicativo", 82.0, 157.0)];
        assert_eq!(found(&paint, "mspaint"), Some(("Paint".into(), 136.0)));
        let shell = [("Best match", 48.0, 93.0), ("Command Prompt", 82.0, 136.0), ("System", 82.0, 157.0)];
        assert_eq!(found(&shell, "command"), None, "never a terminal");
        let manager = [("Best match", 48.0, 93.0), ("Task Manager", 82.0, 136.0), ("System", 82.0, 157.0)];
        assert_eq!(found(&manager, "taskmgr"), Some(("Task Manager".into(), 136.0)));
        assert_eq!(found(&[], "paint"), None);
    }

    #[test]
    fn programs_have_short_names() {
        for (text, short) in [
            ("Task Manager", "taskmgr"),
            ("PowerPoint", "powerpnt"),
            ("Microsoft Edge", "msedge"),
            ("Visual Studio Code", "vscode"),
        ] {
            assert!(is_short_for(&norm(text), short), "{text} for {short}");
        }
        for (text, other) in [("Task Manager", "taskbar"), ("Paint", "pt"), ("Notepad", "task manager"), ("", "word")] {
            assert!(!is_short_for(&norm(text), other), "{text} for {other}");
        }
    }

    #[test]
    fn names_on_the_taskbar_fit() {
        for (text, wanted) in [
            ("Google Chrome - 1 running window", "chrome"),
            ("File Explorer pinned", "File Explorer"),
            ("Paint - 1 janela em execução", "paint"),
        ] {
            assert!(fits(&norm(text), &norm(wanted)), "{text} for {wanted}");
        }
        for (text, wanted) in [("Task View", "vie"), ("Microsoft Edge pinned", "Paint"), ("", "x"), ("Word", "")] {
            assert!(!fits(&norm(text), &norm(wanted)), "{text} for {wanted}");
        }
    }
}
