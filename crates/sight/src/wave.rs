// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! How well a sample fits every place of a picture, worked out for all places at once by way of waves.
//!
//! A picture can be taken apart into waves, by the fast Fourier transform. To move the sample over all places and add
//! up the products each time is, for waves, a single multiplication of each. That takes the same time whatever is in the
//! picture. So it is for pictures in which nearly every place looks a little like the sample, such as a sky.

/// Columns that are worked on together, in a room of their own. In the table their rows would lie so regularly apart that
/// they push each other out of the quick memory of the processor.
const TOGETHER: usize = 16;

type Strip = Vec<[f64; TOGETHER]>;

/// Complex numbers in rows and columns.
#[derive(Clone, Default)]
struct Table {
    real: Vec<f64>,
    imaginary: Vec<f64>,
    rows: usize,
    columns: usize,
}

/// One turn around the circle, cut into as many steps as there are rows.
fn turns(rows: usize) -> Vec<(f64, f64)> {
    (0..rows / 2)
        .map(|step| (-std::f64::consts::TAU * step as f64 / rows as f64).sin_cos())
        .map(|(sin, cos)| (cos, sin))
        .collect()
}

/// Two rows of a strip become their sum and their difference.
#[inline(always)]
fn pair(
    real: &mut Strip,
    imaginary: &mut Strip,
    upper: usize,
    lower: usize,
    step: impl Fn(&mut f64, &mut f64, &mut f64, &mut f64),
) {
    let (a, b) = real.split_at_mut(lower);
    let (c, d) = imaginary.split_at_mut(lower);
    let (a, b, c, d) = (&mut a[upper], &mut b[0], &mut c[upper], &mut d[0]);
    for lane in 0..TOGETHER {
        step(&mut a[lane], &mut b[lane], &mut c[lane], &mut d[lane]);
    }
}

/// Takes every column apart into its waves. They come in another order, which back() expects.
fn forth(real: &mut Strip, imaginary: &mut Strip, turns: &[(f64, f64)]) {
    let rows = real.len();
    let mut long = rows;
    while long > 1 {
        for start in (0..rows).step_by(long) {
            for k in 0..long / 2 {
                let (cos, sin) = turns[k * (rows / long)];
                pair(real, imaginary, start + k, start + k + long / 2, |a, b, c, d| {
                    let (real, imaginary) = (*a - *b, *c - *d);
                    (*a, *c) = (*a + *b, *c + *d);
                    (*b, *d) = (real * cos - imaginary * sin, real * sin + imaginary * cos);
                });
            }
        }
        long /= 2;
    }
}

/// Puts every column together again, as many times larger as there are rows.
fn back(real: &mut Strip, imaginary: &mut Strip, turns: &[(f64, f64)]) {
    let rows = real.len();
    let mut long = 2;
    while long <= rows {
        for start in (0..rows).step_by(long) {
            for k in 0..long / 2 {
                let (cos, sin) = turns[k * (rows / long)];
                pair(real, imaginary, start + k, start + k + long / 2, |a, b, c, d| {
                    let (real, imaginary) = (*b * cos + *d * sin, *d * cos - *b * sin);
                    (*b, *d) = (*a - real, *c - imaginary);
                    (*a, *c) = (*a + real, *c + imaginary);
                });
            }
        }
        long *= 2;
    }
}

impl Table {
    fn new(rows: usize, columns: usize) -> Self {
        Table { real: vec![0.0; rows * columns], imaginary: vec![0.0; rows * columns], rows, columns }
    }

    /// Does this to all columns, and writes each of them as a row. Done twice, all rows were columns once.
    fn turn_over(&self, into: &mut Table, strips: &mut (Strip, Strip), work: impl Fn(&mut Strip, &mut Strip)) {
        let (real, imaginary) = strips;
        real.resize(self.rows, [0.0; TOGETHER]);
        imaginary.resize(self.rows, [0.0; TOGETHER]);
        for left in (0..self.columns).step_by(TOGETHER) {
            let many = TOGETHER.min(self.columns - left);
            for (strip, all) in [(&mut *real, &self.real), (&mut *imaginary, &self.imaginary)] {
                for (strip, row) in strip.iter_mut().zip(all.chunks_exact(self.columns)) {
                    strip[..many].copy_from_slice(&row[left..left + many]);
                }
            }
            work(real, imaginary);
            for (strip, all) in [(&*real, &mut into.real), (&*imaginary, &mut into.imaginary)] {
                for (lane, row) in all[left * self.rows..].chunks_exact_mut(self.rows).take(many).enumerate() {
                    row.iter_mut().zip(strip).for_each(|(number, strip)| *number = strip[lane]);
                }
            }
        }
    }
}

/// A sample as waves, for parts of a picture of one size.
pub struct Waves {
    pub rows: usize,
    pub columns: usize,
    across: Vec<(f64, f64)>,
    down: Vec<(f64, f64)>,
    sample: Table,
}

/// Room to work in.
#[derive(Default)]
pub struct Desk {
    there: Table,
    over: Table,
    strips: (Strip, Strip),
}

impl Desk {
    fn new(rows: usize, columns: usize) -> Self {
        Desk { there: Table::new(rows, columns), over: Table::new(columns, rows), strips: Default::default() }
    }

    /// Where the numbers go before fit(), and what comes out: one picture in the first list, and another in the second.
    pub fn begin(&mut self, waves: &Waves) -> (&mut [f64], &mut [f64]) {
        if (self.there.rows, self.there.columns) != (waves.rows, waves.columns) {
            *self = Desk::new(waves.rows, waves.columns);
        }
        (&mut self.there.real, &mut self.there.imaginary)
    }

    pub fn results(&self) -> [&[f64]; 2] {
        [&self.there.real, &self.there.imaginary]
    }

    fn both(&mut self, across: impl Fn(&mut Strip, &mut Strip), down: impl Fn(&mut Strip, &mut Strip)) {
        self.there.turn_over(&mut self.over, &mut self.strips, down);
        self.over.turn_over(&mut self.there, &mut self.strips, across);
    }
}

impl Waves {
    /// How many steps of work it is, and the rows and columns of the parts for which it is the fewest.
    pub fn cost(width: usize, height: usize, places: (usize, usize)) -> (usize, usize, usize) {
        let cost = |rows: usize, columns: usize| {
            let parts = places.1.div_ceil(rows - height + 1) * places.0.div_ceil(columns - width + 1);
            (parts * rows * columns * (rows * columns).ilog2() as usize, rows, columns)
        };
        let sizes = |least: usize| (0..3).map(move |more| least.max(2).next_power_of_two() << more);
        sizes(height).flat_map(|rows| sizes(width).map(move |columns| cost(rows, columns))).min().unwrap_or((
            usize::MAX,
            2,
            2,
        ))
    }

    /// For a sample of this size, and pictures that have so many places for it.
    pub fn new(sample: &[f64], width: usize, places: (usize, usize)) -> Self {
        let (_, rows, columns) = Self::cost(width, sample.len() / width, places);
        let mut desk = Desk::new(rows, columns);
        for (row, sample) in desk.there.real.chunks_exact_mut(columns).zip(sample.chunks_exact(width)) {
            row[..width].copy_from_slice(sample);
        }
        let (across, down) = (turns(columns), turns(rows));
        desk.both(|a, b| forth(a, b, &across), |a, b| forth(a, b, &down));
        Waves { rows, columns, across, down, sample: desk.there }
    }

    /// The sum of all products of the sample with what lies under it, for each place in both pictures.
    pub fn fit(&self, desk: &mut Desk) {
        desk.both(|a, b| forth(a, b, &self.across), |a, b| forth(a, b, &self.down));
        let one = 1.0 / (self.rows * self.columns) as f64;
        let sample = self.sample.real.iter().zip(&self.sample.imaginary);
        for ((a, b), (c, d)) in desk.there.real.iter_mut().zip(&mut desk.there.imaginary).zip(sample) {
            // With the sample the other way round, which makes it a comparison.
            (*a, *b) = ((*a * c + *b * d) * one, (*b * c - *a * d) * one);
        }
        desk.both(|a, b| back(a, b, &self.across), |a, b| back(a, b, &self.down));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waves_say_the_same_as_adding_up() {
        let mut chance = 7u64;
        let mut next = || {
            chance = chance.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (chance >> 40) as f64 / 1000.0 - 8000.0
        };
        let (width, height) = (5, 3);
        let sample: Vec<f64> = (0..width * height).map(|_| next()).collect();
        let waves = Waves::new(&sample, width, (40, 30));
        let mut desk = Desk::default();
        let (first, second) = desk.begin(&waves);
        first.iter_mut().chain(second).for_each(|number| *number = next());
        let pictures = desk.results().map(<[f64]>::to_vec);
        waves.fit(&mut desk);
        for (picture, result) in pictures.iter().zip(desk.results()) {
            for (y, x) in (0..=waves.rows - height).flat_map(|y| (0..=waves.columns - width).map(move |x| (y, x))) {
                let under = (0..width * height).map(|n| picture[(y + n / width) * waves.columns + x + n % width]);
                let sum: f64 = under.zip(&sample).map(|(a, b)| a * b).sum();
                assert!((sum - result[y * waves.columns + x]).abs() < 1e-3, "at {x},{y}");
            }
        }
    }
}
