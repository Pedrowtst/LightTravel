// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The steps of a plan: each finds its place, asks the person where it has to, waits until they leave that window alone,
//! and looks once more right before it does something.

use std::collections::HashMap;

use lighttravel_bar::talk::{Command, Kind, State};
use lighttravel_eyes::{Item, Shot, Unseen};
use lighttravel_hands::{self as hands, Way, way_through};
use lighttravel_policy::{blocked, is_a_chat, is_letter, is_space, needs_a_yes, quoted, sensitive, stands_for};
use lighttravel_sight::{self as sight, Steps, Watcher, differ, same_spot, thumbnail, what_changed};
use lighttravel_windows::{Listed, Window};
use serde_json::{Value, json};

use crate::asked::{
    Done, No, any_text, between, capitalized, first, float, halt, in_one_line, is, is_there, number, number_or_none,
    rounded, strip, text, whole,
};
use crate::desk::Job;
use crate::parts::Body;
use crate::seeing::{View, say};
use crate::svg;

const NO_CLICK: &str = " (changed without a click, because another window is in front. If the app has not noticed, use \
                        focus and click again)";
const CROSSED: &str = " (the person's mouse came in between, so see whether it is right)";
pub const BROWSERS: &[&str] = &["chrome", "msedge", "firefox", "opera", "brave", "vivaldi", "arc"];
pub const ROW: usize = 5; // keys as in a game. An AI that sends more in one plan is guessing
const SEEN_S: f64 = 0.3; // how long to wait for what one of them does
const EDGE: i32 = 6; // pixels at the edge of a window, where the mouse would change its size
const SKETCH_S: f64 = 40.0; // the longest that one drawing may take, because apps give up on a tool after a minute
const LOOKS_S: f64 = 0.1; // from one look to the next, while it waits for a page or an app,
const STANDS_S: f64 = 0.8; // and when that has stood still for so long, it is there
const MOVES: f64 = 0.002; // of a picture. A caret that blinks is less

/// Where a step points: in the newest picture of a window, or of the whole screen.
struct Place {
    shot: Shot,
    x: i32,
    y: i32,
    window: Window,
    item: Option<Item>,
}

impl Place {
    fn spot(&self) -> (f64, f64) {
        (self.x.into(), self.y.into())
    }
    fn on_screen(&self) -> (i32, i32) {
        (self.x + self.shot.left, self.y + self.shot.top)
    }
    fn name(&self) -> &str {
        self.item.as_ref().map_or("", |item| &item.text)
    }
}

fn floats((x, y): (i32, i32)) -> (f64, f64) {
    (x.into(), y.into())
}

/// A key by the name that LightTravel knows. Models also write page_down, or arrow-left.
pub fn key_name(key: &str) -> String {
    let key = strip(key).to_lowercase();
    if key.chars().count() < 2 { key } else { key.replace([' ', '_', '-'], "") }
}

fn key_of(step: &Value) -> String {
    let key = strip(&any_text(step, "keys")).to_lowercase();
    key.strip_prefix("arrow").map_or(key.clone(), str::to_owned)
}

/// A key as games use it, alone: an arrow, a letter, a digit or Space.
fn plays(step: &Value) -> bool {
    let key = key_of(step);
    let one = key.chars().count() == 1 && key.chars().all(|c| is_letter(c) && c != '_');
    is(step, "do", "press") && (one || ["left", "right", "up", "down", "space"].contains(&key.as_str()))
}

/// What a step does, in words for the person. Taken from the step itself.
pub fn describe(step: &Value) -> Done<String> {
    let target = text(step, "target");
    let at = if target.is_empty() { "here".into() } else { format!("“{target}”") };
    let words = in_one_line(&any_text(step, "text"));
    let short = match words.chars().count() {
        ..=32 => words,
        _ => format!("{}…", first(&words, 31).trim_end_matches(is_space)),
    };
    let keys = any_text(step, "keys");
    let keys = keys.split('+').map(capitalized).collect::<Vec<_>>().join(" + ");
    let long = is_there(step, "seconds");
    let what = match step.get("do") {
        Some(Value::Array(_) | Value::Object(_)) => return Err(No::Broken("TypeError")),
        Some(what @ Value::String(_)) => what.as_str().unwrap_or_default(),
        _ => "",
    };
    Ok(match what {
        "open" => format!("Open {target}"),
        "focus" => format!("Switch to {target}"),
        "click" if long => format!("Press {at} and hold"),
        "click" => format!("Click {at}"),
        "double_click" => format!("Double-click {at}"),
        "right_click" => format!("Right-click {at}"),
        "type" => format!("Type “{short}”"),
        "press" if long => format!("Hold {keys}"),
        "press" => format!("Press {keys}"),
        "scroll" => format!("Scroll {}", step.get("direction").map_or("down".into(), lighttravel_policy::said)),
        "draw" => "Draw".into(),
        "drag" if is_there(step, "path") => "Draw a line".into(),
        "drag" => format!("Drag {at}"),
        "wait_for" => format!("Wait for “{short}”"),
        "wait" => "Wait a moment".into(),
        _ => Some(text(step, "do")).filter(|what| !what.is_empty()).unwrap_or("A step".into()),
    })
}

/// Why a step was not done, for the record. That never says what somebody has on their screen, so the names go.
pub fn reason(no: &No) -> String {
    let text = match no {
        No::Halt(text) => text,
        No::Unseen(no) => &no.text,
        No::Late => "The person came in between.",
        No::Broken(what) => what,
    };
    let parts = text.split('“').enumerate().map(|(i, part)| match part.split_once('”') {
        Some((_, rest)) if i > 0 => format!("“…”{rest}"),
        _ if i > 0 => "“…”".into(), // a name with more than one line
        _ => part.into(),
    });
    first(&parts.collect::<String>(), 160)
}

/// An AI that is only told "Done" believes that every key did what it had in mind.
fn what_keys_did(job: &Job, row: &mut Steps, view: &View, guessing: bool) -> Vec<String> {
    let place = |x: f64, y: f64| ((2.0 * x + 1.0) / view.scale(), (2.0 * y + 1.0) / view.scale());
    row.rest(&view.shot.image);
    let read = |picture: sight::Picture| {
        let items = job.desk.parts.eyes.read(picture).into_iter();
        let item = |i: Item| sight::Item { text: i.text, left: i.left, top: i.top, width: i.width, height: i.height };
        items.map(item).collect()
    };
    let words = |watch: &Watcher, change: &sight::Change| what_changed(watch, change, &place);
    let mut lines = row.tell(&mut Watcher::new(view.scale()), words, read);
    if !lines.is_empty() {
        lines.insert(0, "What each key did, one after the other:".into());
        if guessing {
            lines.push(
                "To play a game, do not guess more keys. Send react a program that finds where everything is and \
                 searches for the way itself."
                    .into(),
            );
        }
    }
    lines
}

impl Job<'_> {
    pub fn act(&mut self, args: &Value) -> Done<Vec<Value>> {
        let desk = self.desk;
        let none = json!([]);
        let steps = args.get("steps").filter(|_| is_there(args, "steps")).unwrap_or(&none);
        let Some(steps) = steps.as_array().filter(|steps| steps.iter().all(Value::is_object)) else {
            return halt("steps is a list of steps such as {\"do\": \"click\", \"target\": \"Save\"}.");
        };
        // Some models write "finished" into the last step, or as a step of its own.
        let finished =
            is_there(args, "finished") || steps.iter().any(|step| step.get("finished") == Some(&true.into()));
        let steps: Vec<_> =
            steps.iter().filter(|step| is_there(step, "do") || step.get("finished").is_none()).collect();
        if finished && steps.is_empty() {
            desk.finish(true);
            return Ok(vec![say("Finished.")]);
        }
        if !(1..=40).contains(&steps.len()) {
            return halt("Send between 1 and 40 steps.");
        }
        let plan: Vec<_> = steps.iter().map(|step| describe(&self.with_names(step))).collect::<Done<_>>()?;
        desk.set_plan(plan.clone(), 0);
        self.work.before = None;
        desk.tell(State::Working);
        let (began, mut notes, mut problem) = (desk.parts.eyes.now(), vec![], None);
        // What each key did, as in a game. In a form or a table, that would only take time.
        let tried = steps.iter().filter(|step| plays(step)).count();
        let only_keys = steps.iter().all(|step| ["press", "click", "wait"].iter().any(|what| is(step, "do", what)));
        let mut row = (tried > 0 && only_keys).then(|| Steps::new((0, 0, 1 << 15, 1 << 15)));
        let mut last = 0;
        for (i, step) in steps.iter().enumerate() {
            last = i;
            desk.set_at(i);
            desk.tell(State::Working);
            let started = desk.parts.eyes.now();
            if started - began > desk.limits.plan {
                problem = Some("Ran out of time. Send the remaining steps in a new call.".into());
                break;
            }
            let what = step.get("do").map_or("None".into(), lighttravel_policy::said);
            let record = desk.audit.start(&desk.record, &self.session.who, &format!("step:{what}"), &json!({}));
            if record == 0 {
                return Err(No::Broken("OperationalError")); // what cannot be written down is not done
            }
            let after = i.checked_sub(1).map(|before| steps[before]);
            let done = self.one_step(step, after, &mut row);
            let took = (desk.parts.eyes.now() - started) * 1000.0;
            let (status, why) = (if done.is_ok() { "succeeded" } else { "failed" }, done.as_ref().err().map(reason));
            desk.audit.finish(record, took, status, true, why.as_deref());
            match done {
                Ok(hint) => notes.push(format!("{}. Done: {}{hint}", i + 1, plan[i])),
                Err(No::Halt(why) | No::Unseen(Unseen { text: why, .. })) => {
                    problem = Some(format!("{}. Not done: {}. {why}", i + 1, plan[i]));
                    break;
                }
                Err(no) => return Err(no),
            }
        }
        let (failed, left) = (problem.is_some(), steps.len() - last - 1);
        if let Some(problem) = problem {
            notes.push(problem);
            if left > 0 {
                let were = if left > 1 { "s were" } else { " was" };
                notes.push(format!("The {left} later step{were} not run."));
            }
        } else {
            desk.set_at(steps.len());
        }
        if desk.is_stopped() {
            // After a pause or a stop it gets no new picture either.
            if !failed {
                notes.push(desk.why());
            }
            return halt(notes.join("\n"));
        }
        desk.tell(State::Working);
        // Text that was waited for is already there, so there is nothing to settle.
        let waited = !failed && steps.last().is_some_and(|step| is(step, "do", "wait_for"));
        let before = self.work.before.clone().filter(|_| !waited);
        let view = match self.see(true, before.as_ref()) {
            Ok(view) => view,
            Err(no) => {
                notes.push(no.text);
                return Err(No::Unseen(Unseen { text: notes.join("\n"), hint: no.hint }));
            }
        };
        if let Some(mut row) = row.filter(|row| !row.is_empty()) {
            notes.extend(what_keys_did(self, &mut row, &view, tried > ROW));
        }
        if finished && !failed {
            desk.finish(true);
        }
        Ok(self.report(view, notes.join("\n"), vec![]))
    }

    /// The same for LightTravel's own assistant, whose steps still come while the first ones are done. A last one that only
    /// says "finished" means that nobody needs to see what came of them.
    pub fn act_along(&mut self, steps: &mut dyn Iterator<Item = Value>) -> Done<(Vec<Value>, bool)> {
        let desk = self.desk;
        self.work.before = None;
        let (mut plan, mut notes, mut failed, mut waited) = (vec![], vec![], false, false);
        while !failed && let Some(step) = steps.next() {
            if step.get("do").is_none() && is_there(&step, "finished") {
                desk.check()?;
                return Ok((vec![say(notes.join("\n") + "\nFinished.")], true));
            }
            plan.push(describe(&self.with_names(&step))?);
            let number = plan.len();
            desk.set_plan(plan.clone(), number - 1);
            desk.tell(State::Working);
            let started = desk.parts.eyes.now();
            let what = step.get("do").map_or("None".into(), lighttravel_policy::said);
            let record = desk.audit.start(&desk.record, &self.session.who, &format!("step:{what}"), &json!({}));
            if record == 0 {
                return Err(No::Broken("OperationalError")); // what cannot be written down is not done
            }
            let done = self.step(&step);
            let took = (desk.parts.eyes.now() - started) * 1000.0;
            let (status, why) = (if done.is_ok() { "succeeded" } else { "failed" }, done.as_ref().err().map(reason));
            desk.audit.finish(record, took, status, true, why.as_deref());
            waited = is(&step, "do", "wait_for");
            match done {
                Ok(hint) => notes.push(format!("{number}. Done: {}{hint}", plan[number - 1])),
                Err(No::Halt(why) | No::Unseen(Unseen { text: why, .. })) => {
                    failed = true;
                    notes.push(format!("{number}. Not done: {}. {why}\nNo later step was run.", plan[number - 1]));
                }
                Err(no) => return Err(no),
            }
        }
        if desk.is_stopped() {
            notes.extend((!failed).then(|| desk.why()));
            return halt(notes.join("\n"));
        }
        desk.set_at(plan.len());
        desk.tell(State::Working);
        let before = self.work.before.clone().filter(|_| failed || !waited);
        let view = self.see(true, before.as_ref()).map_err(|no| {
            notes.push(no.text);
            No::Unseen(Unseen { text: notes.join("\n"), hint: no.hint })
        })?;
        Ok((self.report(view, notes.join("\n"), vec![]), !failed))
    }

    fn one_step(&mut self, step: &Value, last: Option<&Value>, row: &mut Option<Steps>) -> Done<String> {
        if let Some(row) = row.as_mut().filter(|row| row.is_waiting() && !is(step, "do", "wait")) {
            let soon = self.work.before.clone().filter(|_| last.is_some_and(plays));
            if let Ok(shot) = self.grab(soon.as_ref(), SEEN_S) {
                row.rest(&shot.image);
            }
        }
        let hint = self.step(step)?;
        if let (Some(row), Some(before), true) = (row, &self.work.before, plays(step)) {
            for _ in 0..whole(step, "times", 1)?.clamp(1, 99) {
                row.add(&key_of(step), &before.image);
            }
        }
        Ok(hint)
    }

    /// The step with names in place of numbers, for the person and for the AI's own check.
    fn with_names(&self, step: &Value) -> Value {
        let mut named = step.clone();
        for key in ["target", "to"] {
            if let Some(item) = self.numbered(&text(step, key)) {
                named[key] = match item.text.as_str() {
                    "" => format!("{} {}", item.kind, any_text(step, key)).into(),
                    text => text.into(),
                };
            }
        }
        named
    }

    /// Does one step. A hint for the AI comes back when there is something to know about it.
    fn step(&mut self, step: &Value) -> Done<String> {
        self.desk.check()?;
        let target = text(step, "target");
        self.follow();
        self.mark();
        match step.get("do").and_then(Value::as_str).unwrap_or_default() {
            "click" => return self.click(step, "left", 1),
            "double_click" => return self.click(step, "left", 2),
            "right_click" => return self.click(step, "right", 1),
            "type" => {
                if !target.is_empty() || step.get("x").is_some() {
                    self.click(step, "left", 1)?;
                    self.desk.pause(0.12)?; // browsers need a moment to notice the field
                }
                self.write(&any_text(step, "text"))?;
            }
            "press" => self.press(step)?,
            "open" => return self.open(&target),
            "focus" => self.focus(&target)?,
            "scroll" => self.scroll(step)?,
            "drag" => return self.drag(step),
            "draw" => return self.sketch(step),
            "wait_for" => {
                let limit = between(0.5, number(step, "seconds", 10.0)?, 30.0);
                self.await_item(&any_text(step, "text"), limit, true)?;
            }
            "wait" => self.rest(between(0.0, number(step, "seconds", 1.0)?, 5.0))?,
            _ => match step.get("do").filter(|_| is_there(step, "do")) {
                Some(what) => return halt(format!("There is no step called {}.", quoted(what))),
                None => return halt("It has no \"do\", such as \"click\"."),
            },
        }
        Ok(String::new())
    }

    /// For so many seconds. The person's own assistant waits for something that it has just done, and while it waits, so do
    /// they. So that ends as soon as the window has changed and stands still.
    fn rest(&mut self, seconds: f64) -> Done<()> {
        let before = self.work.before.clone().filter(|_| self.session.wish().is_some() && seconds >= 1.0);
        let Some(before) = before else { return self.desk.pause(seconds) };
        let eyes = self.desk.parts.eyes.clone();
        let (began, mut last, mut came) = (eyes.now(), thumbnail(before.view()), None);
        while eyes.now() < began + seconds {
            self.desk.pause(LOOKS_S)?;
            let Ok(shot) = self.grab(None, STANDS_S) else {
                // The window has gone, which may be just what they wanted. There is nothing to look at, but a wait never fails.
                return self.desk.pause((began + seconds - eyes.now()).clamp(0.0, STANDS_S));
            };
            let look = thumbnail(shot.view());
            if differ(&look, &last) >= MOVES {
                (last, came) = (look, Some(eyes.now()));
            } else if came.is_some_and(|came| eyes.now() - came >= STANDS_S) {
                break;
            }
        }
        Ok(())
    }

    pub fn allow(&self, window: Window, by_title: bool) -> Done<()> {
        if self.desk.parts.windows.is_terminal(window, by_title) {
            return halt("LightTravel does not use terminals or the Run box. Do not try another way.");
        }
        Ok(())
    }

    /// Waits until the person leaves that window alone, and sees what is there now.
    fn ready(&mut self, window: Window) -> Done<Shot> {
        self.with_hands(|hands| hands.wait_turn(window))?;
        let shot = self.grab(None, 1.6)?;
        self.work.before = Some(shot.clone());
        Ok(shot)
    }

    /// The app of a window by the names that it has.
    pub fn names_of(&self, window: Window) -> (String, String) {
        let (windows, root) = (&self.desk.parts.windows, self.desk.parts.windows.root_window(window));
        let app = windows.list_top_windows().into_iter().find(|w| w.window == root).map(|w| w.app);
        (app.unwrap_or_default(), windows.title_of(window))
    }

    /// One thing the hands do.
    pub fn with_hands<T>(&self, action: impl FnOnce(&dyn Body) -> Result<T, hands::No>) -> Done<T> {
        self.desk.check()?;
        action(&*self.desk.parts.body).or_else(|no| {
            self.desk.check()?; // when the person stopped it, that is the reason to give
            Err(no.into())
        })
    }

    /// Sends the light there, unless the person has another window in front of that place.
    fn point(&self, window: Window, at: (i32, i32), size: (f64, f64), press: bool, kind: Kind) -> Done<()> {
        let (parts, at) = (&self.desk.parts, floats(at));
        if parts.windows.is_visible_at(window, at.0, at.1) {
            return self.desk.pause(parts.bar.act(Some(at), size, press, kind));
        }
        parts.bar.send(Command::Rest);
        Ok(())
    }

    /// Where a step points: a name, or a number or a place in the AI's last picture.
    fn place(&mut self, step: &Value, target: &str, [x, y]: [&str; 2]) -> Done<Place> {
        let seen = self.own.view.clone();
        let mut item = self.numbered(target);
        if !target.is_empty() && item.is_none() {
            return self.named(target);
        }
        let named = item.is_some();
        let (seen, (x, y)) = if let (Some(seen), Some(item)) = (&seen, &item) {
            (seen.clone(), item.middle())
        } else {
            let (Some(x), Some(y)) = (step.get(x).filter(|x| !x.is_null()), step.get(y).filter(|y| !y.is_null()))
            else {
                return halt("Say where: a target, or x and y in the screenshot.");
            };
            let Some(seen) = seen else { return halt("Look first. x and y are places in your last screenshot.") };
            let (x, y) = (float(x)?, float(y)?);
            if !seen.holds(x, y) {
                return self.beyond(&seen, &[(x, y)]);
            }
            let scaled = |side: f64| (side * seen.scale()).round_ties_even();
            let (x, y, wide, high) = (scaled(x), scaled(y), seen.shot.width() as f64, seen.shot.height() as f64);
            if !(x < wide && y < high) {
                return halt("That point is not in the window.");
            }
            let size = |i: &&Item| i.width * i.height;
            let under = seen.items.iter().filter(|i| i.holds(x, y) && size(i) < wide * high / 6.0);
            item = under.min_by(|a, b| size(a).total_cmp(&size(b))).cloned();
            (seen, (x as i32, y as i32))
        };
        let words = item.as_ref().map_or(String::new(), |item| item.text.clone());
        let place = self.inside(&seen, x, y, item)?;
        if !same_spot(seen.shot.view(), floats((x, y)), place.shot.view(), place.spot()) {
            if named && !words.is_empty() {
                return self.named(&words); // it may only have moved
            }
            if named || self.desk.at() == 0 {
                // Later on, a step before it can be the reason.
                return halt("That spot has changed since you last saw it.");
            }
        }
        Ok(place)
    }

    fn named(&mut self, target: &str) -> Done<Place> {
        loop {
            let (view, item) = self.await_item(target, 4.0, false)?;
            let at = item.middle();
            let place = self.inside(&view, at.0, at.1, Some(item))?;
            if view.window == self.session.window()
                || same_spot(view.shot.view(), floats(at), place.shot.view(), place.spot())
            {
                return Ok(place); // otherwise look again, in its own window now
            }
        }
    }

    /// The same place in the newest picture: the one of its own window, from here on.
    ///
    /// A picture of the whole screen knows which window was there when it was taken. Whatever the person has put in front
    /// of it since then, that is the window that was meant.
    fn inside(&mut self, view: &View, x: i32, y: i32, item: Option<Item>) -> Done<Place> {
        let windows = self.desk.parts.windows.clone();
        if view.window.is_some() {
            if !self.session.window().is_some() {
                self.work_in(view.window);
            }
            let shot = self.picture(None)?;
            if self.session.window() == view.window {
                return Ok(Place { shot, x, y, window: view.window, item });
            }
            return halt(match windows.why_unseen(view.window) == "was closed" {
                true => "That window was closed. Look again.",
                false => "Another window has opened since your last picture. Look at it first.",
            });
        }
        let window = windows.own_window(view.window_at(x.into(), y.into()));
        if window.is_some() && !windows.is_shell(window) {
            self.allow(window, false)?;
            let area = view.area_of(window).unwrap_or_else(|| windows.frame_of(window));
            let (to_x, to_y) = (x + view.shot.left - area.left, y + view.shot.top - area.top);
            self.work_in(window);
            if let Ok(shot) = self.picture(None) {
                if self.session.window() != window {
                    return halt("Another window has opened in front of that. Look at it first.");
                }
                if (0..shot.width() as i32).contains(&to_x) && (0..shot.height() as i32).contains(&to_y) {
                    return Ok(Place { shot, x: to_x, y: to_y, window, item });
                }
            } // otherwise only the screen can show it
        }
        self.work_in(Window::NONE);
        let shot = self.grab(None, 1.6)?;
        if !same_spot(view.shot.view(), floats((x, y)), shot.view(), floats((x, y))) {
            return halt("That spot has changed since you last saw it.");
        }
        let window = windows.window_at((x + shot.left).into(), (y + shot.top).into());
        Ok(Place { shot, x, y, window, item })
    }

    fn click(&mut self, step: &Value, button: &str, count: u32) -> Done<String> {
        let mut asked = None;
        for _ in 0..3 {
            let place = self.place(step, &text(step, "target"), ["x", "y"])?;
            let mut what = json!({"target_description": place.name()});
            if place.name().to_ascii_lowercase().contains(".com") {
                what["in_browser"] = BROWSERS.contains(&self.names_of(place.window).0.as_str()).into();
            }
            self.allow(place.window, false)?;
            if blocked("click_visual_target", &what) {
                return halt(format!("LightTravel does not open “{}”.", place.name()));
            }
            let asks = match self.session.wish() {
                Some(wish) => needs_a_yes(place.name(), &wish),
                None => sensitive("click_visual_target", &what),
            };
            if asks && asked.as_deref() != Some(place.name()) {
                let (name, title) = (place.name().to_owned(), self.desk.parts.windows.title_of(place.window));
                let kind = format!("click {}", self.desk.parts.eyes.norm(&name));
                self.review(&kind, &format!("Click “{name}”?"), &title)?;
                asked = Some(name);
                continue; // that took a while, so find it again
            }
            let size = place.item.as_ref().map_or((0.0, 0.0), |item| (item.width, item.height));
            self.point(place.window, place.on_screen(), size, true, Kind::Point)?;
            let now = self.ready(place.window)?;
            if same_spot(place.shot.view(), place.spot(), now.view(), place.spot()) {
                let at = (place.x + now.left, place.y + now.top); // the window may have been moved
                let plain = (button, count) == ("left", 1);
                let seconds = if plain { between(0.0, number_or_none(step, "seconds")?, 10.0) } else { 0.0 };
                let done = self.with_hands(|hands| match seconds > 0.0 {
                    true => hands.hold_button(place.window, at, seconds),
                    false => hands.click(place.window, at, button, count),
                });
                let way = match done {
                    Err(No::Late) => continue,
                    done => done?,
                };
                self.own.sure = self.desk.parts.eyes.now();
                return Ok(if way == Way::Changed { NO_CLICK } else { "" }.into());
            }
        }
        self.desk.parts.bar.send(Command::Rest);
        halt("That spot kept changing, so LightTravel did not click.")
    }

    /// Where keys go: the window it works in, or else the one in front.
    fn here(&mut self) -> Done<Window> {
        let parts = &self.desk.parts;
        let own = self.session.window();
        let window = if own.is_some() { own } else { parts.windows.front_app() };
        if !window.is_some() {
            return halt("There is no window that could get it. Use open to start an app or a website.");
        }
        if parts.windows.is_start_menu(window) {
            return halt("LightTravel does not type into the Start menu. To start an app, use open with its name.");
        }
        if self.own.sure == 0.0 {
            return halt("You have not seen any window yet. Look first.");
        }
        if parts.body.since_used(window) < parts.eyes.now() - self.own.sure {
            return halt("The person has used that window since you last saw it. Look again first.");
        }
        if !own.is_some() && !parts.windows.is_shell(window) {
            if self.own.view.as_ref().is_none_or(|view| view.front != window) {
                return halt("Say which window: use focus, or click in it first.");
            }
            self.work_in(window);
        }
        self.allow(window, true)?;
        Ok(window)
    }

    fn write(&mut self, text: &str) -> Done<()> {
        if text.is_empty() {
            return halt("There is no text to type.");
        }
        let (window, parts, what) = (self.here()?, &self.desk.parts, json!({"text": text}));
        if blocked("type_text", &what) {
            return halt("LightTravel does not type into terminals or the Run box.");
        }
        let asks = match self.session.wish() {
            // There, every line is sent by itself.
            Some(wish) => {
                let (app, title) = self.names_of(window);
                text.contains(['\n', '\r']) && is_a_chat(&app, &title) && needs_a_yes("Send", &wish)
            }
            None => sensitive("type_text", &what),
        };
        if asks {
            let title = parts.windows.title_of(window);
            self.review(&format!("lines {title}"), "Type several lines here?", &title)?;
        }
        self.ready(window)?;
        let spot = parts.body.caret_of(window).map(floats);
        let in_sight = match spot {
            Some((x, y)) => parts.windows.is_visible_at(window, x, y),
            None => parts.windows.front_app() == window,
        };
        if in_sight {
            parts.bar.act(spot, (0.0, 0.0), false, Kind::Type);
        }
        let window = self.here()?;
        if self.session.wish().is_some() {
            return self.type_out(window, text);
        }
        self.with_hands(|hands| hands.write(window, text))?;
        Ok(())
    }

    fn press(&mut self, step: &Value) -> Done<()> {
        let keys = any_text(step, "keys");
        let keys: Vec<_> = keys.split('+').map(key_name).filter(|key| !key.is_empty()).collect();
        if keys.is_empty() {
            return halt("Say which keys, for example ctrl+s.");
        }
        let what = json!({"keys": keys});
        if blocked("press_hotkey", &what) {
            return halt("LightTravel does not use that shortcut. To start an app, use open with its name.");
        }
        let front = self.desk.parts.windows.front_window();
        if self.desk.parts.windows.is_start_menu(front) && ["esc", "escape"].contains(&&*keys[0]) {
            return self.with_hands(|hands| hands.press(front, &["escape".into()])).map(|_| ()); // that only closes it
        }
        let window = self.here()?;
        let asks = match self.session.wish() {
            Some(wish) => {
                let (app, title) = self.names_of(window);
                stands_for(&keys, &app, &title).is_some_and(|button| needs_a_yes(button, &wish))
            }
            None => sensitive("press_hotkey", &what),
        };
        if asks {
            let title = self.desk.parts.windows.title_of(window);
            let shown = keys.iter().map(|key| capitalized(key)).collect::<Vec<_>>().join(" + ");
            self.review(&format!("{shown} {title}"), &format!("Press {shown}?"), &title)?;
        }
        self.ready(window)?;
        let seconds = between(0.0, number_or_none(step, "seconds")?, 10.0);
        if seconds > 0.0 {
            let window = self.here()?;
            return self.with_hands(|hands| hands.hold_for(window, &keys, seconds));
        }
        for _ in 0..whole(step, "times", 1)?.clamp(1, 40) {
            let window = self.here()?;
            self.with_hands(|hands| hands.press(window, &keys))?;
        }
        Ok(())
    }

    fn open(&mut self, target: &str) -> Done<String> {
        if blocked("open_app", &json!({"target": target})) {
            return halt(format!("LightTravel does not open “{target}”."));
        }
        if self.session.wish().is_some()
            && let Some(hint) = self.open_by_hand(target)?
        {
            return Ok(hint);
        }
        let browser = self.their_browser(target);
        let target = browser.as_deref().unwrap_or(target);
        let parts = &self.desk.parts;
        let (busy, theirs, began) =
            (parts.body.busy_elsewhere(Window::NONE), parts.windows.front_window(), parts.eyes.now());
        let titles = self.titles();
        let result = parts.body.open_app(target);
        if result.denied {
            return halt("LightTravel does not allow that. Do not try it another way.");
        }
        if !result.ok {
            // It may be a window or a tab that is there already.
            match self.focus(target) {
                Ok(()) => return Ok(" (it was open already)".into()),
                Err(No::Halt(_)) => {}
                Err(no) => return Err(no),
            }
            let why = match result.error.as_str() {
                "" => format!("“{target}” was not found on this computer."),
                why => why.into(),
            };
            return halt(why + " Another app may do the same, and so may a website: open takes a web address, too.");
        }
        let window = self.await_opened(&titles, target, began)?;
        let waited = parts.eyes.now() - began;
        let program = |window: Window| parts.windows.program_of(window);
        if busy && window.is_some() && program(parts.windows.front_window()) == program(window) {
            let (used, ago) = parts.body.last_used(); // it opened over what they are doing
            parts.windows.raise_window(if ago < waited { used } else { theirs });
        }
        self.start_in(window)?;
        Ok(String::new())
    }

    /// What the windows are called before something opens.
    pub fn titles(&self) -> HashMap<Window, String> {
        self.work.were_open.iter().map(|w| (*w, self.desk.parts.windows.title_of(*w))).collect()
    }

    /// Waits for the window of what was opened, for as long as an app may take. It may not get one.
    pub fn await_opened(&self, titles: &HashMap<Window, String>, target: &str, began: f64) -> Done<Window> {
        let (mut window, mut waited) = (Window::NONE, 0.0);
        while !window.is_some() && waited < self.desk.limits.open {
            self.desk.pause(0.05)?;
            waited = self.desk.parts.eyes.now() - began;
            window = self.opened(titles);
            if !window.is_some() && waited > 1.5 {
                // It was open already, and nothing has moved.
                window = self.find_window(target).map_or(Window::NONE, |found| found.window);
            }
        }
        Ok(window)
    }

    /// The window that an app or a page has just opened in, once it is there.
    pub fn opened(&self, titles: &HashMap<Window, String>) -> Window {
        let windows = &self.desk.parts.windows;
        let (now, front) = (windows.open_windows(), windows.front_window());
        if let Some(new) = now.iter().find(|w| !titles.contains_key(w)) {
            return *new;
        }
        if self.came_forward(front, &now) {
            return front;
        }
        // A page can open as a tab in a browser that stays in the background.
        let turned: Vec<_> = now.iter().filter(|w| windows.title_of(**w) != titles[w]).collect();
        let pages = if turned.is_empty() { vec![] } else { windows.list_top_windows() };
        let page = pages.iter().find(|w| BROWSERS.contains(&w.app.as_str()) && turned.contains(&&w.window));
        page.map_or(Window::NONE, |page| page.window)
    }

    pub fn start_in(&mut self, window: Window) -> Done<()> {
        self.work_in(window);
        self.mark();
        self.work.before = Some(self.picture(None)?);
        self.own.sure = self.desk.parts.eyes.now();
        Ok(())
    }

    fn focus(&mut self, title: &str) -> Done<()> {
        let parts = &self.desk.parts;
        let (found, in_tab) = match self.find_window(title) {
            Ok(found) => (found, false),
            Err(no) => (self.find_tab(title).ok_or(no)?, true),
        };
        let window = found.window;
        self.allow(window, false)?;
        let busy = parts.body.busy_elsewhere(window);
        if found.minimized {
            parts.windows.show_window(window, if busy { parts.windows.front_window() } else { Window::NONE });
        }
        if !busy {
            parts.windows.raise_window(window); // otherwise the AI works in it, behind what the person is doing
        }
        if in_tab {
            self.turn_to(window, title)?;
        }
        self.start_in(window)
    }

    /// To another tab of that window, until it shows what is in it.
    fn turn_to(&mut self, window: Window, tab: &str) -> Done<()> {
        self.start_in(window)?;
        self.with_hands(|hands| hands.wait_turn(window))?;
        let (desk, before) = (self.desk, self.work.before.clone());
        let end = desk.parts.eyes.now() + desk.limits.tab;
        desk.check()?;
        let turned = desk.parts.eyes.choose(window, tab);
        if turned.is_empty() {
            return halt(format!("The tab “{tab}” does not react to that. Click it instead."));
        }
        // The title is the first to change. The tab itself is painted later, and until then the picture still is the one of
        // the tab before.
        while let (Some(before), true) = (&before, turned == "turned" && desk.parts.eyes.now() < end) {
            if !self.picture(None)?.view().rows().eq(before.view().rows()) {
                self.picture(Some(before))?;
                break;
            }
            desk.pause(0.03)?;
        }
        Ok(())
    }

    /// The window with a tab that this title means. The other tabs stay private.
    fn find_tab(&self, title: &str) -> Option<Listed> {
        let parts = &self.desk.parts;
        let has_tabs =
            |w: &Listed| BROWSERS.contains(&w.app.as_str()) || ["explorer", "notepad"].contains(&w.app.as_str());
        let (mut owners, mut names) = (vec![], vec![]);
        for w in parts.windows.list_top_windows().into_iter().filter(has_tabs) {
            for name in parts.eyes.tabs(w.window) {
                owners.push(w.clone());
                names.push(name);
            }
        }
        parts.eyes.meant(title, &names).map(|i| owners.swap_remove(i))
    }

    fn scroll(&mut self, step: &Value) -> Done<()> {
        let target = text(step, "target");
        let (window, at) = if !target.is_empty() || step.get("x").is_some() {
            let place = self.place(step, &target, ["x", "y"])?;
            (place.window, place.on_screen())
        } else {
            let window = self.here()?;
            let area = self.desk.parts.windows.frame_of(window);
            (window, ((area.left + area.right).div_euclid(2), (area.top + area.bottom).div_euclid(2)))
        };
        self.allow(window, false)?;
        let (direction, kind) = if is(step, "direction", "up") { ("up", Kind::Up) } else { ("down", Kind::Down) };
        self.point(window, at, (0.0, 0.0), false, kind)?;
        let amount = whole(step, "amount", 4)?.clamp(1, 30) as i32;
        self.ready(window)?;
        self.with_hands(|hands| hands.scroll(window, at, direction, amount))?;
        Ok(())
    }

    /// A drag along a way: a line in a drawing, a slider, a swipe.
    fn draw(&mut self, step: &Value, path: &Value) -> Done<String> {
        let points = path.as_array().map(|path| {
            let point = |place: &Value| match place.as_array().map(Vec::as_slice) {
                Some([x, y]) => Some((float(x).ok()?, float(y).ok()?)),
                _ => None,
            };
            path.iter().map(point).collect::<Option<Vec<_>>>()
        });
        let Some(Some(points)) = points else {
            return halt("path is a list of places in the screenshot: [[x, y], [x, y], …].");
        };
        if !(2..=400).contains(&points.len()) {
            return halt("A path has between 2 and 400 places.");
        }
        if let Some(seen) = self.own.view.clone() {
            let (wide, high) = seen.size();
            if points.iter().any(|(x, y)| *x >= wide as f64 || *y >= high as f64) {
                return self.beyond(&seen, &points);
            }
        }
        let curve = is_there(step, "curve");
        self.follow_lines(&[points], |job, window, lines| {
            let way = job.desk.parts.body.way_along(&lines[0], curve);
            let area = job.desk.parts.windows.frame_of(window);
            if way.iter().any(|(a, b, _)| !area.holds((*a).into(), (*b).into())) {
                return halt("That path leaves the window. Stay inside it.");
            }
            let mut light = job.desk.light(window);
            job.with_hands(|hands| hands.draw(window, &way, &mut |x, y| light(x, y, (0.0, 0.0))))
        })
    }

    /// Shapes, with the pen and the colour that the app has right now. Each outline is one line.
    fn sketch(&mut self, step: &Value) -> Done<String> {
        let mut lines = svg::strokes(&any_text(step, "svg")).or_else(halt)?;
        let Some(seen) = self.own.view.clone() else {
            return halt("Look first. The places in svg are pixels of your last screenshot.");
        };
        let (wide, high) = (seen.size().0 as f64, seen.size().1 as f64);
        let all: Vec<_> = lines.iter().flatten().copied().collect();
        let is_inside = |(x, y): &&(f64, f64)| (0.0..wide).contains(x) && (0.0..high).contains(y);
        if 2 * all.iter().filter(is_inside).count() < all.len() {
            return self.beyond(&seen, &all); // it counts in another way
        }
        // A little too far is no reason to refuse a whole drawing. The line only goes along the edge there.
        for (x, y) in lines.iter_mut().flatten() {
            (*x, *y) = (x.clamp(0.0, wide - 1.0), y.clamp(0.0, high - 1.0));
        }
        self.follow_lines(&lines, |job, window, lines| {
            let area = job.desk.parts.windows.frame_of(window);
            // At its very edge, a window would be made larger.
            let side = |at: f64, from: i32, to: i32| {
                let (from, to) = (f64::from(from + EDGE), f64::from(to - EDGE));
                at.clamp(from, to.max(from))
            };
            let inside = |(x, y): &(f64, f64)| (side(*x, area.left, area.right), side(*y, area.top, area.bottom));
            let ways = lines.iter().map(|line| way_through(&line.iter().map(inside).collect::<Vec<_>>()));
            let ways: Vec<_> = ways.collect();
            if ways.iter().flatten().map(|step| step.2).sum::<f64>() > SKETCH_S {
                return halt("That would take too long for one step. Draw it in parts.");
            }
            let mut light = job.desk.light(window);
            job.with_hands(|hands| hands.sketch(window, &ways, &mut |x, y| light(x, y, (0.0, 0.0))))
        })
    }

    /// Draws lines that are given in pixels of the last picture. draw gets them in pixels of the screen, and the window.
    fn follow_lines(
        &mut self,
        lines: &[Vec<(f64, f64)>],
        draw: impl Fn(&Self, Window, &[Vec<(f64, f64)>]) -> Done<Way>,
    ) -> Done<String> {
        let (seen, begins) = (self.own.view.clone(), lines[0][0]);
        if let Some(seen) = &seen {
            lines.iter().try_for_each(|line| self.presses_nothing(seen, line))?;
        }
        // As texts, because JSON knows no infinite numbers, and an AI can send one.
        let first = json!({"x": begins.0.to_string(), "y": begins.1.to_string()});
        for _ in 0..3 {
            let start = self.place(&first, "", ["x", "y"])?;
            self.allow(start.window, false)?;
            self.point(start.window, start.on_screen(), (0.0, 0.0), true, Kind::Point)?;
            self.ready(start.window)?;
            let Some(seen) = &seen else { break }; // place() has refused that already
            let (at, scale) = (floats(start.on_screen()), seen.scale());
            let (x, y) = (at.0 - begins.0 * scale, at.1 - begins.1 * scale);
            let on_screen = |line: &Vec<(f64, f64)>| -> Done<Vec<(f64, f64)>> {
                let line: Vec<_> = line.iter().map(|(a, b)| (x + a * scale, y + b * scale)).collect();
                line.iter().try_for_each(|(a, b)| rounded(*a).and(rounded(*b)).map(drop))?;
                Ok(line)
            };
            let how = match draw(self, start.window, &lines.iter().map(on_screen).collect::<Done<Vec<_>>>()?) {
                Err(No::Late) => continue,
                done => done?,
            };
            self.own.sure = self.desk.parts.eyes.now();
            return Ok(if how == Way::Crossed { CROSSED } else { "" }.into());
        }
        halt("The person is using the mouse there. Try again later.")
    }

    /// A line that begins and ends on the same button presses it. That is a click, and has to ask like one.
    fn presses_nothing(&self, view: &View, line: &[(f64, f64)]) -> Done<()> {
        let scaled = |spot: Option<&(f64, f64)>| spot.map(|(x, y)| (x * view.scale(), y * view.scale()));
        let (Some(first), Some(last)) = (scaled(line.first()), scaled(line.last())) else { return Ok(()) };
        for item in view.items.iter().filter(|item| item.holds(first.0, first.1) && item.holds(last.0, last.1)) {
            let what = json!({"target_description": item.text});
            let asks = match self.session.wish() {
                Some(wish) => needs_a_yes(&item.text, &wish),
                None => sensitive("click_visual_target", &what),
            };
            if asks || blocked("click_visual_target", &what) {
                return halt(format!("A line there would press “{}”. Use click for that.", item.text));
            }
        }
        Ok(())
    }

    fn drag(&mut self, step: &Value) -> Done<String> {
        if is_there(step, "path") {
            return self.draw(step, &step["path"]);
        }
        for _ in 0..3 {
            let start = self.place(step, &text(step, "target"), ["x", "y"])?;
            let end = self.place(step, &text(step, "to"), ["to_x", "to_y"])?;
            self.allow(start.window, false)?;
            self.allow(end.window, false)?;
            self.point(start.window, start.on_screen(), (0.0, 0.0), false, Kind::Point)?;
            self.desk.parts.bar.act(Some(floats(end.on_screen())), (0.0, 0.0), false, Kind::Point);
            self.ready(start.window)?;
            let done =
                self.with_hands(|hands| hands.drag(start.window, start.on_screen(), end.window, end.on_screen()));
            match done {
                Err(No::Late) => continue,
                // Which way it went stands right behind the step: "Done: Drag “Save”real".
                done => return Ok(format!("{:?}", done?).to_lowercase()),
            }
        }
        halt("A drag needs the real mouse, and the person is using it. Try again later.")
    }
}
