// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The way of a line that is drawn.

use crate::Step;

const PICTURE_S: f64 = 0.017; // most apps take in one place of the mouse for each picture they draw
const LINE_PX: f64 = 30.0; // between two places on a straight way,
const CURVE_PX: f64 = 9.0; // and on a curve
const BESIDE_PX: f64 = 0.35; // so far a piece of a finished line may lie beside it. With 0.6, eyes had corners

/// A way along a finished line, which is made of many short pieces. As fast as it stays round: its places lie far apart on a
/// large arc, and close together on a small one.
pub fn way_through(line: &[(f64, f64)]) -> Vec<Step> {
    let whole = |(x, y): (f64, f64), pause: f64| (x.round_ties_even() as i32, y.round_ties_even() as i32, pause);
    let far = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1);
    // How far a place lies beside the straight piece from a to b.
    let beside = |p: (f64, f64), a: (f64, f64), b: (f64, f64)| {
        let (side, long) = ((b.0 - a.0, b.1 - a.1), far(a, b).powi(2));
        let t = if long > 0.0 { ((p.0 - a.0) * side.0 + (p.1 - a.1) * side.1) / long } else { 0.0 };
        far(p, (a.0 + side.0 * t.clamp(0.0, 1.0), a.1 + side.1 * t.clamp(0.0, 1.0)))
    };
    let Some(&first) = line.first() else { return vec![] };
    let (mut way, mut at) = (vec![whole(first, 0.0)], 0);
    while at + 1 < line.len() {
        let fits = |to: &usize| line[at + 1..*to].iter().all(|p| beside(*p, line[at], line[*to]) <= BESIDE_PX);
        let to = (at + 1..line.len()).take_while(fits).last().unwrap_or(at + 1);
        let (a, b) = (line[at], line[to]);
        let steps = (far(a, b) / LINE_PX).ceil().max(1.0) as usize;
        way.extend((1..=steps).map(|n| {
            let t = n as f64 / steps as f64;
            let place = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            whole(place, if n == 1 || n == steps { PICTURE_S } else { PICTURE_S / 2.0 })
        }));
        at = to;
    }
    way
}

/// A way through all these places, for draw(): straight from one to the next, or in a curve.
///
/// Each place comes with the seconds before it. A corner gets a picture of its own, because an app
/// that takes in only the last place for each picture would cut it off.
pub fn way_along(points: &[(f64, f64)], curve: bool) -> Vec<Step> {
    let whole = |(x, y): (f64, f64), pause: f64| (x.round_ties_even() as i32, y.round_ties_even() as i32, pause);
    let far = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1);
    let Some(&first) = points.first() else { return vec![] };
    let (mut way, last) = (vec![whole(first, 0.0)], points.len() - 1);
    let closed = points.len() > 2 && far(first, points[last]) < 1.5;
    for i in 0..last {
        let (a, b) = (points[i], points[i + 1]);
        let before = if i > 0 {
            points[i - 1]
        } else if closed {
            points[last - 1]
        } else {
            a
        };
        let after = if i + 2 <= last {
            points[i + 2]
        } else if closed {
            points[1]
        } else {
            b
        };
        let steps = (far(a, b) / if curve { CURVE_PX } else { LINE_PX }).ceil().max(1.0) as usize;
        for n in 1..=steps {
            let t = n as f64 / steps as f64;
            // Through every point, in the direction of its two neighbours (Catmull-Rom).
            let bend = |p: f64, q: f64, r: f64, s: f64| {
                0.5 * (2.0 * q
                    + (r - p) * t
                    + (2.0 * p - 5.0 * q + 4.0 * r - s) * t.powi(2)
                    + (3.0 * q - p - 3.0 * r + s) * t.powi(3))
            };
            let at = if curve {
                (bend(before.0, a.0, b.0, after.0), bend(before.1, a.1, b.1, after.1))
            } else {
                (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
            };
            way.push(whole(at, if curve || n == 1 || n == steps { PICTURE_S } else { PICTURE_S / 2.0 }));
        }
    }
    way
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_finished_line_is_drawn_as_fast_as_it_stays_round() {
        let circle = |radius: f64| -> Vec<(f64, f64)> {
            let at = |n: usize| (n as f64 * std::f64::consts::TAU / 720.0).sin_cos();
            (0..=720).map(at).map(|(sin, cos)| (500.0 + radius * cos, 500.0 + radius * sin)).collect()
        };
        for (radius, least, most) in [(200.0, 0.4, 1.2), (100.0, 0.3, 0.8), (10.0, 0.08, 0.25)] {
            let (way, line) = (way_through(&circle(radius)), circle(radius));
            let seconds: f64 = way.iter().map(|step| step.2).sum();
            assert!((least..most).contains(&seconds), "{radius}: {seconds} s");
            assert_eq!((way[0].0, way[0].1), (way.last().unwrap().0, way.last().unwrap().1), "it is closed");
            // Each of its places lies on the circle, and so does nearly all between them.
            for pair in way.windows(2) {
                let middle = (f64::from(pair[0].0 + pair[1].0) / 2.0, f64::from(pair[0].1 + pair[1].1) / 2.0);
                let away = line.iter().map(|p| (p.0 - middle.0).hypot(p.1 - middle.1)).fold(f64::INFINITY, f64::min);
                assert!(away < BESIDE_PX + 1.0, "{radius}: {away}");
            }
        }
        // Corners stay corners, and a straight line is quick.
        let way = way_through(&[(0.0, 0.0), (600.0, 0.0), (600.0, 90.0)]);
        assert!(way.iter().any(|step| (step.0, step.1) == (600, 0)) && way.len() == 24);
        assert!(way.iter().map(|step| step.2).sum::<f64>() < 0.3);
        assert_eq!((way_through(&[]).len(), way_through(&[(5.0, 5.0)]).len()), (0, 1));
    }
}
