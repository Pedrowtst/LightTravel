// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What a script does in its window, with the hands of the AI. The person comes first, and what needs their OK is left
//! to them.

use lighttravel_hands::{No, Way, way_along};
use lighttravel_policy::{blocked, sensitive};
use lighttravel_script::{Fault, Value, in_words};
use lighttravel_windows::Window;
use serde_json::json;

use super::value::{briefly, pair, place, row};
use super::{World, refused};
use crate::Fingers;

const LONGEST: usize = 500; // letters to type at once

/// "ctrl+z" as its keys. A space or a plus alone is a key, too.
pub fn parts_of(keys: &str) -> Vec<String> {
    let parts: Vec<String> = keys.split('+').map(|key| key.trim().to_string()).filter(|key| !key.is_empty()).collect();
    let alone = if keys.contains('+') { "+" } else { "space" };
    if parts.is_empty() { vec![alone.into()] } else { parts }
}

/// One line without anything that cannot be seen. Of all spaces, only the usual one is allowed.
fn is_plain(text: &str) -> bool {
    // Behind another letter, this leaves everything as it is that has a shape.
    let letters = || std::iter::once('a').chain(text.chars().filter(|c| !matches!(c, '"' | '\'' | '\\')));
    letters().collect::<String>().escape_debug().eq(letters())
}

impl World<'_> {
    /// A text stands for the place where it is written, and for nothing when it is not in sight.
    fn named(&mut self, place: &[Value]) -> Result<Vec<Value>, Fault> {
        match place {
            [Value::Str(_)] => Ok(self.words(place, None)?.into_iter().take(1).collect()),
            _ => Ok(place.to_vec()),
        }
    }

    /// One thing the hands do. False when it is the person's turn, and then it is left out.
    ///
    /// With a name, the AI gets to know what it did, if there are only a few of them.
    fn act(&mut self, name: &str, action: impl FnOnce(&dyn Fingers, Window) -> Result<(), No>) -> Result<bool, Fault> {
        self.go_on()?;
        if self.eye.is_theirs() || self.eye.now() > self.reins.end {
            return Ok(false);
        }
        match action(self.reins.hands, self.window) {
            Ok(()) => {}
            Err(No::Late(_)) => return Ok(false),
            Err(no) => {
                self.go_on()?; // when the person has stopped it, that is the reason
                return Err(refused(no));
            }
        }
        if !name.is_empty() {
            self.steps.add(name, &self.eye.image);
        }
        if std::mem::take(&mut self.new) {
            // This is the first thing it does about what it has seen.
            self.run.delays.push(self.eye.since(self.eye.appeared));
        }
        Ok(true)
    }

    /// The person has seen on the card which keys it can press. There are no others.
    fn known(&self, keys: &str) -> Result<Vec<String>, Fault> {
        let mut text = keys.trim().to_lowercase();
        if text.is_empty() {
            text = keys.chars().take(1).collect();
        }
        if !self.keys.contains(&text) {
            return Err(Fault::new(format!(
                "it cannot press “{text}”. Each key has to stand in the script as a text of its own, such as \"left\" \
                 or \"ctrl+z\", and a few shortcuts are not possible"
            )));
        }
        Ok(parts_of(&text))
    }

    /// Presses a key, or several together such as "ctrl+z". With seconds it stays down that long.
    pub(super) fn press(&mut self, keys: &str, times: i64, seconds: f64) -> Result<bool, Fault> {
        let (codes, mut done) = (self.known(keys)?, true);
        for _ in 0..times.clamp(1, 100) {
            if seconds == 0.0 {
                done = self.act(keys, |hands, window| hands.tap(window, &codes).map(drop))?;
            } else {
                // On top of what is held down already, as when someone runs and jumps.
                let all = [&self.held[..], &codes].concat();
                done = self.act(keys, |hands, window| hands.hold(window, &all))?;
                self.pass(seconds.min(10.0))?;
                self.reins.hands.hold(self.window, &self.held).map_err(refused)?;
            }
            self.run.keys += u32::from(done);
        }
        Ok(done)
    }

    /// Keeps exactly these keys down from now on. hold() lets go of all of them.
    pub(super) fn hold(&mut self, keys: &[Value]) -> Result<bool, Fault> {
        let mut wanted = Vec::new();
        for key in keys.iter().filter(|key| key.is_true()) {
            wanted.extend(self.known(&in_words(key))?);
        }
        if wanted == self.held {
            return Ok(true);
        }
        let name = if wanted.is_empty() { String::new() } else { format!("hold {}", wanted.join("+")) };
        if !self.act(&name, |hands, window| hands.hold(window, &wanted))? {
            return Ok(false);
        }
        let is_new = |(at, key): &(usize, &String)| !self.held.contains(key) && !wanted[..*at].contains(key);
        self.run.keys += wanted.iter().enumerate().filter(is_new).count() as u32;
        self.held = wanted;
        Ok(true)
    }

    pub(super) fn release(&mut self) -> Result<(), Fault> {
        self.held.clear();
        self.reins.hands.hold(self.window, &[]).map_err(refused)
    }

    /// Clicks a thing, a place or a text. With seconds the button stays down that long.
    pub(super) fn click(&mut self, given: &[Value], is_right: bool, times: i64, seconds: f64) -> Result<bool, Fault> {
        self.go_on()?;
        let there = self.named(given)?;
        if there.is_empty() && !given.is_empty() {
            return Ok(false);
        }
        let name = format!("click {}", briefly(&there)?);
        let (x, y) = self.there(place(&there)?);
        let (to_x, to_y) = self.on_screen((x, y))?;
        let words = self.beside.read(self.eye.scene, self.eye.image.view(), x, y).map_err(Fault::new)?;
        let target = json!({"target_description": words});
        if blocked("click_visual_target", &target) {
            return Err(Fault::called("", "LightTravel does not click there"));
        }
        if sensitive("click_visual_target", &target) {
            let words: String = words.chars().take(60).collect();
            return Err(Fault::called("", format!("“{words}” needs the person's OK. Click it with act")));
        }
        let done = self.act(&name, |hands, window| {
            if seconds > 0.0 {
                return hands.hold_button(window, to_x, to_y, seconds.min(10.0)).map(drop);
            }
            let button = if is_right { "right" } else { "left" };
            hands.click(window, to_x, to_y, button, times.clamp(1, 3) as u32).map(drop)
        })?;
        if done {
            self.run.clicks += 1;
            let side = |name: &str| match &there[0] {
                Value::Thing(thing) => thing.part(name).and_then(|side| side.as_f64()).unwrap_or(0.0) * self.scale,
                _ => 0.0,
            };
            let size = (side("width"), side("height"));
            self.touch.iter_mut().for_each(|touch| touch(to_x, to_y, size));
        }
        Ok(done)
    }

    /// The AI's own mouse to a place, for what follows it. The person's stays where it is.
    pub(super) fn go(&mut self, given: &[Value]) -> Result<bool, Fault> {
        let there = self.named(given)?;
        if there.is_empty() && !given.is_empty() {
            return Ok(false);
        }
        let name = format!("move {}", briefly(&there)?);
        let (x, y) = self.on_screen(self.there(place(&there)?))?;
        let done = self.act(&name, |hands, window| hands.go(window, x, y).map(drop))?;
        self.moves += u32::from(done);
        Ok(done)
    }

    /// With the button down from the first place through all others.
    pub(super) fn drag(&mut self, places: &Value, curve: bool) -> Result<bool, Fault> {
        let places = row(places).unwrap_or_default();
        let ([first, .., last], points) = (&places[..], &mut Vec::new()) else {
            return Err(Fault::new("a drag needs at least two places"));
        };
        for place in &places {
            let (x, y) = self.on_screen(self.there(pair(place)?))?;
            points.push((f64::from(x), f64::from(y)));
        }
        let ends = [first, last].map(|place| briefly(std::slice::from_ref(place)));
        let [first, last] = ends;
        let (name, way) = (format!("drag {} to {}", first?, last?), way_along(points, curve));
        let (mut went, mut touch) = (None, self.touch.take()); // the light goes along with it
        let done = self.act(&name, |hands, window| {
            let mut seen = |x, y| touch.iter_mut().for_each(|touch| touch(x, y, (0.0, 0.0)));
            went = Some(hands.draw(window, &way, &mut seen)?);
            Ok(())
        });
        self.touch = touch;
        let done = done?;
        self.run.clicks += u32::from(done);
        if went == Some(Way::Crossed) {
            self.note("the person's mouse came in between during that drag");
        }
        Ok(done)
    }

    pub(super) fn scroll(&mut self, is_up: bool, amount: i64, given: &[Value]) -> Result<bool, Fault> {
        let middle = (self.eye.image.width as f64 / 2.0, self.eye.image.height as f64 / 2.0);
        let (x, y) = self.on_screen(if given.is_empty() { middle } else { self.there(place(given)?) })?;
        let (way, amount) = (if is_up { "up" } else { "down" }, amount.clamp(1, 30));
        let name = format!("scroll {way} {amount}");
        self.act(&name, |hands, window| hands.scroll(window, x, y, way, amount as i32).map(drop))
    }

    /// Types into the field that has the keyboard.
    pub(super) fn write(&mut self, text: &str) -> Result<bool, Fault> {
        let long = text.chars().count();
        if long == 0 || long > LONGEST || !is_plain(text) {
            let why = "type() takes one line of up to 500 letters. Use act for more";
            return Err(Fault::called("ValueError", why));
        }
        let what = json!({"text": text});
        if blocked("type_text", &what) || sensitive("type_text", &what) {
            return Err(Fault::called("", "LightTravel does not type that on its own. Use act"));
        }
        let done = self.act("", |hands, window| hands.write(window, text).map(drop))?;
        self.run.keys += if done { long as u32 } else { 0 };
        Ok(done)
    }

    fn on_screen(&self, (x, y): (f64, f64)) -> Result<(i32, i32), Fault> {
        let (width, height) = (self.eye.image.width as f64, self.eye.image.height as f64);
        if !(0.0 <= x && x < width && 0.0 <= y && y < height) {
            return Err(Fault::new("that place is outside of what this script can use"));
        }
        Ok(self.eye.spot(x, y))
    }
}
