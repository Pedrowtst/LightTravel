// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! How many clicks a minute, the way another AI app would make them: through LightTravel's connector.
//!
//!     look   the grid test of docs/grid.html, with the rules of the one that OpenAI shows for Skydive.
//!            The quick model sees a picture of every new square and says where it is.
//!     color  the same page, with a reflex: LightTravel is told the colour once and no model looks again.
//!            Do not compare it with the others as if one did.
//!     one    Pairs, a card at a time: every click needs a thought.
//!     board  Pairs, everything on the table at once.
//!
//! No model gets to see anything but the race. There is only one, LightTravel's quick model, and it gets something only
//! while LightTravel follows a rule. That happens in one window, the one in the last picture that LightTravel gave: the model
//! gets a part of that window's own picture, without what lies over it or beside it, and nothing any more once it has
//! closed. So before every rule, Race::ask() makes sure that the last picture is one of the race, and that the window which
//! was opened for it is the only one with that name. Pictures for this test itself go no further.
//!
//! Page and window keep time and score on their own, in their own process.

use std::process::Child;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::thread::{self, sleep};
use std::time::{Duration, Instant};
use std::{env, fmt, fs, process};

use serde_json::{Value, json};

use crate::app::App;
use crate::browser::usual_one;
use crate::desktop::{Window, last_input, open_windows, pointer};
use crate::page::Page;
use crate::patience::{Done, PATIENCE, Trouble, lost};
use crate::picture::{Picture, is_like, span};
use crate::programs::{COMMANDS, Programs, ends};

/// What can be raced.
pub const MODES: [&str; 4] = ["look", "color", "one", "board"];
/// So long the person may take to answer.
const TIME_TO_ANSWER: Duration = Duration::from_secs(900);
/// How LightTravel says that the person does not want something, or not now.
const STOPS: [&str; 7] = ["said no", "stopped", "paused", "has paused", "closed", "has not answered", "uses"];
const LINES: [u8; 3] = [0x2C, 0x3D, 0x5E]; // the colour of the grid's lines

/// What an AI would write after one look at the window. No hints about the kinds of pairs.
fn rule(mode: &str) -> Value {
    match mode {
        "color" => json!({"when": {"color": "#00d5f5"}}),
        "look" => json!({"rule": "Click the Start button if there is one. Otherwise click the lit square.",
                         "see": true, "unsure": "guess"}),
        "one" => json!({"rule": "The first line is a card. Click the other card that belongs with it.",
                        "unsure": "guess"}), // it is a game
        _ => json!({"rule": "Every card belongs with exactly one other card. Click the two that belong together.",
                    "unsure": "guess", "pairs": true}),
    }
}

pub fn called(title: &str) -> Vec<Window> {
    open_windows().into_iter().filter(|window| window.title() == title).collect()
}

/// What stands between these two, as a number, at the first place where that is one.
pub fn number_between(text: &str, before: &str, behind: &str) -> Option<f64> {
    text.match_indices(before).find_map(|(at, _)| text[at + before.len()..].split_once(behind)?.0.parse().ok())
}

/// The beginning of what somebody said.
pub fn first(text: &str, letters: usize) -> String {
    text.chars().take(letters).collect()
}

/// The window of one round, and LightTravel at work in it and nowhere else.
struct Race<'a> {
    app: &'a mut App,
    title: &'static str,
    window: Option<Window>,
    /// The last answer, which also says what the last picture was of.
    said: String,
}

impl<'a> Race<'a> {
    fn new(app: &'a mut App, title: &'static str) -> Done<Race<'a>> {
        if !called(title).is_empty() {
            return lost(format!("There is a “{title}” already. Close it, or LightTravel could take it for the race."));
        }
        Ok(Race { app, title, window: None, said: String::new() })
    }

    /// Until it is there, LightTravel looks at it, and there is something to press.
    fn begin(&mut self, hidden: bool) -> Done {
        let end = Instant::now() + PATIENCE;
        while !self.is_all_that_it_sees() {
            if Instant::now() > end {
                return lost(format!("The race did not open. LightTravel says: {}", first(&self.said, 300)));
            }
            sleep(Duration::from_millis(300));
            if self.window.is_none() {
                self.window = called(self.title).first().copied();
                if let Some(window) = self.window.filter(|_| hidden) {
                    hide(window)?;
                }
            }
            if self.window.is_some() {
                self.ask("look", json!({"window": self.title}))?;
            }
        }
        // Some windows take a while to say what is in them.
        let end = Instant::now() + PATIENCE;
        while !self.ask("act", json!({"steps": [{"do": "wait_for", "text": "Start"}]}))?.contains("1. Done")
            && Instant::now() < end
        {}
        Ok(())
    }

    fn is_all_that_it_sees(&self) -> bool {
        let Some(window) = self.window else { return false };
        self.said.contains(&format!("of “{}”, the window you work in", self.title)) && called(self.title) == [window]
    }

    /// What LightTravel says to that. The person may take their time to allow it.
    fn ask(&mut self, tool: &str, arguments: Value) -> Done<String> {
        let end = Instant::now() + TIME_TO_ANSWER;
        loop {
            if tool == "react" && !self.is_all_that_it_sees() {
                return lost("LightTravel does not look at the race any more, so no model gets to see what it sees.");
            }
            let said = self.app.call(tool, arguments.clone())?;
            let is_no = self.app.refused && STOPS.iter().any(|what| said.contains(&format!("The person {what}")));
            if !is_no {
                self.said.clone_from(&said);
                return Ok(said);
            }
            // Else they have only not answered yet.
            if !said.contains("all this again") || Instant::now() > end {
                return Err(Trouble::No(said));
            }
        }
    }
}

/// At the very back, where one of the person's windows covers all of it. Beyond the edge of the screen, no window of Pairs
/// would draw itself.
fn hide(window: Window) -> Done {
    let own = window.frame();
    for other in open_windows() {
        let area = other.frame();
        let x = (area.left + area.right - own.width()).div_euclid(2);
        let y = (area.top + area.bottom - own.height()).div_euclid(2);
        let is_the_desktop = other.title() == "Program Manager";
        if x >= area.left && y >= area.top && other != window && !is_the_desktop {
            window.put_at_the_back((x, y));
            return Ok(());
        }
    }
    lost("No open window is large enough to hide the race.")
}

/// For how long the person used their own mouse and keyboard. Never what they did with them.
#[derive(Default)]
struct Meanwhile {
    /// In tenths of a second.
    moved: AtomicU32,
    used: AtomicU32,
}

impl Meanwhile {
    fn watch() -> Arc<Meanwhile> {
        let meanwhile = Arc::new(Meanwhile::default());
        let own = Arc::downgrade(&meanwhile);
        thread::spawn(move || {
            let mut before = (pointer(), last_input());
            while let Some(own) = own.upgrade() {
                let now = (pointer(), last_input());
                own.moved.fetch_add(u32::from(before.0 != now.0), SeqCst);
                own.used.fetch_add(u32::from(before.1 != now.1), SeqCst);
                before = now;
                drop(own);
                sleep(Duration::from_millis(100));
            }
        });
        meanwhile
    }

    fn begin(&self) {
        self.moved.store(0, SeqCst);
        self.used.store(0, SeqCst);
    }
}

impl fmt::Display for Meanwhile {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [used, moved] = [&self.used, &self.moved].map(|tenths| f64::from(tenths.load(SeqCst)) / 10.0);
        write!(out, "they used their mouse or keyboard for {used:.1} s, and their mouse moved for {moved:.1} s")
    }
}

/// Where the grid is in a screenshot: left, top, right and bottom. An AI sees that for itself.
pub fn grid_in(picture: &str) -> Done<[usize; 4]> {
    let picture = Picture::read(picture)?;
    let (columns, rows) = picture.count(|pixel| is_like(pixel, LINES, 24));
    let across = span(&columns, 0.4 * picture.height as f64);
    let down = span(&rows, 0.4 * picture.width as f64);
    match (across, down) {
        (Some((left, right)), Some((top, bottom))) if left < right && top < bottom => {
            Ok([left, top, right + 1, bottom + 1])
        }
        _ => lost("LightTravel does not see the grid."),
    }
}

/// The part of an answer that is not about the picture.
fn about_it(said: &str) -> &str {
    said.split("Screenshot").next().unwrap_or_default().trim()
}

/// A game that ends with its round.
struct Game(Child);

impl Drop for Game {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// One app plays all of them, so that the person has to allow it only once.
pub struct Rounds {
    programs: Arc<Programs>,
    pub unseen: bool,
    meanwhile: Arc<Meanwhile>,
}

impl Rounds {
    pub fn new(programs: &Arc<Programs>, unseen: bool) -> Rounds {
        Rounds { programs: programs.clone(), unseen, meanwhile: Meanwhile::watch() }
    }

    /// How the person used their mouse and keyboard in the last round, and whether they did at all.
    pub fn person(&self) -> (String, bool) {
        (self.meanwhile.to_string(), self.meanwhile.used.load(SeqCst) > 0)
    }

    /// The score, as the page or the window has counted it.
    pub fn play(&self, app: &mut App, mode: &str, seconds: f64) -> Done<Value> {
        if ["look", "color"].contains(&mode) { self.grid(app, mode, seconds) } else { self.pairs(app, mode, seconds) }
    }

    fn grid(&self, app: &mut App, mode: &str, seconds: f64) -> Done<Value> {
        let mut race = Race::new(app, "Grid test")?;
        let mut page = Page::grid(&usual_one()?, seconds, self.unseen)?;
        race.begin(false)?;
        let area = grid_in(&race.app.picture)?;
        println!("The grid is at {area:?} in the picture that the AI gets.");
        self.meanwhile.begin();
        // One call covers the start and the whole minute.
        let (mut calls, mut left) = (0, seconds + 2.0);
        while !page.has_reported() && left > 0.0 {
            let mut what = rule(mode);
            what["area"] = json!(area);
            what["seconds"] = json!(left.min(60.0)); // a reflex lasts 40 or 60 seconds at most
            what["times"] = json!(2000);
            let said = race.ask("react", what)?;
            println!("LightTravel says:   {}", about_it(&said));
            // Without the time in which the person was asked.
            let Some(ran) = number_between(&said, " in ", " seconds") else { return lost("It did not go on.") };
            (left, calls) = (left - ran.max(1.0), calls + 1);
        }
        println!("The person:       {}", self.meanwhile);
        let mut report = page.report()?;
        if let Some(report) = report.as_object_mut() {
            report.retain(|name, _| !["log", "beside"].contains(&&**name));
            report.insert("calls".into(), calls.into());
        }
        Ok(report)
    }

    fn pairs(&self, app: &mut App, mode: &str, seconds: f64) -> Done<Value> {
        let mut race = Race::new(app, "Pairs")?;
        let out = env::temp_dir().join(format!("lighttravel-score-{}.json", process::id()));
        let _ = fs::remove_file(&out);
        let mut command = self.programs.command(COMMANDS);
        command.args(["pairs", "--seconds", &seconds.to_string(), "--out"]).arg(&out);
        command.args((mode == "board").then_some("--board")).args(self.unseen.then_some("--unseen"));
        let mut game = Game(command.spawn()?);
        race.begin(self.unseen)?;
        let said = &race.said;
        let size = number_between(said, "Screenshot ", "x");
        let start = said.split_once("“Start” ").and_then(|(_, place)| {
            let (x, y) = place.lines().next()?.split_once(',')?;
            Some((x.parse::<f64>().ok()?, y.parse::<f64>().ok()?))
        });
        let (Some(size), Some((x, y))) = (size, start) else {
            return lost(format!("LightTravel does not see the cards. It says: {}", first(said, 300)));
        };
        let unit = size / 853.0; // the window's width before Windows makes it larger
        let area = |left: f64, top: f64, right: f64, bottom: f64| {
            json!([x + left * unit, y + top * unit, x + right * unit, y + bottom * unit])
        };
        // The question to the person comes before the clock runs. Under the button there is nothing to click yet.
        let mut what = rule(mode);
        (what["area"], what["seconds"]) = (area(-40.0, 60.0, 40.0, 100.0), json!(1));
        race.ask("react", what.clone())?;
        if !race.ask("act", json!({"steps": [{"do": "click", "target": "Start"}]}))?.contains("1. Done") {
            return lost(format!("The race did not start. LightTravel says: {}", first(&race.said, 300)));
        }
        self.meanwhile.begin();
        // The cards around the button, without the score and the clock below them.
        let top = if mode == "one" { -184.0 } else { -80.0 };
        what["area"] = area(-406.0, top, 406.0, 172.0);
        (what["seconds"], what["times"]) = (json!(seconds), json!(2000));
        let said = race.ask("react", what)?;
        println!("LightTravel says:   {}", about_it(&said));
        println!("The person:       {}", self.meanwhile);
        if !ends(&mut game.0, Duration::from_secs_f64(seconds) + PATIENCE) || !out.is_file() {
            return lost("The game has not counted anything.");
        }
        let score = serde_json::from_slice(&fs::read(&out)?)?;
        let _ = fs::remove_file(&out);
        Ok(score)
    }
}
