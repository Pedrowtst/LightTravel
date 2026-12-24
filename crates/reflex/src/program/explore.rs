// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! explore(): presses each key once for a moment, moves the mouse, and notes what each of them moves.
//!
//! Whoever does not know a game begins like this. An AI rarely thinks of it, and the few pictures that it gets do not
//! show it.

use lighttravel_eyes::Part;
use lighttravel_script::{Fault, Value, in_words};
use lighttravel_sight::{Change, Image, Moved, Steps, Watcher, in_both, what_changed, what_moved};

use super::World;

const PAUSE_S: f64 = 0.1; // lets things end
const QUIET_S: f64 = 0.15; // only watches
const TRY_S: f64 = 0.25; // tries something
/// What it tries by itself.
pub const USUAL: &[&str] = &["left", "right", "up", "down", "space"];
pub const OTHERS: &[&str] = &["w", "a", "s", "d"];
const WAY_BACK: &[(&str, &str)] = &[
    ("left", "right"),
    ("right", "left"),
    ("up", "down"),
    ("down", "up"),
    ("w", "s"),
    ("a", "d"),
    ("s", "w"),
    ("d", "a"),
];

type Action<'f> = &'f dyn Fn(&mut World) -> Result<bool, Fault>;

/// How it looked before a quiet moment, after it, and after the action, and how long both took.
struct Seen {
    pictures: [Image; 3],
    quiet: f64,
    during: f64,
}

/// What it knows so far.
struct Known {
    watch: Watcher,
    area: Part,
    nothing: Vec<String>, // what did nothing
    works: Vec<String>,
    went: Vec<(String, Moved)>, // what each of them moved farthest, the last one at the end
}

impl Known {
    fn effect(&mut self, seen: &Seen) -> Change {
        let [a, b, c] = &seen.pictures;
        self.watch.effect([a.view(), b.view(), c.view()], seen.quiet, seen.during)
    }

    fn farthest(&self, name: &str) -> Option<Moved> {
        self.went.iter().find(|(known, _)| known == name).map(|(_, moved)| *moved)
    }

    fn works(&self, name: &str) -> bool {
        self.works.iter().any(|known| known == name)
    }
}

fn press(name: &str, seconds: f64) -> impl Fn(&mut World) -> Result<bool, Fault> {
    let name = name.to_string();
    move |world| world.press(&name, 1, seconds)
}

impl World<'_> {
    /// Nothing when the person is using that window, or when the time is up.
    fn compare(&mut self, area: Part, action: Action) -> Result<Option<Seen>, Fault> {
        self.wait(PAUSE_S)?;
        let (mut pictures, mut times) = (vec![self.eye.image.clone()], vec![self.eye.now()]);
        let quiet = |world: &mut World| world.wait(QUIET_S).map(|()| true);
        for step in [&quiet as Action, action] {
            self.new = false;
            if !step(self)? || self.tick()? {
                return Ok(None);
            }
            pictures.push(self.eye.image.clone());
            times.push(self.eye.now());
        }
        self.looks += 3;
        let (left, top, right, bottom) = area;
        let small = |at: usize| Image::half_of(pictures[at].view().part(left, top, right, bottom));
        Ok(Some(Seen { pictures: [0, 1, 2].map(small), quiet: times[1] - times[0], during: times[2] - times[1] }))
    }

    fn attempt(&mut self, known: &mut Known, name: &str, short: &str, action: Action) -> Result<(), Fault> {
        let Some(seen) = self.compare(known.area, action)? else { return Ok(()) };
        let mut change = known.effect(&seen);
        if known.watch.doubtful(&change.moved) || !change.new.is_empty() && change.gone.is_empty() {
            // By chance, perhaps.
            let again = self.compare(known.area, action)?.map_or(Change::default(), |seen| known.effect(&seen));
            change.moved = in_both(&change.moved, &again.moved);
            change.new.retain(|(color, _)| again.new.iter().any(|(other, _)| other == color));
        }
        let told = self.told(&known.watch, &change);
        if told.is_empty() {
            known.nothing.push(short.into());
        } else {
            self.note(&format!("{name}: {told}."));
            known.works.push(short.into());
        }
        // Of several that went as far, the first one.
        if let Some(farthest) = change.moved.iter().rev().max_by_key(|thing| thing.far()) {
            known.went.retain(|(other, _)| other != name);
            known.went.push((name.into(), *farthest));
        }
        Ok(())
    }

    fn try_key(&mut self, known: &mut Known, name: &str) -> Result<(), Fault> {
        self.attempt(known, name, name, &press(name, TRY_S))
    }

    /// Whether a key is one step, or moves something as long as it is down. An AI cannot see that.
    fn how(&mut self, known: &mut Known) -> Result<String, Fault> {
        let keys: Vec<String> =
            known.went.iter().rev().map(|(name, _)| name.clone()).filter(|name| known.works(name)).collect();
        // That way is free, because it has just come from there.
        let back = WAY_BACK.iter().find(|(way, _)| keys.first().is_some_and(|key| key == way));
        let mut names: Vec<String> = back.iter().map(|(_, back)| back.to_string()).collect();
        for key in &keys {
            if !names.contains(key) {
                names.push(key.clone());
            }
        }
        for name in names.iter().take(4) {
            let Some(one) = known.farthest(name).or_else(|| known.farthest(&keys[0])) else { continue };
            let mut far = [0, 0];
            for (far, held) in far.iter_mut().zip([0.0, 2.0 * TRY_S]) {
                let press_and_wait = |world: &mut World| {
                    world.press(name, 1, held)?;
                    world.wait(if held > 0.0 { 0.0 } else { TRY_S }).map(|()| true)
                };
                let Some(seen) = self.compare(known.area, &press_and_wait)? else { continue };
                let mut moved = known.effect(&seen).moved;
                moved.retain(|thing| thing.color == one.color);
                *far = moved.iter().map(Moved::far).max().unwrap_or(0);
                if !moved.is_empty() && !known.works(name) {
                    known.works.push(name.clone());
                    let told = self.told(&known.watch, &Change { moved, ..Change::default() });
                    self.note(&format!("{name}: {told}."));
                }
            }
            let [short, long] = far;
            let usual = one.far() as f64;
            if short > 0 && short as f64 >= 0.8 * usual {
                let more = if long as f64 <= 1.2 * usual { "" } else { " Held down longer, it goes on step by step." };
                return Ok(format!("Each press is one step of about {short}, and then it stands still.{more}"));
            }
            if long as f64 > 1.3 * usual {
                let less = if short > 0 { format!(", and a short press moves it by {short}") } else { String::new() };
                let speed = (long as f64 - usual) / TRY_S;
                return Ok(format!("It moves as long as the key is down, about {speed:.0} a second{less}."));
            }
        }
        Ok(String::new())
    }

    pub(super) fn explore(&mut self, keys: &[Value]) -> Result<(), Fault> {
        let area = self.part(None)?;
        let (left, top, right, bottom) = area;
        let steps = std::mem::replace(&mut self.steps, Steps::new(area)); // it tells what each key did by itself
        let watch = Watcher::new(self.scale);
        let known = &mut Known { watch, area, nothing: Vec::new(), works: Vec::new(), went: Vec::new() };

        if let Some(seen) = self.compare(area, &|world| world.wait(TRY_S).map(|()| true))? {
            let moving = known.watch.rest(seen.pictures[1].view(), seen.pictures[2].view());
            let told = if moving.is_empty() {
                "Nothing moves by itself.".into()
            } else {
                format!("By itself: {}.", what_moved(&moving, seen.during, None, 3))
            };
            self.note(&told);
        }
        let mut tries: Vec<String> = keys.iter().map(in_words).collect();
        if tries.is_empty() {
            tries = USUAL.iter().map(|key| key.to_string()).collect();
        }
        for name in &tries {
            self.try_key(known, name)?;
        }
        let is_new = |key: &&&str| !tries.iter().any(|name| name == **key);
        let knew = !keys.is_empty() && !known.works.is_empty(); // an AI can also guess wrong, and then the usual ones follow
        for name in USUAL.iter().filter(is_new).filter(|_| !knew) {
            self.try_key(known, name)?;
        }
        if !known.works.is_empty() && !known.nothing.is_empty() {
            // Something may have been in the way, so try again from another place.
            self.press(&known.works[0].clone(), 1, TRY_S)?;
            for name in std::mem::take(&mut known.nothing) {
                self.try_key(known, &name)?;
            }
        }
        if !knew {
            for side in [0.25, 0.75] {
                let (x, y) = self.here(left as f64 + side * (right - left) as f64, (top + bottom) as f64 / 2.0);
                let (x, y) = (x.round_ties_even(), y.round_ties_even());
                let point = |world: &mut World| {
                    let there = world.go(&[Value::Float(x), Value::Float(y)])?;
                    world.wait(TRY_S)?;
                    Ok(there)
                };
                self.attempt(known, &format!("mouse to {x},{y}"), "the mouse", &point)?;
            }
            let is_helpless = known.works.is_empty();
            for name in OTHERS.iter().filter(is_new).filter(|_| is_helpless) {
                self.try_key(known, name)?;
            }
        }
        let way = self.how(known)?;
        if !way.is_empty() {
            self.note(&way);
        }
        let mut nothing: Vec<String> = Vec::new();
        for name in &known.nothing {
            if !known.works(name) && !nothing.contains(name) {
                nothing.push(name.clone());
            }
        }
        if !nothing.is_empty() {
            let hint = " Perhaps it has not begun yet, needs a click first, or other keys: explore(\"e\", \"enter\") tries those.";
            let hint = if known.works.is_empty() { hint } else { "" };
            self.note(&format!("Nothing moved with {}.{hint}", nothing.join(", ")));
        }
        self.steps = steps;
        Ok(())
    }

    /// What has changed in the area, in words, with places that the AI knows.
    pub(super) fn told(&self, watch: &Watcher, change: &Change) -> String {
        let (left, top, ..) = self.part(None).unwrap_or_default();
        what_changed(watch, change, &|x, y| self.here(left as f64 + 2.0 * x + 1.0, top as f64 + 2.0 * y + 1.0))
    }
}
