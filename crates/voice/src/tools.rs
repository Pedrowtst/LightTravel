// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Does what the model asks for, after every check. From ToolDispatcher in tools.py.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lightsuit_bar::talk::{Command, Item, Kind};
use lightsuit_eyes::{Control, Shot};
use lightsuit_hands::No;
use lightsuit_sight::same_spot;
use lightsuit_windows::{Listed, Window};
use serde_json::{Value, json};

use crate::around::Around;
use crate::dialogue::{GUIDANCE, changes, truth};
use crate::grounder::{Found, Grounder, quoted};
use crate::leash::{Leash, Stop, lock};
use crate::marks::{Labels, find, validate};
use crate::words::{norm, says};

const ANSWER_S: f64 = 120.0; // no answer for so long is a no
const READING_S: f64 = 0.65; // as in marks.rs
const LEFT: &str = "left";

#[derive(Default)]
struct State {
    paused: bool,
    acted_at: Option<f64>,
    active: usize,
    asked: u64,
    waits: Option<(String, Arc<Leash>)>, // for the person's answer to this question
}

pub struct Tools {
    around: Around,
    pub labels: Labels,
    grounder: Grounder,
    session: String,
    approval_mode: String,
    one_at_a_time: Mutex<()>,
    state: Mutex<State>,
    changed: Arc<dyn Fn() + Send + Sync>,
}

fn no(error: &str) -> Value {
    json!({"ok": false, "error": error})
}

fn never(error: &str) -> Value {
    json!({"ok": false, "denied": true, "error": error})
}

/// As float() in Python.
fn number(value: &Value) -> Result<f64, Stop> {
    match value {
        Value::Bool(yes) => Ok(f64::from(u8::from(*yes))),
        Value::Number(number) => number.as_f64().ok_or(Stop::Fault("ValueError")),
        Value::String(text) => text.trim().parse().map_err(|_| Stop::Fault("ValueError")),
        _ => Err(Stop::Fault("TypeError")),
    }
}

fn number_or(args: &Value, name: &str, other: f64) -> Result<f64, Stop> {
    args.get(name).map_or(Ok(other), number)
}

/// As str() in Python.
fn text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "None".to_owned(),
        other => other.to_string(),
    }
}

fn text_or(args: &Value, name: &str, other: &str) -> String {
    args.get(name).map_or(other.to_owned(), text)
}

fn needed<'a>(args: &'a Value, name: &str) -> Result<&'a Value, Stop> {
    args.get(name).ok_or(Stop::Fault("KeyError"))
}

/// What the hands did, or why they could not.
fn done(result: Result<(), No>) -> Value {
    match result {
        Ok(()) => json!({"ok": true}),
        Err(No::Unreachable(why) | No::Late(why)) => no(&why),
    }
}

/// A place in a picture of the screen, from thousandths to pixels.
fn pixel(start: i32, share: f64, size: usize) -> i32 {
    start + (share / 1000.0 * (size as f64 - 1.0)).round_ties_even() as i32
}

/// Whether a click would still hit what it was meant for.
fn same_target(before: &Shot, after: &Shot, x: f64, y: f64) -> bool {
    let whole = |side: usize, share: f64| (side as f64 * share / 1000.0).round_ties_even();
    let spot = (whole(before.width(), x), whole(before.height(), y));
    let sizes = [before, after].map(|shot| (shot.width(), shot.height()));
    sizes[0] == sizes[1] && same_spot(before.view(), spot, after.view(), spot)
}

/// What can be done with a kind of control.
fn actions(kind: &str) -> &'static [&'static str] {
    match kind {
        "field" => &["focus", "set_text", "click"],
        "checkbox" | "item" | "option" | "tab" => &["press", "invoke", "select", "click"],
        "dropdown" | "menu" => &["press", "invoke", "expand", "collapse", "click"],
        _ => &["press", "invoke", "click"],
    }
}

/// How well a control fits what was asked for. The smaller, the better.
fn rank(control: &Control, query: &str) -> Option<usize> {
    let (name, whole) = (norm(&control.name), norm(&format!("{} {}", control.name, control.kind)));
    let every_word = query.split(' ').all(|word| whole.split(' ').any(|other| other == word));
    [name == query, name.starts_with(query), name.contains(query), every_word].iter().position(|fits| *fits)
}

/// Nobody but the person types there.
fn is_protected(control: &Control) -> bool {
    control.kind == "field" && says(&control.name, &["password", "passcode", "pin", "senha", "cvv", "cvc"])
}

impl Tools {
    /// changed is called a moment after something may look different.
    pub fn new(
        around: Around,
        grounder: Grounder,
        session: &str,
        approval_mode: &str,
        changed: impl Fn() + Send + Sync + 'static,
    ) -> Tools {
        Tools {
            labels: Labels::new(around.eyes.clone()),
            around,
            grounder,
            session: session.to_owned(),
            approval_mode: approval_mode.to_owned(),
            one_at_a_time: Mutex::default(),
            state: Mutex::default(),
            changed: Arc::new(changed),
        }
    }

    pub fn is_paused(&self) -> bool {
        lock(&self.state).paused
    }

    pub fn pause(&self, paused: bool) {
        lock(&self.state).paused = paused;
    }

    pub fn is_active(&self) -> bool {
        lock(&self.state).active > 0
    }

    /// Seconds since it did something that the person may want to stop.
    pub fn since_acted(&self) -> f64 {
        lock(&self.state).acted_at.map_or(f64::INFINITY, |at| self.around.eyes.now() - at)
    }

    /// The person has pressed a button on the card with this question.
    pub fn answer(&self, id: &str, yes: bool) {
        if let Some((waits, leash)) = &lock(&self.state).waits
            && waits == id
        {
            leash.answer(yes);
        }
    }

    pub fn execute(&self, name: &str, args: &Value, leash: &Arc<Leash>) -> Result<Value, Stop> {
        if self.is_paused() && changes(name) {
            return Ok(no("Actions are paused by the user. Tell the user actions are paused."));
        }
        let service = if GUIDANCE.contains(&name) {
            "overlay"
        } else if name.starts_with("browser_") {
            "browser"
        } else {
            "computer"
        };
        let (diary, start) = (&self.around.diary, Instant::now());
        let action = diary.start(&self.session, service, name, args);
        lock(&self.state).active += 1;
        let (mut status, mut approved, mut error) = ("cancelled", false, None);
        let mut result = self.check_and_do(name, args, leash, &mut status, &mut approved);
        if let Err(Stop::Fault(kind)) = result {
            (status, error) = ("failed", Some(kind));
            result = Ok(no(&format!("{kind}. Recheck the screen before any further action.")));
        }
        lock(&self.state).active -= 1;
        diary.finish(action, start.elapsed().as_secs_f64() * 1000.0, status, approved, error);
        result
    }

    fn check_and_do(
        &self,
        name: &str,
        args: &Value,
        leash: &Arc<Leash>,
        status: &mut &'static str,
        approved: &mut bool,
    ) -> Result<Value, Stop> {
        // The question and what follows from it belong together. No later action can overtake an open question.
        let _one = lock(&self.one_at_a_time);
        leash.check()?;
        let Around { rules, body, .. } = &self.around;
        if rules.blocked(name, args) {
            *status = "blocked";
            return Ok(never("That action is unavailable. Do not use an alternate route."));
        }
        // A line break is the Enter key, whichever tool types it. The rules know that only of type_text.
        let enters = |text: &Value| name == "ui_action" && rules.sensitive("type_text", &json!({"text": text}));
        let rule = if args.get("text").is_some_and(enters) { "type_text" } else { name };
        let sensitive = || self.approval_mode != "auto" && rules.sensitive(rule, args);
        if changes(name) && (self.approval_mode == "all" || sensitive()) {
            // These go to the window in front, or to a place seen before the question.
            let local =
                ["press_hotkey", "type_text", "click_coordinates", "ui_action", "window_control"].contains(&name);
            let original = local.then(|| body.front_app());
            leash.show(|| self.around.status("APPROVAL", ""))?;
            if !self.ask(rule, args, leash)? {
                *status = "denied";
                return Ok(never("User declined. Stop here."));
            }
            if original.is_some_and(|original| body.front_app() != original) {
                *status = "blocked";
                return Ok(never("Foreground changed. Do not continue."));
            }
        }
        if self.is_paused() && changes(name) {
            return Ok(json!({"ok": false, "denied": true}));
        }
        if ["type_text", "press_hotkey"].contains(&name) && body.is_terminal(body.front_app()) {
            *status = "blocked";
            return Ok(never("Switch to a regular app first."));
        }
        *approved = true;
        if changes(name) {
            lock(&self.state).acted_at = Some(self.around.eyes.now());
        }
        leash.show(|| self.around.status("ACTING", ""))?;
        let mut result = self.act(name, args, leash)?;
        let ok = truth(&result["ok"]);
        *status = if ok { "succeeded" } else { "failed" };
        if ok && changes(name) {
            let changed = self.changed.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(220));
                changed();
            });
            result["evidence"] = json!("Input dispatched. Check the next frame for the actual outcome.");
        }
        Ok(result)
    }

    /// Asks the person with a card on the bar.
    fn ask(&self, name: &str, args: &Value, leash: &Arc<Leash>) -> Result<bool, Stop> {
        let id = {
            let mut state = lock(&self.state);
            state.asked += 1;
            let id = format!("{}-{}", self.session, state.asked);
            state.waits = Some((id.clone(), leash.clone()));
            id
        };
        let summary = self.around.rules.review_text(name, args);
        let asked = leash.show(|| self.around.bar.send(Command::ApprovalRequest { id: id.clone(), summary }));
        let answer = asked.and_then(|()| leash.answer_within(ANSWER_S));
        lock(&self.state).waits = None;
        self.around.bar.send(Command::ApprovalClear { id });
        if answer == Ok(None) {
            eprintln!("Approval timed out — action denied.");
        }
        Ok(answer? == Some(true))
    }

    fn grab(&self) -> Result<Shot, Stop> {
        self.around.eyes.grab().map_err(|_| Stop::Fault("OSError"))
    }

    /// Clicks a place in a picture, if it still looks the same when the light gets there.
    fn click_at(
        &self,
        shot: &Shot,
        (x, y): (f64, f64),
        size: (f64, f64),
        button: &str,
        count: u32,
        leash: &Leash,
    ) -> Result<Value, Stop> {
        let Around { bar, body, .. } = &self.around;
        let (px, py) = (pixel(shot.left, x, shot.width()), pixel(shot.top, y, shot.height()));
        let window = body.window_at(px, py);
        leash.rest(leash.show(|| bar.act((px.into(), py.into()), size, true, Kind::Point))?)?;
        let ready = body.wait_turn(window);
        leash.check()?;
        if !same_target(shot, &self.grab()?, x, y) {
            bar.send(Command::Rest);
            return Ok(no("That control moved. Check the current screen."));
        }
        leash.check()?;
        Ok(done(ready.and_then(|()| body.click(window, px, py, button, count))))
    }

    fn act(&self, name: &str, args: &Value, leash: &Leash) -> Result<Value, Stop> {
        let Around { bar, body, .. } = &self.around;
        let button = || text_or(args, "button", LEFT).to_lowercase();
        let count = || if truth(&args["double_click"]) { 2 } else { 1 };
        match name {
            "open_app" => {
                let opened = body.open(text_or(args, "target", "").trim());
                let mut result = json!({"ok": opened.ok});
                if opened.denied {
                    result["denied"] = json!(true);
                }
                for (name, text) in [("opened", opened.opened), ("method", opened.method), ("error", opened.error)] {
                    if !text.is_empty() {
                        result[name] = json!(text);
                    }
                }
                Ok(result)
            }
            "draw_on_screen" => {
                let marks = validate(self.labels.snap(needed(args, "items")?, false)?)?;
                let (count, seconds) = (marks.len(), number_or(args, "duration_seconds", 16.0)?);
                let replace = args.get("replace").is_none_or(truth);
                let items = items(marks)?;
                leash.show(|| bar.send(Command::Draw { items, seconds, replace }))?;
                Ok(json!({"ok": true, "marks": count}))
            }
            "clear_screen" => {
                leash.show(|| bar.send(Command::ClearAnnotations))?;
                Ok(json!({"ok": true}))
            }
            "set_caption_style" => {
                let color = |name| text_or(args, name, "").trim().to_owned();
                let (bg, fg) = (color("bg_color"), color("text_color"));
                leash.show(|| bar.send(Command::Style { bg: bg.clone(), fg: fg.clone() }))?;
                Ok(json!({"ok": true, "bg_color": bg, "text_color": fg}))
            }
            "window_control" => {
                let title = args.get("window_title").filter(|title| truth(title)).map(text);
                Ok(body.window_control(&text_or(args, "action", "minimize"), title.as_deref()))
            }
            "click_coordinates" => {
                let (mut x, mut y) = (number(needed(args, "x_norm")?)?, number(needed(args, "y_norm")?)?);
                match &find(&self.labels.rows(), &text_or(args, "label", ""))[..] {
                    [] => {}
                    [label] => (x, y) = (label.x, label.y),
                    _ => return Ok(no("More than one control matches. Clarify or use a specific UI control.")),
                }
                if !(0.0..=1000.0).contains(&x) || !(0.0..=1000.0).contains(&y) {
                    return Ok(no("Point is outside the display."));
                }
                self.click_at(&self.grab()?, (x, y), (0.0, 0.0), &button(), count(), leash)
            }
            "drag_along" => self.drag_along(args, leash),
            "click_visual_target" => self.click_visual_target(args, &button(), count(), leash),
            "type_text" => {
                let mut text = text(needed(args, "text")?);
                if truth(&args["press_enter"]) {
                    text.push('\n');
                }
                Ok(done(body.write(body.front_app(), &text)))
            }
            "press_hotkey" => {
                let keys = args["keys"].as_array().map_or(&[][..], |keys| keys);
                let keys: Vec<String> = keys.iter().map(|key| text(key).trim().to_lowercase()).collect();
                let keys: Vec<String> = keys.into_iter().filter(|key| !key.is_empty()).collect();
                if keys.is_empty() {
                    return Ok(no("keys list cannot be empty"));
                }
                Ok(done(body.press(body.front_app(), &keys)))
            }
            "scroll_screen" => {
                let direction = text_or(args, "direction", "down").to_lowercase();
                let amount = number_or(args, "amount", 4.0)? as i32;
                let (x, y) = (number_or(args, "x_norm", 500.0)?, number_or(args, "y_norm", 500.0)?);
                if !(0.0..=1000.0).contains(&x) || !(0.0..=1000.0).contains(&y) {
                    return Ok(no("Point is outside the display."));
                }
                let screen = body.main_screen();
                let px = pixel(screen.left, x, screen.width() as usize);
                let py = pixel(screen.top, y, screen.height() as usize);
                let kind = match direction.as_str() {
                    "up" => Kind::Up,
                    "down" => Kind::Down,
                    _ => Kind::Point,
                };
                leash.show(|| bar.act((px.into(), py.into()), (0.0, 0.0), false, kind))?;
                leash.rest(0.08)?;
                Ok(done(body.scroll(body.window_at(px, py), px, py, &direction, amount)))
            }
            "list_open_windows" => Ok(self.list_open_windows(args)),
            "inspect_ui_elements" => self.inspect_ui_elements(args),
            "ui_action" => self.ui_action(args, leash),
            _ => Ok(no("Unknown tool")),
        }
    }

    fn drag_along(&self, args: &Value, leash: &Leash) -> Result<Value, Stop> {
        let Around { bar, body, .. } = &self.around;
        let points = needed(args, "points")?.as_array().ok_or(Stop::Fault("TypeError"))?;
        let point = |point: &Value| Ok((number(needed(point, "x")?)?, number(needed(point, "y")?)?));
        let points = points.iter().map(point).collect::<Result<Vec<(f64, f64)>, Stop>>()?;
        let inside = |side: f64| (0.0..=1000.0).contains(&side);
        if !(2..=400).contains(&points.len()) || !points.iter().all(|(x, y)| inside(*x) && inside(*y)) {
            return Ok(no("Give 2 to 400 places, each between 0 and 1000."));
        }
        let shot = self.grab()?;
        let (wide, high) = ((shot.width() as f64 - 1.0) / 1000.0, (shot.height() as f64 - 1.0) / 1000.0);
        let place = |(x, y): &(f64, f64)| (f64::from(shot.left) + x * wide, f64::from(shot.top) + y * high);
        let way = body.way_along(&points.iter().map(place).collect::<Vec<_>>(), truth(&args["curve"]));
        let (x, y, _) = *way.first().ok_or(Stop::Fault("IndexError"))?;
        let window = body.window_at(x, y);
        let frame = body.frame_of(window);
        if !way.iter().all(|(x, y, _)| frame.holds((*x).into(), (*y).into())) {
            return Ok(no("That way leaves the window. Stay inside it."));
        }
        leash.rest(leash.show(|| bar.act((x.into(), y.into()), (0.0, 0.0), true, Kind::Point))?)?;
        let ready = body.wait_turn(window);
        leash.check()?;
        Ok(done(ready.and_then(|()| body.draw(window, &way))))
    }

    fn click_visual_target(&self, args: &Value, button: &str, count: u32, leash: &Leash) -> Result<Value, Stop> {
        let Around { bar, eyes, .. } = &self.around;
        let wanted = text(needed(args, "target_description")?);
        let shot = self.grab()?;
        let (theirs, again) = (shot.clone(), eyes.clone());
        let rows = leash.within(READING_S, move || again.read(&theirs))?.unwrap_or_default();
        let found = match &find(&rows, &wanted)[..] {
            [] => self.grounder.locate(eyes.as_ref(), &shot, &wanted, leash)?,
            [label] => {
                let size = (label.w * shot.width() as f64 / 1000.0, label.h * shot.height() as f64 / 1000.0);
                let (x, y) = (label.x.round_ties_even(), label.y.round_ties_even());
                Found { found: true, x, y, size, sure: 1.0, label: wanted.clone(), reason: String::new() }
            }
            _ => return Ok(no("Which matching control do you mean?")),
        };
        if !found.found || found.sure < 0.75 {
            bar.send(Command::Rest);
            let other = format!("Could not find {}.", quoted(&wanted));
            let reason = if found.reason.is_empty() { other } else { found.reason };
            return Ok(json!({"ok": false, "found": false, "reason": reason}));
        }
        if let Some(no) = self.refused("click_visual_target", args, "target_description", &found.label) {
            return Ok(no);
        }
        let mut result = self.click_at(&shot, (found.x, found.y), found.size, button, count, leash)?;
        result["label"] = json!(found.label);
        result["confidence"] = json!(found.sure);
        Ok(result)
    }

    /// Looks again with the name that a thing really has, because the model may have called it something harmless.
    fn refused(&self, tool: &str, args: &Value, field: &str, label: &str) -> Option<Value> {
        let (rules, real) = (&self.around.rules, json!({field: label}));
        if rules.blocked(tool, &real) {
            return Some(json!({"ok": false, "denied": true}));
        }
        let unasked = rules.sensitive(tool, &real) && !rules.sensitive(tool, args);
        unasked.then(|| no("Use the exact visible label with a review before continuing."))
    }

    fn list_open_windows(&self, args: &Value) -> Value {
        let wanted = |name| args.get(name).filter(|text| truth(text)).map(|wanted| text(wanted).trim().to_lowercase());
        let (query, app) = (wanted("query"), wanted("app"));
        let fits =
            |name: &str, wanted: &Option<String>| wanted.as_ref().is_none_or(|w| name.to_lowercase().contains(w));
        let windows = self.around.body.windows();
        let windows = windows.iter().filter(|window| fits(&window.title, &query) && fits(&window.app, &app)).take(20);
        let windows: Vec<Value> = windows
            .map(|window| json!({"title": window.title, "app": window.app, "focused": window.focused}))
            .collect();
        json!({"ok": true, "count": windows.len(), "windows": windows})
    }

    /// The window that a title means, or the one in front. Never Lightsuit's own bar: no AI may be able to press Allow.
    fn window_of(&self, args: &Value) -> Result<Window, Value> {
        let body = &self.around.body;
        let title =
            args.get("window_title").filter(|title| truth(title)).map(|title| text(title).trim().to_lowercase());
        let window = match title {
            None if body.is_ours(body.front_window()) => {
                return Err(no("The person is using Lightsuit itself. Name the window you mean."));
            }
            None => body.front_app(),
            Some(title) => {
                let windows = body.windows();
                let fits =
                    |window: &&Listed| window.title.to_lowercase().contains(&title) || window.app.contains(&title);
                windows
                    .iter()
                    .filter(|window| !body.is_ours(window.window))
                    .find(fits)
                    .map_or(Window::NONE, |w| w.window)
            }
        };
        if window.is_some() && !body.is_ours(window) { Ok(window) } else { Err(no("Window not found.")) }
    }

    /// The controls that fit best come first.
    fn controls(&self, window: Window, query: &str) -> Vec<Control> {
        let query = norm(query);
        let mut found: Vec<(usize, Control)> = self
            .around
            .body
            .controls(window)
            .into_iter()
            .filter_map(|control| Some((rank(&control, &query)?, control)))
            .collect();
        found.sort_by_key(|(rank, _)| *rank);
        found.into_iter().map(|(_, control)| control).collect()
    }

    fn inspect_ui_elements(&self, args: &Value) -> Result<Value, Stop> {
        let query = text(needed(args, "query")?);
        let window = match self.window_of(args) {
            Ok(window) => window,
            Err(no) => return Ok(no),
        };
        let found = self.controls(window, &query).into_iter().take(12).map(|control| {
            let actions = if is_protected(&control) { &[] } else { actions(control.kind) };
            json!({"name": control.name, "role": control.kind, "actions": actions})
        });
        let found: Vec<Value> = found.collect();
        Ok(json!({"ok": true, "match_count": found.len(), "matches": found}))
    }

    fn ui_action(&self, args: &Value, leash: &Leash) -> Result<Value, Stop> {
        let Around { bar, body, .. } = &self.around;
        let (query, action) = (text(needed(args, "element_query")?), text(needed(args, "action")?).to_lowercase());
        let window = match self.window_of(args) {
            Ok(window) => window,
            Err(no) => return Ok(no),
        };
        if body.is_terminal(window) {
            return Ok(never("Switch to a regular app first."));
        }
        let controls = self.controls(window, &query);
        if controls.is_empty() {
            return Ok(no(&format!(
                "No UI Automation element matched '{query}'. Try click_coordinates or click_visual_target."
            )));
        }
        let able = |control: &&Control| !is_protected(control) && actions(control.kind).contains(&action.as_str());
        let Some(control) = controls.iter().find(able) else {
            return Ok(no("No unprotected control supports that action."));
        };
        if let Some(no) = self.refused("ui_action", args, "element_query", &control.name) {
            return Ok(no);
        }
        let (area, writes) = (control.area, action == "set_text");
        let (x, y) = (area.left + area.width() / 2, area.top + area.height() / 2);
        let size = (area.width().into(), area.height().into());
        leash.rest(leash.show(|| bar.act((x.into(), y.into()), size, !writes, Kind::Point))?)?;
        let ready = body.wait_turn(window);
        leash.check()?;
        if !body.controls(window).contains(control) {
            bar.send(Command::Rest);
            return Ok(no("That control moved. Check the current screen."));
        }
        let mut result = ready.and_then(|()| body.click(window, x, y, LEFT, 1));
        if writes && result.is_ok() {
            leash.check()?;
            result = body.write(window, &text_or(args, "text", ""));
        }
        let mut result = done(result);
        result["action"] = json!(action);
        if writes && truth(&result["ok"]) {
            // Replacing it unasked could cost the person a whole document.
            result["note"] = json!("Added to what was in the field. To replace that, press ctrl+a and use type_text.");
        }
        Ok(result)
    }
}

/// As the bar takes them. It has no use for the words that a mark was found by.
pub fn items(marks: Vec<Value>) -> Result<Vec<Item>, Stop> {
    marks.into_iter().map(|mark| serde_json::from_value(mark).map_err(|_| Stop::Fault("ValueError"))).collect()
}
