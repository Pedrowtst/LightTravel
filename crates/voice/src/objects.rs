// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Finds things such as "all red squares" in a picture of the screen, without a model. From objects.py.

use lightsuit_sight::Picture;
use serde_json::{Value, json};

/// The picture is made at most this large first.
pub const SIZE: (usize, usize) = (768, 512);

/// The middle of each colour on a circle of 256, and how far around it still counts.
fn hue_of(color: &str) -> (i32, i32) {
    match color {
        "red" => (0, 12),
        "orange" => (20, 8),
        "yellow" => (42, 12),
        "green" => (85, 28),
        "cyan" => (128, 13),
        "blue" => (157, 15),
        "purple" => (193, 18),
        _ => (229, 15), // pink
    }
}

/// Hue, saturation and value as Pillow has them, with its rounding.
fn hsv([b, g, r, _]: [u8; 4]) -> [i32; 3] {
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    if most == least {
        return [0, 0, most.into()];
    }
    let range = f32::from(most - least);
    let [red, green, blue] = [r, g, b].map(|channel| f64::from(f32::from(most - channel) / range));
    let hue = if r == most {
        f64::from((blue as f32) - (green as f32))
    } else if g == most {
        2.0 + red - blue
    } else {
        4.0 + green - red
    };
    let hue = ((f64::from(hue as f32) / 6.0 + 1.0) % 1.0) as f32;
    let byte = |share: f32| (f64::from(share) * 255.0) as i32;
    [byte(hue).clamp(0, 255), byte(range / f32::from(most)).clamp(0, 255), most.into()]
}

/// A connected part: left, top, right, bottom, and how many pixels it has.
type Region = (usize, usize, usize, usize, usize);

/// Joins the runs of a row with those above that they touch, but not across a corner. So things that stand close
/// together stay apart. Nothing when there are far too many.
fn regions(mask: &[bool], wide: usize) -> Vec<Region> {
    let (mut found, mut above, mut count): (Vec<Option<Region>>, Vec<(usize, usize, usize)>, _) = (vec![], vec![], 0);
    for (y, row) in mask.chunks_exact(wide).enumerate() {
        let (mut here, mut at) = (vec![], 0);
        while let Some(start) = row[at..].iter().position(|cell| *cell).map(|more| at + more) {
            at = row[start..].iter().position(|cell| !cell).map_or(wide, |more| start + more);
            count += 1;
            if count > 6000 {
                return vec![];
            }
            let touches: Vec<usize> = above.iter().filter(|run| start < run.1 && run.0 < at).map(|run| run.2).collect();
            let root = touches.iter().copied().min().unwrap_or(found.len());
            let mut whole = (start, y, at, y + 1, at - start);
            for part in touches.iter().filter_map(|touched| found[*touched].take()) {
                let (left, top, right, _, size) = part;
                whole = (whole.0.min(left), whole.1.min(top), whole.2.max(right), y + 1, whole.4 + size);
            }
            for run in above.iter_mut().chain(&mut here).filter(|run| touches.contains(&run.2)) {
                run.2 = root;
            }
            if root == found.len() {
                found.push(None);
            }
            found[root] = Some(whole);
            here.push((start, at, root));
        }
        above = here;
    }
    found.into_iter().flatten().collect()
}

/// A circle around each of them, as items of draw_on_screen. The picture has at most SIZE.
pub fn locate(picture: Picture, (color, kind): (&str, &str)) -> Vec<Value> {
    let (hue, limit) = hue_of(color);
    let has_color = |pixel: &[u8; 4]| {
        let [h, s, v] = hsv(*pixel);
        let apart = (h - hue).abs();
        apart.min(256 - apart) <= limit && s >= 98 && v >= 100
    };
    let mask: Vec<bool> = picture.all().map(has_color).collect();
    let (w, h) = (picture.width as f64, picture.height as f64);
    let mut items = vec![];
    for (x, y, x2, y2, size) in regions(&mask, picture.width) {
        let (width, height) = ((x2 - x) as f64, (y2 - y) as f64);
        let (ratio, fraction) = (width / height, size as f64 / (width * height));
        let fits = match kind {
            "button" => (1.35..=9.0).contains(&ratio) && 10.0 <= height && height <= h * 0.18 && fraction >= 0.62,
            "rectangle" => fraction >= 0.86,
            "square" => (0.85..=1.17).contains(&ratio) && fraction >= 0.90,
            _ => (0.85..=1.17).contains(&ratio) && (0.68..=0.85).contains(&fraction),
        };
        if fits && width.min(height) >= 8.0 && width * height <= w * h * 0.18 {
            let middle = (500.0 * (x + x2) as f64 / w, 500.0 * (y + y2) as f64 / h);
            let size = ((1000.0 * (width + 10.0) / w).min(1000.0), (1000.0 * (height + 9.0) / h).min(1000.0));
            items.push((middle, size));
        }
    }
    if items.len() > 12 {
        return vec![]; // it was asked for all of them, so never quietly for some
    }
    items.sort_by(|((x, y), _), ((x2, y2), _)| (y, x).partial_cmp(&(y2, x2)).unwrap());
    items.iter().map(|((x, y), (w, h))| json!({"shape": "circle", "x": x, "y": y, "w": w, "h": h})).collect()
}

#[cfg(test)]
pub mod tests {
    use lightsuit_sight::Image;

    use super::*;

    /// Draws what make.py has drawn: boxes with left, top, right and bottom, and discs with their middle and radius.
    fn draw(scene: &Value) -> Image {
        let [wide, high] = [0, 1].map(|i| scene["size"][i].as_u64().unwrap() as usize);
        let mut pixels = vec![[250u8, 250, 250, 255]; wide * high];
        for shape in scene["shapes"].as_array().unwrap() {
            let n: Vec<i64> = shape.as_array().unwrap()[1..].iter().map(|n| n.as_i64().unwrap()).collect();
            let (color, box_) =
                ([n[n.len() - 1], n[n.len() - 2], n[n.len() - 3], 255].map(|c| c as u8), shape[0] == "box");
            for (i, pixel) in pixels.iter_mut().enumerate() {
                let (x, y) = ((i % wide) as i64, (i / wide) as i64);
                if (box_ && n[0] <= x && x < n[2] && n[1] <= y && y < n[3])
                    || (!box_ && (x - n[0]).pow(2) + (y - n[1]).pow(2) <= n[2].pow(2))
                {
                    *pixel = color;
                }
            }
        }
        Image::new(pixels.as_flattened().to_vec(), wide, high)
    }

    #[test]
    fn it_finds_the_same_things_as_in_python() {
        let expected: Value = serde_json::from_str(include_str!("../tests/expected/objects.json")).unwrap();
        for case in expected["hsv"].as_array().unwrap() {
            let n = |i: usize| case[i].as_i64().unwrap() as i32;
            assert_eq!(hsv([n(2) as u8, n(1) as u8, n(0) as u8, 0]), [n(3), n(4), n(5)], "{case}");
        }
        for scene in expected["scenes"].as_array().unwrap() {
            let picture = draw(scene);
            for case in scene["found"].as_array().unwrap() {
                let request = (case[0].as_str().unwrap(), case[1].as_str().unwrap());
                // Both read by the same reader, which is a hair off in the last digit.
                let found: Value = serde_json::from_str(&json!(locate(picture.view(), request)).to_string()).unwrap();
                assert_eq!(found, case[2], "{request:?} in {}", scene["shapes"]);
            }
        }
    }
}
