// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! A picture, the colour of a place in it, and whether two places look the same.

/// Rows of pixels, each blue, green, red and one byte that does not count. It can be a part of a larger picture.
#[derive(Clone, Copy)]
pub struct Picture<'a> {
    pixels: &'a [u8],
    pub width: usize,
    pub height: usize,
    row: usize, // bytes from the beginning of one row to that of the next
}

pub type Rgb = (u8, u8, u8);

impl<'a> Picture<'a> {
    /// All pixels, row by row.
    pub fn new(pixels: &'a [u8], width: usize, height: usize) -> Self {
        assert_eq!(pixels.len(), width * height * 4, "four bytes for each pixel");
        Picture { pixels, width, height, row: width * 4 }
    }

    /// The part from left and top up to right and bottom, as far as there is one.
    pub fn part(&self, left: usize, top: usize, right: usize, bottom: usize) -> Picture<'a> {
        let (right, bottom) = (right.min(self.width), bottom.min(self.height));
        let (left, top) = (left.min(right), top.min(bottom));
        let (width, height) = (right - left, bottom - top);
        let pixels = if width * height == 0 { &[] } else { &self.pixels[top * self.row + left * 4..(bottom - 1) * self.row + right * 4] };
        Picture { pixels, width, height, row: self.row }
    }

    pub fn row(&self, y: usize) -> &'a [u8] {
        let start = y * self.row;
        &self.pixels[start..start + self.width * 4]
    }

    pub fn rows(&self) -> impl Iterator<Item = &'a [u8]> + use<'a> {
        let picture = *self;
        (0..self.height).map(move |y| picture.row(y))
    }

    /// Every second pixel of every second row, or every third.
    pub fn thin(&self, step: usize) -> impl Iterator<Item = &'a [u8]> + use<'a> {
        self.rows().step_by(step)
    }

    pub fn color(&self, x: usize, y: usize) -> Rgb {
        let pixel = &self.row(y)[x * 4..x * 4 + 3];
        (pixel[2], pixel[1], pixel[0])
    }

    /// All its pixels without gaps between the rows.
    pub fn copy(&self) -> Vec<u8> {
        self.rows().flatten().copied().collect()
    }
}

/// Such as "#1f7ae0".
pub fn name((r, g, b): Rgb) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// How far two colours are apart, in the channel where that is the most.
pub fn apart(a: Rgb, b: Rgb) -> u8 {
    a.0.abs_diff(b.0).max(a.1.abs_diff(b.1)).max(a.2.abs_diff(b.2))
}

/// How light each pixel of a row is, from 0 to 255.
fn light(row: &[u8], step: usize) -> impl Iterator<Item = u8> {
    row.chunks_exact(4).step_by(step).map(|p| ((u32::from(p[2]) * 19595 + u32::from(p[1]) * 38470 + u32::from(p[0]) * 7471 + 0x8000) >> 16) as u8)
}

/// Whether two pictures show the same thing around a place, wherever it is in each.
pub fn same_spot(before: Picture, spot: (f64, f64), after: Picture, to: (f64, f64)) -> bool {
    let whole = |side: f64| side.round_ties_even() as i64;
    let (x, y, to_x, to_y) = (whole(spot.0), whole(spot.1), whole(to.0), whole(to.1));
    let room = |a: i64, b: i64, most: i64| a.min(b).min(most);
    let (left, right) = (room(x, to_x, 44), room(before.width as i64 - x, after.width as i64 - to_x, 44));
    let (up, down) = (room(y, to_y, 32), room(before.height as i64 - y, after.height as i64 - to_y, 32));
    if left + right < 8 || up + down < 8 || left.min(right).min(up).min(down) < 0 {
        return false;
    }
    let around = |picture: Picture, x: i64, y: i64| {
        let part = picture.part((x - left) as usize, (y - up) as usize, (x + right) as usize, (y + down) as usize);
        part.rows().flat_map(|row| row.chunks_exact(4)).map(|p| [p[0], p[1], p[2]]).collect::<Vec<_>>()
    };
    let (old, new) = (around(before, x, y), around(after, to_x, to_y));
    let mut apart = [0u32; 3];
    for (a, b) in old.iter().zip(&new) {
        (0..3).for_each(|channel| apart[channel] += u32::from(a[channel].abs_diff(b[channel])));
    }
    apart.iter().all(|sum| *sum < 10 * old.len() as u32)
}

// --- smaller pictures ------------------------------------------------------------------------------------------------

/// How to make a picture smaller: from the plain average of what lies under a new pixel, or also with what is beside it.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Average,
    Soft,
}

const ONE: i32 = 1 << 22; // the shares of the old pixels in a new one are whole numbers of this

/// For each new pixel, where the old ones begin that make it, and the share of each. The rounding is that of Pillow,
/// which the Python version uses, so that both see the same.
fn shares(old: usize, new: usize, way: Way) -> Vec<(usize, Vec<i32>)> {
    let scale = old as f64 / new as f64;
    let wide = scale.max(1.0);
    let reach = wide * if way == Way::Average { 0.5 } else { 1.0 };
    let make = |place: usize| {
        let middle = (place as f64 + 0.5) * scale;
        let first = (middle - reach + 0.5).max(0.0) as usize;
        let last = ((middle + reach + 0.5) as usize).min(old);
        let weight = |at: usize| {
            let far = (at as f64 - middle + 0.5) * (1.0 / wide);
            match way {
                Way::Average => f64::from(u8::from(far > -0.5 && far <= 0.5)),
                Way::Soft => (1.0 - far.abs()).max(0.0),
            }
        };
        let weights: Vec<f64> = (first..last).map(weight).collect();
        let all: f64 = weights.iter().sum();
        (first, weights.iter().map(|weight| (0.5 + weight / all * f64::from(ONE)) as i32).collect())
    };
    (0..new).map(make).collect()
}

/// A picture of which each pixel is N bytes, in another size.
fn resize<const N: usize>(pixels: Vec<[u8; N]>, from: (usize, usize), to: (usize, usize), way: Way) -> Vec<[u8; N]> {
    // Pillow begins with the height when that loses more than twice as much, and the rounding shows which came first.
    let down_first = to.1 < from.1 && from.1 as i64 - to.1 as i64 > 2 * (from.0 as i64 - to.0 as i64);
    if down_first {
        let pixels = resize_down(pixels, from.0, from.1, to.1, way);
        resize_across(pixels, from.0, to.0, way)
    } else {
        let pixels = resize_across(pixels, from.0, to.0, way);
        resize_down(pixels, to.0, from.1, to.1, way)
    }
}

fn add<const N: usize>(sum: &mut [i32; N], share: i32, pixel: &[u8; N]) {
    (0..N).for_each(|channel| sum[channel] += share * i32::from(pixel[channel]));
}

fn done<const N: usize>(sum: [i32; N]) -> [u8; N] {
    sum.map(|channel| (channel >> 22).clamp(0, 255) as u8)
}

fn resize_across<const N: usize>(pixels: Vec<[u8; N]>, old: usize, new: usize, way: Way) -> Vec<[u8; N]> {
    if old == new {
        return pixels;
    }
    let shares = shares(old, new, way);
    let mut made = Vec::with_capacity(pixels.len() / old * new);
    for row in pixels.chunks_exact(old) {
        for (first, all) in &shares {
            let mut sum = [ONE / 2; N];
            all.iter().zip(&row[*first..]).for_each(|(share, pixel)| add(&mut sum, *share, pixel));
            made.push(done(sum));
        }
    }
    made
}

fn resize_down<const N: usize>(pixels: Vec<[u8; N]>, wide: usize, old: usize, new: usize, way: Way) -> Vec<[u8; N]> {
    if old == new {
        return pixels;
    }
    let mut made = Vec::with_capacity(wide * new);
    let mut sums = vec![[0; N]; wide];
    for (first, all) in shares(old, new, way) {
        sums.fill([ONE / 2; N]);
        for (share, row) in all.iter().zip(pixels[first * wide..].chunks_exact(wide)) {
            sums.iter_mut().zip(row).for_each(|(sum, pixel)| add(sum, *share, pixel));
        }
        made.extend(sums.iter().map(|sum| done(*sum)));
    }
    made
}

/// 96x54 pixels, each as light as it is, from 0 to 1. Enough to see whether anything changes.
pub fn thumbnail(picture: Picture) -> Vec<f32> {
    let step = (picture.width / 480).max(1);
    let small: Vec<[u8; 1]> = picture.thin(step).flat_map(|row| light(row, step)).map(|light| [light]).collect();
    let size = (picture.width.div_ceil(step), picture.height.div_ceil(step));
    resize(small, size, (96, 54), Way::Average).iter().map(|[light]| f32::from(*light) / 255.0).collect()
}

/// How much two of them differ on average.
pub fn differ(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(a, b)| (a - b).abs()).sum::<f32>() / a.len().max(1) as f32
}

/// 96x54 numbers from 0 to 255: where a picture is full of text and edges. It is made most_wide pixels wide first.
pub fn edge_density(picture: Picture, most_wide: usize) -> Vec<u8> {
    const WIDE: usize = 384;
    const HIGH: usize = 216;
    let mut size = (picture.width, picture.height);
    let mut colors: Vec<[u8; 3]> = picture.rows().flat_map(|row| row.chunks_exact(4)).map(|p| [p[0], p[1], p[2]]).collect();
    if size.0 > most_wide {
        let high = (size.1 as f64 * (most_wide as f64 / size.0 as f64)) as usize;
        colors = resize(colors, size, (most_wide, high.max(1)), Way::Soft);
        size = (most_wide, high.max(1));
    }
    let gray: Vec<[u8; 1]> = colors.iter().flat_map(|[b, g, r]| light(&[*b, *g, *r, 0], 1).map(|light| [light]).collect::<Vec<_>>()).collect();
    let gray = resize(gray, size, (WIDE, HIGH), Way::Soft);
    let at = |x: usize, y: usize| i32::from(gray[y * WIDE + x][0]);
    let edge = |x: usize, y: usize| {
        let (across, down) = (at(x, y) - at(x.saturating_sub(1), y), at(x, y) - at(x, y.saturating_sub(1)));
        (across.abs().max(down.abs()) * 6).min(255)
    };
    let mut density = Vec::with_capacity(96 * 54);
    for y in (0..HIGH).step_by(4) {
        for x in (0..WIDE).step_by(4) {
            let cell = (0..16).map(|i| edge(x + i % 4, y + i / 4));
            let (sum, most) = cell.fold((0, 0), |(sum, most), edge| (sum + edge, most.max(edge)));
            density.push((0.7 * (f64::from(sum) / 16.0) + 0.3 * f64::from(most)) as u8);
        }
    }
    density
}
