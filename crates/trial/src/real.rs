// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Works in real programs the way an AI app would: Notepad, Settings, Explorer and browsers.
//!
//! It starts the connector, which starts everything else, and looks at what comes of it from the outside, with nothing of
//! LightTravel in it. This opens windows, clicks and types, so it only runs on a test machine, where CI is set. There it runs
//! with every change. It needs no model and no key: the steps are written down here, the grid test is played by its colour,
//! and for the races there is a stand-in for the quick model.

use std::f64::consts::PI;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::thread::{self, sleep};
use std::time::{Duration, Instant};
use std::{env, fs, process};

use serde_json::{Value, json};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

use crate::app::App;
use crate::bar::Bar;
use crate::controls::{Kind, controls_of};
use crate::desktop::{Window, front_window, name_of, open_windows, top_windows};
use crate::model::Model;
use crate::page::Page;
use crate::pages::{FORM, PLAYGROUND, ROLL};
use crate::patience::{Done, PATIENCE, Trouble, lost, until};
use crate::person::Person;
use crate::picture::{Picture, from_base64, is_like, span};
use crate::programs::{BAR, COMMANDS, CONNECTOR, Programs, build_of_windows, host_is_there, installed, quietly};
use crate::race::{Rounds, called, first, grid_in, number_between};
use crate::witness::{Witness, now};

const BROWSERS: [&str; 3] = ["chrome.exe", "msedge.exe", "firefox.exe"];
/// The first Windows in which Explorer has tabs, by the number of its build.
const HAS_TABS: u32 = 22_621;
/// So long after somebody has clicked or typed, LightTravel works behind their windows.
const BUSY: Duration = Duration::from_millis(10_500);
/// So long after the last AI app is gone, the host waits for another one.
const LEAVES: Duration = Duration::from_secs(180);
/// Whatever hangs, the end of this is not to wait for. All of it usually takes ten minutes, and GitHub ends it after 40.
const LIMIT: Duration = Duration::from_secs(25 * 60);

struct Trial {
    /// Where the pictures go.
    folder: PathBuf,
    app: App,
    programs: Arc<Programs>,
    model: Arc<Model>,
    witness: Arc<Witness>,
    person: Arc<Person>,
    /// Where the person keeps theirs.
    papers: PathBuf,
    checks: Checks,
}

#[derive(Default)]
struct Checks {
    many: usize,
    failed: Vec<String>,
    left_out: Vec<String>,
}

impl Checks {
    fn check(&mut self, what: impl Into<String>, is_right: bool, said: impl AsRef<str>) {
        let what = what.into();
        println!("  {}  {what}", if is_right { "yes" } else { "NO " });
        self.many += 1;
        if !is_right {
            println!("       It said: {}", first(said.as_ref(), 1500).replace('\n', "\n       "));
            self.failed.push(what);
        }
    }

    /// Only for what this computer does not have. What is only slow is waited for.
    fn leave_out(&mut self, why: impl Into<String>) {
        let why = why.into();
        println!("  --   {why}.");
        self.left_out.push(why);
    }
}

impl Trial {
    /// Some steps in one call, as an AI sends them. Keeps the picture that it gets back.
    fn act(&mut self, name: &str, steps: Value) -> Done<String> {
        let said = self.app.call("act", json!({"steps": steps}))?;
        self.keep(name)?;
        fs::write(self.folder.join(format!("{name}.txt")), &said)?;
        Ok(said)
    }

    /// The same for the first thing that is found by its name in a page. A browser tells what is in a page only some time
    /// after somebody has asked, so this asks again, as an AI does that sees it in the picture.
    fn first(&mut self, name: &str, title: &str, steps: Value) -> Done<String> {
        let end = Instant::now() + PATIENCE;
        loop {
            let said = self.act(name, steps.clone())?;
            if !said.contains("is not in “") || Instant::now() > end {
                return Ok(said);
            }
            sleep(Duration::from_secs(1));
            // While a page looks the same, LightTravel goes on with the names of its first look, unless it looks elsewhere.
            self.app.call("look", json!({"window": "screen"}))?;
            self.app.call("look", json!({"window": title}))?;
        }
    }

    /// Looks again until it has come to that, as an AI does with an app that is slow. What it said last.
    fn look_until(&mut self, name: &str, said: String, look: Value, is_so: impl Fn(&str) -> bool) -> Done<String> {
        let (mut said, end) = (said, Instant::now() + PATIENCE);
        while !is_so(&said) && Instant::now() < end {
            seconds(1.0);
            said = self.app.call("look", look.clone())?;
            self.keep(name)?;
        }
        Ok(said)
    }

    /// The same for a text in the window that it works in.
    fn look_for(&mut self, name: &str, said: String, text: &str) -> Done<String> {
        self.look_until(name, said, json!({}), |said| shows(said, text))
    }

    fn keep(&self, name: &str) -> Done {
        if let Some(picture) = from_base64(&self.app.picture) {
            fs::write(self.folder.join(format!("{name}.jpg")), picture)?;
        }
        Ok(())
    }

    fn check(&mut self, what: impl Into<String>, is_right: bool, said: impl AsRef<str>) {
        self.checks.check(what, is_right, said);
    }

    /// Something of which every step needs the one before. When one fails, that is what did not work.
    fn attempt(&mut self, what: impl Into<String>, part: impl FnOnce(&mut Trial) -> Done) {
        if let Err(why) = part(self) {
            let said = format!("{why}\n{}", self.app.said);
            self.check(what, false, said);
        }
    }
}

/// Whether a text is in the picture, by the list of what is in it. Above that list are the steps, and one that waits for
/// something names it also when it never came.
fn shows(said: &str, text: &str) -> bool {
    said.lines().any(|line| line.starts_with('#') && line.contains(text))
}

/// Whether the picture is of a window with this title.
fn is_of(said: &str, title: &str) -> bool {
    said.contains(&format!("of “{title}"))
}

/// Whether it comes to that, on a slow computer, too.
fn soon(mut is_so: impl FnMut() -> bool) -> bool {
    until("", Duration::from_secs(20), || is_so().then_some(())).is_ok()
}

fn seconds(many: f64) {
    sleep(Duration::from_secs_f64(many));
}

/// Whoever opens something has it in front. Windows does not always take it there, and then they do.
fn turn_to(window: Window) -> Done {
    until("a new window in front", PATIENCE, || {
        seconds(0.3);
        window.raise();
        (front_window() == Some(window)).then_some(())
    })
}

/// What the person writes in Notepad. They close it in the end.
struct Letter(Window);

impl Letter {
    fn open(paper: Option<&Path>) -> Done<Letter> {
        let (title, before) = (if paper.is_some() { "secret letter" } else { "Notepad" }, open_windows());
        quietly("notepad.exe").args(paper).spawn()?;
        let is_new = |window: &Window| window.title().contains(title) && !before.contains(window);
        let letter = Letter(until("a letter", PATIENCE, || open_windows().into_iter().find(is_new))?);
        turn_to(letter.0)?;
        Ok(letter)
    }
}

impl Drop for Letter {
    fn drop(&mut self) {
        self.0.close();
    }
}

fn in_front() -> String {
    format!("in front: {}", name_of(front_window()))
}

/// A click on the bar leaves the keyboard where it is. Only its field takes it, and gives it back.
fn the_bar(trial: &mut Trial, _: &str) -> Done {
    let letter = Letter::open(None)?;
    let mut bar = Bar::open(trial.programs.command(BAR))?;
    if let Err(why) = at_the_bar(trial, &mut bar, letter.0) {
        trial.check("the bar: it answers", false, format!("{why} {}", in_front()));
    }
    trial.person.goes_away(false);
    let closed = bar.close();
    drop(letter);
    sleep(BUSY);
    closed
}

fn at_the_bar(trial: &mut Trial, bar: &mut Bar, letter: Window) -> Done {
    let question = |id: &str| {
        json!({"cmd": "drive", "who": "Claude", "state": "review", "steps": ["A plan"], "id": id,
               "question": "Let Claude act on its own?", "detail": "Only in Notepad."})
    };
    // What the bar says next about that. Then everything has a moment to come to rest.
    let heard = |bar: &mut Bar, kind: &str, what: &str| -> Done<String> {
        let said = bar.says(kind)?[what].as_str().unwrap_or_default().to_owned();
        seconds(0.4);
        Ok(said)
    };
    let is_in_the_letter = || front_window() == Some(letter);
    let is_in_the_bar = || front_window().is_some_and(Window::is_ours);

    bar.tell(question("1"))?;
    let answer = heard(bar, "drive_answer", "answer")?;
    let stays = is_in_the_letter();
    trial.check(
        "the bar: a click on Allow leaves the keyboard where it is",
        answer == "always" && stays,
        format!("{answer}, {}", in_front()),
    );
    bar.tell(json!({"cmd": "drive"}))?;
    seconds(1.0);
    let field = until("the field of the bar", PATIENCE, || {
        let bars = top_windows().into_iter().filter(|window| window.is_ours());
        bars.flat_map(controls_of).find(|control| control.kind == Kind::Field)
    })?;
    trial.person.click(field.area);
    seconds(0.5);
    trial.check("the bar: a click into its field takes the keyboard", soon(is_in_the_bar), in_front());
    trial.person.press(&[VK_H, VK_I, VK_RETURN]);
    let text = heard(bar, "user_text", "text")?;
    let goes_back = soon(is_in_the_letter);
    trial.check(
        "the bar: what the person writes there arrives, and the keyboard goes back",
        text == "hi" && goes_back,
        format!("{text}, {}", in_front()),
    );
    trial.person.goes_away(true);
    bar.tell(question("2"))?;
    seconds(1.0);
    bar.tell(json!({"cmd": "focus"}))?;
    seconds(0.5);
    let comes = soon(is_in_the_bar);
    trial.person.press(&[VK_ESCAPE]);
    let answer = heard(bar, "drive_answer", "answer")?;
    let goes_back = soon(is_in_the_letter);
    trial.check(
        "the bar: it can be used with the keyboard alone, which goes back as well",
        comes && answer == "deny" && goes_back,
        format!("{comes}, {answer}, {}", in_front()),
    );
    Ok(())
}

/// Another AI app works with the person through the bar. They answer it there, and close the bar in the end.
fn a_session(trial: &mut Trial, _: &str) -> Done {
    let letter = Letter::open(None)?;
    let mut app = App::open(trial.programs.command(CONNECTOR), "codex-mcp-client")?;
    let done = in_a_session(trial, &mut app, letter.0);
    let closed = app.close();
    drop(letter);
    sleep(BUSY);
    done.and(closed)
}

fn in_a_session(trial: &mut Trial, app: &mut App, letter: Window) -> Done {
    let is_in_the_bar = || front_window().is_some_and(Window::is_ours);
    let field = || {
        until("the field for what they want", PATIENCE, || {
            let bars = top_windows().into_iter().filter(|window| window.is_ours());
            bars.flat_map(controls_of).find(|control| control.name == "Tell ChatGPT what to do")
        })
    };
    let person = trial.person.clone();
    let writes = thread::spawn(move || -> Done<bool> {
        field()?; // it comes when they have allowed this app to begin
        let has_keyboard = soon(is_in_the_bar);
        person.press(&[VK_H, VK_I, VK_RETURN]);
        Ok(has_keyboard)
    });
    let said = app.call("listen", json!({"say": "What shall I do?"}))?;
    let has_keyboard = writes.join().unwrap_or_else(|_| lost("The person has a fault."))?;
    let arrives = said == "The person says: hi" && !app.picture.is_empty();
    trial.check("in a session: the AI gets what the person writes in the bar, and a picture", arrives, &said);
    trial.check("in a session: they can write as soon as they have allowed it", has_keyboard, in_front());
    trial.check("in a session: the keyboard goes back", soon(|| front_window() == Some(letter)), in_front());

    let person = trial.person.clone();
    let closes = thread::spawn(move || -> Done {
        person.click(field()?.area);
        soon(is_in_the_bar);
        person.press(&[VK_ESCAPE]);
        Ok(())
    });
    let said = app.call("listen", json!({"say": "It is done."}))?;
    closes.join().unwrap_or_else(|_| lost("The person has a fault."))?;
    let ends = said.starts_with("The person has closed LightTravel's bar.");
    trial.check("in a session: it is told that they have closed the bar", ends, &said);
    Ok(())
}

fn notepad(trial: &mut Trial, _: &str) -> Done {
    let file = trial.papers.join("shopping list.txt");
    let said =
        trial.act("notepad", json!([{"do": "open", "target": "notepad"}, {"do": "type", "text": "Bread\nMilk"}]))?;
    trial.check("it opens Notepad and types", said.contains("Notepad") && said.contains("1. Done"), &said);
    let said =
        trial.act("save as", json!([{"do": "press", "keys": "ctrl+s"}, {"do": "wait_for", "text": "File name"}]))?;
    trial.check("it sees the dialog that opens", is_of(&said, "Save") && shows(&said, "Cancel"), &said);
    let said = trial.act("saved", json!([{"do": "type", "text": file}, {"do": "press", "keys": "enter"}]))?;
    let text = fs::read_to_string(&file).unwrap_or_default();
    let is_whole = text.trim_start_matches('\u{feff}').split_whitespace().eq(["Bread", "Milk"]);
    trial.check("the file is there with both lines", is_whole, format!("{said}{text:?}"));
    trial.check("it is back in the main window", is_of(&said, "shopping list"), &said);
    let said = trial.act("menu", json!([{"do": "click", "target": "File"}, {"do": "wait_for", "text": "Print"}]))?;
    let said = trial.look_for("menu", said, "Print")?;
    trial.check("it sees the menu that it opened", shows(&said, "Print"), &said);
    trial.act("menu closed", json!([{"do": "press", "keys": "escape"}, {"do": "press", "keys": "alt+f4"}]))?;
    Ok(())
}

fn settings_app(trial: &mut Trial, _: &str) -> Done {
    let said = trial.act("settings", json!([{"do": "open", "target": "settings"}]))?;
    // Its first start takes long.
    let said =
        trial.look_until("settings", said, json!({"window": "Settings"}), |said| shows(said, "Personalization"))?;
    let is_there = is_of(&said, "Settings") && shows(&said, "Accessibility");
    trial.check("it opens Settings and reads it", is_there, &said);
    let steps = json!([{"do": "click", "target": "Personalization"}, {"do": "wait_for", "text": "Colors"}]);
    let said = trial.act("settings turned", steps)?;
    let said = trial.look_for("settings turned", said, "Colors")?;
    trial.check("it turns to another page", shows(&said, "Colors"), &said);
    trial.act("settings closed", json!([{"do": "press", "keys": "alt+f4"}]))?;
    Ok(())
}

fn explorer(trial: &mut Trial, _: &str) -> Done {
    let (folder, other) = (trial.papers.clone(), trial.papers.join("Second place"));
    let name = folder.file_name().unwrap_or_default().to_string_lossy();
    let steps = json!([{"do": "open", "target": folder}, {"do": "wait_for", "text": "shopping list"}]);
    let said = trial.act("explorer", steps)?;
    let said = trial.look_until("explorer", said, json!({"window": name}), |said| shows(said, "shopping list"))?;
    trial.check("it opens a folder and reads it", shows(&said, "shopping list"), &said);
    let steps = json!([{"do": "right_click", "target": "shopping list"}, {"do": "wait_for", "text": "Properties"}]);
    let said = trial.act("explorer menu", steps)?;
    let said = trial.look_for("explorer menu", said, "Properties")?;
    trial.check("it sees the menu of the right mouse button", shows(&said, "Properties"), &said);
    trial.act("menu gone", json!([{"do": "press", "keys": "escape"}]))?;
    if build_of_windows() >= HAS_TABS {
        fs::create_dir(&other)?;
        let steps = json!([
            {"do": "press", "keys": "ctrl+t"}, {"do": "wait", "seconds": 2}, {"do": "press", "keys": "alt+d"},
            {"do": "type", "text": other}, {"do": "press", "keys": "enter"}, {"do": "wait", "seconds": 2},
        ]);
        let said = trial.act("explorer tabs", steps)?;
        let there = trial.look_until("explorer tabs", said, json!({}), |said| is_of(said, "Second place"))?;
        let said = trial.act("explorer turned", json!([{"do": "focus", "target": name}]))?;
        let turns = is_of(&there, "Second place") && is_of(&said, &name);
        trial.check("it turns to another tab of Explorer", turns, format!("{there}\n{said}"));
    } else {
        trial.checks.leave_out("The Explorer of this Windows has no tabs yet");
    }
    trial.act("explorer closed", json!([{"do": "press", "keys": "alt+f4"}]))?;
    Ok(())
}

/// Its places are pixels of the picture, in which the window of Paint is as large as the screen.
const CAT: &str = "<path d='M405 235 C400 200 402 170 410 148 C432 160 452 178 466 198 C482 194 508 194 524 198 C538 178 \
    558 160 580 148 C588 170 590 200 585 235 C602 275 590 325 550 345 C515 360 475 360 440 345 C400 325 388 275 405 235 Z'/>\
    <ellipse cx='450' cy='262' rx='19' ry='22'/><ellipse cx='540' cy='262' rx='19' ry='22'/>\
    <path d='M483 292 L507 292 L495 305 Z'/><path d='M495 305 C495 325 470 328 464 314'/>\
    <path d='M430 307 L342 310'/><path d='M560 307 L648 310'/>";

fn paint(trial: &mut Trial, _: &str) -> Done {
    let said = trial.act("paint", json!([{"do": "open", "target": "paint"}, {"do": "wait", "seconds": 3}]))?;
    if said.contains("was not found on this computer") {
        trial.checks.leave_out("This computer has no Paint");
        return Ok(());
    }
    let (what, title) = ("it draws a house in Paint", "Untitled - Paint");
    let said = trial.look_until("paint", said, json!({"window": title}), |said| is_of(said, title))?;
    if !is_of(&said, title) {
        trial.check(what, false, said);
        return Ok(());
    }
    let before = Picture::read(&trial.app.picture)?;
    let (width, height) = (before.width as f64, before.height as f64);
    let house = [(0.3, 0.75), (0.3, 0.5), (0.4, 0.35), (0.5, 0.5), (0.5, 0.75), (0.3, 0.75)];
    let path = house.map(|(x, y)| [x * width, y * height].map(|side: f64| side.round_ties_even() as i64));
    let said = trial.act("paint house", json!([{"do": "drag", "path": path}]))?;
    let after = Picture::read(&trial.app.picture)?;
    if (after.width, after.height) != (before.width, before.height) {
        return lost("The window of Paint has another size now.");
    }
    let part = |side: f64, from: f64, to: f64| (from * side) as usize..(to * side) as usize;
    let (rows, columns) = (part(height, 0.34, 0.77), part(width, 0.29, 0.51));
    let both = before.rows().zip(after.rows()).skip(rows.start).take(rows.len());
    let changed = both.flat_map(|(old, new)| old[columns.clone()].iter().zip(&new[columns.clone()]));
    let many = changed.filter(|(old, new)| !is_like(**old, **new, 61)).count();
    let said = format!("{many} pixels of {width}x{height}\n{said}");
    trial.check(what, many as f64 > 1.2 * width * 0.6, said);
    // A head with two ears and a face, and a colour that must not run out of it.
    trial.act("paint empty", json!([{"do": "press", "keys": "ctrl+a"}, {"do": "press", "keys": "delete"}]))?;
    let said = trial.act(
        "paint cat",
        json!([
            {"do": "click", "target": "Brushes"}, // to select everything has changed the tool
            {"do": "draw", "svg": CAT},
            {"do": "click", "target": "Fill with color"},
            {"do": "click", "x": 717, "y": 59}, // orange, which has no name there
            {"do": "click", "x": 495, "y": 230},
            {"do": "wait", "seconds": 0.5},
        ]),
    )?;
    let after = Picture::read(&trial.app.picture)?;
    let is_orange =
        |x: usize, y: usize| is_like(after.rows().nth(y).map_or([0; 3], |row| row[x]), [0xFF, 0x7F, 0x27], 30);
    let inside = [(495, 210), (415, 270), (560, 300), (415, 165), (575, 165)].iter().all(|(x, y)| is_orange(*x, *y));
    let outside = [(300, 200), (495, 170), (700, 300), (495, 380)].iter().any(|(x, y)| is_orange(*x, *y));
    trial.check("it draws a cat in Paint, and the colour stays in its head", inside && !outside, said);
    trial.act("paint closed", json!([{"do": "press", "keys": "alt+f4"}, {"do": "wait", "seconds": 1}]))?;
    trial.act("paint gone", json!([{"do": "click", "target": "Don't save"}]))?;
    Ok(())
}

// --- in browsers ----------------------------------------------------------------------------------

fn program(name: &str) -> Done<String> {
    installed(name).map_or_else(|| lost(format!("There is no {name} here.")), Ok)
}

fn page_called(title: &str) -> Option<Window> {
    open_windows().into_iter().find(|window| window.title().starts_with(title))
}

/// Browsers ask Windows and their person for things once, and here nobody would answer.
fn first_start(trial: &mut Trial, name: &str) -> Done {
    let (began, _page) = (now(), Page::grid(&program(name)?, 1.0, false)?);
    opened(trial, "Grid test")?;
    if page_called("Grid test").is_none() {
        // The next start decides. But whoever reads this should know where the time went.
        let there: Vec<_> = open_windows().into_iter().map(|window| name_of(Some(window))).collect();
        println!("       Its page did not come. These windows are open: {}", there.join(", "));
        trial.witness.tell(began);
    }
    seconds(8.0);
    Ok(())
}

/// Until the page is there, and until its browser is done with its own first start.
fn opened(trial: &mut Trial, title: &str) -> Done {
    let _ = until("the page", PATIENCE, || page_called(title)).and_then(turn_to); // or LightTravel says what is there instead
    // No AI is quicker. And Firefox 162 never tells what is in a page when it was asked too early: within the first third
    // of a second in 11 of 30 tries, after a second in none of 16.
    seconds(1.0);
    let end = Instant::now() + PATIENCE;
    while !is_of(&trial.app.call("look", json!({"window": title}))?, title) {
        if Instant::now() > end {
            return Ok(());
        }
        seconds(0.5);
    }
    let Some(window) = page_called(title) else { return lost("The page has gone.") };
    let mut quiet = Instant::now();
    while quiet.elapsed() < Duration::from_secs(3) && Instant::now() < end {
        if window.answer() > Duration::from_millis(100) {
            quiet = Instant::now();
        }
        seconds(0.02);
    }
    Ok(())
}

/// The steps that need no more than a name.
fn step(kind: &str, target: &str) -> Value {
    if kind == "wait_for" { json!({"do": kind, "text": target}) } else { json!({"do": kind, "target": target}) }
}

fn grid(trial: &mut Trial, name: &str) -> Done {
    let time = 10.0;
    let mut page = Page::grid(&program(name)?, time, false)?;
    trial.attempt(format!("{name}: the test runs"), |trial| {
        opened(trial, "Grid test")?;
        trial.first(&format!("grid {name}"), "Grid test", json!([step("wait_for", "Start")]))?;
        let area = grid_in(&trial.app.picture)?;
        let what = json!({"when": {"color": "#00d5f5"}, "area": area, "seconds": time + 2.0, "times": 2000});
        let said = trial.app.call("react", what)?;
        let mut report = page.report()?;
        trial.keep(&format!("grid {name} afterwards"))?;
        let (log, beside) = (report["log"].take(), report["beside"].take());
        tell_of_the_grid(&report, serde_json::from_value(log)?, &beside);
        let went_well = report["clicks"].as_f64() > Some(time) && report["missed"] == 0;
        trial.check(format!("{name}: many hits, and none missed"), went_well, said);
        Ok(())
    });
    Ok(())
}

/// When, which square, and after how long it was hit. Nothing for a click beside the lit one.
type Click = (f64, i64, Option<f64>);

fn tell_of_the_grid(report: &Value, log: Vec<Click>, beside: &Value) {
    println!("       {report}");
    for miss in beside.as_array().into_iter().flatten() {
        println!("       a click beside: {miss}");
    }
    let mut waits: Vec<(f64, f64)> = log.iter().filter_map(|(at, _, wait)| Some(((*wait)?, *at))).collect();
    waits.sort_by(|a, b| b.0.total_cmp(&a.0));
    let waits: Vec<_> =
        waits.iter().take(4).map(|(wait, at)| format!("{wait:.0} ms at {:.1} s", at / 1000.0)).collect();
    println!("       longest waits: {}", waits.join(", "));
    for (n, (at, square, _)) in log.iter().enumerate().filter(|(_, (_, _, wait))| wait.is_none()) {
        let hit = |(_, square, wait): &Click| wait.map(|_| square.to_string());
        let last = log[..n].iter().rev().find_map(hit).unwrap_or("nothing".into());
        let next = log[n..].iter().find_map(hit).unwrap_or("nothing".into());
        let at = at / 1000.0;
        println!("       beside at {at:.1} s: square {square}. Before it {last} was hit, after it {next}.");
    }
}

/// Fills in a page: clicks into fields, types, changes its mind, and presses the button.
fn form(trial: &mut Trial, name: &str) -> Done {
    let mut page = Page::other(&program(name)?, FORM, &[], "form")?;
    trial.attempt(format!("{name}: the form is sent"), |trial| {
        opened(trial, "Grid test")?;
        trial.first(&format!("form {name}"), "Grid test", json!([step("wait_for", "Your city")]))?;
        let steps = json!([
            {"do": "click", "target": "Your name"},
            {"do": "type", "text": "Peter Müller 🚀"},
            {"do": "press", "keys": "tab"},
            {"do": "type", "text": "Londn"},
            {"do": "press", "keys": "ctrl+a"},
            {"do": "type", "text": "Lisbon"},
            {"do": "click", "target": "Send it"},
            {"do": "wait_for", "text": "Thank you!"},
        ]);
        let said = trial.act(&format!("form {name}"), steps)?;
        let got = page.report()?;
        let is_right = got == json!(["Peter Müller 🚀", "Lisbon"]);
        trial.check(format!("{name}: a form is filled in and sent"), is_right, format!("{got}\n{said}"));
        Ok(())
    });
    Ok(())
}

type Spot = (f64, f64);

fn far((x, y): Spot, (other_x, other_y): Spot) -> f64 {
    (x - other_x).hypot(y - other_y)
}

fn smallest(numbers: impl Iterator<Item = f64>) -> f64 {
    numbers.fold(f64::INFINITY, f64::min)
}

fn largest(numbers: impl Iterator<Item = f64>) -> f64 {
    numbers.fold(f64::NEG_INFINITY, f64::max)
}

/// Finds a page in a hidden tab, draws in it, holds keys, lets a program play, and carries a card.
fn playground(trial: &mut Trial, name: &str) -> Done {
    let mut page = Page::other(&program(name)?, PLAYGROUND, &["mail"], "play")?;
    trial.attempt(format!("{name}: the playground works"), |trial| {
        opened(trial, "Mail")?;
        let steps = json!([step("focus", "Grid test playground"), step("wait_for", "I am done")]);
        let said = trial.first(&format!("tab {name}"), "Grid test playground", steps)?;
        let is_there = is_of(&said, "Grid test playground");
        trial.check(format!("{name}: it finds the page in a hidden tab"), is_there, &said);

        let picture = Picture::read(&trial.app.picture)?;
        let (columns, rows) = picture.count(|pixel| is_like(pixel, [0x70, 0x48, 0xE8], 40));
        let (Some((left, right)), Some((top, _))) = (span(&columns, 120.0), span(&rows, 250.0)) else {
            return lost("The drawing area is not in the picture.");
        };
        let scale = (right + 1 - left) as f64 / 608.0; // with its frame, which is four wide
        let place = |(x, y): Spot| {
            let at = |begins: usize, side: f64| (begins as f64 + (4.0 + side) * scale).round_ties_even() as i64;
            [at(left, x), at(top, y)]
        };
        let house = [(60.0, 280.0), (60.0, 150.0), (150.0, 60.0), (240.0, 150.0), (240.0, 280.0), (60.0, 280.0)];
        let circle: [Spot; 9] = std::array::from_fn(|i| {
            let angle = i as f64 * PI / 4.0;
            (430.0 + 100.0 * angle.cos(), 170.0 + 100.0 * angle.sin())
        });
        let steps = json!([
            {"do": "drag", "path": house.map(place)},
            {"do": "drag", "path": circle.map(place), "curve": true},
            {"do": "press", "keys": "left", "seconds": 1},
        ]);
        let mut said = trial.act(&format!("drawing {name}"), steps)?;
        trial.witness.note("a program shall roll the ball");
        said += &trial.app.call("react", json!({"program": ROLL, "seconds": 45}))?; // it stops by itself, and the page may be slow
        trial.witness.note("it has ended");
        trial.keep(&format!("ball {name}"))?;
        let path = [(60.0, 440.0), (400.0, 440.0)].map(place);
        let away = trial.act(&format!("card held {name}"), json!([{"do": "drag", "path": path}]))?;
        let steps = json!([{"do": "drag", "target": "Yellow card", "to": "Put it here"}]);
        let mut kept = trial.act(&format!("card carried {name}"), steps)?;
        let steps = json!([step("click", "I am done"), step("wait_for", "Thank you!")]);
        kept += &trial.act(&format!("playground {name}"), steps)?;
        let log = page.report()?;
        trial.witness.add(serde_json::from_value::<Vec<(f64, String)>>(log["noticed"].clone())?);

        let lines: Vec<Vec<Spot>> = serde_json::from_value(log["lines"].clone())?;
        let nothing = vec![];
        let (straight, round) = (lines.first().unwrap_or(&nothing), lines.get(1).unwrap_or(&nothing));
        let near = house.map(|corner| smallest(straight.iter().map(|spot| far(corner, *spot))));
        trial.check(
            format!("{name}: it draws a line through all its places"),
            lines.len() == 2 && largest(near.into_iter()) < 3.0,
            format!("{} lines, {near:?}\n{said}", lines.len()),
        );
        let away_from_middle = || round.iter().map(|spot| far((430.0, 170.0), *spot));
        let (least, most) = (smallest(away_from_middle()), largest(away_from_middle()));
        let is_round = !round.is_empty() && 97.0 < least && most < 103.0;
        trial.check(format!("{name}: and a round one"), is_round, format!("{least} to {most}"));
        let (keys, held) = (&log["keys"], &log["keys"][0]);
        let stays = held["seconds"].as_f64().is_some_and(|long| 0.9 < long && long < 1.5);
        trial.check(
            format!("{name}: a key stays down for a second and repeats"),
            held["key"] == "ArrowLeft" && stays && held["again"].as_f64() > Some(8.0),
            keys.to_string(),
        );
        let ball = log["ball"].as_f64().unwrap_or(-1.0);
        let is_there = (ball - 431.0).abs() <= 6.0;
        trial.check(format!("{name}: a program rolls the ball to its mark"), is_there, format!("{ball}\n{said}"));
        // The first time was by messages, and then it has to put it back. A slow browser begins only when the line has
        // ended already, so nobody notices. Windows ends that at once and drops nothing: tried 540 times.
        let noticed = i64::from(away.contains("picked something up"));
        let count = |what: &str| log[what].as_i64().unwrap_or(-1);
        let (dropped, carried) = (count("dropped"), count("carried"));
        trial.check(
            format!("{name}: messages carry nothing away"),
            dropped == 1 && (1 + noticed..=2).contains(&carried),
            format!("dropped {dropped}, carried {carried}\n{away}"),
        );
        trial.check(format!("{name}: a card is carried into its box"), dropped > 0, kept);
        Ok(())
    });
    Ok(())
}

/// The person turns to their letter while the AI is at work in a page. Nothing that it types or holds down gets lost.
fn behind(trial: &mut Trial, name: &str) -> Done {
    let title = "Grid test playground";
    let mut page = Page::other(&program(name)?, PLAYGROUND, &["front"], "play")?;
    let mut letter = None;
    trial.attempt(format!("{name}: it works behind another window"), |trial| {
        opened(trial, title)?;
        let Some(window) = page_called(title) else { return lost("The page has gone.") };
        let paper = letter.insert(Letter::open(None)?).0;
        paper.put((900, 60), (700, 700)); // beside the page
        window.raise();
        let mut said = trial.first(&format!("field {name}"), title, json!([step("click", "Some words")]))?;
        trial.person.turns_to(paper);
        let steps = json!([{"do": "type", "text": "Bread"}, {"do": "press", "keys": "right", "seconds": 1}]);
        said += &trial.act(&format!("behind {name}"), steps)?;
        let stays = front_window() == Some(paper);
        window.raise();
        let person = trial.person.clone();
        let turning = thread::spawn(move || {
            seconds(1.5);
            person.turns_to(paper);
        });
        trial.witness.note("a key shall stay down for four seconds");
        let steps = json!([{"do": "press", "keys": "right", "seconds": 4}]);
        said += &trial.act(&format!("turned away {name}"), steps)?;
        let _ = turning.join();
        let stays = stays && front_window() == Some(paper);
        trial.act(&format!("behind done {name}"), json!([step("click", "I am done")]))?;
        let log = page.report()?;
        trial.witness.add(serde_json::from_value::<Vec<(f64, String)>>(log["noticed"].clone())?);

        let (words, keys) = (&log["words"], &log["keys"]);
        let types_on = words == "Bread";
        trial.check(
            format!("{name}: it types on after the person has turned away"),
            types_on,
            format!("{words}\n{said}"),
        );
        let right = keys.as_array().into_iter().flatten().filter(|key| key["key"] == "ArrowRight");
        let held: Vec<f64> = right.filter_map(|key| key["seconds"].as_f64()).collect();
        let said = format!("{keys}\n{said}");
        let is_held = held.first().is_some_and(|long| 0.8 < *long && *long < 1.6);
        trial.check(format!("{name}: and holds down a key"), is_held, &said);
        let is_held = held.len() > 1 && held.last().is_some_and(|long| 1.8 < *long && *long < 4.6);
        trial.check(format!("{name}: also when they turn away in the middle of it"), is_held, &said);
        trial.check(format!("{name}: and their window stays in front"), stays, in_front());
        Ok(())
    });
    drop(page);
    drop(letter);
    sleep(BUSY);
    Ok(())
}

// --- the races ------------------------------------------------------------------------------------

/// The four races, while a letter lies over them. No model may see anything of that letter.
fn races(trial: &mut Trial, _: &str) -> Done {
    let paper = trial.papers.join("secret letter.txt");
    fs::write(&paper, "A secret for nobody but me\n".repeat(80))?;
    let letter = Letter::open(Some(&paper))?;
    letter.0.put_on_top((40, 110), (900, 860)); // but not over the bar
    let mut rounds = Rounds::new(&trial.programs, false);
    let mut mode = "";
    let done = (|| -> Done {
        for (name, unseen) in [("look", false), ("color", true), ("one", false), ("board", true)] {
            (mode, rounds.unseen) = (name, unseen);
            let (asked, guesses) = (trial.person.answers(), trial.model.shown().guesses);
            let score = rounds.play(&mut trial.app, mode, 6.0)?;
            trial.keep(&format!("race {mode}"))?;
            let guesses = trial.model.shown().guesses - guesses; // those of the stand-in are no misses of LightTravel
            let guessed =
                if guesses > 0 { format!(" The stand-in had to guess {guesses} times.") } else { String::new() };
            println!("       {score}{guessed}");
            let count = |names: [&str; 2]| names.iter().find_map(|name| score[*name].as_i64());
            let (hits, misses) = (count(["clicks", "right"]), count(["missed", "wrong"]));
            let went_well = hits > Some(5) && misses.is_some_and(|misses| misses - (guesses as i64) < 5);
            trial.check(format!("races: it hits in “{mode}”"), went_well, score.to_string());
            if trial.person.answers() == asked {
                let (how, used) = rounds.person();
                let what = format!("races: and leaves the person's mouse and keyboard alone in “{mode}”");
                trial.check(what, !used, how);
            } else {
                println!("       The person was asked in this one, so their own click on the bar counts, too.");
            }
        }
        let mut as_people_do = trial.programs.this_one()?;
        let done = as_people_do.args(["clicks", "look:5"]).stdout(Stdio::piped()).stderr(Stdio::piped()).output()?;
        let said = String::from_utf8_lossy(&[done.stdout, done.stderr].concat()).into_owned();
        let hits = number_between(&said, "\"clicks\":", ",");
        trial.check("races: they can be started as docs/tests.md says", hits > Some(5.0), said);

        let before = trial.model.shown().bright.len();
        let model = trial.model.clone();
        thread::spawn(move || {
            let is_on = || (model.shown().bright.len() > before + 5).then_some(());
            if until("a race that is on", PATIENCE, is_on).is_ok() {
                called("Grid test").into_iter().for_each(Window::close);
            }
        });
        rounds.unseen = false;
        match rounds.play(&mut trial.app, "look", 30.0) {
            Ok(score) => trial.check("races: one ends when its window closes", false, score.to_string()),
            Err(Trouble::Lost(_)) => {}
            Err(no) => return Err(no),
        }
        seconds(2.0);
        let shown = trial.model.shown();
        let (pictures, words) = (shown.bright.len(), shown.words.len());
        let brightest = largest(shown.bright.iter().copied());
        println!(
            "       It was shown {pictures} pictures, the brightest to {:.1}%, and {words} texts.",
            100.0 * brightest
        );
        let nothing_else = brightest < 0.1 && !shown.words.iter().any(|words| words.contains("secret"));
        trial.check(
            "races: the model has seen them, and nothing of the letter",
            pictures > before + 5 && words > 5 && nothing_else,
            format!("{:?}", &shown.words[words.saturating_sub(3)..]),
        );
        Ok(())
    })();
    if let Err(why) = done {
        trial.check(format!("races: “{mode}” runs"), false, why.to_string());
    }
    Ok(())
}

// --- all of it --------------------------------------------------------------------------------------

/// Says which computer this is, as for a report. In there is also where LightTravel keeps its logs.
fn about(programs: &Programs) -> Done<PathBuf> {
    let done = programs.command(COMMANDS).arg("check").stdout(Stdio::piped()).output()?;
    let said = String::from_utf8_lossy(&done.stdout);
    println!("{}", said.trim());
    let place = said.lines().find_map(|line| line.strip_prefix("Settings and logs are in "));
    match place.filter(|_| done.status.success()) {
        Some(place) => Ok(Path::new(place.trim()).join("logs")),
        None => lost("LightTravel does not say where its logs are."),
    }
}

fn tell_the_logs(folder: &Path) {
    let files = fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path());
    let mut files: Vec<_> = files.filter(|file| file.extension().is_some_and(|end| end == "log")).collect();
    files.sort();
    for file in files {
        let text = String::from_utf8_lossy(&fs::read(&file).unwrap_or_default()).into_owned();
        let from = text.char_indices().rev().nth(2499).map_or(0, |(at, _)| at);
        println!("--- {}\n{}", file.file_name().unwrap_or_default().display(), &text[from..]);
    }
}

/// Whether nothing of LightTravel is there any more.
fn has_left() -> bool {
    !host_is_there() && !top_windows().into_iter().any(Window::is_ours)
}

type Part = fn(&mut Trial, &str) -> Done;

/// Whether everything went well.
pub fn run(words: &[String]) -> Done<bool> {
    let [folder, only @ ..] = words else { return lost("Where do the pictures go?") };
    let (folder, model, mut programs) = (PathBuf::from(folder), Arc::new(Model::open()?), Programs::built()?);
    programs.tell("LIGHTTRAVEL_QUICK_URL", model.address.clone());
    programs.tell("LIGHTTRAVEL_QUICK_MODEL", "stand-in".into());
    let logs = about(&programs)?;
    let papers = env::temp_dir().join(format!("papers{}", process::id()));
    fs::create_dir_all(&folder)?;
    fs::create_dir_all(&papers)?;
    let witness = Witness::come();
    let person = Person::sit_down(&witness);
    let (own, own_logs) = (witness.clone(), logs.clone());
    thread::spawn(move || {
        sleep(LIMIT);
        println!("  NO   IT TAKES FAR TOO LONG");
        own.tell(now() - 120.0);
        tell_the_logs(&own_logs);
        process::exit(1);
    });
    let app = App::open(programs.command(CONNECTOR), "claude-ai")?;
    let checks = Checks::default();
    let programs = Arc::new(programs);
    let mut trial = Trial { folder, app, programs, model, witness, person, papers, checks };

    let began = Instant::now();
    let said = trial.app.call("look", json!({}))?;
    let is_there = said.to_lowercase().contains("window");
    trial.check("the bar comes, the person allows it, and the screen is there", is_there, first(&said, 300));
    let (took, answers) = (began.elapsed().as_secs_f64(), trial.person.answers());
    println!("From the first question of the AI to its first picture: {took:.1} s, with {answers} answers");

    let mut parts: Vec<(&str, Part)> = vec![
        ("The bar", the_bar),
        ("A session", a_session),
        ("Notepad", notepad),
        ("Settings", settings_app),
        ("Explorer", explorer),
        ("Paint", paint),
    ];
    for browser in BROWSERS {
        if installed(browser).is_none() {
            trial.checks.leave_out(format!("This computer has no {browser}"));
            continue;
        }
        let all: [Part; 5] = [first_start, grid, form, playground, behind];
        parts.extend(all.map(|part| (browser, part)));
    }
    parts.push(("The races", races));
    for (name, part) in parts {
        if !only.is_empty() && !only.iter().any(|wanted| wanted == name) {
            continue;
        }
        println!("{name}");
        let (began, failed) = (now(), trial.checks.failed.len());
        let done = catch_unwind(AssertUnwindSafe(|| part(&mut trial, name)));
        if let Err(why) = done.unwrap_or_else(|_| lost("The trial itself has a fault.")) {
            trial.check(format!("{name}: the trial gets to its end"), false, why.to_string());
        }
        if trial.checks.failed.len() > failed {
            trial.witness.tell(began);
        }
    }

    let was_there = host_is_there();
    let Trial { app, mut checks, papers, .. } = trial;
    if let Err(why) = app.close() {
        checks.check("the connector ends", false, why.to_string());
    }
    println!("The connector is closed. Now the host has three minutes until it leaves by itself.");
    let began = Instant::now();
    let _ = until("its end", LEAVES + Duration::from_secs(20), || has_left().then_some(()));
    let what = format!("the host leaves, here after {:.0} s", began.elapsed().as_secs_f64());
    checks.check(what, was_there && has_left(), if was_there { "It is still there." } else { "It was gone already." });
    tell_the_logs(&logs);
    let _ = fs::remove_dir_all(papers);
    let Checks { many, failed, left_out } = checks;
    if !left_out.is_empty() {
        println!("Left out: {}.", left_out.join("; "));
    }
    if failed.is_empty() {
        println!("Everything worked, in {many} checks.");
    } else {
        println!("{} of {many} did not work: {}", failed.len(), failed.join("; "));
    }
    Ok(failed.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_step_has_waited_for_in_vain_is_not_there() {
        let said = "1. Done: Click “File”\n2. Not done: Wait for “Print”. “Print” is not in “a - Notepad”.\n\
                    Screenshot 1280x669 of “a - Notepad”, the window you work in.\n\
                    In the picture (as a target, use a text, or its number with the #):\n#1 menu “File” 15,36";
        assert!(shows(said, "File") && !shows(said, "Print"));
        assert!(is_of(said, "a - Notepad") && !is_of(said, "Print"));
    }
}
