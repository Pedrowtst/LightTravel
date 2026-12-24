// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What is written in a picture, for whoever has to decide by it.

use std::collections::HashMap;

use lighttravel_eyes::Item;
use lighttravel_sight::{Image, Picture};

use crate::{Scene, alike};

const BESIDE: (f64, f64) = (110.0, 28.0); // pixels around a place, within which the words say what a click there does

/// What was read last beside a place, with the place where that part begins.
#[derive(Default)]
pub struct Beside(Option<((usize, usize), Image, Vec<Item>)>);

impl Beside {
    /// The words within reach of a place. They say what a click there does.
    pub fn read(&mut self, scene: &dyn Scene, image: Picture, x: f64, y: f64) -> Result<String, String> {
        let (across, down) = BESIDE;
        let corner = [(x, across), (y, down)].map(|(place, near)| (place.trunc() - 2.0 * near).max(0.0) as usize);
        let end = [(x, across), (y, down)].map(|(place, near)| (place.trunc() + 2.0 * near).max(0.0) as usize);
        let (corner, part) = ((corner[0], corner[1]), image.part(corner[0], corner[1], end[0], end[1]));
        if !self.0.as_ref().is_some_and(|(last, before, _)| *last == corner && alike(before.view(), part)) {
            self.0 = Some((corner, Image::of(part), scene.read(part)?));
        }
        let near = |item: &&Item| {
            let (wide, high) = (item.width / 2.0, item.height / 2.0);
            (corner.0 as f64 + item.left + wide - x).abs() < across + wide
                && (corner.1 as f64 + item.top + high - y).abs() < down + high
        };
        let there = self.0.iter().flat_map(|(.., items)| items).filter(near);
        Ok(there.map(|item| &*item.text).collect::<Vec<_>>().join(" "))
    }
}

/// Gives every item a name of its own, and writes them down the way they are placed.
pub fn lay_out(found: &[Item]) -> (Vec<(String, Item)>, String) {
    let name = |item: &Item| {
        let text = item.text.split_whitespace().collect::<Vec<_>>().join(" ");
        text.chars().take(100).collect::<String>().trim().to_string()
    };
    let mut often: HashMap<String, usize> = HashMap::new();
    found.iter().for_each(|item| *often.entry(name(item)).or_default() += 1);
    let mut sorted: Vec<&Item> = found.iter().collect();
    sorted.sort_by_key(|item| item.middle().1);
    let (mut lines, mut last): (Vec<Vec<&Item>>, i32) = (Vec::new(), 0);
    for item in sorted {
        let y = item.middle().1;
        if lines.is_empty() || f64::from(y - last) > 0.6 * item.height {
            lines.push(Vec::new());
            last = y;
        }
        lines.last_mut().into_iter().for_each(|line| line.push(item));
    }
    let (mut names, mut seen): (Vec<(String, Item)>, HashMap<String, usize>) = Default::default();
    let mut rows = Vec::new();
    for mut line in lines {
        line.sort_by(|a, b| a.left.total_cmp(&b.left));
        let mut row = Vec::new();
        for item in line {
            let mut name = name(item);
            if often[&name] > 1 {
                let count = seen.entry(name.clone()).or_default();
                *count += 1;
                name = format!("{name} ({count})");
            }
            match names.iter_mut().find(|(known, _)| *known == name) {
                Some((_, there)) => *there = item.clone(),
                None => names.push((name.clone(), item.clone())),
            }
            row.push(name);
        }
        rows.push(row.join(" | "));
    }
    (names, rows.join("\n"))
}
