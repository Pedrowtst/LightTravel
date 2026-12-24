// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What an AI gets back about its program, which it could not see while it ran.

use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use lighttravel_eyes::Part;
use lighttravel_script::{Value, briefly};
use lighttravel_sight::{ColorMask, Image, Mask, Patch, Rgb, Watcher, apart, name, nearest_color, patches};

use super::{EFFECT_S, World};

const NOTES: usize = 60;
pub const LETTERS: usize = 240;
const VALUES: i64 = 700; // letters about what its names stand for in the end
const EXACT: u8 = 4; // so close is a colour to one that was read from the screen, and not guessed
const MOMENTS: usize = 12; // pictures that are kept from while it runs
const NEVER: usize = 6; // things that it is told of because they were never there
const BY_CHANCE: f64 = 0.125; // of the picture. That something lies in a larger area by chance is no wonder

/// Something that a script has looked for. An AI that is wrong about whether it was there is in the dark.
pub struct Sought {
    what: String,
    was_there: bool,
    /// The quick model saw it, but not where.
    pub is_unsure: bool,
    /// For a colour: the colour itself, what counts as near to it, where it was looked for, and the least size.
    pub color: Option<(Rgb, ColorMask, Part, f64)>,
}

impl World<'_> {
    /// Remembers whether it was ever there.
    pub(super) fn has_sought(&mut self, what: &str, is_there: bool) -> &mut Sought {
        let at = self.sought.iter().position(|known| known.what == what).unwrap_or_else(|| {
            self.sought.push(Sought { what: what.into(), was_there: false, is_unsure: false, color: None });
            self.sought.len() - 1
        });
        self.sought[at].was_there |= is_there;
        &mut self.sought[at]
    }

    /// Something for the AI to read afterwards.
    pub(super) fn note(&mut self, text: &str) {
        let text: String = text.chars().take(LETTERS).collect();
        if self.notes.last().and_then(|last| last.split_once("] ")).is_some_and(|(_, last)| last == text) {
            return;
        }
        self.notes.push(format!("[{:.1}] {text}", self.seconds()));
        if self.notes.len() > NOTES {
            self.notes.remove(NOTES / 4); // the beginning and the end say the most
        }
    }

    /// Keeps this moment for the AI, which sees nothing while this runs. The longer that takes, the fewer.
    pub(super) fn keep(&mut self) {
        let now = self.seconds();
        if self.film.last().is_some_and(|(last, _)| now < last + self.apart) {
            return;
        }
        self.film.push((now, self.eye.image.clone()));
        if self.film.len() > MOMENTS {
            let mut at = 0;
            self.film.retain(|_| {
                at += 1;
                at % 2 == 1
            });
            self.apart *= 2.0;
        }
    }

    /// Evenly from the whole run, but not its beginning and its end, which the AI sees anyway.
    pub(super) fn moments(&self, most: usize) -> Vec<(f64, Arc<Image>)> {
        if self.run.seconds < 1.5 {
            return Vec::new();
        }
        let there = self.film.iter().skip(1).filter(|(at, _)| *at < self.run.seconds - 0.3);
        let there: Vec<(f64, Arc<Image>)> = there.cloned().collect();
        if there.len() <= most {
            return there;
        }
        let place = |i: usize| (i as f64 * (there.len() - 1) as f64 / (most - 1) as f64).round_ties_even() as usize;
        (0..most).map(|i| there[place(i)].clone()).collect()
    }

    /// What each key and each click did, when there were only a few.
    pub(super) fn tell_steps(&mut self) -> String {
        if self.reins.stop.load(Ordering::Relaxed) || self.eye.has_gone() || self.steps.is_empty() {
            return String::new();
        }
        if self.steps.is_waiting() {
            self.eye.scene.sleep(EFFECT_S);
            self.eye.blink();
            self.steps.rest(&self.eye.image);
        }
        let scene = self.eye.scene;
        let read = |picture: lighttravel_sight::Picture| {
            let items = scene.read(picture).unwrap_or_default().into_iter();
            let item = |item: lighttravel_eyes::Item| {
                let (left, top, width, height) = (item.left, item.top, item.width, item.height);
                lighttravel_sight::Item { text: item.text, left, top, width, height }
            };
            items.map(item).collect()
        };
        let lines = self.steps.tell(&mut Watcher::new(self.scale), |watch, change| self.told(watch, change), read);
        if lines.is_empty() {
            return String::new();
        }
        format!("What each of them did, one after the other:\n{}\n", lines.join("\n"))
    }

    /// What the AI needs to find its mistake: what was never there, and what its names stand for.
    pub(super) fn afterwards(&mut self, mut values: Vec<(Rc<str>, Value)>, memory: &Value) -> String {
        let sought = std::mem::take(&mut self.sought);
        let never = sought.iter().filter(|one| !one.was_there).take(NEVER);
        let never: Vec<String> = never.map(|one| format!("{}{}", one.what, self.instead(one))).collect();
        let mut told = String::new();
        if !never.is_empty() {
            told += &format!(" It never found {}.", never.join(", "));
        }
        if self.looks > 5 && self.changes == 0 {
            told += " Nothing on the display changed while it ran.";
        }
        self.spent.sort_by(|a, b| b.1.total_cmp(&a.1));
        let slow = self.spent.iter().filter(|(_, spent)| *spent > (self.run.seconds / 5.0).max(1.0));
        let slow = slow.map(|(name, spent)| {
            let is_restless = *name == "settle" && self.restless > spent / 2.0;
            let why = if is_restless { ", because something always moves here" } else { "" };
            format!("{name}() took {spent:.0} seconds{why}")
        });
        let slow: Vec<String> = slow.collect();
        if !slow.is_empty() {
            told += &format!(" Of that time, {}.", slow.join(", and "));
        }
        if memory.is_true() {
            match values.iter_mut().find(|(name, _)| &**name == "memory") {
                Some((_, value)) => *value = memory.clone(),
                None => values.push(("memory".into(), memory.clone())),
            }
        }
        let (mut left, mut texts) = (VALUES, Vec::new());
        for (name, value) in &values {
            let text = format!("{name} = {}", briefly(value));
            left -= text.chars().count() as i64 + 2;
            if left < 0 {
                texts.push("…".into());
                break;
            }
            texts.push(text);
        }
        if !texts.is_empty() {
            told += &format!("\nIn the end: {}", texts.join(", "));
        }
        told
    }

    /// Where a colour is that was not found, or which one comes closest. An AI guesses them by eye.
    fn instead(&mut self, sought: &Sought) -> String {
        if sought.is_unsure {
            return " (the quick model saw it, but was not sure where. If there are several, say which one, or look for \
                    it in one part, with inside)"
                .into();
        }
        let Some((color, near, (left, top, right, bottom), least)) = sought.color else { return String::new() };
        let (a, b) = (self.here(left as f64, top as f64), self.here(right as f64, bottom as f64));
        let (asked, turned) = ([a.0, a.1, b.0, b.1], [a.1, a.0, b.1, b.0]);
        let (wide, high) = self.shown;
        // The same numbers, meant as thousandths of the picture.
        let grown = |[left, top, right, bottom]: [f64; 4]| {
            [(left, wide), (top, high), (right, wide), (bottom, high)].map(|(side, most)| side * most as f64 / 1000.0)
        };
        let middle = |p: &Patch| self.here(2.0 * p.x + 1.0, 2.0 * p.y + 1.0);
        // How far it is from an area, in the pixels that the AI knows.
        let away = |p: &Patch, [left, top, right, bottom]: [f64; 4]| {
            let (x, y) = middle(p);
            (left - x).max(x - right).max(top - y).max(y - bottom).max(0.0)
        };
        let (exact, mut mask) = (ColorMask::new(color, EXACT), Mask::default());
        for (_, picture) in self.film.iter().rev() {
            let mut there = Vec::new();
            for near in [exact, near] {
                if there.is_empty() {
                    near.look(picture.view(), 2, &mut mask);
                    there = patches(&mask, 5.0);
                }
            }
            let large = there.iter().filter(|p| 4.0 * p.size as f64 >= least);
            let Some(p) = large.min_by(|p, q| away(p, asked).total_cmp(&away(q, asked))).or(there.first()) else {
                continue;
            };
            let ((x, y), size) = (middle(p), |long: usize| 2.0 * long as f64 / self.scale);
            let what = format!(
                "There was one of {:.0}x{:.0} at {x:.0},{y:.0}",
                size(p.right - p.left),
                size(p.bottom - p.top)
            );
            let far = away(p, asked);
            if far == 0.0 {
                return format!(" ({what}, so use a smaller least)");
            }
            let here = format!("from {:.0},{:.0} to {:.0},{:.0}", a.0, a.1, b.0, b.1);
            // Models learn different ways to name a place. Only a guess, so it is said and not done. And in a large area,
            // nearly everything would fit in some way.
            let is_small = |[left, top, right, bottom]: [f64; 4]| {
                ((right - left) * (bottom - top)).abs() <= BY_CHANCE * (wide * high) as f64
            };
            let fits = |sides: [f64; 4]| is_small(sides) && away(p, sides) == 0.0;
            let mut counts = fits(grown(asked));
            let mut turns = false;
            if !counts && far > 40.0 {
                counts = fits(grown(turned));
                turns = counts || (is_small(turned) && away(p, turned) < far / 4.0);
            }
            let mut advice = Vec::new();
            if turns {
                advice.push(
                    "Your area seems to be [top, left, bottom, right], but it has to be [left, top, right, bottom]."
                        .to_string(),
                );
            }
            if counts {
                advice.push(format!(
                    "You seem to count from 0 to 1000, and your picture was {wide} wide and {high} high. From now on \
                     your pictures are 1000 x 1000, so that this is right. Use only places from the next picture."
                ));
            }
            if advice.is_empty() {
                return format!(" {here} ({what}, so make that area larger, or leave it out)");
            }
            self.thousandths |= counts;
            return format!(" {here} ({what}. {})", advice.join(" ").trim_end_matches('.'));
        }
        let near = self.film.iter().filter_map(|(_, picture)| nearest_color(picture.view(), color, 12));
        let best = near.min_by_key(|there| apart(*there, color));
        best.map_or(String::new(), |best| format!(" (the closest there was {})", name(best)))
    }
}
