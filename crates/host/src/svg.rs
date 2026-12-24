// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The outlines of shapes in SVG, for a pointer that draws them. Models know this language from millions of pictures, so they
//! draw far better in it than with lists of places.
//!
//! Only shapes count here. How an app paints them is up to the pen and the colour that it has.

use std::f64::consts::{FRAC_PI_2, TAU};
use std::fmt::Write;

pub type Spot = (f64, f64);

const NEAR: f64 = 0.2; // pixels that a straight piece may lie beside its curve
const MOST: usize = 400; // strokes, and
const MOST_SPOTS: usize = 40_000; // places on them

/// Every outline is one stroke, in the order in which they stand there. The error is a text for the AI.
pub fn strokes(svg: &str) -> Result<Vec<Vec<Spot>>, String> {
    let mut all = vec![];
    if !svg.contains('<') {
        all = path(svg)?; // only what would stand in d
    }
    let mut rest = svg;
    let mut groups = vec![AS_IT_IS]; // how the shapes in each group are moved, turned and sized
    while let Some(at) = rest.find('<') {
        let (tag, after) = tag(&rest[at + 1..])?;
        rest = after;
        let number = |name: &str| tag.number(name);
        let before = all.len();
        let of_group = groups.last().copied().unwrap_or(AS_IT_IS);
        let moves =
            tag.get("transform").map_or(Ok(of_group), |text| Ok::<_, String>(both(of_group, transform(text)?)))?;
        match tag.name {
            "path" => all.extend(path(tag.get("d").unwrap_or_default())?),
            "circle" => all.push(oval((number("cx")?, number("cy")?), (number("r")?, number("r")?))),
            "ellipse" => all.push(oval((number("cx")?, number("cy")?), (number("rx")?, number("ry")?))),
            "line" => all.push(vec![(number("x1")?, number("y1")?), (number("x2")?, number("y2")?)]),
            "rect" => all.push(rect(&tag)?),
            "polyline" | "polygon" => {
                let sides = Reader(tag.get("points").unwrap_or_default()).numbers()?;
                let mut spots: Vec<Spot> = sides.chunks_exact(2).map(|two| (two[0], two[1])).collect();
                spots.extend(spots.first().copied().filter(|_| tag.name == "polygon"));
                all.push(spots);
            }
            "svg" | "g" if !tag.is_empty => groups.push(moves),
            "/svg" | "/g" if groups.len() > 1 => _ = groups.pop(),
            // Whatever only says something about them.
            "svg" | "g" | "title" | "desc" | "defs" | "style" | "" => {}
            other if other.starts_with('/') => {}
            "text" | "tspan" => return Err("draw makes no letters. Use the text tool of the app and type.".into()),
            other => {
                return Err(format!(
                    "draw knows path, circle, ellipse, rect, line, polyline and polygon, not {other}."
                ));
            }
        }
        if moves != AS_IT_IS {
            let [a, b, c, d, e, f] = moves;
            for (x, y) in all[before..].iter_mut().flatten() {
                (*x, *y) = (a * *x + c * *y + e, b * *x + d * *y + f);
            }
        }
    }
    all.retain(|stroke| !stroke.is_empty());
    let is_finite = |stroke: &Vec<Spot>| stroke.iter().all(|(x, y)| x.abs() < 1e6 && y.abs() < 1e6);
    match all.len() {
        0 => Err("There is no shape in svg, such as <path d='M300 400 C320 380 360 380 380 400'/>.".into()),
        many if many > MOST || all.iter().map(Vec::len).sum::<usize>() > MOST_SPOTS => {
            Err(format!("That is too much for one step. Draw it in parts of less than {MOST} shapes."))
        }
        _ if !all.iter().all(is_finite) => Err("One of the numbers in svg makes no sense.".into()),
        _ => Ok(all),
    }
}

/// The six numbers of matrix() in SVG.
type Moves = [f64; 6];
const AS_IT_IS: Moves = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// First the second, and then the first.
fn both(first: Moves, second: Moves) -> Moves {
    let ([a, b, c, d, e, f], [g, h, i, j, k, l]) = (first, second);
    [a * g + c * h, b * g + d * h, a * i + c * j, b * i + d * j, a * k + c * l + e, b * k + d * l + f]
}

/// What stands in transform, such as "translate(300 200) rotate(-12)".
fn transform(text: &str) -> Result<Moves, String> {
    let (mut moves, mut rest) = (AS_IT_IS, text.trim());
    while !rest.is_empty() {
        let (name, after) = rest.split_once('(').ok_or_else(|| strange(rest))?;
        let (numbers, after) = after.split_once(')').ok_or_else(|| strange(rest))?;
        let numbers = Reader(numbers).numbers()?;
        let at = |n: usize| numbers.get(n).copied();
        let turned = |by: f64| {
            let (sin, cos) = by.to_radians().sin_cos();
            [cos, sin, -sin, cos, 0.0, 0.0]
        };
        let moved = |x: f64, y: f64| [1.0, 0.0, 0.0, 1.0, x, y];
        let one = match (name.trim(), at(0)) {
            ("translate", Some(x)) => moved(x, at(1).unwrap_or(0.0)),
            ("scale", Some(x)) => [x, 0.0, 0.0, at(1).unwrap_or(x), 0.0, 0.0],
            ("rotate", Some(by)) => match (at(1), at(2)) {
                (Some(x), Some(y)) => both(both(moved(x, y), turned(by)), moved(-x, -y)),
                _ => turned(by),
            },
            ("skewX", Some(by)) => [1.0, 0.0, by.to_radians().tan(), 1.0, 0.0, 0.0],
            ("skewY", Some(by)) => [1.0, by.to_radians().tan(), 0.0, 1.0, 0.0, 0.0],
            ("matrix", _) if numbers.len() == 6 => std::array::from_fn(|n| numbers[n]),
            _ => return Err(strange(rest)),
        };
        moves = both(moves, one);
        rest = after.trim_start_matches(|sign: char| sign.is_whitespace() || sign == ',');
    }
    Ok(moves)
}

struct Tag<'a> {
    name: &'a str,
    has: Vec<(&'a str, &'a str)>,
    /// It ends with "/>", so nothing stands in it.
    is_empty: bool,
}

impl<'a> Tag<'a> {
    fn get(&self, name: &str) -> Option<&'a str> {
        self.has.iter().find(|(other, _)| *other == name).map(|(_, value)| *value)
    }

    /// Without it, SVG means nothing. Units such as px stand behind some.
    fn number(&self, name: &str) -> Result<f64, String> {
        let Some(text) = self.get(name) else { return Ok(0.0) };
        Reader(text).number().ok_or_else(|| format!("{name}='{text}' is not a number."))
    }
}

/// What stands behind a "<", and the rest after its ">".
fn tag(text: &str) -> Result<(Tag<'_>, &str), String> {
    let broken = || "svg breaks off in the middle of a shape.".to_owned();
    if let Some(note) = text.strip_prefix("!--") {
        let end = note.find("-->").ok_or_else(broken)?;
        return Ok((Tag { name: "", has: vec![], is_empty: true }, &note[end + 3..]));
    }
    if text.starts_with(['/', '?', '!']) {
        let end = text.find('>').ok_or_else(broken)?;
        let name = if text.starts_with('/') { text[..end].trim_end() } else { "" };
        return Ok((Tag { name, has: vec![], is_empty: true }, &text[end + 1..]));
    }
    let is_end = |sign: char| sign.is_whitespace() || sign == '/' || sign == '>';
    let (name, mut rest) = text.split_at(text.find(is_end).ok_or_else(broken)?);
    let mut has = vec![];
    loop {
        rest = rest.trim_start_matches(|sign: char| sign.is_whitespace() || sign == '/' || sign == ',');
        if let Some(after) = rest.strip_prefix('>') {
            let is_empty = text[..text.len() - rest.len()].ends_with('/');
            return Ok((Tag { name, has, is_empty }, after));
        }
        let at = rest.find(|sign: char| is_end(sign) || sign == '=').ok_or_else(broken)?;
        let (key, after) = rest.split_at(at);
        let Some(value) = after.trim_start().strip_prefix('=').map(str::trim_start) else {
            rest = after;
            continue;
        };
        let quote = value.chars().next().filter(|sign| "'\"".contains(*sign)).ok_or_else(broken)?;
        let (value, after) = value[1..].split_once(quote).ok_or_else(broken)?;
        has.push((key, value));
        rest = after;
    }
}

/// Reads numbers as SVG allows them: "10-5.5.5" are three.
struct Reader<'a>(&'a str);

impl Reader<'_> {
    fn skip(&mut self) {
        self.0 = self.0.trim_start_matches(|sign: char| sign.is_whitespace() || sign == ',');
    }

    fn number(&mut self) -> Option<f64> {
        self.skip();
        let bytes = self.0.as_bytes();
        let is = |at: usize, some: &[u8]| bytes.get(at).is_some_and(|sign| some.contains(sign));
        let digits = |mut at: usize| {
            while bytes.get(at).is_some_and(u8::is_ascii_digit) {
                at += 1;
            }
            at
        };
        let begins = usize::from(is(0, b"+-"));
        let mut end = digits(begins);
        let mut many = end - begins;
        if is(end, b".") {
            let after = digits(end + 1);
            many += after - end - 1;
            end = after;
        }
        if many == 0 {
            return None;
        }
        if is(end, b"eE") {
            let from = end + 1 + usize::from(is(end + 1, b"+-"));
            end = if digits(from) > from { digits(from) } else { end };
        }
        let (number, rest) = self.0.split_at(end);
        self.0 = rest;
        number.parse().ok()
    }

    /// A flag of an arc can stand right before the next number: "0 01-5".
    fn flag(&mut self) -> Option<bool> {
        self.skip();
        let sign = self.0.chars().next().filter(|sign| "01".contains(*sign))?;
        self.0 = &self.0[1..];
        Some(sign == '1')
    }

    fn letter(&mut self) -> Option<char> {
        self.skip();
        let letter = self.0.chars().next().filter(char::is_ascii_alphabetic)?;
        self.0 = &self.0[1..];
        Some(letter)
    }

    fn numbers(&mut self) -> Result<Vec<f64>, String> {
        let mut all = vec![];
        while let Some(number) = self.number() {
            all.push(number);
        }
        if self.0.is_empty() { Ok(all) } else { Err(strange(self.0)) }
    }
}

fn strange(rest: &str) -> String {
    let mut text = "svg breaks off, or makes no sense, at “".to_owned();
    rest.chars().take(24).for_each(|sign| _ = text.write_char(sign));
    text + "”."
}

/// What stands in d. Each part that begins with an M is a stroke of its own.
fn path(d: &str) -> Result<Vec<Vec<Spot>>, String> {
    let (mut reader, mut all, mut now) = (Reader(d), vec![], vec![]);
    let ((mut x, mut y), mut begins): (Spot, Spot) = ((0.0, 0.0), (0.0, 0.0));
    let (mut order, mut last) = (None, None::<(char, Spot)>);
    loop {
        reader.skip();
        if reader.0.is_empty() {
            break;
        }
        if let Some(letter) = reader.letter() {
            order = Some(letter);
        }
        let Some(letter) = order else { return Err(strange(reader.0)) };
        let (kind, left) = (letter.to_ascii_uppercase(), reader.0);
        if kind == 'Z' {
            if !now.is_empty() {
                now.push(begins);
                all.push(std::mem::take(&mut now));
            }
            ((x, y), last, order) = (begins, None, None);
            continue;
        }
        let from = if letter.is_ascii_lowercase() { (x, y) } else { (0.0, 0.0) };
        let mut side = || reader.number().ok_or_else(|| strange(left));
        if kind == 'M' {
            all.extend(Some(std::mem::take(&mut now)).filter(|stroke| stroke.len() > 1));
            (x, y) = (from.0 + side()?, from.1 + side()?);
            (begins, last) = ((x, y), None);
            now.push((x, y));
            order = Some(if letter == 'm' { 'l' } else { 'L' }); // more places behind it are lines
            continue;
        }
        if now.is_empty() {
            now.push((x, y)); // after a Z it goes on from where that began
        }
        let mut spot = || -> Result<Spot, String> { Ok((from.0 + side()?, from.1 + side()?)) };
        // The other side of the last bend, so that the line goes on without a corner.
        let across =
            |of: char| last.filter(|(kind, _)| *kind == of).map_or((x, y), |(_, (a, b))| (2.0 * x - a, 2.0 * y - b));
        (x, y) = match kind {
            'L' => {
                last = None;
                spot()?
            }
            'H' => {
                last = None;
                (from.0 + side()?, y)
            }
            'V' => {
                last = None;
                (x, from.1 + side()?)
            }
            'C' | 'S' => {
                let one = if kind == 'S' { across('C') } else { spot()? };
                let (two, end) = (spot()?, spot()?);
                bend(&mut now, &[(x, y), one, two, end]);
                last = Some(('C', two));
                end
            }
            'Q' | 'T' => {
                let one = if kind == 'T' { across('Q') } else { spot()? };
                let end = spot()?;
                let part = |a: Spot, b: Spot| (a.0 + (b.0 - a.0) * 2.0 / 3.0, a.1 + (b.1 - a.1) * 2.0 / 3.0);
                bend(&mut now, &[(x, y), part((x, y), one), part(end, one), end]);
                last = Some(('Q', one));
                end
            }
            'A' => {
                let wide = (side()?.abs(), side()?.abs());
                let turned = side()?.to_radians();
                let (large, right) = (reader.flag(), reader.flag());
                let (Some(large), Some(right)) = (large, right) else { return Err(strange(left)) };
                let mut side = || reader.number().ok_or_else(|| strange(left));
                let end = (from.0 + side()?, from.1 + side()?);
                arc(&mut now, (x, y), end, wide, turned, (large, right));
                last = None;
                end
            }
            _ => return Err(format!("A path has no order called {letter}.")),
        };
        if now.last() != Some(&(x, y)) {
            now.push((x, y));
        }
    }
    all.extend(Some(now).filter(|stroke| stroke.len() > 1));
    Ok(all)
}

/// A curve of Bézier, without the place where it begins.
fn bend(to: &mut Vec<Spot>, by: &[Spot; 4]) {
    let away = |a: Spot, b: Spot, c: Spot| (a.0 - 2.0 * b.0 + c.0).hypot(a.1 - 2.0 * b.1 + c.1);
    let most = away(by[0], by[1], by[2]).max(away(by[1], by[2], by[3]));
    let steps = (0.75 * most / NEAR).sqrt().ceil().clamp(1.0, 400.0) as usize;
    to.extend((1..=steps).map(|n| {
        let t = n as f64 / steps as f64;
        let u = 1.0 - t;
        let parts = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
        let sum = |side: fn(&Spot) -> f64| by.iter().zip(parts).map(|(spot, part)| side(spot) * part).sum();
        (sum(|spot| spot.0), sum(|spot| spot.1))
    }));
}

/// How far to turn from one place on an arc to the next.
fn turn(wide: Spot) -> f64 {
    2.0 * (1.0 - (NEAR / wide.0.max(wide.1).max(NEAR)).min(1.0)).acos().max(0.02)
}

fn oval(middle: Spot, wide: Spot) -> Vec<Spot> {
    let steps = (TAU / turn(wide)).ceil().max(12.0) as usize;
    // From the top and to the right, as people do it.
    let at = |n: usize| (TAU * (n % steps) as f64 / steps as f64 - FRAC_PI_2).sin_cos();
    (0..=steps).map(at).map(|(sin, cos)| (middle.0 + wide.0.abs() * cos, middle.1 + wide.1.abs() * sin)).collect()
}

fn rect(tag: &Tag) -> Result<Vec<Spot>, String> {
    let (x, y, w, h) = (tag.number("x")?, tag.number("y")?, tag.number("width")?, tag.number("height")?);
    let (rx, ry) = (tag.number("rx")?, tag.number("ry")?);
    let (rx, ry) = (if rx > 0.0 { rx } else { ry }, if ry > 0.0 { ry } else { rx });
    let (rx, ry) = (rx.min(w / 2.0), ry.min(h / 2.0));
    if rx <= 0.0 || ry <= 0.0 {
        return Ok(vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h), (x, y)]);
    }
    let mut spots = vec![(x + rx, y)];
    let corners = [
        ((x + w - rx, y), (x + w, y + ry)),
        ((x + w, y + h - ry), (x + w - rx, y + h)),
        ((x + rx, y + h), (x, y + h - ry)),
        ((x, y + ry), (x + rx, y)),
    ];
    for (from, to) in corners {
        spots.push(from);
        arc(&mut spots, from, to, (rx, ry), 0.0, (false, true));
        spots.push(to);
    }
    Ok(spots)
}

/// An arc as SVG describes it: from here to there on an ellipse, on the long way or not, and to the right or not. Its end is
/// left to the caller.
fn arc(to: &mut Vec<Spot>, from: Spot, end: Spot, wide: Spot, turned: f64, (large, right): (bool, bool)) {
    let (mut rx, mut ry) = wide;
    if rx == 0.0 || ry == 0.0 || from == end {
        return; // a straight line
    }
    let (sin, cos) = turned.sin_cos();
    let half = ((from.0 - end.0) / 2.0, (from.1 - end.1) / 2.0);
    let (a, b) = (cos * half.0 + sin * half.1, cos * half.1 - sin * half.0);
    let too_small = (a / rx).powi(2) + (b / ry).powi(2);
    if too_small > 1.0 {
        (rx, ry) = (rx * too_small.sqrt(), ry * too_small.sqrt());
    }
    let (up, down) = ((rx * ry).powi(2) - (rx * b).powi(2) - (ry * a).powi(2), (rx * b).powi(2) + (ry * a).powi(2));
    let far = (up / down).max(0.0).sqrt() * if large == right { -1.0 } else { 1.0 };
    let (cx, cy) = (far * rx * b / ry, -far * ry * a / rx);
    let middle = (cos * cx - sin * cy + (from.0 + end.0) / 2.0, sin * cx + cos * cy + (from.1 + end.1) / 2.0);
    let angle = |x: f64, y: f64| ((y - cy) / ry).atan2((x - cx) / rx);
    let begins = angle(a, b);
    let mut all = (angle(-a, -b) - begins).rem_euclid(TAU);
    if !right {
        all -= TAU;
    }
    let steps = (all.abs() / turn((rx, ry))).ceil().max(1.0) as usize;
    to.extend((1..steps).map(|n| {
        let (sin_t, cos_t) = (begins + all * n as f64 / steps as f64).sin_cos();
        (middle.0 + rx * cos_t * cos - ry * sin_t * sin, middle.1 + rx * cos_t * sin + ry * sin_t * cos)
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(svg: &str) -> Vec<Spot> {
        let mut all = strokes(svg).unwrap_or_else(|why| panic!("{svg}: {why}"));
        assert_eq!(all.len(), 1, "{svg}");
        all.remove(0)
    }

    fn near(a: Spot, b: Spot) -> bool {
        (a.0 - b.0).hypot(a.1 - b.1) < 0.01
    }

    /// The farthest that a stroke gets from a circle.
    fn off(stroke: &[Spot], middle: Spot, radius: f64) -> f64 {
        stroke.iter().map(|(x, y)| ((x - middle.0).hypot(y - middle.1) - radius).abs()).fold(0.0, f64::max)
    }

    #[test]
    fn every_shape_is_one_stroke() {
        assert_eq!(one("<line x1='1' y1=\"2\" x2='3' y2='4'/>"), [(1.0, 2.0), (3.0, 4.0)]);
        assert_eq!(one("<polyline points='1,2 3,4 5 6'/>"), [(1.0, 2.0), (3.0, 4.0), (5.0, 6.0)]);
        assert_eq!(one("<polygon points='0 0 9 0 9 9'></polygon>").last(), Some(&(0.0, 0.0)));
        let corners = [(5.0, 6.0), (15.0, 6.0), (15.0, 26.0), (5.0, 26.0), (5.0, 6.0)];
        assert_eq!(one("<rect x='5' y='6' width='10' height='20px' fill='none'/>"), corners);
        let circle = one("<circle cx='100' cy='100' r='50'/>");
        assert!(off(&circle, (100.0, 100.0), 50.0) < 0.001 && near(circle[0], (100.0, 50.0)), "from the top");
        assert!(near(circle[0], *circle.last().unwrap()) && circle[1].0 > 100.0, "and to the right");
        let oval = one("<ellipse cx='0' cy='0' rx='100' ry='10'/>");
        assert!(oval.iter().all(|(x, y)| ((x / 100.0).powi(2) + (y / 10.0).powi(2) - 1.0).abs() < 0.001));
        let round = one("<rect x='0' y='0' width='100' height='60' rx='10'/>");
        assert!(near(round[0], (10.0, 0.0)) && near(round[0], *round.last().unwrap()));
        assert!(round.iter().all(|(x, y)| (0.0..=100.0).contains(x) && (0.0..=60.0).contains(y)));
        assert!(!round.iter().any(|spot| near(*spot, (0.0, 0.0))), "its corners are round");
    }

    #[test]
    fn shapes_can_be_moved_turned_and_sized() {
        for (svg, spots) in [
            ("<line x1='0' y1='0' x2='10' y2='0' transform='translate(5,6)'/>", [(5.0, 6.0), (15.0, 6.0)]),
            ("<line x1='0' y1='0' x2='10' y2='0' transform='translate(5 6) rotate(90)'/>", [(5.0, 6.0), (5.0, 16.0)]),
            ("<line x1='10' y1='10' x2='20' y2='10' transform='rotate(180 10 10)'/>", [(10.0, 10.0), (0.0, 10.0)]),
            ("<line x1='1' y1='1' x2='2' y2='1' transform='scale(10) , translate(1)'/>", [(20.0, 10.0), (30.0, 10.0)]),
            ("<line x1='1' y1='2' x2='3' y2='2' transform='matrix(1 0 0 -1 0 100)'/>", [(1.0, 98.0), (3.0, 98.0)]),
            (
                "<g transform='translate(100 0)'><g transform='scale(2)'><line x1='0' y1='0' x2='5' y2='0'/></g></g>",
                [(100.0, 0.0), (110.0, 0.0)],
            ),
        ] {
            let line = one(svg);
            assert!(near(line[0], spots[0]) && near(line[1], spots[1]), "{svg}: {line:?}");
        }
        // Behind a group, everything is as it was.
        let two = strokes("<g transform='scale(9)'><g/><path d='M0 0L1 0'/></g><path d='M0 0L1 0'/>").unwrap();
        assert_eq!(two, [[(0.0, 0.0), (9.0, 0.0)], [(0.0, 0.0), (1.0, 0.0)]]);
        for wrong in ["turn(5)", "rotate", "matrix(1 2)", "scale()"] {
            assert!(strokes(&format!("<circle r='5' transform='{wrong}'/>")).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_path_can_be_written_in_every_way() {
        let square = [(10.0, 10.0), (20.0, 10.0), (20.0, 20.0), (10.0, 20.0), (10.0, 10.0)];
        for d in [
            "M10 10 L20 10 L20 20 L10 20 Z",
            "M10,10 20,10 20,20 10,20z",
            "m10 10 10 0 0 10 -10 0z",
            "M10 10H20V20H10Z",
            "m10,10h10v10h-10z",
            "M1e1 10l10-0 0,10-10 .0Z",
        ] {
            assert_eq!(one(&format!("<path d='{d}'/>")), square, "{d}");
        }
        assert_eq!(one("M10 10 L20 10 L20 20 L10 20 Z"), square, "without anything around it");
        let two = strokes("<path d='M0 0 L5 5 M10 10 L15 15'/>").unwrap();
        assert_eq!(two, [[(0.0, 0.0), (5.0, 5.0)], [(10.0, 10.0), (15.0, 15.0)]]);
        // After a Z it goes on from the beginning.
        let two = strokes("<path d='M0 0 L5 0 L5 5 Z L-5 -5'/>").unwrap();
        assert_eq!((two.len(), &two[1]), (2, &vec![(0.0, 0.0), (-5.0, -5.0)]));
        assert_eq!(strokes("<path d='M1.5.5.25-3'/>").unwrap(), [[(1.5, 0.5), (0.25, -3.0)]]);
    }

    #[test]
    fn curves_stay_where_they_belong() {
        // A quarter of a circle in three languages.
        let bend = 100.0 * 0.552_284_75;
        for svg in [
            format!("<path d='M100 0 C100 {bend} {bend} 100 0 100'/>"),
            "<path d='M100 0 A100 100 0 0 1 0 100'/>".into(),
            "<path d='M100 0a100,100 0 01-100,100'/>".into(),
        ] {
            let quarter = one(&svg);
            assert!(off(&quarter, (0.0, 0.0), 100.0) < 0.05, "{svg}");
            assert!(near(quarter[0], (100.0, 0.0)) && near(*quarter.last().unwrap(), (0.0, 100.0)), "{svg}");
            // No piece of it leaves the curve by more than a part of a pixel.
            let middles: Vec<Spot> =
                quarter.windows(2).map(|p| ((p[0].0 + p[1].0) / 2.0, (p[0].1 + p[1].1) / 2.0)).collect();
            assert!(off(&middles, (0.0, 0.0), 100.0) < 2.0 * NEAR, "{svg}");
            assert!(quarter.len() < 60, "{svg}: {}", quarter.len());
        }
        // The long way round, and to the left.
        let most = one("<path d='M100 0 A100 100 0 1 0 0 100'/>");
        assert!(
            off(&most, (0.0, 0.0), 100.0) < 0.05
                && most.iter().any(|spot| near(*spot, (-100.0, 0.0)) || spot.0 < -99.0)
        );
        // One that is too small for its way grows until it fits.
        let half = one("<path d='M0 0 A1 1 0 0 1 100 0'/>");
        assert!(off(&half, (50.0, 0.0), 50.0) < 0.05 && half.iter().all(|(_, y)| *y < 0.01));
        // S and T go on without a corner.
        let wave = one("<path d='M0 0 Q50 100 100 0 T200 0'/>");
        assert!(wave.iter().any(|(_, y)| *y > 49.0) && wave.iter().any(|(_, y)| *y < -49.0));
        let wave = one("<path d='M0 0 C0 50 100 50 100 0 S200 -50 200 0'/>");
        assert!(wave.iter().any(|(_, y)| *y > 37.0) && wave.iter().any(|(_, y)| *y < -37.0));
    }

    #[test]
    fn whole_pictures_come_in_their_order() {
        let svg = "<svg viewBox='0 0 1280 720' xmlns='http://www.w3.org/2000/svg'>\n<!-- the <head> -->\n<g fill='none'>\
                   <circle cx='1' cy='1' r='1'/><path stroke='#000' d='M5 5 L6 6'/></g></svg>";
        let all = strokes(svg).unwrap();
        assert_eq!((all.len(), &all[1]), (2, &vec![(5.0, 5.0), (6.0, 6.0)]));
    }

    #[test]
    fn what_makes_no_sense_is_explained() {
        for (svg, why) in [
            ("", "There is no shape in svg"),
            ("<svg></svg>", "There is no shape in svg"),
            ("<path d=''/>", "There is no shape in svg"),
            ("<path d='M5 5 L6'/>", "at “6”"),
            ("<path d='5 5'/>", "at “5 5”"),
            ("<path d='M1 1 X5'/>", "no order called X"),
            ("<path d='M1 1 L2 2", "breaks off"),
            ("<path d=M1/>", "breaks off"),
            ("<text x='1' y='2'>Moo</text>", "makes no letters"),
            ("<image href='cow.png'/>", "not image"),
            ("<circle cx='5' cy='5' r='2' transform='bend(2)'/>", "at “bend(2)”"),
            ("<circle cx='a' cy='5' r='2'/>", "cx='a' is not a number"),
            ("<path d='M0 0 L1e300 5'/>", "makes no sense"),
        ] {
            let said = strokes(svg).expect_err(svg);
            assert!(said.contains(why), "{svg}: {said}");
        }
        let many = "<line x1='1' y1='1' x2='2' y2='2'/>".repeat(401);
        assert!(strokes(&many).unwrap_err().contains("in parts"));
    }
}
