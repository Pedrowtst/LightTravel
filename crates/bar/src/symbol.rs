// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The symbol: a drop of glass that a ray of light travels through. Here is where it is, where its ray points, and how much
//! its light is alive. What it looks like is in glass.hlsl.
//!
//! It comes from where the person has pressed, or from where it lives on the taskbar, and it goes back there. On its way it
//! flies in a curve, and the faster it is, the longer it gets, as a drop does.

use std::f64::consts::{FRAC_PI_4, TAU};

use crate::glass::Stone;
use crate::motion::Spring;

pub const HALF: f64 = 22.0; // of its width, in units
const SMALL: f64 = 7.0; // and where it lives
const COMES_S: f64 = 0.34;
const GOES_S: f64 = 0.36;
const WAITS_S: f64 = 0.09; // until the glass under it has folded away
const ROUND_S: f64 = 2.6; // for one turn while it thinks

/// A way through the air, on a curve.
#[derive(Clone, Copy, Debug)]
struct Flight {
    from: (f64, f64),
    over: (f64, f64),
    to: (f64, f64),
    half: (f64, f64),
    /// How far it is, from 0 to 1. Below 0 it waits.
    at: f64,
    lasts: f64,
    comes: bool,
}

#[derive(Clone, Debug)]
pub struct Symbol {
    scale: f64,
    x: Spring,
    y: Spring,
    half: f64,
    opacity: Spring,
    /// By how much it is turned, in radians. At rest its ray points up and to the right.
    turn: Spring,
    points: bool,
    loud: Spring,
    thinks: Spring,
    awake: Spring,
    lit: Spring,
    speed: (f64, f64),
    flight: Option<Flight>,
    time: f64,
}

/// How much its light swells for a voice, from 0 to 1. Ears hear in steps of ten, so a quiet voice shows as well, and a
/// silent room does not.
pub fn lively(level: f64) -> f64 {
    (1.0 + level.max(1e-6).log10() / 2.2).clamp(0.0, 1.0)
}

/// Slow at both ends.
fn eased(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (2.0 - 2.0 * t).powi(3) / 2.0 }
}

fn between(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

impl Symbol {
    pub fn new(k: f64) -> Symbol {
        Symbol {
            scale: k,
            x: Spring::new(0.0, 0.38, 0.80),
            y: Spring::new(0.0, 0.38, 0.80),
            half: HALF * k,
            opacity: Spring::new(0.0, 0.14, 0.95),
            turn: Spring::new(0.0, 0.42, 0.80),
            points: false,
            loud: Spring::new(0.0, 0.20, 0.95),
            thinks: Spring::new(0.0, 0.50, 0.95),
            awake: Spring::new(0.0, 0.45, 0.95),
            lit: Spring::new(1.0, 0.30, 0.95),
            speed: (0.0, 0.0),
            flight: None,
            time: 0.0,
        }
    }

    pub fn is_seen(&self) -> bool {
        self.opacity.x > 0.01 || self.opacity.goal > 0.0
    }

    /// Whether it is here to stay.
    pub fn stays(&self) -> bool {
        self.opacity.goal > 0.0 && self.flight.is_none_or(|flight| flight.comes)
    }

    /// So near to its place that the glass under it may unfold.
    pub fn arrives(&self) -> bool {
        self.flight.is_none_or(|flight| flight.at > 0.72)
    }

    pub fn at(&self) -> (f64, f64) {
        (self.x.x, self.y.x)
    }

    /// Where its light sets off, and where it comes home to: the end of its ray.
    pub fn door(&self) -> (f64, f64) {
        let on = self.turn.x - FRAC_PI_4;
        (self.x.x + 0.55 * self.half * on.cos(), self.y.x + 0.55 * self.half * on.sin())
    }

    /// Its place, in pixels. From nowhere it comes flying.
    pub fn come(&mut self, from: (f64, f64), to: (f64, f64)) {
        match &mut self.flight {
            Some(flight) if flight.comes => flight.to = to, // it is on its way
            None if self.opacity.goal > 0.0 => (self.x.goal, self.y.goal) = to,
            _ => {
                let from = if self.is_seen() { self.at() } else { from };
                self.fly(from, to, true);
            }
        }
    }

    /// It has not set off yet, and this is where it does.
    pub fn sets_off(&mut self, from: (f64, f64)) {
        if let Some(Flight { to, at: 0.0, comes: true, .. }) = self.flight {
            self.half = SMALL * self.scale;
            self.opacity.x = 0.0;
            self.fly(from, to, true);
        }
    }

    pub fn go(&mut self, to: (f64, f64)) {
        if self.stays() {
            self.fly(self.at(), to, false);
        }
    }

    /// Up first and then to the side, or the other way round, as a thing does that somebody has thrown.
    fn fly(&mut self, from: (f64, f64), to: (f64, f64), comes: bool) {
        let (low, high) = if comes { (from, to) } else { (to, from) };
        let over = (between(low.0, high.0, 0.16), between(high.1, low.1, 0.10));
        let small = SMALL * self.scale;
        let half = if comes {
            (if self.is_seen() { self.half } else { small }, HALF * self.scale)
        } else {
            (self.half, small)
        };
        let (at, lasts) = if comes { (0.0, COMES_S) } else { (-WAITS_S / GOES_S, GOES_S) };
        self.flight = Some(Flight { from, over, to, half, at, lasts, comes });
        (self.x.x, self.y.x, self.half) = (from.0, from.1, half.0);
        (self.opacity.goal, self.opacity.response) = (1.0, 0.10);
    }

    /// It turns until its ray points there, in pixels. Without such a place it comes to rest, unless it thinks.
    pub fn point_at(&mut self, spot: Option<(f64, f64)>) {
        self.points = spot.is_some();
        if let Some(spot) = spot {
            self.turn.goal = self.nearest((spot.1 - self.y.x).atan2(spot.0 - self.x.x) + FRAC_PI_4);
        } else if self.thinks.goal == 0.0 {
            self.turn.goal = self.nearest(0.0);
        }
    }

    /// The same direction, but by the short way from where it points now.
    fn nearest(&self, turn: f64) -> f64 {
        turn + ((self.turn.x - turn) / TAU).round() * TAU
    }

    /// loud: how loud somebody speaks, from 0 to 1. awake: whether anything happens at all. home: whether its light is.
    pub fn feel(&mut self, loud: f64, thinks: bool, awake: bool, home: bool) {
        // A voice rises at once and fades slowly, so that nothing in there ever jumps.
        (self.loud.goal, self.loud.response) = (loud, if loud > self.loud.x { 0.26 } else { 0.55 });
        self.thinks.goal = f64::from(thinks);
        self.awake.goal = f64::from(awake || loud > 0.02);
        (self.lit.goal, self.lit.response) = if home { (1.0, 0.30) } else { (0.0, 0.10) };
    }

    /// True while it moves from one place to another.
    pub fn step(&mut self, dt: f64) -> bool {
        let before = self.at();
        let mut moves = self.flight.is_some();
        if let Some(flight) = &mut self.flight {
            flight.at += dt / flight.lasts;
            let (f, t) = (*flight, eased(flight.at));
            let on = |a: f64, b: f64, c: f64| between(between(a, b, t), between(b, c, t), t);
            (self.x.x, self.y.x) = (on(f.from.0, f.over.0, f.to.0), on(f.from.1, f.over.1, f.to.1));
            self.half = between(f.half.0, f.half.1, t);
            if f.at >= 1.0 {
                self.flight = None;
                (self.x.goal, self.y.goal) = f.to;
                // It lands softly, and still swings a little.
                (self.x.v, self.y.v) = if f.comes { (0.10 * self.speed.0, 0.10 * self.speed.1) } else { (0.0, 0.0) };
                self.opacity.goal = f64::from(f.comes);
            }
        } else {
            moves |= self.x.step(dt, 0.1) | self.y.step(dt, 0.1);
        }
        let share = (dt * 34.0).min(1.0); // the length of a drop follows its speed, and does not jump
        for (speed, (now, before)) in
            [(&mut self.speed.0, (self.x.x, before.0)), (&mut self.speed.1, (self.y.x, before.1))]
        {
            let new = if moves && dt > 0.0 { (now - before) / dt } else { 0.0 };
            *speed += (new - *speed) * share;
            if new == 0.0 && speed.abs() < 1.0 {
                *speed = 0.0;
            }
        }
        moves |= self.speed != (0.0, 0.0);
        moves |= self.opacity.step(dt, 0.004);
        if self.thinks.goal > 0.0 && !self.points {
            self.turn.goal += dt * TAU / ROUND_S;
        }
        moves |= self.turn.step(dt, 0.004);
        if self.turn.x == self.turn.goal {
            let rounds = (self.turn.x / TAU).round() * TAU; // nobody sees whole ones
            (self.turn.x, self.turn.goal) = (self.turn.x - rounds, self.turn.x - rounds);
        }
        moves |= self.lit.step(dt, 0.004) | self.awake.step(dt, 0.004);
        moves |= self.loud.step(dt, 0.003) | self.thinks.step(dt, 0.004);
        if self.is_alive() || moves {
            self.time += dt;
        }
        moves
    }

    /// Whether something in it moves by itself, slowly.
    pub fn is_alive(&self) -> bool {
        self.is_seen() && (self.loud.x > 0.01 || self.thinks.x > 0.01)
    }

    pub fn picture(&self) -> Stone {
        let mut at = self.at();
        if self.speed == (0.0, 0.0) {
            at = (at.0.round_ties_even(), at.1.round_ties_even()); // sharp whenever it stands still
        }
        Stone {
            x: at.0,
            y: at.1,
            half: self.half,
            opacity: self.opacity.x.clamp(0.0, 1.0),
            lit: self.lit.x.clamp(0.0, 1.0),
            turn: self.turn.x,
            loud: self.loud.x.clamp(0.0, 1.0),
            thinks: self.thinks.x.clamp(0.0, 1.0),
            awake: self.awake.x.clamp(0.0, 1.0),
            speed: self.speed,
            time: self.time,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: (f64, f64) = (900.0, 1000.0);
    const TOP: (f64, f64) = (640.0, 26.0);

    /// Until it rests, and how long that takes.
    fn settle(it: &mut Symbol) -> f64 {
        let steps = (0..2000).take_while(|_| it.step(1.0 / 240.0)).count();
        steps as f64 / 240.0
    }

    #[test]
    fn it_flies_in_and_flies_home() {
        let mut it = Symbol::new(1.0);
        assert!(!it.is_seen() && !it.step(0.01));
        it.come(HOME, TOP);
        assert!(it.stays() && !it.arrives());
        let (mut longest, mut path) = (0.0f64, vec![]);
        while !it.arrives() {
            it.step(1.0 / 240.0);
            let now = it.picture();
            longest = longest.max(now.speed.0.hypot(now.speed.1));
            path.push((now.x, now.y));
        }
        assert!(longest > 4000.0, "it is fast: {longest}");
        let middle = path[path.len() / 2];
        assert!(middle.0 > 800.0, "on a curve, and not straight: {middle:?}");
        assert!(settle(&mut it) < 1.6);
        assert_eq!((it.at(), it.picture().half), (TOP, HALF));

        it.go(HOME);
        assert!(!it.stays() && it.is_seen());
        it.come((0.0, 0.0), TOP); // changed their mind: it turns round where it is
        assert_eq!(it.at(), TOP);
        settle(&mut it);
        it.go(HOME);
        settle(&mut it);
        assert_eq!((it.is_seen(), it.at()), (false, HOME));
        assert!(!it.step(0.01), "nothing may keep drawing at rest");
    }

    #[test]
    fn a_voice_makes_its_light_swell_and_never_jump() {
        let mut it = Symbol::new(1.0);
        it.come(HOME, TOP);
        settle(&mut it);
        let (mut before, mut most) = (it.picture().loud, 0.0f64);
        for i in 0..480 {
            // As a voice is: loud and quiet, many times a second.
            it.feel(if i % 24 < 12 && i < 240 { 0.9 } else { 0.0 }, false, false, true);
            it.step(1.0 / 60.0);
            let now = it.picture().loud;
            most = most.max((now - before).abs());
            before = now;
        }
        assert!(most < 0.16, "it jumps by {most}");
        settle(&mut it);
        assert_eq!((it.picture().loud, it.is_alive()), (0.0, false));
        assert_eq!(it.picture().awake, 0.0, "and in the silence it is pale");
    }

    #[test]
    fn a_quiet_voice_shows_and_a_silent_room_does_not() {
        let level = |loudness: f64| loudness * 5.2; // as the assistant says it
        assert_eq!((lively(0.0), lively(level(0.0008))), (0.0, 0.0));
        assert!((0.25..0.4).contains(&lively(level(0.007))), "somebody far away");
        assert!((0.5..0.7).contains(&lively(level(0.02))), "somebody who talks as usual");
        assert!(lively(level(0.1)) > 0.8 && lively(1.0) <= 1.0);
    }

    #[test]
    fn its_ray_points_where_something_happens() {
        let mut it = Symbol::new(1.0);
        it.come(HOME, TOP);
        settle(&mut it);
        let at_rest = it.door();
        assert!(at_rest.0 > TOP.0 && at_rest.1 < TOP.1, "up and to the right");
        it.point_at(Some((TOP.0 - 500.0, TOP.1))); // to the left, which is less than half a turn the other way round
        settle(&mut it);
        let door = it.door();
        assert!(door.0 < TOP.0 - 10.0 && (door.1 - TOP.1).abs() < 0.1, "{door:?}");
        it.point_at(None);
        settle(&mut it);
        assert_eq!(it.picture().turn, 0.0);
    }

    #[test]
    fn it_turns_while_it_thinks_and_comes_to_rest_as_it_was() {
        let mut it = Symbol::new(1.0);
        it.come(HOME, TOP);
        settle(&mut it);
        it.feel(0.0, true, true, true);
        let mut before = 0.0;
        for i in 0..600 {
            it.point_at(None);
            it.step(1.0 / 120.0);
            let turn = it.picture().turn;
            assert!(turn >= before - 1e-6, "it never turns back: {before} and then {turn} in step {i}");
            before = turn;
        }
        assert!(before > TAU, "after five seconds it has gone round: {before}");
        it.feel(0.0, false, false, true);
        it.point_at(None);
        settle(&mut it);
        assert_eq!((it.picture().turn, it.picture().awake), (0.0, 0.0));
        assert!(!it.step(0.01));
    }
}
