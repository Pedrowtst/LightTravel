// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! A picture, the colour of a place in it, and whether two places look the same.

/// Blue, green, red, and one byte that does not count.
pub type Pixel = [u8; 4];

/// Rows of pixels. It can be a part of a larger picture.
#[derive(Clone, Copy)]
pub struct Picture<'a> {
    pixels: &'a [Pixel],
    pub width: usize,
    pub height: usize,
    row: usize, // pixels from the beginning of one row to that of the next
}

pub type Rgb = (u8, u8, u8);

impl<'a> Picture<'a> {
    /// All pixels, row by row, as four bytes each.
    pub fn new(pixels: &'a [u8], width: usize, height: usize) -> Self {
        assert_eq!(pixels.len(), width * height * 4, "four bytes for each pixel");
        Picture { pixels: pixels.as_chunks().0, width, height, row: width }
    }

    /// The part from left and top up to right and bottom, as far as there is one.
    pub fn part(&self, left: usize, top: usize, right: usize, bottom: usize) -> Picture<'a> {
        let (right, bottom) = (right.min(self.width), bottom.min(self.height));
        let (left, top) = (left.min(right), top.min(bottom));
        let (width, height) = (right - left, bottom - top);
        if width * height == 0 {
            return Picture { pixels: &[], width, height, row: 0 }; // it can still have rows, with nothing in them
        }
        let pixels = &self.pixels[top * self.row + left..(bottom - 1) * self.row + right];
        Picture { pixels, width, height, row: self.row }
    }

    pub fn row(&self, y: usize) -> &'a [Pixel] {
        &self.pixels[y * self.row..y * self.row + self.width]
    }

    pub fn rows(&self) -> impl Iterator<Item = &'a [Pixel]> + use<'a> {
        let picture = *self;
        (0..self.height).map(move |y| picture.row(y))
    }

    /// Every pixel, row by row.
    pub fn all(&self) -> impl Iterator<Item = &'a Pixel> + use<'a> {
        self.rows().flatten()
    }

    pub fn color(&self, x: usize, y: usize) -> Rgb {
        let [b, g, r, _] = self.row(y)[x];
        (r, g, b)
    }
}

/// A picture that has its own pixels.
pub struct Image {
    pixels: Vec<u8>,
    pub width: usize,
    pub height: usize,
}

impl Image {
    /// All pixels, row by row, as four bytes each.
    pub fn new(pixels: Vec<u8>, width: usize, height: usize) -> Self {
        assert_eq!(pixels.len(), width * height * 4, "four bytes for each pixel");
        Image { pixels, width, height }
    }

    /// A copy. It is made in whole rows, because one pixel after the other takes ten times as long.
    pub fn of(picture: Picture) -> Self {
        let mut pixels = Vec::with_capacity(picture.width * picture.height);
        picture.rows().for_each(|row| pixels.extend_from_slice(row));
        Image::new(pixels.into_flattened(), picture.width, picture.height)
    }

    /// Every second pixel of every second row.
    pub fn half_of(picture: Picture) -> Self {
        let (width, height) = (picture.width.div_ceil(2), picture.height.div_ceil(2));
        let mut pixels: Vec<Pixel> = Vec::with_capacity(width * height);
        picture.rows().step_by(2).for_each(|row| pixels.extend(row.iter().step_by(2)));
        Image::new(pixels.into_flattened(), width, height)
    }

    pub fn view(&self) -> Picture<'_> {
        Picture::new(&self.pixels, self.width, self.height)
    }
}

/// A pixel as one number, without the byte that does not count.
#[inline(always)]
pub(crate) fn number(pixel: &Pixel) -> i32 {
    i32::from_le_bytes(*pixel) & 0xFF_FFFF
}

/// Such as "#1f7ae0".
pub fn name((r, g, b): Rgb) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// How far two colours are apart, in the channel where that is the most.
pub fn apart(a: Rgb, b: Rgb) -> u8 {
    a.0.abs_diff(b.0).max(a.1.abs_diff(b.1)).max(a.2.abs_diff(b.2))
}

/// How light a pixel is, from 0 to 255.
fn light(pixel: &Pixel) -> [u8; 1] {
    let pixel = number(pixel);
    [(((pixel >> 16) * 19595 + (pixel >> 8 & 255) * 38470 + (pixel & 255) * 7471 + 0x8000) >> 16) as u8]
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
    let around = |x: i64, y: i64| [x - left, y - up, x + right, y + down].map(|side| side as usize);
    let [old, new] = [(before, around(x, y)), (after, around(to_x, to_y))]
        .map(|(picture, [left, top, right, bottom])| picture.part(left, top, right, bottom));
    let mut apart = [0; 3];
    for (a, b) in old.all().zip(new.all()) {
        (0..3).for_each(|channel| apart[channel] += usize::from(a[channel].abs_diff(b[channel])));
    }
    apart.iter().all(|sum| *sum < 10 * old.width * old.height)
}

// --- smaller pictures ------------------------------------------------------------------------------------------------

/// How to make a picture smaller: from the plain average of what lies under a new pixel, or also with what is beside it.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Average,
    Soft,
}

const ONE: i32 = 1 << 22; // the shares of the old pixels in a new one are whole numbers of this

/// For each new pixel, where the old ones begin that make it, and the share of each.
struct Shares {
    first: Vec<usize>,
    all: Vec<i32>, // as many for each of them, the last ones can be nothing
    many: usize,
}

impl Shares {
    /// The rounding is that of Pillow, so that what was measured before 0.6 still means the same.
    fn new(old: usize, new: usize, way: Way) -> Shares {
        let scale = old as f64 / new as f64;
        let wide = scale.max(1.0);
        let reach = wide * if way == Way::Average { 0.5 } else { 1.0 };
        let many = (reach.ceil() as usize * 2 + 1).min(old);
        let mut shares = Shares { first: Vec::with_capacity(new), all: vec![0; new * many], many };
        for (place, all) in shares.all.chunks_exact_mut(many).enumerate() {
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
            let sum: f64 = (first..last).map(weight).sum();
            let first = first.min(old - many); // so that there are always as many
            shares.first.push(first);
            for (at, share) in (first..last).zip(all) {
                let weight = if at < (middle - reach + 0.5).max(0.0) as usize { 0.0 } else { weight(at) };
                *share = (0.5 + weight / sum * f64::from(ONE)) as i32;
            }
        }
        shares
    }

    fn iter(&self) -> impl Iterator<Item = (usize, &[i32])> {
        self.first.iter().copied().zip(self.all.chunks_exact(self.many))
    }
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

/// A sum of pixels, each with its share. A share has 23 bits, which the usual wide instructions cannot multiply. So it is
/// cut into two halves, and both sums are put together at the end.
#[derive(Clone, Copy)]
struct Sum<const N: usize>([i32; N], [i32; N]);

const HALF: u32 = 11; // bits

impl<const N: usize> Sum<N> {
    #[inline(always)]
    fn add(&mut self, share: i32, pixel: &[u8; N]) {
        let (upper, lower) = (i32::from((share >> HALF) as i16), i32::from((share & ((1 << HALF) - 1)) as i16));
        (0..N).for_each(|channel| self.0[channel] += upper * i32::from(pixel[channel]));
        (0..N).for_each(|channel| self.1[channel] += lower * i32::from(pixel[channel]));
    }

    #[inline(always)]
    fn done(&self) -> [u8; N] {
        std::array::from_fn(|channel| {
            (((self.0[channel] << HALF) + self.1[channel] + ONE / 2) >> 22).clamp(0, 255) as u8
        })
    }
}

/// Does something for bands of rows, each in a thread of its own, when there is enough of it.
fn in_bands<const N: usize>(made: &mut [[u8; N]], wide: usize, work: impl Fn(usize, &mut [[u8; N]]) + Sync) {
    let rows = made.len() / wide;
    let threads = std::thread::available_parallelism().map_or(1, usize::from).min(8).min(made.len() / 100_000 + 1);
    let each = rows.div_ceil(threads).max(1);
    let mut bands = made.chunks_mut(each * wide).enumerate();
    let own = bands.next();
    std::thread::scope(|scope| {
        let work = &work;
        bands.for_each(|(n, band)| drop(scope.spawn(move || work(n * each, band))));
        own.into_iter().for_each(|(n, band)| work(n * each, band));
    });
}

fn resize_across<const N: usize>(pixels: Vec<[u8; N]>, old: usize, new: usize, way: Way) -> Vec<[u8; N]> {
    if old == new {
        return pixels;
    }
    let shares = Shares::new(old, new, way);
    let mut made = vec![[0; N]; pixels.len() / old * new];
    in_bands(&mut made, new, |first_row, band| {
        for (made, row) in band.chunks_exact_mut(new).zip(pixels[first_row * old..].chunks_exact(old)) {
            for (made, (first, all)) in made.iter_mut().zip(shares.iter()) {
                let mut sum = Sum([0; N], [0; N]);
                all.iter().zip(&row[first..first + shares.many]).for_each(|(share, pixel)| sum.add(*share, pixel));
                *made = sum.done();
            }
        }
    });
    made
}

fn resize_down<const N: usize>(pixels: Vec<[u8; N]>, wide: usize, old: usize, new: usize, way: Way) -> Vec<[u8; N]> {
    if old == new {
        return pixels;
    }
    let shares = Shares::new(old, new, way);
    let mut made = vec![[0; N]; wide * new];
    in_bands(&mut made, wide, |first_row, band| {
        let mut sums = vec![Sum([0; N], [0; N]); wide];
        for (made, (first, all)) in band.chunks_exact_mut(wide).zip(shares.iter().skip(first_row)) {
            sums.fill(Sum([0; N], [0; N]));
            for (share, row) in all.iter().zip(pixels[first * wide..].chunks_exact(wide)) {
                sums.iter_mut().zip(row).for_each(|(sum, pixel)| sum.add(*share, pixel));
            }
            made.iter_mut().zip(&sums).for_each(|(made, sum)| *made = sum.done());
        }
    });
    made
}

/// 96x54 pixels, each as light as it is, from 0 to 1. Enough to see whether anything changes.
pub fn thumbnail(picture: Picture) -> Vec<f32> {
    let step = (picture.width / 480).max(1);
    let size = (picture.width.div_ceil(step), picture.height.div_ceil(step));
    let mut small: Vec<[u8; 1]> = Vec::with_capacity(size.0 * size.1);
    picture.rows().step_by(step).for_each(|row| small.extend(row.chunks(step).map(|some| light(&some[0]))));
    resize(small, size, (96, 54), Way::Average).iter().map(|[light]| f32::from(*light) / 255.0).collect()
}

/// How much two of them differ on average.
pub fn differ(a: &[f32], b: &[f32]) -> f64 {
    a.iter().zip(b).map(|(a, b)| f64::from((a - b).abs())).sum::<f64>() / a.len().max(1) as f64
}

/// 96x54 numbers from 0 to 255: where a picture is full of text and edges. It is made most_wide pixels wide first.
pub fn edge_density(picture: Picture, most_wide: usize) -> Vec<u8> {
    const WIDE: usize = 384;
    const HIGH: usize = 216;
    let mut size = (picture.width, picture.height);
    let mut colors: Vec<Pixel> = Vec::with_capacity(size.0 * size.1);
    picture.rows().for_each(|row| colors.extend_from_slice(row));
    if size.0 > most_wide {
        let high = (size.1 as f64 * (most_wide as f64 / size.0 as f64)) as usize;
        colors = resize(colors, size, (most_wide, high.max(1)), Way::Soft);
        size = (most_wide, high.max(1));
    }
    let gray: Vec<[u8; 1]> = colors.iter().map(light).collect();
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
