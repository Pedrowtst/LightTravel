// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Where a picture has a colour, and the connected patches there.
//!
//! Each row is a few runs of cells that belong together. Runs that touch in the next row belong together, too, also
//! across a corner. That is far less to go through than all pixels.

use crate::picture::{Picture, Pixel, Rgb, number};

/// A picture of true and false, as 1 and 0.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Mask {
    pub cells: Vec<u8>,
    pub width: usize,
    pub height: usize,
}

impl Mask {
    pub(crate) fn empty(&mut self, width: usize, height: usize) {
        self.cells.clear();
        self.cells.resize(width * height, 0);
        (self.width, self.height) = (width, height);
    }

    pub fn rows(&self) -> impl Iterator<Item = &[u8]> {
        self.cells.chunks_exact(self.width.max(1))
    }
}

/// Finds the pixels that are near enough to a colour.
#[derive(Clone, Copy, Debug)]
pub struct ColorMask {
    least: [u8; 3],
    room: [u8; 3], // from the least up to the most
}

impl ColorMask {
    pub fn new((r, g, b): Rgb, tolerance: u8) -> Self {
        let near = tolerance.saturating_sub(1);
        let want = [b, g, r];
        let least = want.map(|channel| channel.saturating_sub(near));
        let most = want.map(|channel| channel.saturating_add(near));
        ColorMask { least, room: [0, 1, 2].map(|i| most[i] - least[i]) }
    }

    /// One for each pixel, or for every second or third one of every second or third row.
    pub fn look(&self, picture: Picture, step: usize, mask: &mut Mask) {
        mask.empty(picture.width.div_ceil(step), picture.height.div_ceil(step));
        let ([b, g, r], [db, dg, dr]) = (self.least.map(i32::from), self.room.map(i32::from));
        let near = |pixel: &Pixel| {
            // All three channels at once, in a way that the compiler can do for several pixels at a time.
            let pixel = number(pixel);
            let (blue, green, red) = ((pixel & 255) - b, (pixel >> 8 & 255) - g, (pixel >> 16) - r);
            u8::from((blue | green | red | (db - blue) | (dg - green) | (dr - red)) >= 0)
        };
        for (cells, row) in mask.cells.chunks_exact_mut(mask.width.max(1)).zip(picture.rows().step_by(step)) {
            if step == 1 {
                cells.iter_mut().zip(row).for_each(|(cell, pixel)| *cell = near(pixel));
            } else {
                cells.iter_mut().zip(row.chunks(step)).for_each(|(cell, pixels)| *cell = near(&pixels[0]));
            }
        }
    }
}

/// Where one picture was not like the next, at half their size. Those of another size than the last one do not count.
pub fn changed(pictures: &[Picture], more: u8) -> Mask {
    let (mut there, more) = (Mask::default(), i32::from(more));
    let Some(last) = pictures.last() else { return there };
    there.empty(last.width.div_ceil(2), last.height.div_ceil(2));
    let alike: Vec<&Picture> = pictures.iter().filter(|p| (p.width, p.height) == (last.width, last.height)).collect();
    for both in alike.windows(2) {
        let rows = both[0].rows().step_by(2).zip(both[1].rows().step_by(2));
        for (cells, (before, after)) in there.cells.chunks_exact_mut(there.width.max(1)).zip(rows) {
            // Most of a picture is the same as before, so it looks at many pixels at once.
            for ((cells, before), after) in cells.chunks_mut(16).zip(before.chunks(32)).zip(after.chunks(32)) {
                if before != after {
                    for (cell, (a, b)) in cells.iter_mut().zip(before.chunks(2).zip(after.chunks(2))) {
                        let (a, b) = (number(&a[0]), number(&b[0]));
                        let [blue, green, red] = [0, 8, 16].map(|channel| (a >> channel & 255) - (b >> channel & 255));
                        let too_far = (more - blue)
                            | (more + blue)
                            | (more - green)
                            | (more + green)
                            | (more - red)
                            | (more + red);
                        *cell |= u8::from(too_far < 0);
                    }
                }
            }
        }
    }
    there
}

/// A connected part of a picture that has one colour. All in cells of the mask that it was found in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patch {
    pub left: usize,
    pub top: usize,
    pub right: usize,
    pub bottom: usize,
    /// How many cells have the colour.
    pub size: usize,
    /// Its middle, by weight.
    pub x: f64,
    pub y: f64,
}

/// The connected parts, the largest first. Those that are smaller than least do not count.
pub fn patches(mask: &Mask, least: f64) -> Vec<Patch> {
    let mut runs = Runs::default();
    for row in mask.rows() {
        let mut at = 0;
        while let Some(start) = next(row, at, 0) {
            at = next(row, start, 1).unwrap_or(row.len());
            runs.add(start, at, 0);
        }
        runs.end_row();
    }
    runs.patches(1, least).remove(0)
}

/// The next cell from here on that is not like this one. Most of a row is empty or full, so it looks at many at once.
fn next(row: &[u8], from: usize, like: u8) -> Option<usize> {
    let mut at = from;
    for many in row[from..].chunks_exact(16) {
        if many.iter().fold(0, |other, cell| other | (cell ^ like)) != 0 {
            break;
        }
        at += 16;
    }
    row[at..].iter().position(|cell| *cell != like).map(|more| at + more)
}

struct Run {
    start: u32,
    end: u32,
    label: u32,
    group: u32, // another run that belongs to it and comes before it, or itself
}

/// The runs of a picture, row by row, each of them with a label. Only those with the same one belong together.
#[derive(Default)]
pub(crate) struct Runs {
    all: Vec<Run>,
    rows: Vec<u32>, // where in all each row ends
}

impl Runs {
    pub fn add(&mut self, start: usize, end: usize, label: u32) {
        let row = self.rows.last().map_or(0, |end| *end as usize);
        if let Some(last) = self.all[row..].last_mut()
            && last.end as usize == start
            && last.label == label
        {
            last.end = end as u32;
            return;
        }
        let group = self.all.len() as u32;
        self.all.push(Run { start: start as u32, end: end as u32, label, group });
    }

    /// Joins the runs of this row with those above them.
    pub fn end_row(&mut self) {
        let row = self.rows.last().map_or(0, |end| *end as usize);
        let mut above = self.rows.len().checked_sub(2).map_or(0, |row| self.rows[row] as usize);
        for below in row..self.all.len() {
            let (start, end, label) = (self.all[below].start, self.all[below].end, self.all[below].label);
            while above < row && self.all[above].end < start {
                above += 1;
            }
            let mut touches = above;
            while touches < row && self.all[touches].start <= end {
                if self.all[touches].label == label {
                    let (a, b) = (self.first(touches), self.first(below));
                    let (first, other) = (a.min(b), a.max(b));
                    self.all[other].group = first as u32;
                }
                touches += 1;
            }
        }
        self.rows.push(self.all.len() as u32);
    }

    /// The first run of the patch that this one belongs to.
    fn first(&mut self, mut run: usize) -> usize {
        while self.all[run].group as usize != run {
            let further = self.all[self.all[run].group as usize].group;
            self.all[run].group = further;
            run = further as usize;
        }
        run
    }

    /// The patches of each label, the largest first, and of equal ones the one that begins first.
    pub fn patches(mut self, labels: usize, least: f64) -> Vec<Vec<Patch>> {
        const NONE: u32 = u32::MAX;
        struct Sum {
            label: u32,
            patch: Patch,
            x: u64, // twice the sum of all places
            y: u64,
        }
        let mut sums: Vec<Sum> = Vec::new();
        let mut which = vec![NONE; self.all.len()];
        let mut run = 0;
        for y in 0..self.rows.len() {
            while run < self.rows[y] as usize {
                let first = self.first(run);
                let Run { start, end, label, .. } = self.all[run];
                let (left, right) = (start as usize, end as usize);
                if which[first] == NONE {
                    which[first] = sums.len() as u32;
                    let patch = Patch { left, top: y, right, bottom: y + 1, size: 0, x: 0.0, y: 0.0 };
                    sums.push(Sum { label, patch, x: 0, y: 0 });
                }
                let Sum { patch, x, y: rows, .. } = &mut sums[which[first] as usize];
                (patch.left, patch.right, patch.bottom) = (patch.left.min(left), patch.right.max(right), y + 1);
                patch.size += right - left;
                *x += ((right - left) * (left + right - 1)) as u64;
                *rows += ((right - left) * y) as u64;
                run += 1;
            }
        }
        let mut found = vec![Vec::new(); labels];
        for Sum { label, mut patch, x, y } in sums {
            if patch.size as f64 >= least {
                (patch.x, patch.y) = (x as f64 / 2.0 / patch.size as f64, y as f64 / patch.size as f64);
                found[label as usize].push(patch);
            }
        }
        found
            .iter_mut()
            .for_each(|patches: &mut Vec<Patch>| patches.sort_by_key(|patch| std::cmp::Reverse(patch.size)));
        found
    }
}
