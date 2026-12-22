// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Finds a small picture in a large one.
//!
//! How much a place looks like the sample is a number from -1 to 1, the normalized correlation of their light. To work
//! it out for every place takes long. But only the places above some number count, and an upper limit is quick to have:
//! cut the sample into a few blocks, and take only the average of each block. What is left out by that can at best
//! fit perfectly (the inequality of Cauchy and Schwarz). Where even that is not enough, nobody has to look closer.

use crate::find::Thing;
use crate::picture::Picture;

const OTHER_COLOR: u64 = 45; // of 255, on average, is no longer a trick of the light
const LANES: usize = 16; // places that are looked at together, so that the compiler can use wide instructions
const SURE: f32 = 1e-3; // the limit is worked out with small numbers, so it gets some room

/// The light of a pixel in thousandths, which keeps it a whole number.
fn light(pixel: &[u8]) -> u32 {
    u32::from(pixel[0]) * 114 + u32::from(pixel[1]) * 587 + u32::from(pixel[2]) * 299
}

/// Where something looks like the sample, by its left and top corner, and how much.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub x: usize,
    pub y: usize,
    pub score: f64,
}

/// A small picture to look for.
pub struct Likeness {
    light: Vec<u32>,
    pub width: usize,
    pub height: usize,
    sum: f64,   // of the light
    power: f64, // of all that differs from the average
    across: usize, // blocks beside each other
    block: (usize, usize),
    /// How much each block differs from the average, and how much power is left when that is taken away.
    blocks: Vec<f32>,
    rest: f32,
}

impl Likeness {
    /// None when it is one flat colour, which nothing can look like.
    pub fn new(sample: Picture) -> Option<Likeness> {
        let light: Vec<u32> = sample.rows().flat_map(|row| row.chunks_exact(4)).map(light).collect();
        let (width, height, many) = (sample.width, sample.height, light.len() as f64);
        let sum = light.iter().map(|light| u64::from(*light)).sum::<u64>() as f64;
        let squares = light.iter().map(|light| u64::from(*light).pow(2)).sum::<u64>() as f64;
        let power = squares - sum * sum / many;
        if light.is_empty() || power < 10.0 * many * 1e6 {
            return None;
        }
        // Three to five blocks on each side, whichever leaves the least over.
        let cut = |long: usize| (3..=5).rev().filter(|n| *n <= long).min_by_key(|n| long % n).unwrap_or(1);
        let (across, down) = (cut(width), cut(height));
        let block = (width / across, height / down);
        let size = (block.0 * block.1) as f64;
        let average = |n: usize| {
            let (left, top) = (n % across * block.0, n / across * block.1);
            let cells = (0..block.1).flat_map(|y| &light[(top + y) * width + left..][..block.0]);
            cells.map(|light| u64::from(*light)).sum::<u64>() as f64 / size - sum / many
        };
        let averages: Vec<f64> = (0..across * down).map(average).collect();
        let kept: f64 = averages.iter().map(|average| average * average * size).sum();
        let blocks = averages.iter().map(|average| *average as f32).collect();
        Some(Likeness { light, width, height, sum, power, across, block, blocks, rest: (power - kept).max(0.0).sqrt() as f32 })
    }

    /// Every place that looks at least this much like it, the most alike first.
    pub fn places(&self, picture: Picture, least: f64) -> Vec<Place> {
        if picture.width < self.width || picture.height < self.height {
            return Vec::new();
        }
        let rows = picture.height - self.height + 1;
        // Another thread is worth its start only for a good part of the work.
        let threads = std::thread::available_parallelism().map_or(1, usize::from).min(8).min(rows * picture.width / 200_000 + 1);
        let each = rows.div_ceil(threads);
        let mut found = std::thread::scope(|scope| {
            let band = |n: usize| (n * each, ((n + 1) * each).min(rows));
            let others: Vec<_> = (1..threads).map(|n| scope.spawn(move || self.band(picture, band(n), least))).collect();
            let mut found = self.band(picture, band(0), least);
            others.into_iter().for_each(|other| found.extend(other.join().unwrap_or_default()));
            found
        });
        found.sort_by(|a, b| b.score.total_cmp(&a.score).then((a.y, a.x).cmp(&(b.y, b.x))));
        found
    }

    /// The places whose top is in these rows.
    fn band(&self, picture: Picture, (first, last): (usize, usize), least: f64) -> Vec<Place> {
        let (mut found, wide) = (Vec::new(), picture.width);
        if first >= last {
            return found;
        }
        let part = picture.part(0, first, wide, last + self.height - 1);
        let light: Vec<u32> = part.rows().flat_map(|row| row.chunks_exact(4)).map(light).collect();
        let blocks = sums(&light, wide, self.block);
        let block_row = wide - self.block.0 + 1;
        let mut whole = Windows::new(&light, wide, (self.width, self.height));
        let places = wide - self.width + 1;
        let (size, many) = ((self.block.0 * self.block.1) as f32, (self.width * self.height) as f64);
        let (mut averages, mut spreads) = (vec![0f32; places], vec![0f32; places]);
        let enough = (least as f32 - SURE) * self.power.sqrt() as f32;
        let mut maybe: Vec<usize> = Vec::new();
        for y in 0..last - first {
            whole.go_to(y, &light);
            for ((average, spread), (sum, squares)) in averages.iter_mut().zip(&mut spreads).zip(whole.sums.iter().zip(&whole.squares)) {
                *average = (*sum as f64 / many) as f32 * size;
                *spread = ((*squares as f64 - *sum as f64 * *sum as f64 / many).max(1e6)) as f32;
            }
            maybe.clear();
            for x in (0..places).step_by(LANES) {
                let lanes = LANES.min(places - x);
                let (mut fits, mut kept) = ([0f32; LANES], [0f32; LANES]);
                for (n, wanted) in self.blocks.iter().enumerate() {
                    let at = (y + n / self.across * self.block.1) * block_row + x + n % self.across * self.block.0;
                    let mut row = [0f32; LANES];
                    row[..lanes].copy_from_slice(&blocks[at..at + lanes]);
                    let mut average = [0f32; LANES];
                    average[..lanes].copy_from_slice(&averages[x..x + lanes]);
                    for lane in 0..LANES {
                        let differs = row[lane] - average[lane];
                        fits[lane] += wanted * differs;
                        kept[lane] += differs * differs;
                    }
                }
                for lane in 0..lanes {
                    let spread = spreads[x + lane];
                    let most = fits[lane] + self.rest * (spread - kept[lane] / size).max(0.0).sqrt();
                    if most >= enough * spread.sqrt() {
                        maybe.push(x + lane);
                    }
                }
            }
            for x in &maybe {
                let score = self.score(&light, wide, *x, y, whole.sums[*x], whole.squares[*x]);
                if score >= least {
                    found.push(Place { x: *x, y: first + y, score });
                }
            }
        }
        found
    }

    /// How much one place looks like it, exactly.
    fn score(&self, light: &[u32], wide: usize, x: usize, y: usize, sum: u64, squares: u64) -> f64 {
        let rows = self.light.chunks_exact(self.width).zip(light[y * wide..].chunks(wide));
        let both: u64 = rows.map(|(a, b)| a.iter().zip(&b[x..]).map(|(a, b)| u64::from(*a) * u64::from(*b)).sum::<u64>()).sum();
        let (sum, many) = (sum as f64, self.light.len() as f64);
        let spread = (squares as f64 - sum * sum / many).max(1e6); // so that a flat place looks like nothing
        (both as f64 - self.sum * sum / many) / (spread * self.power).sqrt()
    }
}

/// The sum of the light in every block of this size, by its left and top corner.
fn sums(light: &[u32], wide: usize, (width, height): (usize, usize)) -> Vec<f32> {
    let (across, down) = (wide - width + 1, light.len() / wide - height + 1);
    let mut all = Vec::with_capacity(across * down);
    let mut columns = vec![0u32; wide];
    for y in 0..light.len() / wide {
        columns.iter_mut().zip(&light[y * wide..]).for_each(|(sum, light)| *sum += light);
        if y + 1 < height {
            continue;
        }
        let mut sum: u64 = columns[..width - 1].iter().map(|sum| u64::from(*sum)).sum();
        for x in 0..across {
            sum += u64::from(columns[x + width - 1]);
            all.push(sum as f32);
            sum -= u64::from(columns[x]);
        }
        columns.iter_mut().zip(&light[(y + 1 - height) * wide..]).for_each(|(sum, light)| *sum -= light);
    }
    all
}

/// The sums of the light and of its squares in every window of one row of places, going down row by row.
struct Windows {
    sums: Vec<u64>,
    squares: Vec<u64>,
    columns: Vec<u32>,
    square_columns: Vec<u64>,
    wide: usize,
    size: (usize, usize),
}

impl Windows {
    fn new(light: &[u32], wide: usize, size: (usize, usize)) -> Self {
        let mut windows = Windows {
            sums: vec![0; wide - size.0 + 1], squares: vec![0; wide - size.0 + 1], columns: vec![0; wide], square_columns: vec![0; wide], wide, size,
        };
        (0..size.1 - 1).for_each(|y| windows.add_row(light, y));
        windows
    }

    fn add_row(&mut self, light: &[u32], y: usize) {
        let row = &light[y * self.wide..(y + 1) * self.wide];
        self.columns.iter_mut().zip(row).for_each(|(sum, light)| *sum += light);
        self.square_columns.iter_mut().zip(row).for_each(|(sum, light)| *sum += u64::from(*light) * u64::from(*light));
    }

    /// One row after the other.
    fn go_to(&mut self, y: usize, light: &[u32]) {
        self.add_row(light, y + self.size.1 - 1);
        let width = self.size.0;
        let mut sum: u64 = self.columns[..width - 1].iter().map(|sum| u64::from(*sum)).sum();
        let mut squares: u64 = self.square_columns[..width - 1].iter().sum();
        for x in 0..self.sums.len() {
            sum += u64::from(self.columns[x + width - 1]);
            squares += self.square_columns[x + width - 1];
            (self.sums[x], self.squares[x]) = (sum, squares);
            sum -= u64::from(self.columns[x]);
            squares -= self.square_columns[x];
        }
        let row = &light[y * self.wide..(y + 1) * self.wide];
        self.columns.iter_mut().zip(row).for_each(|(sum, light)| *sum -= light);
        self.square_columns.iter_mut().zip(row).for_each(|(sum, light)| *sum -= u64::from(*light) * u64::from(*light));
    }
}

/// Whether a place in a picture has the colours of a small one, too. Likeness only knows light and dark.
///
/// What stands out in it and what is behind that are compared apart, so that a small red dot does not pass for a blue
/// one, nor a green button with a white sign for a red one.
pub struct SameColors {
    want: Vec<[u8; 3]>,
    stands_out: Vec<bool>,
    width: usize,
    height: usize,
}

impl SameColors {
    pub fn new(sample: Picture) -> Self {
        let want: Vec<[u8; 3]> = sample.rows().flat_map(|row| row.chunks_exact(4)).map(|p| [p[0], p[1], p[2]]).collect();
        // Twice the one in the middle, because that can be between two.
        let middle: [i32; 3] = std::array::from_fn(|channel| {
            let mut all: Vec<i32> = want.iter().map(|color| i32::from(color[channel])).collect();
            all.sort_unstable();
            if all.is_empty() { 0 } else { all[(all.len() - 1) / 2] + all[all.len() / 2] }
        });
        let stands_out = want.iter().map(|color| (0..3).any(|channel| (2 * i32::from(color[channel]) - middle[channel]).abs() > 60)).collect();
        SameColors { want, stands_out, width: sample.width, height: sample.height }
    }

    pub fn at(&self, picture: Picture, x: usize, y: usize) -> bool {
        let there = picture.part(x, y, x + self.width, y + self.height);
        let (mut apart, mut many) = ([[0u64; 3]; 2], [0u64; 2]);
        for ((want, pixel), out) in self.want.iter().zip(there.rows().flat_map(|row| row.chunks_exact(4))).zip(&self.stands_out) {
            let part = usize::from(*out);
            many[part] += 1;
            (0..3).for_each(|channel| apart[part][channel] += u64::from(want[channel].abs_diff(pixel[channel])));
        }
        (0..2).all(|part| many[part] <= 8 || apart[part].iter().all(|sum| *sum < OTHER_COLOR * many[part]))
    }
}

/// The best match for a small picture that has not been clicked yet.
pub struct ImageFinder {
    look: Likeness,
    same: SameColors,
    threshold: f64,
}

impl ImageFinder {
    /// None when the sample is one flat colour.
    pub fn new(sample: Picture, threshold: f64) -> Option<Self> {
        Some(ImageFinder { look: Likeness::new(sample)?, same: SameColors::new(sample), threshold })
    }

    /// done: what was clicked before. Afterwards it holds what of that is still there.
    pub fn find(&self, picture: Picture, done: &mut Vec<Thing>) -> Option<Thing> {
        let (half_wide, half_high) = (self.look.width / 2, self.look.height / 2);
        let mut places = self.look.places(picture, self.threshold);
        let mut still = Vec::new();
        for thing in done.iter() {
            // It may have moved by up to half its size.
            let near = |place: &Place| {
                (thing.top.saturating_sub(half_high)..=thing.top + half_high).contains(&place.y)
                    && (thing.left.saturating_sub(half_wide)..=thing.left + half_wide).contains(&place.x)
            };
            if let Some(there) = self.best(picture, &mut places, &near) {
                still.push(there);
                places.retain(|place| !near(place));
            }
        }
        *done = still;
        self.best(picture, &mut places, &|_| true)
    }

    /// The first of the places that count which has the colours, too. The others go, with all that is close to them.
    fn best(&self, picture: Picture, places: &mut Vec<Place>, counts: &dyn Fn(&Place) -> bool) -> Option<Thing> {
        for _ in 0..100 {
            let Place { x, y, .. } = *places.iter().find(|place| counts(place))?;
            let (width, height) = (self.look.width, self.look.height);
            if self.same.at(picture, x, y) {
                let mut thing = Thing::new(x, y, width, height);
                thing.spot = (x + width / 2, y + height / 2);
                return Some(thing);
            }
            places.retain(|place| !counts(place) || place.x.abs_diff(x) > width / 2 || place.y.abs_diff(y) > height / 2);
        }
        None
    }
}
