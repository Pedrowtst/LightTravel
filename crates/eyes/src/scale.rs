// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Pictures in another size, to the last bit as Pillow makes them, because what models see was measured with those.
//!
//! lightsuit-sight has the first half of this for itself. When it lends that out, it can go from here.

use lightsuit_sight::{Image, Picture, Pixel};

/// How the pixels of a picture become those of another size.
#[derive(Clone, Copy, PartialEq)]
pub enum Way {
    /// BOX: the plain average of what lies under a new pixel.
    Average,
    /// BILINEAR: also what is beside it, but less of that.
    Soft,
}

/// Its pixels one after the other. In whole rows, because one by one takes thirty times as long.
pub(crate) fn pixels_of(picture: Picture) -> Vec<Pixel> {
    let mut pixels = Vec::with_capacity(picture.width * picture.height);
    picture.rows().for_each(|row| pixels.extend_from_slice(row));
    pixels
}

/// The same as Image::of() in lightsuit-sight, as long as that one goes from pixel to pixel.
pub fn copy_of(picture: Picture) -> Image {
    Image::new(pixels_of(picture).into_flattened(), picture.width, picture.height)
}

/// resize() in Pillow.
pub fn resized(picture: Picture, wide: usize, high: usize, way: Way) -> Image {
    let span = (picture.width as f32, picture.height as f32);
    resize(pixels_of(picture), (picture.width, picture.height), span, (wide, high), way)
}

/// resize() with BOX and a reducing_gap of 2: first whole blocks of pixels, and then the rest of the way.
pub fn reduced(picture: Picture, wide: usize, high: usize) -> Image {
    let block = |old: usize, new: usize| ((old as f64 / new as f64 / 2.0) as usize).max(1);
    let (across, down) = (block(picture.width, wide), block(picture.height, high));
    let from = (picture.width.div_ceil(across), picture.height.div_ceil(down));
    let mut pixels = Vec::with_capacity(from.0 * from.1);
    for top in (0..picture.height).step_by(down) {
        let (rows, mut sums) = (top..picture.height.min(top + down), vec![[0u32; 4]; from.0]);
        for row in rows.clone().map(|y| picture.row(y)) {
            for (sum, pixels) in sums.iter_mut().zip(row.chunks(across)) {
                pixels.iter().for_each(|pixel| (0..4).for_each(|i| sum[i] += u32::from(pixel[i])));
            }
        }
        for (x, sum) in sums.into_iter().enumerate() {
            let many = (rows.len() * across.min(picture.width - x * across)) as u32;
            pixels.push(sum.map(|sum| (((sum + many / 2) * ((1 << 24) / many)) >> 24) as u8));
        }
    }
    let span = (picture.width as f32 / across as f32, picture.height as f32 / down as f32);
    resize(pixels, from, span, (wide, high), Way::Average)
}

/// span: how many of the old pixels the new picture stands for, which can end within one. As exact as in Pillow.
fn resize(pixels: Vec<Pixel>, from: (usize, usize), span: (f32, f32), to: (usize, usize), way: Way) -> Image {
    if pixels.is_empty() || to.0 * to.1 == 0 {
        return Image::new(vec![0; to.0 * to.1 * 4], to.0, to.1); // nothing can be made of nothing
    }
    // It begins with the height when that loses more than twice as much, and the rounding shows which came first.
    let down_first = to.1 < from.1 && from.1 as i64 - to.1 as i64 > 2 * (from.0 as i64 - to.0 as i64);
    let (across, down) = (Shares::new(from.0, span.0, to.0, way), Shares::new(from.1, span.1, to.1, way));
    let pixels = if down_first {
        across.across(down.down(pixels, from.0), from.0)
    } else {
        down.down(across.across(pixels, from.0), to.0)
    };
    Image::new(pixels.into_flattened(), to.0, to.1)
}

const ONE: i32 = 1 << 22; // the shares of the old pixels in a new one are whole numbers of this
const HALF: u32 = 11; // bits. A share has 23, which the usual wide instructions cannot multiply, so it is cut in two

/// For each new pixel, where the old ones begin that make it, and the share of each.
struct Shares {
    first: Vec<usize>,
    all: Vec<i32>, // as many for each of them, the last ones can be nothing
    many: usize,
    same: bool, // nothing is to be done
}

impl Shares {
    fn new(old: usize, span: f32, new: usize, way: Way) -> Shares {
        let scale = f64::from(span) / new as f64;
        let wide = scale.max(1.0);
        let reach = wide * if way == Way::Average { 0.5 } else { 1.0 };
        let middle = |place: usize| (place as f64 + 0.5) * scale;
        let begin = |place| (middle(place) - reach + 0.5).max(0.0) as usize;
        let end = |place| ((middle(place) + reach + 0.5) as usize).min(old);
        let many = (0..new).map(|place| end(place) - begin(place)).max().unwrap_or(0);
        let same = old == new && span == old as f32;
        let mut shares = Shares { first: Vec::with_capacity(new), all: vec![0; new * many], many, same };
        for (place, all) in shares.all.chunks_exact_mut(many.max(1)).enumerate() {
            let (middle, begin, end) = (middle(place), begin(place), end(place));
            let weight = |at: usize| {
                let far = (at as f64 - middle + 0.5) * (1.0 / wide);
                match way {
                    Way::Average => f64::from(u8::from(far > -0.5 && far <= 0.5)),
                    Way::Soft => (1.0 - far.abs()).max(0.0),
                }
            };
            let sum: f64 = (begin..end).map(weight).sum();
            let first = begin.min(old - many); // so that there are always as many
            shares.first.push(first);
            for at in begin..end {
                all[at - first] = (0.5 + weight(at) / sum * f64::from(ONE)) as i32;
            }
        }
        shares
    }

    fn iter(&self) -> impl Iterator<Item = (usize, &[i32])> {
        self.first.iter().copied().zip(self.all.chunks_exact(self.many))
    }

    fn across(&self, pixels: Vec<Pixel>, old: usize) -> Vec<Pixel> {
        if self.same {
            return pixels;
        }
        let new = self.first.len();
        in_bands(pixels.len() / old, new, |first_row, band| {
            for (made, row) in band.chunks_exact_mut(new).zip(pixels[first_row * old..].chunks_exact(old)) {
                for (made, (first, all)) in made.iter_mut().zip(self.iter()) {
                    let mut sum = Sum::default();
                    all.iter().zip(&row[first..first + self.many]).for_each(|(share, pixel)| sum.add(*share, pixel));
                    *made = sum.done();
                }
            }
        })
    }

    fn down(&self, pixels: Vec<Pixel>, wide: usize) -> Vec<Pixel> {
        if self.same {
            return pixels;
        }
        in_bands(self.first.len(), wide, |first_row, band| {
            let mut sums = vec![Sum::default(); wide];
            for (made, (first, all)) in band.chunks_exact_mut(wide).zip(self.iter().skip(first_row)) {
                sums.fill(Sum::default());
                for (share, row) in all.iter().zip(pixels[first * wide..].chunks_exact(wide)) {
                    sums.iter_mut().zip(row).for_each(|(sum, pixel)| sum.add(*share, pixel));
                }
                made.iter_mut().zip(&sums).for_each(|(made, sum)| *made = sum.done());
            }
        })
    }
}

/// A sum of pixels, each with its share.
#[derive(Clone, Copy, Default)]
struct Sum([i32; 4], [i32; 4]);

impl Sum {
    #[inline(always)]
    fn add(&mut self, share: i32, pixel: &Pixel) {
        let (upper, lower) = (i32::from((share >> HALF) as i16), i32::from((share & ((1 << HALF) - 1)) as i16));
        (0..4).for_each(|channel| self.0[channel] += upper * i32::from(pixel[channel]));
        (0..4).for_each(|channel| self.1[channel] += lower * i32::from(pixel[channel]));
    }

    #[inline(always)]
    fn done(&self) -> Pixel {
        std::array::from_fn(|i| (((self.0[i] << HALF) + self.1[i] + ONE / 2) >> 22).clamp(0, 255) as u8)
    }
}

/// Makes bands of rows, each in a thread of its own, when there is enough of it.
fn in_bands(rows: usize, wide: usize, work: impl Fn(usize, &mut [Pixel]) + Sync) -> Vec<Pixel> {
    let mut made = vec![[0; 4]; rows * wide];
    let threads = std::thread::available_parallelism().map_or(1, usize::from).min(8).min(made.len() / 100_000 + 1);
    let each = rows.div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        let work = &work;
        let mut bands = made.chunks_mut(each * wide.max(1)).enumerate();
        let own = bands.next();
        bands.for_each(|(n, band)| drop(scope.spawn(move || work(n * each, band))));
        own.into_iter().for_each(|(n, band)| work(n * each, band));
    });
    made
}
