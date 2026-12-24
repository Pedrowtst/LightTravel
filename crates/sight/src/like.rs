// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Finds a small picture in a large one.
//!
//! How much a place looks like the sample is a number from -1 to 1, the normalized correlation of their light. To work
//! it out for every place takes long. But only the places above some number count, and an upper limit is quick to have:
//! take a part of what is known about the sample, and suppose that all the rest fits perfectly (by the inequality of
//! Cauchy and Schwarz it cannot fit better). Where even that is not enough, nobody has to look closer.
//!
//! The first part is the average of a few blocks. The next ones are single pixels, those first that stand out the most.
//! So most places of a picture are done after a few numbers, and only the very few that are left are worked out exactly.
//!
//! There are pictures for which that does not work, because nearly every place looks a little like the sample. When it
//! turns out to be too much, it is done by way of waves instead (wave.rs).

use crate::find::Thing;
use crate::picture::{Picture, Pixel, number};
use crate::wave::{Desk, Waves};

const OTHER_COLOR: u64 = 45; // of 255, on average, is no longer a trick of the light
const LANES: usize = 16; // places that are looked at together, so that the compiler can use wide instructions
const FEW: u32 = 2; // of them are quicker to work out one by one
const SURE: f32 = 1e-3; // the limits are worked out with small numbers, so they get some room
const FLAT: f64 = 1e6; // a place that varies less than this looks like nothing
const BLOCK: usize = 90; // the longest side of a block, so that the sum of its light fits into 31 bits
const AGAIN: u32 = 20; // pictures by way of waves, until it tries the quick way again

/// The light of a pixel in thousandths, which keeps it a whole number.
#[inline(always)]
fn light(pixel: &Pixel) -> i32 {
    let pixel = number(pixel);
    (pixel & 255) * 114 + (pixel >> 8 & 255) * 587 + (pixel >> 16) * 299
}

/// Where something looks like the sample, by its left and top corner, and how much.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub x: usize,
    pub y: usize,
    pub score: f64,
}

/// A part of what is known about the sample.
struct Part {
    /// Where it is, in columns and rows, and how much it differs from the average.
    all: Vec<(usize, usize, f32)>,
    /// How much of the power is still missing after it and all parts before it, as a root.
    rest: f32,
}

/// The same for pictures that are so wide: where each of them is from a place on.
struct Ready {
    all: Vec<(usize, f32)>,
    rest: f32,
}

impl Part {
    fn ready(&self, wide: usize) -> Ready {
        Ready { all: self.all.iter().map(|(x, y, differs)| (y * wide + x, *differs)).collect(), rest: self.rest }
    }
}

/// A small picture to look for.
pub struct Likeness {
    pub width: usize,
    pub height: usize,
    light: Vec<i32>,
    sum: f64,   // of the light
    power: f64, // of all that differs from the average
    block: (usize, usize),
    blocks: Vec<Part>,
    pixels: Vec<Part>,
    rooms: Vec<Room>,
    waves: Option<((usize, usize), Waves)>, // for pictures of this size
    by_waves: u32,                          // how many of the next ones are not worth trying the quick way
}

impl Likeness {
    /// None when it is one flat colour, which nothing can look like.
    pub fn new(sample: Picture) -> Option<Likeness> {
        let light: Vec<i32> = sample.all().map(light).collect();
        let (width, height, many) = (sample.width, sample.height, light.len() as f64);
        let sum: f64 = light.iter().map(|light| f64::from(*light)).sum();
        let average = sum / many;
        let power: f64 = light.iter().map(|light| (f64::from(*light) - average).powi(2)).sum();
        if light.is_empty() || power < 10.0 * many * 1e6 {
            return None;
        }
        // Three to five blocks on each side, whichever leaves the least over, and more if they would be too large to add up.
        let cut = |long: usize| {
            let fewest = long.div_ceil(BLOCK).max(3);
            (fewest..fewest + 3).rev().filter(|n| *n <= long).min_by_key(|n| long % n).unwrap_or(1)
        };
        let (across, down) = (cut(width), cut(height));
        let block = (width / across, height / down);
        let size = (block.0 * block.1) as f64;
        let one = |n: usize| {
            let (x, y) = (n % across * block.0, n / across * block.1);
            let cells = (y..y + block.1).flat_map(|y| &light[y * width + x..][..block.0]);
            (x, y, (cells.map(|light| f64::from(*light)).sum::<f64>() / size - average) as f32)
        };
        let blocks = parts((0..across * down).map(one).collect(), 6, size, power);
        let pixel = |(at, light): (usize, &i32)| (at % width, at / width, (f64::from(*light) - average) as f32);
        let mut pixels = parts(light.iter().enumerate().map(pixel).collect(), 32, 1.0, power);
        if let Some(last) = pixels.last_mut() {
            last.rest = 0.0;
        }
        Some(Likeness {
            width,
            height,
            light,
            sum,
            power,
            block,
            blocks,
            pixels,
            rooms: Vec::new(),
            waves: None,
            by_waves: 0,
        })
    }

    /// Every place that looks at least this much like it, the most alike first.
    pub fn places(&mut self, picture: Picture, least: f64) -> Vec<Place> {
        if picture.width < self.width || picture.height < self.height {
            return Vec::new();
        }
        let places = (picture.width - self.width + 1, picture.height - self.height + 1);
        // Another thread is worth its start only for a good part of the work.
        let threads = std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(8)
            .min(places.1 * picture.width / 200_000 + 1);
        let mut rooms = std::mem::take(&mut self.rooms);
        rooms.resize_with(threads, Room::default);
        let mut found = None;
        if self.by_waves == 0 {
            let each = places.1.div_ceil(threads);
            let most = Waves::cost(self.width, self.height, places).0 / 8 / threads;
            let look = &*self;
            found = in_threads(&mut rooms, |n, room| {
                look.band(room, picture, n * each, ((n + 1) * each).min(places.1), least, most)
            });
            self.by_waves = if found.is_none() { AGAIN } else { 0 };
        }
        let mut found = found.unwrap_or_else(|| {
            self.by_waves -= 1;
            if self.waves.as_ref().is_none_or(|(size, _)| *size != places) {
                let average = self.sum / self.light.len() as f64;
                let sample: Vec<f64> = self.light.iter().map(|light| f64::from(*light) - average).collect();
                self.waves = Some((places, Waves::new(&sample, self.width, places)));
            }
            let look = &*self;
            in_threads(&mut rooms, |n, room| Some(look.with_waves(room, picture, places, (n, threads), least)))
                .unwrap_or_default()
        });
        self.rooms = rooms;
        found.sort_by(|a, b| b.score.total_cmp(&a.score).then((a.y, a.x).cmp(&(b.y, b.x))));
        found
    }

    /// The places whose top is in these rows. None when that takes more numbers than so many.
    fn band(
        &self,
        room: &mut Room,
        picture: Picture,
        first: usize,
        last: usize,
        least: f64,
        most: usize,
    ) -> Option<Vec<Place>> {
        let (mut found, wide, mut work) = (Vec::new(), picture.width, 0);
        if first >= last {
            return Some(found);
        }
        let part = picture.part(0, first, wide, last + self.height - 1);
        room.read(part);
        let Room { light, sums, columns, windows, .. } = room;
        let (sums_wide, sums_high) = (wide - self.block.0 + 1, part.height - self.block.1 + 1);
        sums.resize(sums_wide * sums_high + LANES, 0.0);
        add_up(light, wide, self.block, columns, &mut sums[..sums_wide * sums_high]);

        let blocks: Vec<Ready> = self.blocks.iter().map(|part| part.ready(sums_wide)).collect();
        let pixels: Vec<Ready> = self.pixels.iter().map(|part| part.ready(wide)).collect();
        let (size, root) = ((self.block.0 * self.block.1) as f32, self.power.sqrt() as f32);
        let enough = (least as f32 - SURE) * root;
        let rounding = 0.02 * (self.light.len() as f32).sqrt() * root; // of the numbers in averages and sums
        let flat = (least as f32 - SURE).max(0.0).powi(2) * FLAT as f32;
        windows.begin(light, wide, (self.width, self.height));
        let places = wide - self.width + 1;
        for y in 0..last - first {
            if work > most {
                return None;
            }
            windows.go_to(y, light);
            for x in (0..places).step_by(LANES) {
                let varies = lanes(&windows.varies, x);
                if varies.iter().all(|varies| *varies < flat) {
                    continue;
                }
                let need = varies
                    .map(|varies| enough * (if varies > FLAT as f32 { varies } else { FLAT as f32 }).sqrt() - rounding);
                let average = lanes(&windows.averages, x);
                let mut maybe = u32::MAX;
                let (mut limit, averages) = (Limit::default(), average.map(|average| average * size));
                for part in blocks.iter() {
                    work += part.all.len();
                    limit.add(part, &sums[y * sums_wide + x..], &averages, |sum| sum);
                    maybe = limit.reaches(&need, varies, 1.0 / size, part.rest);
                    if maybe.count_ones() <= FEW {
                        break;
                    }
                }
                let mut limit = Limit::default();
                for part in pixels.iter() {
                    if maybe.count_ones() <= FEW {
                        break;
                    }
                    work += part.all.len();
                    limit.add(part, &light[y * wide + x..], average, |light| light as f32);
                    maybe = limit.reaches(&need, varies, 1.0, part.rest);
                }
                while maybe != 0 {
                    let x = x + maybe.trailing_zeros() as usize;
                    maybe &= maybe - 1;
                    if x < places {
                        work += self.light.len() / 4;
                        let score = self.score(light, wide, x, y);
                        if score >= least {
                            found.push(Place { x, y: first + y, score });
                        }
                    }
                }
            }
        }
        Some(found)
    }

    /// The same by way of waves, in every so-manyth part of the picture. It takes equally long for every picture.
    fn with_waves(
        &self,
        room: &mut Room,
        picture: Picture,
        places: (usize, usize),
        (turn, threads): (usize, usize),
        least: f64,
    ) -> Vec<Place> {
        let mut found = Vec::new();
        let Some((_, waves)) = &self.waves else { return found };
        let (across, down) = (waves.columns - self.width + 1, waves.rows - self.height + 1); // places in one part
        // Two parts at a time, beside each other.
        let parts =
            (0..places.1).step_by(down).flat_map(|top| (0..places.0).step_by(2 * across).map(move |left| (left, top)));
        for (left, top) in parts.skip(turn).step_by(threads) {
            let (wide, high) = ((2 * across).min(places.0 - left), down.min(places.1 - top));
            let part = picture.part(left, top, left + wide + self.width - 1, top + high + self.height - 1);
            room.read(part);
            let Room { light, windows, desk, .. } = room;
            let (one, other) = desk.begin(waves);
            for (there, from) in [(one, 0), (other, across)] {
                there.fill(0.0);
                for (there, light) in there.chunks_exact_mut(waves.columns).zip(light.chunks_exact(part.width)) {
                    // From the middle of all light, so that the numbers stay small.
                    there
                        .iter_mut()
                        .zip(light.iter().skip(from))
                        .for_each(|(there, light)| *there = f64::from(*light - 127_500));
                }
            }
            waves.fit(desk);
            windows.begin(light, part.width, (self.width, self.height));
            for y in 0..high {
                windows.go_to(y, light);
                for (fits, from) in desk.results().into_iter().zip([0, across]) {
                    let varies = windows.varies[..wide].iter().skip(from).take(across);
                    for (x, (fits, varies)) in fits[y * waves.columns..].iter().zip(varies).enumerate() {
                        let score = |varies: f64| fits / (varies.max(FLAT) * self.power).sqrt();
                        if score(f64::from(*varies)) < least - f64::from(SURE) {
                            continue;
                        }
                        let score = rounded(score(windows.varies(from + x)));
                        if score >= least {
                            found.push(Place { x: left + from + x, y: top + y, score });
                        }
                    }
                }
            }
        }
        found
    }

    /// How much one place looks like it, exactly.
    fn score(&self, light: &[i32], wide: usize, x: usize, y: usize) -> f64 {
        let (mut both, mut sum, mut squares) = (0u64, 0u64, 0u64);
        for (sample, row) in self.light.chunks_exact(self.width).zip(light[y * wide..].chunks(wide)) {
            for (a, b) in sample.iter().zip(&row[x..]) {
                let (a, b) = (u64::from(*a as u32), u64::from(*b as u32));
                both += a * b;
                sum += b;
                squares += b * b;
            }
        }
        let (sum, many) = (sum as f64, self.light.len() as f64);
        let varies = (squares as f64 - sum * sum / many).max(FLAT);
        rounded((both as f64 - self.sum * sum / many) / (varies * self.power).sqrt())
    }
}

/// So that two places that look exactly alike have the same number, whichever way it was worked out.
fn rounded(score: f64) -> f64 {
    (score * 1e10).round() / 1e10
}

/// Does a part of the work in each of these rooms at the same time. None when one of them gave up.
fn in_threads(rooms: &mut [Room], work: impl Fn(usize, &mut Room) -> Option<Vec<Place>> + Sync) -> Option<Vec<Place>> {
    std::thread::scope(|scope| {
        let mut rooms = rooms.iter_mut().enumerate();
        let (own, work) = (rooms.next(), &work);
        let others: Vec<_> = rooms.map(|(n, room)| scope.spawn(move || work(n, room))).collect();
        let mut found = own.and_then(|(n, room)| work(n, room));
        for other in others {
            let more = other.join().ok().flatten();
            found = found.zip(more).map(|(mut found, more)| {
                found.extend(more);
                found
            });
        }
        found
    })
}

fn lanes<X>(all: &[X], from: usize) -> &[X; LANES] {
    all[from..from + LANES].try_into().expect("as many as were asked for")
}

/// How well a few places fit so far, and how much of what varies in them has been looked at.
#[derive(Default)]
struct Limit {
    fits: [f32; LANES],
    seen: [f32; LANES],
}

impl Limit {
    #[inline]
    fn add<X: Copy>(&mut self, part: &Ready, from: &[X], average: &[f32; LANES], number: impl Fn(X) -> f32) {
        let (mut fits, mut seen) = (self.fits, self.seen);
        for (at, wanted) in &part.all {
            let there = lanes(from, *at);
            for lane in 0..LANES {
                let differs = number(there[lane]) - average[lane];
                fits[lane] += wanted * differs;
                seen[lane] += differs * differs;
            }
        }
        (self.fits, self.seen) = (fits, seen);
    }

    /// Those that can still get there, one bit for each. rest: how much of the sample is missing.
    #[inline]
    fn reaches(&self, need: &[f32; LANES], varies: &[f32; LANES], share: f32, rest: f32) -> u32 {
        let mut most = [0f32; LANES];
        for lane in 0..LANES {
            let left = varies[lane] - self.seen[lane] * share;
            most[lane] = self.fits[lane] + rest * (if left > 0.0 { left } else { 0.0 }).sqrt() - need[lane];
        }
        most.iter().rev().fold(0, |bits, most| bits << 1 | u32::from(*most >= 0.0))
    }
}

/// Cuts what is known about the sample into parts, first the few that differ the most, and then twice as many each time.
fn parts(mut all: Vec<(usize, usize, f32)>, few: usize, size: f64, power: f64) -> Vec<Part> {
    all.sort_by(|a, b| b.2.abs().total_cmp(&a.2.abs()));
    let (mut parts, mut left, mut from) = (Vec::new(), power, 0);
    while from < all.len() {
        let to = (2 * from).max(few).min(all.len());
        let mut some = all[from..to].to_vec();
        some.sort_by_key(|(x, y, _)| (*y, *x)); // which is how they lie in memory
        left -= some.iter().map(|(.., differs)| f64::from(*differs).powi(2) * size).sum::<f64>();
        parts.push(Part { all: some, rest: left.max(0.0).sqrt() as f32 });
        from = to;
    }
    parts
}

/// What one thread needs while it looks. It is kept, because so much memory takes long to get.
#[derive(Default)]
struct Room {
    light: Vec<i32>,
    sums: Vec<f32>, // of the light in every block, by its left and top corner
    columns: Vec<[i32; 2]>,
    windows: Windows,
    desk: Desk,
}

impl Room {
    fn read(&mut self, picture: Picture) {
        self.light.resize(picture.width * picture.height + LANES, 0); // so that the last places can be looked at together, too
        for (light, row) in self.light.chunks_exact_mut(picture.width).zip(picture.rows()) {
            light.iter_mut().zip(row).for_each(|(light, pixel)| *light = self::light(pixel));
        }
    }
}

/// The sum of the light in every block of this size. columns is only room to work in.
fn add_up(light: &[i32], wide: usize, (width, height): (usize, usize), columns: &mut Vec<[i32; 2]>, sums: &mut [f32]) {
    // For each column its sum over the height of a block, and what all columns before it have together. That may run
    // over, because only the difference between two of them counts, and a block is small enough.
    columns.clear();
    columns.resize(wide + 1, [0; 2]);
    let row = |y: usize| &light[y * wide..(y + 1) * wide];
    for y in 0..height - 1 {
        columns.iter_mut().zip(row(y)).for_each(|([column, _], light)| *column += light);
    }
    for (y, sums) in sums.chunks_exact_mut(wide - width + 1).enumerate() {
        let mut before = 0i32;
        for ([column, all], new) in columns.iter_mut().zip(row(y + height - 1)) {
            *column += new;
            *all = before;
            before = before.wrapping_add(*column);
        }
        columns[wide][1] = before;
        for (sum, (from, to)) in sums.iter_mut().zip(columns.iter().zip(&columns[width..])) {
            *sum = to[1].wrapping_sub(from[1]) as f32;
        }
        columns.iter_mut().zip(row(y)).for_each(|([column, _], old)| *column -= old);
    }
}

/// What is in every window of one row of places, going down row by row. The sums are whole numbers, so they stay exact.
#[derive(Default)]
struct Windows {
    columns: Vec<f64>, // the light in each column of the windows, and its squares
    square_columns: Vec<f64>,
    before: Vec<f64>, // what all columns before one have together. So a window is the difference between two of them
    squares_before: Vec<f64>,
    averages: Vec<f32>,
    varies: Vec<f32>,
    wide: usize,
    size: (usize, usize),
}

impl Windows {
    fn begin(&mut self, light: &[i32], wide: usize, size: (usize, usize)) {
        (self.wide, self.size) = (wide, size);
        for numbers in [&mut self.columns, &mut self.square_columns, &mut self.before, &mut self.squares_before] {
            numbers.clear();
            numbers.resize(wide + 1, 0.0);
        }
        self.averages.resize(wide + LANES, 0.0);
        self.varies.resize(wide + LANES, 0.0);
        let nothing = vec![0; wide];
        light.chunks_exact(wide).take(size.1 - 1).for_each(|row| self.change(row, &nothing));
    }

    /// Adds the row that comes into the windows, and takes away the one that leaves them.
    fn change(&mut self, new: &[i32], old: &[i32]) {
        for (((column, squares), new), old) in self.columns.iter_mut().zip(&mut self.square_columns).zip(new).zip(old) {
            let (more, both) = (f64::from(new - old), f64::from(new + old));
            *column += more;
            *squares += more * both;
        }
    }

    /// One row after the other, from the first one on.
    fn go_to(&mut self, y: usize, light: &[i32]) {
        let row = |y: usize| &light[y * self.wide..(y + 1) * self.wide];
        let (new, nothing) = (row(y + self.size.1 - 1), vec![0; if y > 0 { 0 } else { self.wide }]);
        self.change(new, if y > 0 { row(y - 1) } else { &nothing });
        let (mut sum, mut squares) = (0.0, 0.0);
        for x in 0..self.wide {
            (self.before[x], self.squares_before[x]) = (sum, squares);
            sum += self.columns[x];
            squares += self.square_columns[x];
        }
        (self.before[self.wide], self.squares_before[self.wide]) = (sum, squares);
        let (width, one) = (self.size.0, 1.0 / (self.size.0 * self.size.1) as f64);
        let sums = self.before[width..].iter().zip(&self.before);
        let squares = self.squares_before[width..].iter().zip(&self.squares_before);
        for (((to, from), (squares_to, squares_from)), (average, varies)) in
            sums.zip(squares).zip(self.averages.iter_mut().zip(&mut self.varies))
        {
            let sum = to - from;
            (*average, *varies) = ((sum * one) as f32, (squares_to - squares_from - sum * sum * one) as f32);
        }
    }

    /// How much the light in one window varies, exactly.
    fn varies(&self, x: usize) -> f64 {
        let in_window = |before: &[f64]| before[x + self.size.0] - before[x];
        let sum = in_window(&self.before);
        in_window(&self.squares_before) - sum * sum / (self.size.0 * self.size.1) as f64
    }
}

/// Whether a place in a picture has the colours of a small one, too. Likeness only knows light and dark.
///
/// What stands out in it and what is behind that are compared apart, so that a small red dot does not pass for a blue
/// one, nor a green button with a white sign for a red one.
pub struct SameColors {
    want: Vec<Pixel>,
    stands_out: Vec<bool>,
    width: usize,
    height: usize,
}

impl SameColors {
    pub fn new(sample: Picture) -> Self {
        let want: Vec<Pixel> = sample.all().copied().collect();
        // Twice the one in the middle, because that can be between two.
        let middle: [i32; 3] = std::array::from_fn(|channel| {
            let mut all: Vec<i32> = want.iter().map(|color| i32::from(color[channel])).collect();
            all.sort_unstable();
            if all.is_empty() { 0 } else { all[(all.len() - 1) / 2] + all[all.len() / 2] }
        });
        let stands_out = want
            .iter()
            .map(|color| (0..3).any(|channel| (2 * i32::from(color[channel]) - middle[channel]).abs() > 60))
            .collect();
        SameColors { want, stands_out, width: sample.width, height: sample.height }
    }

    pub fn at(&self, picture: Picture, x: usize, y: usize) -> bool {
        let there = picture.part(x, y, x + self.width, y + self.height);
        let (mut apart, mut many) = ([[0u64; 3]; 2], [0u64; 2]);
        for ((want, pixel), out) in self.want.iter().zip(there.all()).zip(&self.stands_out) {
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
    pub fn find(&mut self, picture: Picture, done: &mut Vec<Thing>) -> Option<Thing> {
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
            places
                .retain(|place| !counts(place) || place.x.abs_diff(x) > width / 2 || place.y.abs_diff(y) > height / 2);
        }
        None
    }
}
