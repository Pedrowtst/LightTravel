// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What a script sees in its window: colours, look-alikes, words, and what the quick model says about it.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;

use lighttravel_eyes::{Item, Part};
use lighttravel_judge::{Choice, Map};
use lighttravel_script::{Fault, Value, briefly, in_words, numbers_in};
use lighttravel_sight::{ColorMask, Image, Likeness, Rgb, SameColors, apart, name, patches};

use super::World;
use super::value::{Spot, number, place, rgb, row, side, written_on};
use crate::alike;
use crate::questions::Question;
use crate::rule::SURE;

const MANY: usize = 400; // things of one colour
const SMALL: usize = 700_000; // pixels, up to which every one of them is looked at
const WIDE: usize = 3_000_000; // and every second one
const READINGS: usize = 24; // that are kept
const ROOM: usize = 20; // pixels around a text, which the reader needs when it is small

pub fn are_alike(a: &str, b: &str, near: i64) -> Result<Value, Fault> {
    Ok(Value::Bool(i64::from(apart(rgb(a)?, rgb(b)?)) < near))
}

impl World<'_> {
    /// A place of the AI in the picture of the eye.
    pub(super) fn there(&self, (x, y): (f64, f64)) -> (f64, f64) {
        (x * self.scale - self.off.0, y * self.scale - self.off.1)
    }

    /// And back.
    pub(super) fn here(&self, x: f64, y: f64) -> (f64, f64) {
        ((x + self.off.0) / self.scale, (y + self.off.1) / self.scale)
    }

    /// The part of the eye's picture that lies in [left, top, right, bottom].
    pub(super) fn part(&self, inside: Option<&Value>) -> Result<Part, Fault> {
        let (width, height) = (self.eye.image.width, self.eye.image.height);
        let sides = match inside {
            None | Some(Value::None) => return Ok(self.all.unwrap_or((0, 0, width, height))),
            Some(Value::Thing(thing)) => {
                Some(["left", "top", "right", "bottom"].iter().filter_map(|side| thing.part(side)).collect())
            }
            Some(Value::Deque(_)) => None,
            Some(area) => row(area),
        };
        let Some(sides) = sides.filter(|sides: &Vec<Value>| sides.len() == 4) else {
            let area = briefly(inside.unwrap_or(&Value::None));
            return Err(Fault::new(format!("an area is [left, top, right, bottom], and not {area}")));
        };
        let place = |at: usize| Ok(self.there((side(&sides[at])?, side(&sides[at + 1])?)));
        let whole = |side: f64| side.round_ties_even().max(0.0) as usize;
        let ((left, top), (right, bottom)) = (place(0)?, place(2)?);
        let (left, top) = (whole(left), whole(top));
        let (right, bottom) = (whole(right).min(width), whole(bottom).min(height));
        if right <= left || bottom <= top {
            return Err(Fault::new(format!(
                "an area is [left, top, right, bottom], and in {} nothing is in sight, because your picture is {} wide \
                 and {} high",
                briefly(&Value::list(sides)),
                self.shown.0,
                self.shown.1
            )));
        }
        Ok((left, top, right, bottom))
    }

    /// Something in the picture of the eye, for the script.
    fn spot(&self, (x, y): (f64, f64), [left, top, right, bottom]: [f64; 4], size: f64) -> Spot {
        let ((x, y), (left, top), (right, bottom)) = (self.here(x, y), self.here(left, top), self.here(right, bottom));
        let size = size / self.scale.powi(2);
        Spot { x, y, sides: [left, top, right, bottom], size, color: "".into(), text: "".into() }
    }

    /// The connected patches of a colour, the largest first.
    pub(super) fn things(
        &mut self,
        color: &str,
        near: i64,
        inside: Option<&Value>,
        least: f64,
    ) -> Result<Value, Fault> {
        self.use_eyes()?;
        let (left, top, right, bottom) = self.part(inside)?;
        let image = self.eye.image.clone();
        let part = image.view().part(left, top, right, bottom);
        let many = part.width * part.height;
        let step = if many < SMALL { 1 } else { 2 + usize::from(many >= WIDE) };
        let (rgb, wide) = (rgb(color)?, step as f64);
        let (mask, least) = (ColorMask::new(rgb, near.clamp(1, 255) as u8), least * self.scale.powi(2));
        mask.look(part, step, &mut self.mask);
        let color: Rc<str> = name(rgb).into();
        let mut there = patches(&self.mask, (least / wide.powi(2)).max(1.0));
        there.truncate(MANY);
        let place = |start: usize, cells: f64| start as f64 + cells * wide;
        let spots = there.iter().map(|p| {
            let sides = [
                place(left, p.left as f64),
                place(top, p.top as f64),
                place(left, p.right as f64),
                place(top, p.bottom as f64),
            ];
            let spot = self.spot((place(left, p.x + 0.5), place(top, p.y + 0.5)), sides, p.size as f64 * wide.powi(2));
            Value::thing(Spot { color: color.clone(), ..spot })
        });
        let spots: Vec<Value> = spots.collect();
        self.has_sought(&color, !spots.is_empty()).color = Some((rgb, mask, (left, top, right, bottom), least));
        Ok(Value::list(spots))
    }

    /// Everything that looks like a part of the AI's last screenshot, the most alike first.
    pub(super) fn like(&mut self, area: &Value, sure: f64, inside: Option<&Value>) -> Result<Value, Fault> {
        self.use_eyes()?;
        let sides = row(area).ok_or_else(|| Fault::new(format!("'{}' object is not iterable", area.kind())))?;
        let many = if sides.len() < 4 { "not enough" } else { "too many" };
        let wrong = Fault::new(format!("{many} values to unpack (expected 4, got {})", sides.len()));
        let sides = sides.iter().map(number).collect::<Result<Vec<f64>, Fault>>()?;
        let sides = <[f64; 4]>::try_from(sides).map_err(|_| wrong)?;
        let key = sides.map(f64::to_bits);
        if !self.samples.contains_key(&key) {
            let side = sides.map(|side| (side * self.scale).round_ties_even().max(0.0) as usize);
            let sample = self.last.view().part(side[0], side[1], side[2], side[3]);
            let (small, large) = (sample.width.min(sample.height), sample.width.max(sample.height));
            if small < 4 || large as f64 > 300.0 * self.scale {
                return Err(Fault::new("an example is between 4 and 300 pixels wide and high"));
            }
            let flat = || Fault::new("That area is one flat colour. React to the colour instead");
            let look = Likeness::new(sample).ok_or_else(flat)?;
            self.samples.insert(key, (look, SameColors::new(sample)));
        }
        let (left, top, right, bottom) = self.part(inside)?;
        let image = self.eye.image.clone();
        let part = image.view().part(left, top, right, bottom);
        let mut found: Vec<(usize, usize)> = Vec::new();
        let (mut wide, mut high) = (0, 0);
        if let Some((look, same)) = self.samples.get_mut(&key) {
            (wide, high) = (look.width, look.height);
            for place in look.places(part, sure.max(0.5)).iter().take(50 * MANY) {
                let is_far =
                    |(x, y): &(usize, usize)| 2 * place.x.abs_diff(*x) > wide || 2 * place.y.abs_diff(*y) > high;
                if found.iter().all(is_far) && same.at(part, place.x, place.y) {
                    found.push((place.x, place.y));
                    if found.len() == MANY / 4 {
                        break;
                    }
                }
            }
        }
        let (wide, high) = (wide as f64, high as f64);
        let spots = found.iter().map(|(x, y)| {
            let (x, y) = ((left + x) as f64, (top + y) as f64);
            Value::thing(self.spot((x + wide / 2.0, y + high / 2.0), [x, y, x + wide, y + high], wide * high))
        });
        let spots: Vec<Value> = spots.collect();
        let sides = sides.map(|side| side.round_ties_even() as i64);
        self.has_sought(&format!("anything like {sides:?}"), !spots.is_empty());
        Ok(Value::list(spots))
    }

    /// The colour of one pixel, such as "#1f7ae0".
    pub(super) fn color(&mut self, place: &[Value]) -> Result<Value, Fault> {
        self.use_eyes()?;
        Ok(Value::from(&*name(self.pixel(place)?)))
    }

    /// Whether a pixel has nearly this colour: is_color(x, y, "#1f7ae0").
    pub(super) fn is_color(&mut self, given: &[Value], near: i64) -> Result<Value, Fault> {
        self.use_eyes()?;
        let Some((color, place)) = given.split_last() else { return Err(Fault::new("is_color() needs a place")) };
        let there = self.pixel(place)?;
        Ok(Value::Bool(i64::from(apart(there, rgb(&in_words(color))?)) < near))
    }

    fn pixel(&self, given: &[Value]) -> Result<Rgb, Fault> {
        let ((x, y), image) = (self.there(place(given)?), &self.eye.image);
        let (x, y) = (x.trunc(), y.trunc());
        if !(0.0 <= x && x < image.width as f64 && 0.0 <= y && y < image.height as f64) {
            return Err(Fault::new("that place is outside of what this script can see"));
        }
        Ok(image.view().color(x as usize, y as usize))
    }

    /// What is written there, each phrase with its place. With a text, only where that one stands.
    pub(super) fn words(&mut self, which: &[Value], inside: Option<&Value>) -> Result<Vec<Value>, Fault> {
        self.use_eyes()?;
        let text = which.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ");
        let area = which.iter().find(|one| !matches!(one, Value::None | Value::Str(_)));
        let (left, top, right, bottom) = self.part(area.or(inside))?;
        let mut found = self.written((left, top, right, bottom))?.to_vec();
        let text = text.trim();
        if !text.is_empty() {
            // Where nothing else stands beside it, it is a button or a label of its own.
            let long = |item: &Item| item.text.chars().count() as i64;
            let parts = found.iter().flat_map(|item| item.parts(text).into_iter().map(move |part| (item, part)));
            let mut there: Vec<(i64, Item)> = parts.map(|(item, part)| (long(item) - long(&part), part)).collect();
            there.sort_by_key(|(more, _)| *more);
            found = there.into_iter().map(|(_, part)| part).collect();
            self.has_sought(&format!("“{text}”"), !found.is_empty());
        }
        let spots = found.iter().map(|item| {
            let (x, y) = (left as f64 + item.left, top as f64 + item.top);
            let middle = (x + item.width / 2.0, y + item.height / 2.0);
            let spot = self.spot(middle, [x, y, x + item.width, y + item.height], item.width * item.height);
            Value::thing(Spot { text: item.text.as_str().into(), ..spot })
        });
        Ok(spots.collect())
    }

    /// All words there as one text, row by row.
    pub(super) fn read(&mut self, inside: Option<&Value>) -> Result<String, Fault> {
        self.use_eyes()?;
        let found = self.written(self.part(inside)?)?;
        Ok(found.iter().map(|item| &*item.text).collect::<Vec<_>>().join(" "))
    }

    /// The numbers in a text. An area is read first: everybody who knows words() and read() expects that. Without it, the
    /// score was the left side of its own area, and a model learned the wrong rules from that. And of what was read only the
    /// text counts, because its place consists of numbers as well.
    pub(super) fn numbers(&mut self, what: &Value) -> Result<Value, Fault> {
        let parts = row(what);
        if parts.as_ref().is_some_and(|sides| sides.len() == 4 && sides.iter().all(|side| side.as_f64().is_some())) {
            return numbers_in(&Value::from(&*self.read(Some(what))?));
        }
        let texts: Option<Vec<String>> = parts.unwrap_or_else(|| vec![what.clone()]).iter().map(written_on).collect();
        texts
            .filter(|texts| !texts.is_empty())
            .map_or_else(|| numbers_in(what), |texts| numbers_in(&Value::from(&*texts.join(" "))))
    }

    /// Reading takes a while, so it is done again only when that part has changed.
    fn written(&mut self, area: Part) -> Result<Rc<Vec<Item>>, Fault> {
        let (left, top, right, bottom) = area;
        let (before, above) = (left.saturating_sub(ROOM), top.saturating_sub(ROOM));
        let part = self.eye.image.view().part(before, above, right + ROOM, bottom + ROOM);
        if let Some((.., found)) = self.written.iter().find(|(at, last, _)| *at == area && alike(last.view(), part)) {
            return Ok(found.clone());
        }
        let mut found = self.eye.scene.read(part).map_err(Fault::new)?;
        for item in &mut found {
            item.left += before as f64 - left as f64;
            item.top += above as f64 - top as f64;
        }
        found.retain(|item| {
            let (x, y) = (item.left + item.width / 2.0, item.top + item.height / 2.0);
            0.0 <= x && x < (right - left) as f64 && 0.0 <= y && y < (bottom - top) as f64
        });
        let (part, found) = (Image::of(part), Rc::new(found));
        self.written.retain(|(at, ..)| *at != area);
        if self.written.len() >= READINGS {
            self.written.remove(0);
        }
        self.written.push((area, part, found.clone()));
        Ok(found)
    }

    // --- the quick model ------------------------------------------------------------------------------------

    /// Where the quick model sees something, in words such as "the red car". None if it does not.
    pub(super) fn find(&mut self, what: &str, inside: Option<&Value>) -> Result<Value, Fault> {
        let (left, top, right, bottom) = self.part(inside)?;
        let part = Arc::new(Image::of(self.eye.image.view().part(left, top, right, bottom)));
        let (rule, picture, name) = (format!("Click {what}."), part.clone(), format!("“{what}”"));
        let question: Question = Arc::new(move |judge| judge.find(&rule, &Map::new(picture.view())));
        let choice = self.think(vec!["find".into(), what.into()], &part, question)?;
        let Some((choice, first)) = choice.as_ref().and_then(|choice| Some((choice, choice.clicks.first()?))) else {
            self.has_sought(&name, false);
            return Ok(Value::None);
        };
        if choice.sure < SURE {
            self.has_sought(&name, false).is_unsure = true;
            return Ok(Value::None);
        }
        self.has_sought(&name, true);
        let (x, y, wide, high) = choice.area.unwrap_or_else(|| Map::new(part.view()).field(&first[0]));
        let (x, y) = (left as f64 + x, top as f64 + y);
        let spot = self.spot((x + wide / 2.0, y + high / 2.0), [x, y, x + wide, y + high], wide * high);
        Ok(Value::thing(spot))
    }

    /// Lets the quick model choose an answer, from what it sees there.
    pub(super) fn ask(&mut self, question: &str, options: &Value, inside: Option<&Value>) -> Result<Value, Fault> {
        let (left, top, right, bottom) = self.part(inside)?;
        let part = Arc::new(Image::of(self.eye.image.view().part(left, top, right, bottom)));
        let options: Vec<String> = row(options).unwrap_or_default().iter().map(in_words).collect();
        if options.iter().all(|option| *option == options[0]) {
            return Err(Fault::new("ask() needs at least two different options"));
        }
        let mut about = vec!["ask".into(), question.into()];
        about.extend(options.iter().cloned());
        let (question, picture) = (question.to_string(), part.clone());
        let question: Question = Arc::new(move |judge| judge.answer(&question, &options, &Map::photo(picture.view())));
        let choice = self.think(about, &part, question)?;
        let answer = choice.as_ref().and_then(|choice| choice.clicks.first()?.first());
        Ok(answer.map_or(Value::None, |answer| Value::from(&**answer)))
    }

    /// Asks the quick model. The same question about the same picture gets the answer from before.
    fn think(&mut self, about: Vec<String>, picture: &Image, question: Question) -> Result<Option<Choice>, Fault> {
        self.use_eyes()?;
        let Some(asks) = &self.asks else {
            return Err(Fault::called("", "find() and ask() need the quick model, and LightTravel has none yet"));
        };
        let mut hash = DefaultHasher::new();
        (picture.width, picture.height).hash(&mut hash);
        picture.view().rows().for_each(|row| row.hash(&mut hash));
        let (about, start) = ((about, hash.finish()), self.eye.now());
        while !self.answers.contains_key(&about) && !self.reins.tick(&self.eye)? {
            // Again, when the model wanted a pause.
            let (reins, mut fault) = (self.reins, None);
            let choice = asks.ask(&mut self.eye, &mut self.run, &question, |eye, _| {
                reins.tick(eye).unwrap_or_else(|no| {
                    fault = Some(no);
                    true
                })
            });
            if let Some(no) = fault {
                return Err(no);
            }
            if !self.run.trouble.is_empty() {
                return Err(Fault::called("", &*self.run.trouble));
            }
            if let Some(choice) = choice {
                self.answers.insert(about.clone(), choice);
            }
        }
        self.seen += self.eye.now() - start; // it was not the script that took so long
        Ok(self.answers.get(&about).cloned())
    }
}
