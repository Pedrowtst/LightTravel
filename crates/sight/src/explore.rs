// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What moves when: how to get to know something that nobody has explained.
//!
//! Whoever sees a game for the first time presses each key once and watches what happens. An AI that sees a picture now
//! and then cannot do that well. So this compares pictures for it. What counts is what a thing does otherwise than just
//! before the key, because much of a game moves by itself.
//!
//! The pictures that are compared for this have every second pixel only.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use crate::colors::made_of;
use crate::mask::{Mask, Patch, patches};
use crate::picture::{Image, Picture, Rgb, apart, name};

const SHADE: u8 = 14; // colours that are closer than this have the same name
const STILL: usize = 2; // pixels of the half-size picture that a thing may seem to move while it stands
const LEAST: f64 = 60.0; // of the AI's pixels. What is smaller than a thing can move, but it can also be a letter
const THING: f64 = 500.0;
const MANY: usize = 60; // things of one colour
const THIN: f64 = 5.0; // what is not as wide and high as this is an edge or a frame
const SHORT: i64 = 12; // what moves less than this may only have made room for a longer number
const JUMP: f64 = 3.0; // times as far as the others: then one of them has gone and another one has come
const STEPS: usize = 40; // actions, up to which each one is told
const ROOM: usize = 200_000_000; // and bytes for their pictures
const TOGETHER: usize = 3; // different actions without a rest in between
const ABOVE: usize = 20; // pixels around what has changed, so that a number is read with its name
const BESIDE: usize = 240;
const READ_S: f64 = 1.5; // for all that has been written meanwhile

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moved {
    pub color: Rgb,
    /// In the AI's pixels, as is how far it went.
    pub size: (i64, i64),
    pub by: (i64, i64),
    pub was: Patch,
    pub now: Patch,
}

impl Moved {
    pub fn far(&self) -> i64 {
        self.by.0.abs().max(self.by.1.abs())
    }
}

/// What is different between two pictures.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Change {
    pub moved: Vec<Moved>,
    pub gone: Vec<(Rgb, Patch)>,
    pub new: Vec<(Rgb, Patch)>,
}

/// Tells pictures of one window apart by the things in them, not by their pixels.
pub struct Watcher {
    size: f64,
    names: Vec<Rgb>,
    restless: HashSet<Rgb>, // colours of what comes, goes or moves by itself
}

impl Watcher {
    /// scale: how many pixels of the window are one in the AI's picture.
    pub fn new(scale: f64) -> Self {
        Watcher { size: 2.0 / scale, names: Vec::new(), restless: HashSet::new() }
    }

    /// What moves although nobody does anything.
    pub fn rest(&mut self, before: Picture, after: Picture) -> Vec<Moved> {
        let Change { mut moved, gone, new } = self.between(before, after);
        self.restless
            .extend(moved.iter().map(|thing| thing.color).chain(gone.iter().chain(&new).map(|(color, _)| *color)));
        let mut slowest: HashMap<Rgb, i64> = HashMap::new();
        for thing in &moved {
            slowest.entry(thing.color).and_modify(|far| *far = thing.far().min(*far)).or_insert(thing.far());
        }
        moved.retain(|thing| thing.far() as f64 <= JUMP * slowest[&thing.color] as f64 + 6.0);
        moved
    }

    /// What moves otherwise than just before, what is gone, and what is new.
    ///
    /// The pictures are from before a quiet moment, from its end, and from the end of the action. Both took so long.
    pub fn effect(&mut self, pictures: [Picture; 3], quiet: f64, during: f64) -> Change {
        let mut usual: HashMap<Rgb, Vec<(f64, f64)>> = HashMap::new();
        for thing in self.rest(pictures[0], pictures[1]) {
            let way = (thing.by.0 as f64 * during / quiet, thing.by.1 as f64 * during / quiet);
            usual.entry(thing.color).or_default().push(way);
        }
        let Change { mut moved, mut gone, mut new } = self.between(pictures[1], pictures[2]);
        // As fast and in the same direction as before. Or so far that it must be another one.
        let goes_on = |thing: &Moved| {
            let Some(ways) = usual.get(&thing.color) else { return false };
            let most = ways.iter().flat_map(|(x, y)| [x.abs(), y.abs()]).fold(0.0, f64::max);
            thing.far() as f64 > JUMP * most + 6.0
                || ways.iter().any(|(x, y)| {
                    let apart = (thing.by.0 as f64 - x).abs().max((thing.by.1 as f64 - y).abs());
                    apart <= 4.0 + 0.35 * x.abs().max(y.abs())
                })
        };
        moved.retain(|thing| !goes_on(thing));
        [&mut gone, &mut new].into_iter().for_each(|there| there.retain(|(color, _)| !self.restless.contains(color)));
        self.large(Change { moved, gone, new })
    }

    /// What has moved, what is gone, and what is new.
    pub fn apart(&mut self, before: Picture, after: Picture) -> Change {
        let change = self.between(before, after);
        self.large(change)
    }

    /// Without letters, and without the eyes of a figure, which go where it goes.
    fn large(&self, mut change: Change) -> Change {
        let is_large = |thing: &Moved| (thing.size.0 * thing.size.1) as f64 >= THING;
        if change.moved.iter().any(is_large) {
            change.moved.retain(is_large);
        }
        for there in [&mut change.gone, &mut change.new] {
            // And no frame around something.
            there.retain(|(_, p)| {
                p.size as f64 * self.size.powi(2) >= THING && 4 * p.size > (p.right - p.left) * (p.bottom - p.top)
            });
        }
        change
    }

    /// What moves by itself, too, or only a little, may have done this by chance.
    pub fn doubtful(&self, moved: &[Moved]) -> bool {
        moved.iter().any(|thing| self.restless.contains(&thing.color) || thing.far() < SHORT)
    }

    fn between(&mut self, before: Picture, after: Picture) -> Change {
        let (was, now) = (self.things(before), self.things(after));
        let mut change = Change::default();
        let mut colors: Vec<Rgb> = was.iter().map(|(color, _)| *color).collect();
        colors.extend(now.iter().map(|(color, _)| *color).filter(|color| !was.iter().any(|(known, _)| known == color)));
        for color in colors {
            let of = |there: &[(Rgb, Vec<Patch>)]| {
                there.iter().find(|(known, _)| *known == color).map_or(Vec::new(), |(_, all)| all.clone())
            };
            let (mut old, mut there) = (of(&was), of(&now));
            for near in [0, STILL] {
                (old, there) = (without(&old, &there, near), without(&there, &old, near));
            }
            let mut pairs = Vec::new();
            for (i, p) in old.iter().enumerate() {
                let same = there.iter().enumerate().filter(|(_, q)| same_size(p, q));
                pairs.extend(same.map(|(j, q)| (p.left.abs_diff(q.left) + p.top.abs_diff(q.top), i, j)));
            }
            pairs.sort_unstable();
            let (mut taken, mut found) = (vec![false; old.len()], vec![false; there.len()]);
            for (_, i, j) in pairs {
                if taken[i] || found[j] {
                    continue;
                }
                (taken[i], found[j]) = (true, true);
                let (p, q) = (old[i], there[j]);
                let far = |from: usize, to: usize| whole((to as f64 - from as f64) * self.size);
                change.moved.push(Moved {
                    color,
                    size: self.size(&p),
                    by: (far(p.left, q.left), far(p.top, q.top)),
                    was: p,
                    now: q,
                });
            }
            change.gone.extend(old.iter().zip(&taken).filter(|(_, taken)| !**taken).map(|(p, _)| (color, *p)));
            change.new.extend(there.iter().zip(&found).filter(|(_, found)| !**found).map(|(q, _)| (color, *q)));
        }
        change
    }

    /// Of a thing, in the AI's pixels.
    pub fn size(&self, p: &Patch) -> (i64, i64) {
        (whole((p.right - p.left) as f64 * self.size), whole((p.bottom - p.top) as f64 * self.size))
    }

    /// By colour, without what is a letter, and without what the things stand on.
    fn things(&mut self, picture: Picture) -> Vec<(Rgb, Vec<Patch>)> {
        let mut found: Vec<(Rgb, Vec<Patch>)> = Vec::new();
        for (color, mut there) in made_of(picture, 16, (LEAST / self.size.powi(2)).round_ties_even().max(1.0)) {
            let known = self.names.iter().find(|known| apart(**known, color) < SHADE).copied();
            let color = known.unwrap_or_else(|| {
                self.names.push(color);
                color
            });
            there.retain(|p| {
                let (wide, high) = (p.right - p.left, p.bottom - p.top);
                2 * wide < picture.width
                    && 8 * p.size < picture.width * picture.height
                    && wide.min(high) as f64 * self.size >= THIN
            });
            there.truncate(MANY);
            match found.iter_mut().find(|(known, _)| *known == color) {
                Some((_, all)) => all.append(&mut there),
                None => found.push((color, there)),
            }
        }
        found
    }
}

fn whole(number: f64) -> i64 {
    number.round_ties_even() as i64
}

/// Those that have no other one in the same place.
fn without(some: &[Patch], others: &[Patch], near: usize) -> Vec<Patch> {
    let sides = |p: &Patch| [p.left, p.top, p.right, p.bottom];
    let there: HashSet<[usize; 4]> = others.iter().map(sides).collect();
    let is_there = |p: &Patch| match near {
        0 => there.contains(&sides(p)), // most things on a screen stand still, and there can be many
        _ => others.iter().any(|q| sides(p).iter().zip(sides(q)).all(|(a, b)| a.abs_diff(b) <= near)),
    };
    some.iter().filter(|p| !is_there(p)).copied().collect()
}

fn same_size(p: &Patch, q: &Patch) -> bool {
    let alike = |a: usize, b: usize| a.abs_diff(b) as f64 <= 1.0 + 0.06 * a.max(b) as f64;
    alike(p.right - p.left, q.right - q.left) && alike(p.bottom - p.top, q.bottom - q.top)
}

/// What has moved the same way two times.
pub fn in_both(once: &[Moved], again: &[Moved]) -> Vec<Moved> {
    let alike = |a: &Moved, b: &Moved| {
        let near = |p: i64, q: i64| (p - q).abs() as f64 <= 6.0 + 0.35 * a.far() as f64;
        a.color == b.color && near(a.by.0, b.by.0) && near(a.by.1, b.by.1)
    };
    once.iter().filter(|thing| again.iter().any(|other| alike(thing, other))).copied().collect()
}

/// Turns a place in the picture into one that the AI knows.
pub type There<'a> = &'a dyn Fn(f64, f64) -> (f64, f64);

/// Such as "#16202e 118x23 went left by 96 to 302,842". With seconds, how far it goes in one second.
pub fn what_moved(moved: &[Moved], seconds: f64, place: Option<There>, most: usize) -> String {
    let mut groups: Vec<Vec<&Moved>> = Vec::new();
    for thing in moved {
        let same =
            |group: &&mut Vec<&Moved>| (thing.by.0 - group[0].by.0).abs().max((thing.by.1 - group[0].by.1).abs()) <= 4;
        match groups.iter_mut().find(same) {
            Some(group) => group.push(thing),
            None => groups.push(vec![thing]),
        }
    }
    groups.sort_by_key(|group| std::cmp::Reverse(group.len()));
    let mut texts = Vec::new();
    for group in groups.iter().take(most) {
        let mut names: Vec<String> = Vec::new();
        for thing in group {
            let name = format!("{} {}x{}", name(thing.color), thing.size.0, thing.size.1);
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names.truncate(3);
        let more =
            if group.len() > names.len() { format!(" and {} more", group.len() - names.len()) } else { String::new() };
        let per = if seconds == 0.0 { 1.0 } else { seconds };
        let (x, y) = (group[0].by.0 as f64 / per, group[0].by.1 as f64 / per);
        let mut ways = Vec::new();
        for (side, way) in [(x, if x > 0.0 { "right" } else { "left" }), (y, if y > 0.0 { "down" } else { "up" })] {
            if side != 0.0 && side.abs() >= x.abs().max(y.abs()) / 8.0 {
                ways.push(format!("{way} {}{:.0}", if seconds == 0.0 { "by " } else { "" }, side.abs()));
            }
        }
        let verb = if seconds == 0.0 {
            "went"
        } else if group.len() == 1 {
            "goes"
        } else {
            "go"
        };
        let end = match place {
            _ if seconds != 0.0 => " a second".into(),
            Some(place) if group.len() == 1 => {
                let (x, y) = place(group[0].now.x, group[0].now.y);
                format!(" to {x:.0},{y:.0}")
            }
            _ => String::new(),
        };
        texts.push(format!("{}{more} {verb} {}{end}", names.join(", "), ways.join(" and ")));
    }
    texts.join("; ")
}

/// All of it in one line.
pub fn what_changed(watch: &Watcher, change: &Change, place: There) -> String {
    let shown = |(color, p): &(Rgb, Patch)| {
        let (wide, high) = watch.size(p);
        format!("{} {wide}x{high}", name(*color))
    };
    let mut told = Vec::new();
    if !change.moved.is_empty() {
        told.push(what_moved(&change.moved, 0.0, Some(place), 3));
    }
    told.extend(change.gone.iter().take(2).map(|thing| format!("{} is gone", shown(thing))));
    told.extend(change.new.iter().take(2).map(|thing| {
        let (x, y) = place(thing.1.x, thing.1.y);
        format!("{} is new at {x:.0},{y:.0}", shown(thing))
    }));
    told.join("; ")
}

// --- several actions, one after the other ----------------------------------------------------------------------------

/// Something that was read in a picture, with its place there.
#[derive(Clone, Debug)]
pub struct Item {
    pub text: String,
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

struct Step {
    before: Arc<Image>,
    image: Option<Arc<Image>>, // the same with all pixels, until it is known what has changed
    after: Option<Arc<Image>>,
    names: Vec<(String, usize)>,     // each with how often it was done in a row
    changed: Option<(Image, Image)>, // that part, before and after, with all pixels
    corner: (usize, usize),          // where it begins in the area
}

/// What each of a few actions did.
///
/// An AI that sends a row of keys sees only how it ends, and believes that all the others did what it had in mind. So
/// this compares how it looked before each of them, and how it looked when all had come to rest again.
pub struct Steps {
    area: (usize, usize, usize, usize), // left, top, right and bottom of what counts
    all: Vec<Step>,
    count: usize,
    bytes: usize,
    last: Option<(Arc<Image>, Arc<Image>)>, // a picture, and what is kept of it
}

impl Steps {
    pub fn new(area: (usize, usize, usize, usize)) -> Self {
        Steps { area, all: Vec::new(), count: 0, bytes: 0, last: None }
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    /// Whether nobody has seen yet what the last one did.
    pub fn is_waiting(&self) -> bool {
        self.all.last().is_some_and(|step| step.after.is_none())
    }

    pub fn add(&mut self, name: &str, before: &Arc<Image>) {
        self.count += 1;
        if self.count > STEPS || self.bytes > ROOM {
            return self.give_up(); // that is a reflex, and nobody wants to read all of it
        }
        if !self.is_waiting() {
            let small = self.keep(before);
            self.all.push(Step {
                before: small,
                image: Some(before.clone()),
                after: None,
                names: Vec::new(),
                changed: None,
                corner: (0, 0),
            });
        }
        if let Some(Step { names, .. }) = self.all.last_mut() {
            match names.last_mut() {
                Some((last, times)) if last == name => *times += 1,
                _ => names.push((name.into(), 1)),
            }
        }
    }

    pub fn rest(&mut self, after: &Arc<Image>) {
        let Some(image) = self.all.last_mut().filter(|step| step.after.is_none()).and_then(|step| step.image.take())
        else {
            return;
        };
        if (image.width, image.height) != (after.width, after.height) {
            return self.give_up(); // another window, or one that has another size now
        }
        let small = self.keep(after);
        let (left, top, right, bottom) = self.area;
        let [old, new] = [&image, after].map(|image| image.view().part(left, top, right, bottom));
        let changed = where_not_alike(old, new);
        let Some(step) = self.all.last_mut() else { return };
        step.after = Some(small);
        if let Some((left, top, right, bottom)) = changed {
            let (left, top) = (left.saturating_sub(BESIDE), top.saturating_sub(ABOVE));
            let part = |picture: Picture| Image::of(picture.part(left, top, right - 1 + BESIDE, bottom - 1 + ABOVE));
            let (old, new) = (part(old), part(new));
            self.bytes += 2 * old.width * old.height * 4;
            (step.changed, step.corner) = (Some((old, new)), (left, top));
        }
    }

    fn give_up(&mut self) {
        (self.all, self.count, self.last) = (Vec::new(), STEPS, None);
    }

    fn keep(&mut self, image: &Arc<Image>) -> Arc<Image> {
        if let Some((_, small)) = self.last.as_ref().filter(|(last, _)| Arc::ptr_eq(last, image)) {
            return small.clone();
        }
        let (left, top, right, bottom) = self.area;
        let small = Arc::new(Image::half_of(image.view().part(left, top, right, bottom)));
        self.bytes += small.width * small.height * 4;
        self.last = Some((image.clone(), small.clone()));
        small
    }

    /// A line for each of them. words says what has moved, what is gone, and what is new. read reads a picture.
    pub fn tell(
        &self,
        watch: &mut Watcher,
        mut words: impl FnMut(&Watcher, &Change) -> String,
        mut read: impl FnMut(Picture) -> Vec<Item>,
    ) -> Vec<String> {
        if self.all.iter().any(|step| step.names.len() > TOGETHER) {
            return Vec::new();
        }
        let (mut done, start) = (Vec::new(), Instant::now());
        for step in &self.all {
            let Some(after) = &step.after else { continue };
            let names = step
                .names
                .iter()
                .map(|(name, times)| if *times == 1 { name.clone() } else { format!("{name} {times} times") });
            let names = names.collect::<Vec<_>>().join(", ");
            let change =
                if step.changed.is_some() { watch.apart(step.before.view(), after.view()) } else { Change::default() };
            let late = start.elapsed().as_secs_f64() > READ_S;
            let news = if late { String::new() } else { news(step, &change, &mut read) };
            done.push((step, names, change, news));
        }

        // What nearly every one of them did, whichever it was, is nothing that it did.
        #[derive(Clone, Copy, Hash, PartialEq, Eq)]
        enum What {
            Moved(Rgb, i64, i64),
            Gone(Rgb),
            New(Rgb),
        }
        let turn = |side: i64| i64::from(side > 2) - i64::from(side < -2);
        let way = |thing: &Moved| What::Moved(thing.color, turn(thing.by.0), turn(thing.by.1));
        let mut often: HashMap<What, (usize, HashSet<&str>)> = HashMap::new();
        for (_, names, change, _) in &done {
            let gone = change.gone.iter().map(|(color, _)| What::Gone(*color));
            let new = change.new.iter().map(|(color, _)| What::New(*color));
            for what in change.moved.iter().map(way).chain(gone).chain(new).collect::<HashSet<What>>() {
                let (times, by) = often.entry(what).or_default();
                *times += 1;
                by.insert(names);
            }
        }
        let usual =
            |what: What| often.get(&what).is_some_and(|(times, by)| by.len() > 1 && 4 * times >= 3 * done.len());
        let mut lines: Vec<(&str, String, usize)> = Vec::new();
        for (step, names, change, news) in &done {
            let mut change = change.clone();
            change.moved.retain(|thing| !usual(way(thing)));
            change.gone.retain(|(color, _)| !usual(What::Gone(*color)));
            change.new.retain(|(color, _)| !usual(What::New(*color)));
            let mut text = words(watch, &change);
            if text.is_empty() {
                text = if step.changed.is_some() { "nothing moved" } else { "no change" }.into();
            }
            text += news;
            match lines.last_mut() {
                Some((last, before, times)) if last == names && *before == text => *times += 1,
                _ => lines.push((names, text, 1)),
            }
        }
        let line = |(names, text, times): &(&str, String, usize)| {
            format!("{names}: {text}{}.", if *times > 1 { format!(", {times} times") } else { String::new() })
        };
        lines.iter().map(line).collect()
    }
}

/// The smallest part that holds every pixel in which they differ: left, top, right and bottom.
fn where_not_alike(old: Picture, new: Picture) -> Option<(usize, usize, usize, usize)> {
    let mut found: Option<(usize, usize, usize, usize)> = None;
    for (y, (a, b)) in old.rows().zip(new.rows()).enumerate().filter(|(_, (a, b))| a != b) {
        let both = || a.iter().zip(b);
        let (Some(first), Some(last)) = (both().position(|(a, b)| a != b), both().rposition(|(a, b)| a != b)) else {
            continue;
        };
        let (left, top, right, _) = found.unwrap_or((first, y, last + 1, y));
        found = Some((left.min(first), top, right.max(last + 1), y + 1));
    }
    found
}

/// What is written there that was not there before, such as a new number of points.
///
/// What the things did that have moved is known already, so it does not count here.
fn news(step: &Step, change: &Change, read: &mut impl FnMut(Picture) -> Vec<Item>) -> String {
    let Some((before, after)) = &step.changed else { return String::new() };
    let mut cells = Vec::with_capacity(before.width * before.height);
    for (a, b) in before.view().rows().zip(after.view().rows()) {
        cells.extend(a.iter().zip(b).map(|(a, b)| u8::from(a != b)));
    }
    let mut differs = Mask { cells, width: before.width, height: before.height };
    let things = change
        .moved
        .iter()
        .flat_map(|thing| [thing.was, thing.now])
        .chain(change.gone.iter().chain(&change.new).map(|(_, p)| *p));
    for p in things {
        let start = |place: usize, corner: usize| (2 * place as i64 - corner as i64 - 3).max(0) as usize;
        // A thing that lies above or left of that part is nowhere in it.
        let end = |place: usize, corner: usize, most: usize| {
            (2 * place as i64 - corner as i64 + 3).clamp(0, most as i64) as usize
        };
        let (left, right) = (start(p.left, step.corner.0), end(p.right, step.corner.0, differs.width));
        for y in start(p.top, step.corner.1)..end(p.bottom, step.corner.1, differs.height) {
            differs.cells[y * differs.width..][left.min(right)..right].fill(0);
        }
    }
    if !differs.cells.contains(&1) {
        return String::new();
    }
    let known: HashSet<String> = read(before.view()).into_iter().map(|item| item.text).collect();
    let items = read(after.view());
    let (mut new, mut same): (Vec<String>, Vec<String>) = Default::default();
    for p in patches(&differs, 4.0).iter().take(MANY) {
        let (left, top, right, bottom) = (p.left as f64, p.top as f64, p.right as f64, p.bottom as f64);
        let beside = items.iter().filter(|item| top < item.top + item.height && bottom > item.top);
        // A name stands before what it names, so it can be twice as far away as one behind it.
        let gap = |item: &Item| (2.0 * (item.left - right)).max(left - item.left - item.width).max(0.0);
        let Some(item) = beside.min_by(|a, b| gap(a).total_cmp(&gap(b))).filter(|item| gap(item) <= 6.0 * item.height)
        else {
            continue;
        };
        let there = if known.contains(&item.text) { &mut same } else { &mut new };
        let text = format!("“{}”", item.text.chars().take(60).collect::<String>());
        if !there.contains(&text) {
            there.push(text);
        }
    }
    let more = if new.len() > 3 { format!(" and {} more", new.len() - 3) } else { String::new() };
    let first = |all: &[String]| all.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
    let mut told = if new.is_empty() { String::new() } else { format!("; it now says {}{more}", first(&new)) };
    if !same.is_empty() && more.is_empty() {
        // Such as three hearts beside it, which no reader knows, and one of them is empty now.
        told += &format!("; {} look{} different", first(&same), if same.len() == 1 { "s" } else { "" });
    }
    told
}
