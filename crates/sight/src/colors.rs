// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The colours that a picture is made of.

use crate::mask::{Patch, Runs};
use crate::picture::{Picture, Pixel, Rgb, apart, number};

const FAR: u8 = 90; // of 255, and a colour is not one that an AI has only guessed a little wrong
const SHADE: u8 = 14; // closer than this, nobody would tell two apart
const NOTHING: u32 = u32::MAX;

/// How many pixels have each colour.
struct Colors {
    all: Vec<(u32, u32)>,   // each colour as one number, and how often it is there
    table: Vec<(u32, u32)>, // a colour, and where it is in all, by its own number
}

impl Colors {
    fn new() -> Self {
        Colors { all: Vec::new(), table: vec![(NOTHING, NOTHING); 1 << 12] }
    }

    fn slot(&self, color: u32) -> usize {
        let mask = self.table.len() - 1;
        let mut at = (color.wrapping_mul(0x9E37_79B1) >> 8) as usize & mask;
        while self.table[at].0 != color && self.table[at].0 != NOTHING {
            at = (at + 1) & mask;
        }
        at
    }

    /// Which one it is.
    fn add(&mut self, color: u32, often: u32) -> u32 {
        let slot = self.slot(color);
        let (_, mut which) = self.table[slot];
        if which != NOTHING {
            self.all[which as usize].1 += often;
            return which;
        }
        which = self.all.len() as u32;
        self.table[slot] = (color, which);
        self.all.push((color, often));
        if self.all.len() * 2 > self.table.len() {
            self.table = vec![(NOTHING, NOTHING); self.table.len() * 4];
            for which in 0..self.all.len() {
                let color = self.all[which].0;
                let slot = self.slot(color);
                self.table[slot] = (color, which as u32);
            }
        }
        which
    }

    /// Those that fill the most, each with how many pixels have it or one that looks the same.
    fn main(&self, most: usize, pixels: usize) -> Vec<(Rgb, u32)> {
        let mut order: Vec<(std::cmp::Reverse<u32>, u32)> =
            self.all.iter().map(|(color, often)| (std::cmp::Reverse(*often), *color)).collect();
        if order.len() > 400 {
            order.select_nth_unstable(400);
            order.truncate(400);
        }
        order.sort_unstable(); // of equal ones, the darker red first
        let mut found: Vec<(Rgb, u32)> = Vec::new();
        for (often, color) in order {
            let color = rgb(color);
            // The edge of something, or a shade that nobody would tell apart.
            if let Some(known) = found.iter_mut().find(|(known, _)| apart(*known, color) < SHADE) {
                known.1 += often.0;
            } else if found.len() < 3 * most {
                found.push((color, often.0));
            }
        }
        found.retain(|(_, often)| *often as usize >= (pixels / 5000).max(24));
        found.sort_by_key(|(_, often)| std::cmp::Reverse(*often));
        found.truncate(most);
        found
    }
}

fn rgb(color: u32) -> Rgb {
    ((color >> 16) as u8, (color >> 8) as u8, color as u8)
}

/// Goes through the runs of equal pixels in a row: the colour of each, where it begins, and where it ends.
fn equal_runs(row: &[Pixel], mut run: impl FnMut(u32, usize, usize)) {
    let mut start = 0;
    while start < row.len() {
        let pixel = row[start];
        let mut end = start + 1;
        if row.get(end) == Some(&pixel) {
            end += 8 * row[end..].as_chunks::<8>().0.iter().take_while(|many| **many == [pixel; 8]).count();
            end += row[end..].iter().take_while(|one| **one == pixel).count();
        }
        run(number(&pixel) as u32, start, end);
        start = end;
    }
}

/// The colours that fill the most of a picture, exactly, each with its share.
pub fn main_colors(picture: Picture, most: usize) -> Vec<(Rgb, f64)> {
    let mut colors = Colors::new();
    picture.rows().for_each(|row| {
        equal_runs(row, |color, start, end| {
            colors.add(color, (end - start) as u32);
        })
    });
    let pixels = picture.width * picture.height;
    colors.main(most, pixels).into_iter().map(|(color, often)| (color, f64::from(often) / pixels as f64)).collect()
}

/// The main colours of a picture and the patches that have them. Each pixel counts for one of them only.
pub fn made_of(picture: Picture, near: u8, least: f64) -> Vec<(Rgb, Vec<Patch>)> {
    // Which colour each run of equal pixels has, and where it ends.
    let (mut colors, mut all, mut rows): (_, Vec<(u32, u32)>, _) =
        (Colors::new(), Vec::new(), Vec::with_capacity(picture.height));
    for row in picture.rows() {
        equal_runs(row, |color, start, end| all.push((colors.add(color, (end - start) as u32), end as u32)));
        rows.push(all.len());
    }
    let main = colors.main(12, picture.width * picture.height);
    let label = |color: Rgb| {
        let away = main.iter().enumerate().map(|(i, (main, _))| (apart(*main, color), i)).min();
        away.filter(|(away, _)| *away <= near).map_or(NOTHING, |(_, i)| i as u32)
    };
    let labels: Vec<u32> = colors.all.iter().map(|(color, _)| label(rgb(*color))).collect();
    let (mut runs, mut from) = (Runs::default(), 0);
    for row in rows {
        let mut start = 0;
        for (color, end) in &all[from..row] {
            let label = labels[*color as usize];
            if label != NOTHING {
                runs.add(start, *end as usize, label);
            }
            start = *end as usize;
        }
        runs.end_row();
        from = row;
    }
    let found = runs.patches(main.len(), least);
    main.into_iter().map(|(color, _)| color).zip(found).collect()
}

/// The exact colour in a picture that comes closest to this one, unless it is far from it.
///
/// A colour that only a few pixels have is an edge between two others, and does not count. It looks at every second
/// pixel of every second row.
pub fn nearest_color(picture: Picture, wanted: Rgb, least: u32) -> Option<Rgb> {
    let mut colors = Colors::new();
    let mut thin = Vec::with_capacity(picture.width.div_ceil(2));
    for row in picture.rows().step_by(2) {
        thin.clear();
        thin.extend(row.chunks(2).map(|both| both[0]));
        equal_runs(&thin, |color, start, end| {
            colors.add(color, (end - start) as u32);
        });
    }
    let enough = colors.all.iter().filter(|(_, often)| *often >= least);
    let (away, best) = enough.map(|(color, _)| (apart(rgb(*color), wanted), *color)).min()?;
    (away < FAR).then_some(rgb(best))
}
