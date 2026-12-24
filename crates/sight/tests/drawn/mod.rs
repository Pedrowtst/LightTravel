// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Pictures that the tests draw for themselves. The same ones every time, to the last pixel.
#![allow(dead_code)] // each test needs only some of it

use std::sync::Arc;

use lighttravel_sight::{Image, Picture, Rgb};

pub const GROUND: Rgb = (20, 20, 20);
pub const BLUE: Rgb = (51, 153, 255);
pub const RED: Rgb = (220, 40, 40);

/// Letters of three by five squares: each digit is a row, and each of its three bits a square.
const LETTERS: &str = "0:75557 1:26227 2:71747 3:71717 4:55711 5:74717 6:74757 7:71111 8:75757 9:75717 A:25755 B:65656 C:34443 D:65556 \
    E:74647 F:74644 G:34553 H:55755 I:72227 J:11152 K:55655 L:44447 M:57755 N:65555 O:25552 P:65644 Q:25563 R:65655 S:34216 T:72222 \
    U:55557 V:55552 W:55775 X:55255 Y:55222 Z:71247 ::02020";

/// A picture of one colour, to draw on.
#[derive(Clone)]
pub struct Canvas {
    pub pixels: Vec<u8>,
    pub width: usize,
    pub height: usize,
}

impl Canvas {
    pub fn new(width: usize, height: usize) -> Self {
        let mut canvas = Canvas { pixels: vec![255; width * height * 4], width, height };
        canvas.fill(0, 0, width, height, GROUND);
        canvas
    }

    pub fn dot(&mut self, x: usize, y: usize, (r, g, b): Rgb) {
        if x < self.width && y < self.height {
            self.pixels[(y * self.width + x) * 4..][..3].copy_from_slice(&[b, g, r]);
        }
    }

    pub fn fill(&mut self, x: usize, y: usize, wide: usize, high: usize, color: Rgb) -> &mut Self {
        (0..wide * high).for_each(|n| self.dot(x + n % wide, y + n / wide, color));
        self
    }

    pub fn disc(&mut self, x: usize, y: usize, side: usize, color: Rgb) -> &mut Self {
        self.ring(x, y, side, side, color)
    }

    /// thick: how much of it, from the outside.
    pub fn ring(&mut self, x: usize, y: usize, side: usize, thick: usize, color: Rgb) -> &mut Self {
        let inside = (side as i64 - 2 * thick as i64).max(0);
        for n in 0..side * side {
            let far = |at: usize| (2 * at as i64 + 1 - side as i64).pow(2);
            let far = far(n % side) + far(n / side);
            if far <= (side * side) as i64 && (far > inside * inside || inside == 0) {
                self.dot(x + n % side, y + n / side, color);
            }
        }
        self
    }

    /// size: that of one square of a letter.
    pub fn words(&mut self, mut x: usize, y: usize, size: usize, text: &str, color: Rgb) -> &mut Self {
        for letter in text.chars() {
            let rows =
                LETTERS.split_whitespace().find(|known| known.starts_with(letter)).map_or("", |known| &known[2..]);
            for (row, bits) in rows.bytes().enumerate() {
                for column in (0..3).filter(|column| (bits - b'0') >> (2 - column) & 1 == 1) {
                    self.fill(x + column * size, y + row * size, size, size, color);
                }
            }
            x += size * if letter == ' ' { 2 } else { 4 };
        }
        self
    }

    /// Every pixel a little lighter or darker, always in the same way.
    pub fn grain(&mut self) -> &mut Self {
        let mut chance = 1u32;
        for channel in &mut self.pixels {
            chance = chance.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *channel ^= (chance >> 30) as u8;
        }
        self
    }

    pub fn view(&self) -> Picture<'_> {
        Picture::new(&self.pixels, self.width, self.height)
    }

    pub fn image(&self) -> Arc<Image> {
        Arc::new(Image::new(self.pixels.clone(), self.width, self.height))
    }
}

/// Numbers that look like chance.
pub struct Chance(pub u64);

impl Chance {
    pub fn below(&mut self, most: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % most
    }

    pub fn of<T: Clone>(&mut self, some: &[T]) -> T {
        some[self.below(some.len())].clone()
    }

    fn color(&mut self) -> Rgb {
        let any = [0; 3].map(|_| self.below(256) as u8);
        self.of(&[BLUE, RED, (60, 200, 90), (250, 250, 250), GROUND, any.into()])
    }
}

/// One colour, or one that turns into another, or noise.
fn ground(chance: &mut Chance, (width, height): (usize, usize)) -> Canvas {
    let (mut canvas, kind, a, b) = (Canvas::new(width, height), chance.below(10), chance.color(), chance.color());
    let across = chance.below(2) == 0;
    for n in 0..width * height {
        let (x, y) = (n % width, n / width);
        let (at, all) = if across { (x, width) } else { (y, height) };
        let mix = |a: u8, b: u8| ((usize::from(a) * (all - at) + usize::from(b) * at) / all) as u8;
        canvas.dot(
            x,
            y,
            match kind {
                0..6 => a,
                6..9 => (mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2)),
                _ => [0; 3].map(|_| 100 + chance.below(16) as u8).into(),
            },
        );
    }
    canvas
}

/// Shapes in a few colours, some of them half outside, and some words.
fn game(chance: &mut Chance, size: (usize, usize)) -> Canvas {
    let (mut canvas, colors) = (ground(chance, size), [0; 4].map(|_| chance.color()));
    for _ in 0..chance.below(30) {
        let (x, y, color) = (chance.below(size.0), chance.below(size.1), chance.of(&colors));
        let (wide, high) = chance.of(&[(1, 1), (3, 2), (16, 16), (40, 40), (90, 24), (200, 6), (7, 120)]);
        match chance.below(4) {
            0 => canvas.fill(x, y, wide, high, color),
            1 => canvas.disc(x, y, wide.min(high), color),
            2 => canvas.ring(x, y, wide.max(high) / 2 + 1, 3, color),
            _ => canvas.words(x, y, 1 + wide % 4, chance.of(&["SCORE: 1200", "START", "X", "LEVEL 3"]), color),
        };
    }
    canvas
}

/// Nearly every place looks a little like every other one, such as in a sky or in a pattern.
fn unkind(chance: &mut Chance, size: (usize, usize)) -> Canvas {
    let (mut canvas, kind) = (Canvas::new(size.0, size.1), chance.below(4));
    for n in 0..size.0 * size.1 {
        let (x, y) = (n % size.0, n / size.0);
        let light = match kind {
            0 => x * 250 / size.0,
            1 => (x + 2 * y) * 250 / (size.0 + 2 * size.1),
            2 => (x / 8 + y / 8) % 2 * 200,
            _ => (x * x / 97 + y * y / 61) % 251,
        };
        canvas.dot(x, y, (light as u8, (light * 9 / 10) as u8, (light * 8 / 10) as u8));
    }
    canvas.grain();
    canvas
}

/// The same things a little further on in each picture. Some come, some go, and there is a score.
fn moving(chance: &mut Chance, size: (usize, usize), many: usize) -> Vec<Canvas> {
    let ground = ground(chance, size);
    let things: Vec<_> = (0..2 + chance.below(5))
        .map(|_| {
            let place = (
                chance.below(size.0),
                chance.below(size.1),
                chance.of(&[(24, 24), (60, 14), (40, 70), (34, 34), (9, 9)]),
            );
            let way = (chance.of(&[0, 0, 2, 9, 40]), chance.of(&[0, 0, 3, 8]), chance.below(many));
            (place, way, (chance.of(&[0, 0, 2]), chance.of(&[99, 99, 3])), chance.color(), chance.below(4))
        })
        .collect();
    let picture = |n: usize| {
        let mut canvas = ground.clone();
        for ((x, y, (wide, high)), (right, down, begins), (comes, goes), color, shape) in &things {
            if (*comes..*goes).contains(&n) {
                let far = n.saturating_sub(*begins);
                let (x, y) = (x + right * far, y + down * far);
                match shape {
                    0 | 1 => canvas.fill(x, y, *wide, *high, *color).fill(x + 2, y + 2, 4, 4, (255, 255, 255)),
                    2 => canvas.disc(x, y, *wide, *color),
                    _ => canvas.ring(x, y, *wide, 4, *color),
                };
            }
        }
        canvas.words(8, 4, 2, &format!("SCORE: {}", n / 2 * 10), (255, 204, 0));
        canvas.grain();
        canvas
    };
    (0..many).map(picture).collect()
}

/// Two pictures of each size, of which the second is a little different, then two that are hard, and then six and six that
/// follow each other.
pub fn pictures(seed: u64) -> Vec<Arc<Image>> {
    let (mut chance, mut all) = (Chance(seed), vec![]);
    for sizes in [
        &[(1, 1), (2, 3), (7, 5), (33, 17)][..],
        &[(96, 54), (97, 55), (200, 150)],
        &[(301, 171), (320, 240), (480, 270)],
    ] {
        let size = chance.of(sizes);
        let canvas = game(&mut chance, size);
        let mut other = canvas.clone();
        let (from, more) = (chance.below(size.0 * size.1), chance.of(&[8, 24, 32, 255]));
        other.pixels[from * 4..]
            .chunks_exact_mut(4)
            .for_each(|pixel| pixel[..3].iter_mut().for_each(|channel| *channel ^= more));
        all.extend([canvas, other]);
    }
    all.extend([(240, 160), (321, 183)].map(|size| unkind(&mut chance, size)));
    all.extend([(320, 200), (400, 300)].into_iter().flat_map(|size| moving(&mut chance, size, 6)));
    all.iter().map(Canvas::image).collect()
}
