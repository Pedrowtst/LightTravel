// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Everything made of glass: the bar, the light with its cursor, and the notes. In physical pixels.

use std::f64::consts::TAU;

use crate::glass::{Helmet, Shape};
use crate::motion::{Body, Callout, Cursor, Of::*, Spring};
use crate::talk::Kind;

pub const LOGO: f64 = 30.0; // the helmet
const HALF: f64 = 24.0; // half the height of the bar

/// Where the AI acts, in pixels, and how fast the light gets there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Act {
    pub kind: Kind,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub w: f64,
    pub h: f64,
    pub press: bool,
    pub glide: f64,
}

pub struct Stage {
    pub scale: f64,
    pub bar: Body,
    pub cursor: Cursor,
    pub notes: Vec<(u64, Callout)>, // each with the number of its mark
    pub level: Spring,
    angle: Spring,
    pub inset: Spring, // the helmet, from the bar's left
    pub drop: Spring,  // and from its top
    lit: Spring,
    pub busy: bool,
    pub driving: bool,
    pub home_in: f64,
    fast: bool,
}

impl Stage {
    pub fn new(k: f64) -> Stage {
        let mut bar = Body::new(0.38, 0.80, &[(Depth, 17.0 * k), (Bright, 0.0)]);
        bar.light = false;
        Stage {
            scale: k,
            bar,
            cursor: Cursor::new(k),
            notes: vec![],
            level: Spring::new(0.0, 0.14, 0.9),
            angle: Spring::new(rest_light(), 0.9, 0.95),
            inset: Spring::new(HALF * k, 0.38, 0.80),
            drop: Spring::new(HALF * k, 0.38, 0.80),
            lit: Spring::new(1.0, 0.30, 0.95),
            busy: false,
            driving: false,
            home_in: 0.0,
            fast: false,
        }
    }

    pub fn light(&self) -> (f64, f64) {
        (self.angle.x.cos(), self.angle.x.sin())
    }

    /// Where the helmet is, its size, how visible it is, and how much light is inside.
    pub fn helmet(&self) -> Helmet {
        let (bar, side) = (&self.bar, self.side());
        let mut x = bar[X] - bar[W] / 2.0 + self.inset.x - side / 2.0;
        let mut y = bar[Y] - bar[H] / 2.0 + self.drop.x - side / 2.0;
        if !self.fast {
            (x, y) = (x.round_ties_even(), y.round_ties_even()); // sharp whenever it stands still
        }
        Helmet {
            x: x + side / 2.0,
            y: y + side / 2.0,
            side,
            opacity: bar[Opacity].clamp(0.0, 1.0),
            lit: self.lit.x.clamp(0.0, 1.0),
        }
    }

    /// The pixels that the helmet takes up in each direction.
    pub fn side(&self) -> f64 {
        (LOGO * self.scale).round_ties_even()
    }

    /// Only the slow light is moving, so half the frame rate is plenty.
    pub fn ambient(&self) -> bool {
        self.busy && !self.fast
    }

    pub fn step(&mut self, dt: f64) -> bool {
        if self.home_in > 0.0 {
            self.home_in -= dt;
            if self.home_in <= 0.0 {
                self.cursor.go_home();
            }
        }
        let spot = self.helmet();
        self.cursor.home = (spot.x - 0.05 * spot.side, spot.y); // the middle of the visor
        let mut fast = self.bar.step(dt);
        fast |= self.inset.step(dt, 0.1) | self.drop.step(dt, 0.1);
        fast |= self.cursor.step(dt);
        (self.lit.goal, self.lit.response) = if self.cursor.away() { (0.0, 0.10) } else { (1.0, 0.30) };
        fast |= self.lit.step(dt, 0.004);
        fast |= self.level.step(dt, 0.004);
        for (_, note) in &mut self.notes {
            fast |= note.step(dt);
        }
        self.notes.retain(|(_, note)| !note.gone());
        self.fast = fast || self.home_in > 0.0;
        if self.busy {
            self.angle.x += 2.0 * dt; // one turn in about three seconds
            return true;
        }
        if self.angle.x != rest_light() {
            let turns = ((self.angle.x - rest_light()) / TAU + 0.5).floor();
            self.angle.x -= turns * TAU;
        }
        self.angle.step(dt, 0.004) || self.fast
    }

    /// From back to front.
    pub fn shapes(&self) -> Vec<Shape> {
        let mut shapes: Vec<Shape> = self.notes.iter().flat_map(|(_, note)| note.shapes()).collect();
        if self.bar[Opacity] > 0.01 {
            let mut bar = self.bar.shape();
            let swell = self.level.x * self.scale;
            (bar.x, bar.w) = (bar.x - 7.0 * swell, bar.w + 14.0 * swell);
            (bar.y, bar.h) = (bar.y - 2.5 * swell, bar.h + 5.0 * swell);
            shapes.push(bar);
        }
        shapes.extend(self.cursor.shapes());
        shapes
    }

    /// What carries text, so that its colour can follow the desktop behind it.
    fn surfaces(&mut self) -> impl Iterator<Item = &mut Body> {
        let notes = self.notes.iter_mut().flat_map(|(_, note)| [&mut note.card, &mut note.ring]);
        std::iter::once(&mut self.bar).chain(notes)
    }

    /// Switches glass and text between light and dark, without flickering in between. True if
    /// anything has changed by that.
    pub fn tone(&mut self, brightness: impl Fn(&Shape) -> Option<f64>) -> bool {
        let mut changed = false;
        for body in self.surfaces() {
            let Some(level) = brightness(&body.shape()) else { continue };
            let light = level > if body.light { 0.50 } else { 0.62 };
            let bright = light as u8 as f64;
            if light != body.light || body.goal(Bright) != bright {
                body.light = light;
                body.to(0.5, 0.95, &[(Bright, bright)]);
                changed = true;
            }
        }
        changed
    }

    /// Where light comes from: the cursor while it is out, else the helmet's visor.
    pub fn spark(&self) -> (f64, f64) {
        if self.cursor.out { (self.cursor.body[X], self.cursor.body[Y]) } else { self.cursor.home }
    }

    /// Shows an action where it happens. The cursor stays out while an AI drives.
    pub fn act(&mut self, act: &Act) {
        let cursor = &mut self.cursor;
        let (x, y) = (act.x.unwrap_or(cursor.body.goal(X)), act.y.unwrap_or(cursor.body.goal(Y)));
        match act.kind {
            Kind::Type => cursor.type_here(act.x, act.y),
            Kind::Up | Kind::Down => cursor.roll(x, y, act.kind == Kind::Down),
            Kind::Point => {
                cursor.aim(x, y, act.w, act.h, act.glide);
                if act.press {
                    cursor.press_after(act.glide);
                }
            }
        }
        self.home_in = if self.driving { 60.0 } else { 1.4 };
    }
}

fn rest_light() -> f64 {
    (-0.866f64).atan2(-0.5)
}
