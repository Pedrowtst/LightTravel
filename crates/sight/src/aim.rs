// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Where exactly to click, when a model has only named a field of a picture.

use crate::colors::made_of;
use crate::mask::Patch;
use crate::picture::{Picture, apart};

const NEAR: u8 = 24; // a colour and its shades are one thing
const AROUND: f64 = 2.0; // so many fields on each side count, because a thing is rarely larger than that
const BESIDE: f64 = 0.5; // so far around the field a thing may lie that is meant
const LEAST: f64 = 0.03; // of a field. Whatever is smaller is no thing, but a letter or a speck

/// The thing that is meant by a field whose middle is nothing but ground: a flat button across the border of two fields, a
/// small ball in the corner of one, or else what lies right beside it. The place belongs to that thing. Nothing when the middle
/// is good enough.
///
/// A model that names a field knows what it means, and only roughly where that is. Measured on 24 December 2026: of 20 times,
/// Sonnet 5.6 named the field with the middle of a button 14 times, and one above or below it 6 times.
/// field: left, top, width and height.
pub fn aim(picture: Picture, (left, top, width, height): (f64, f64, f64, f64)) -> Option<(f64, f64)> {
    let within = |side: f64, most: usize| (side.round().max(0.0) as usize).min(most);
    let (from_x, from_y) =
        (within(left - AROUND * width, picture.width), within(top - AROUND * height, picture.height));
    let (to_x, to_y) = (left + (1.0 + AROUND) * width, top + (1.0 + AROUND) * height);
    let around = picture.part(from_x, from_y, within(to_x, picture.width), within(to_y, picture.height));
    // From here on, everything is as far from the corner of that part.
    let (left, top) = (within(left - from_x as f64, around.width), within(top - from_y as f64, around.height));
    let (right, bottom) = (within(left as f64 + width, around.width), within(top as f64 + height, around.height));
    if right <= left || bottom <= top {
        return None;
    }
    let (x, y) = ((left + right) / 2, (top + bottom) / 2);
    let (here, least) = (around.color(x, y), LEAST * ((right - left) * (bottom - top)) as f64);
    let all = made_of(around, NEAR, least);
    let reaches_across = |patch: &Patch| {
        (patch.left == 0 && patch.right == around.width) || (patch.top == 0 && patch.bottom == around.height)
    };
    let is_here = |patch: &Patch| (patch.left..patch.right).contains(&x) && (patch.top..patch.bottom).contains(&y);
    let is_ground = all.iter().any(|(color, patches)| {
        apart(*color, here) <= NEAR && patches.iter().any(|patch| is_here(patch) && reaches_across(patch))
    });
    if !is_ground {
        return None;
    }
    // What of each thing lies in the field, or else beside it.
    let largest = |left: usize, top: usize, right: usize, bottom: usize| {
        let parts = all.iter().filter(|(color, _)| apart(*color, here) > NEAR).flat_map(|(color, patches)| {
            patches.iter().filter(|patch| !reaches_across(patch)).filter_map(move |patch| {
                let (l, t) = (patch.left.max(left), patch.top.max(top));
                let (r, b) = (patch.right.min(right), patch.bottom.min(bottom));
                let size = r.saturating_sub(l) * b.saturating_sub(t);
                (size as f64 >= least).then_some((size, *color, (l, t, r, b)))
            })
        });
        parts.max_by_key(|(size, ..)| *size)
    };
    let (wide, high) = ((BESIDE * width) as usize, (BESIDE * height) as usize);
    let beside = || largest(left.saturating_sub(wide), top.saturating_sub(high), right + wide, bottom + high);
    let (_, color, (l, t, r, b)) = largest(left, top, right, bottom).or_else(beside)?;
    // The middle of it, or whatever of that thing is nearest to there.
    let (x, y) = ((l + r) / 2, (t + b) / 2);
    let places = (t..b).flat_map(|y| (l..r).map(move |x| (x, y)));
    let (x, y) = places
        .filter(|(x, y)| apart(around.color(*x, *y), color) <= NEAR)
        .min_by_key(|(at_x, at_y)| at_x.abs_diff(x).pow(2) + at_y.abs_diff(y).pow(2))?;
    Some(((from_x + x) as f64, (from_y + y) as f64))
}
