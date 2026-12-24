// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Finds a colour in a window, many times a second.
//!
//! A finder gets the newest picture and the things that were clicked before. It says what to click next, and what of
//! the old is still there. So everything gets one click, even when it moves, when several things are in sight, when the
//! next one appears before the last one has gone, and when a program draws one thing in two halves.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::mask::{ColorMask, Mask};
use crate::picture::{Picture, Rgb};

const LEAST: usize = 6; // cells of a colour that make a thing. Fewer are the edge of something else
const DRAWN_S: f64 = 0.15; // how long a thing may take until all of it is there
const MANY: usize = 60; // patches to look at in one picture, so that a page full of specks stays quick
const GAP: usize = 10; // pixels between two parts of one thing, such as a pause sign
const GAP_IN_WORDS: usize = 32; // or a line of text

/// Something to click, or that was clicked. All in pixels.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Thing {
    pub left: usize,
    pub top: usize,
    pub width: usize,
    pub height: usize,
    /// Where to click it.
    pub spot: (usize, usize),
    /// When it was clicked, in seconds. Whoever clicks it says so.
    pub clicked: f64,
    id: u64,
    belongs_to: Option<u64>, // what this turned out to be the rest of
    cells: Mask,             // where it had its colour in the last picture
    has_gone: bool,          // from the moment when most of it has
}

/// A part of a mask: the first row and the one after the last, and the same for columns.
#[derive(Clone, Copy, PartialEq)]
struct Cells {
    top: usize,
    bottom: usize,
    left: usize,
    right: usize,
}

impl Cells {
    fn with(self, other: Cells) -> Cells {
        Cells {
            top: self.top.min(other.top),
            bottom: self.bottom.max(other.bottom),
            left: self.left.min(other.left),
            right: self.right.max(other.right),
        }
    }

    fn touches(self, other: Cells) -> bool {
        self.top <= other.bottom && self.bottom >= other.top && self.left <= other.right && self.right >= other.left
    }
}

impl Thing {
    pub(crate) fn new(left: usize, top: usize, width: usize, height: usize) -> Self {
        static COUNT: AtomicU64 = AtomicU64::new(1);
        Thing { left, top, width, height, id: COUNT.fetch_add(1, Ordering::Relaxed), ..Thing::default() }
    }

    fn of(cells: Cells, step: usize) -> Self {
        Thing::new(
            cells.left * step,
            cells.top * step,
            (cells.right - cells.left) * step,
            (cells.bottom - cells.top) * step,
        )
    }

    fn move_to(&mut self, to: Cells, step: usize) {
        (self.left, self.top) = (to.left * step, to.top * step);
        (self.width, self.height) = ((to.right - to.left) * step, (to.bottom - to.top) * step);
        self.cells = Mask::default();
        self.has_gone = false;
    }

    /// Whether what shows in its place now is something else, or this has jumped.
    ///
    /// What only covers it or undraws it adds no colour, and a button that turns into an outline or into plain words is
    /// not solid any more.
    fn is_replaced_by(&mut self, there: Mask) -> bool {
        let last = std::mem::replace(&mut self.cells, there);
        let there = &self.cells;
        if last.cells.is_empty() || (last.width, last.height) != (there.width, there.height) {
            return false;
        }
        let count = |cells: &[u8]| cells.iter().map(|cell| usize::from(*cell)).sum::<usize>();
        let kept: usize = there.cells.iter().zip(&last.cells).map(|(a, b)| usize::from(a & b)).sum();
        if kept as f64 > 0.6 * count(&last.cells) as f64 {
            return false;
        }
        self.has_gone = true;
        let Some(cells) = full_part(there, 0, 0) else { return false };
        let (now, area) = (count(&there.cells), (cells.bottom - cells.top) * (cells.right - cells.left));
        now - kept >= LEAST && now as f64 / area as f64 > 0.5
    }

    /// Whether this one is the same as before, a little further on.
    fn has_moved_to(&self, new: &Thing) -> bool {
        let alike = |new: usize, old: usize| new as f64 / old as f64 > 0.6 && new as f64 / (old as f64) < 1.5;
        if !alike(new.width, self.width) || !alike(new.height, self.height) {
            return false;
        }
        let shared = |a: usize, long: usize, b: usize, other: usize| (a + long).min(b + other) as i64 - a.max(b) as i64;
        let across = shared(self.left, self.width, new.left, new.width);
        let down = shared(self.top, self.height, new.top, new.height);
        across.min(down) > 0 && (across * down) as f64 > 0.4 * new.width as f64 * new.height as f64
    }
}

/// The smallest part that holds everything that is true, with the place where the mask begins.
fn full_part(mask: &Mask, top: usize, left: usize) -> Option<Cells> {
    let full = |row: &[u8]| row.contains(&1);
    let first = mask.rows().position(full)?;
    let last =
        mask.height - 1 - (0..mask.height).rev().position(|y| full(&mask.cells[y * mask.width..][..mask.width]))?;
    let from = mask.rows().filter_map(|row| row.iter().position(|cell| *cell == 1)).min()?;
    let to = mask.rows().filter_map(|row| row.iter().rposition(|cell| *cell == 1)).max()?;
    Some(Cells { top: top + first, bottom: top + last + 1, left: left + from, right: left + to + 1 })
}

/// The first patch of a colour that has not been clicked yet.
pub struct ColorFinder {
    color: ColorMask,
    near: Mask,
}

impl ColorFinder {
    pub fn new(color: Rgb, tolerance: u8) -> Self {
        ColorFinder { color: ColorMask::new(color, tolerance), near: Mask::default() }
    }

    /// done: what was clicked before. Afterwards it holds what of that is still there. now: the time, in seconds.
    pub fn find(&mut self, picture: Picture, done: &mut Vec<Thing>, now: f64) -> Option<Thing> {
        let step = if picture.width * picture.height < 1_000_000 { 2 } else { 3 };
        self.color.look(picture, step, &mut self.near);
        let near = &mut self.near;
        let (mut still, mut rests): (Vec<Thing>, Vec<Cells>) = (Vec::with_capacity(done.len()), Vec::new());
        let mut gone: Vec<Thing> = Vec::new(); // or perhaps only further on
        let mut found: Option<Thing> = None;
        for mut thing in done.drain(..) {
            if thing.belongs_to.is_some_and(|other| !still.iter().any(|thing| thing.id == other)) {
                continue; // that has gone, and this has not, so it is a thing of its own
            }
            let (top, left) = ((thing.top / step).min(near.height), (thing.left / step).min(near.width));
            let bottom = (top + thing.height.div_ceil(step)).min(near.height);
            let right = (left + thing.width.div_ceil(step)).min(near.width);
            let part = Cells { top, bottom, left, right };
            let there = near.part(part);
            let Some(rest) = full_part(&there, top, left) else { continue };
            if thing.is_replaced_by(there) {
                gone.push(thing);
            } else {
                rests.push(rest);
                still.push(thing);
                near.clear(part);
            }
        }
        let mut from = 0;
        for _ in 0..MANY {
            let Some(patch) = first_patch(near, &mut from, step) else { break };
            let cells = near.part(patch);
            near.clear(patch);
            if cells.cells.iter().map(|cell| usize::from(*cell)).sum::<usize>() < LEAST {
                continue;
            }
            let mut new = Thing::of(patch, step);
            if let Some(n) = gone.iter().position(|thing| thing.has_moved_to(&new)) {
                let mut old = gone.remove(n);
                old.move_to(patch, step);
                still.push(old);
                rests.push(patch);
                continue;
            }
            let mut is_known = false;
            for n in 0..still.len() {
                let whole = patch.with(rests[n]);
                if still[n].has_moved_to(&Thing::of(whole, step)) {
                    still[n].move_to(whole, step);
                    rests[n] = whole;
                    is_known = true;
                    break;
                }
                let old = &still[n];
                if patch.touches(rests[n]) && !old.has_gone && now - old.clicked < DRAWN_S {
                    (new.belongs_to, new.clicked) = (old.belongs_to.or(Some(old.id)), old.clicked);
                    new.cells = cells.clone();
                    still.push(new.clone());
                    rests.push(patch);
                    is_known = true;
                    break;
                }
            }
            if is_known {
                continue;
            }
            if found.is_none() {
                new.spot = middle(&cells, patch, step);
                new.cells = cells;
                found = Some(new);
            }
            if gone.is_empty() {
                break;
            }
        }
        *done = still;
        found
    }
}

/// On the thing itself, even when it is a ring or has words in its middle.
fn middle(cells: &Mask, patch: Cells, step: usize) -> (usize, usize) {
    // Twice the distance, so that it stays a whole number.
    let far = |at: usize, long: usize| (2 * at as i64 - (long as i64 - 1)).pow(2);
    let there =
        (0..cells.cells.len()).filter(|at| cells.cells[*at] == 1).map(|at| (at / cells.width, at % cells.width));
    let (y, x) = there.min_by_key(|(y, x)| far(*y, cells.height) + far(*x, cells.width)).unwrap_or_default();
    ((patch.left + x) * step, (patch.top + y) * step)
}

impl Mask {
    fn part(&self, part: Cells) -> Mask {
        let (width, height) = (part.right - part.left, part.bottom - part.top);
        let mut cells = Vec::with_capacity(width * height);
        (part.top..part.bottom).for_each(|y| cells.extend_from_slice(&self.row(y)[part.left..part.right]));
        Mask { cells, width, height }
    }

    fn clear(&mut self, part: Cells) {
        (part.top..part.bottom)
            .for_each(|y| self.cells[y * self.width + part.left..y * self.width + part.right].fill(0));
    }

    fn row(&self, y: usize) -> &[u8] {
        &self.cells[y * self.width..(y + 1) * self.width]
    }
}

/// The first patch in a picture of true and false. from is where to begin, and afterwards where it was found.
///
/// Small gaps belong to it. They can be wider when the patch is mostly empty, as words are, so a link stays one thing
/// while two balloons next to each other are two.
fn first_patch(cells: &Mask, from: &mut usize, step: usize) -> Option<Cells> {
    let many = cells.cells[*from..]
        .chunks_exact(32)
        .take_while(|many| many.iter().fold(0, |all, cell| all | cell) == 0)
        .count();
    *from += 32 * many;
    *from += cells.cells[*from..].iter().position(|cell| *cell == 1)?;
    let (top, left) = (*from / cells.width, *from % cells.width);
    let mut patch = Cells { top, bottom: top + 1, left, right: left + 1 };
    let mut columns = cells.row(top).to_vec(); // whether a column has anything in the rows of the patch
    loop {
        let area = (patch.bottom - patch.top) * (patch.right - patch.left);
        let full: usize = (patch.top..patch.bottom)
            .map(|y| cells.row(y)[patch.left..patch.right].iter().map(|cell| usize::from(*cell)).sum::<usize>())
            .sum();
        let gap = if 2 * full > area { GAP } else { GAP_IN_WORDS } / step;
        let (left, right) =
            reach(cells.width, |x| columns[x] == 1, patch.left, (3 * (patch.bottom - patch.top) / 2).min(gap));
        let across = |y: usize| cells.row(y)[left..right].contains(&1);
        let (top, bottom) = reach(cells.height, across, patch.top, (3 * (right - left) / 2).min(GAP / step));
        let larger = patch.with(Cells { top, bottom, left, right });
        if larger == patch {
            return Some(larger);
        }
        for y in (larger.top..patch.top).chain(patch.bottom..larger.bottom) {
            columns.iter_mut().zip(cells.row(y)).for_each(|(any, cell)| *any |= cell);
        }
        patch = larger; // it only grows, so this comes to an end
    }
}

/// How far a row of true and false goes on around a true place, across small gaps.
fn reach(long: usize, is_true: impl Fn(usize) -> bool, start: usize, gap: usize) -> (usize, usize) {
    let (mut first, mut last) = (start, start);
    while let Some(at) = (first.saturating_sub(gap + 1)..first).rev().find(|at| is_true(*at)) {
        first = at;
    }
    while let Some(at) = (last + 1..(last + gap + 2).min(long)).find(|at| is_true(*at)) {
        last = at;
    }
    (first, last + 1)
}
