// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The picture that a model gets, with a ruler around it.

use lightsuit_eyes::{base64, copy_of, jpeg, reduced, with_texts};
use lightsuit_sight::{Image, Picture};

const MAP_FIELDS: f64 = 16.0; // along the longer side of a picture
const MAP_PIXELS: usize = 256; // the same
const EDGE: usize = 18; // of the ruler
pub const PLAIN_PIXELS: usize = 512; // the same as MAP_PIXELS, for a model that can point at a place by itself

/// A picture with a ruler around it, so that a model can name a place in it, such as C7.
pub struct Map {
    picture: Image,
    ruler: bool,
    pub(crate) columns: Vec<String>,
    pub(crate) rows: Vec<String>,
}

impl Map {
    pub fn new(picture: Picture) -> Map {
        let longer = picture.width.max(picture.height) as f64;
        let fields = |side: usize| (MAP_FIELDS * side as f64 / longer).round_ties_even().max(1.0) as u8;
        Map {
            picture: copy_of(picture),
            ruler: true,
            columns: (0..fields(picture.width)).map(|i| char::from(b'A' + i).to_string()).collect(),
            rows: (1..=fields(picture.height)).map(|i| i.to_string()).collect(),
        }
    }

    /// Photo in Python: without a ruler, for a question about all of it. So it stays larger.
    pub fn photo(picture: Picture) -> Map {
        Map { ruler: false, ..Map::new(picture) }
    }

    pub(crate) fn width(&self) -> f64 {
        self.picture.width as f64
    }

    pub(crate) fn height(&self) -> f64 {
        self.picture.height as f64
    }

    /// Left, top, width and height of a field that find() has named, in pixels of the picture. All zero for any other name.
    pub fn field(&self, name: &str) -> (f64, f64, f64, f64) {
        let (width, height) = (self.width() / self.columns.len() as f64, self.height() / self.rows.len() as f64);
        let at = |names: &[String], name: &str| names.iter().position(|other| other == name);
        let place = name.split_at_checked(1).and_then(|(x, y)| at(&self.columns, x).zip(at(&self.rows, y)));
        place.map_or((0.0, 0.0, 0.0, 0.0), |(x, y)| (x as f64 * width, y as f64 * height, width, height))
    }

    /// The picture itself, made small.
    pub(crate) fn small(&self, longest: usize) -> Image {
        let scale = (longest as f64 / self.width().max(self.height())).min(1.0);
        let side = |side: f64| (side * scale).round_ties_even().max(1.0) as usize;
        reduced(self.picture.view(), side(self.width()), side(self.height()))
    }

    /// The picture made small, with letters above and below and numbers on both sides.
    pub(crate) fn sheet(&self) -> Image {
        if !self.ruler {
            return self.small(PLAIN_PIXELS);
        }
        let small = self.small(MAP_PIXELS);
        let (width, height) = (small.width + 2 * EDGE, small.height + 2 * EDGE);
        let mut pixels = vec![[255; 4]; width * height];
        for (y, row) in small.view().rows().enumerate() {
            pixels[(EDGE + y) * width + EDGE..][..row.len()].copy_from_slice(row);
        }
        let (edge, mut marks) = (EDGE as f64, Vec::new());
        let across = (&self.columns, small.width as f64, small.height as f64, true);
        let down = (&self.rows, small.height as f64, small.width as f64, false);
        for (names, side, other, is_across) in [across, down] {
            for (i, name) in names.iter().enumerate() {
                let along = edge + (i as f64 + 0.5) * side / names.len() as f64;
                for off in [edge / 2.0, edge + other + edge / 2.0] {
                    let (x, y) = if is_across { (along, off) } else { (off, along) };
                    marks.push((x, y, name.as_str()));
                }
            }
        }
        with_texts(Picture::new(pixels.as_flattened(), width, height), &marks)
    }

    /// The sheet as a file, in base64. The smaller, the sooner the answer.
    pub(crate) fn packed(&self) -> String {
        base64(&jpeg(self.sheet().view(), 70))
    }
}
