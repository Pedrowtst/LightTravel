// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The way of a line that is drawn. way_along() in hands.py.

use crate::Step;

const PICTURE_S: f64 = 0.017; // most apps take in one place of the mouse for each picture they draw
const LINE_PX: f64 = 30.0; // between two places on a straight way,
const CURVE_PX: f64 = 9.0; // and on a curve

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
