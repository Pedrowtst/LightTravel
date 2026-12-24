// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Everything made of glass: the bar, the light with its cursor, and the notes. In physical pixels.

use std::f64::consts::TAU;

use crate::glass::{Shape, Stone};
use crate::motion::{Body, Callout, Cursor, Of, Of::*, Spring};
use crate::symbol::Symbol;
use crate::talk::Kind;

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

/// The shape and the material that the bar shall have.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub at: (f64, f64), // its centre
    pub size: (f64, f64),
    pub radius: f64,
    pub frost: f64,
    pub depth: f64,
    pub tint: f64,
}

pub struct Stage {
    pub scale: f64,
    pub bar: Body,
    /// The button that closes it, a drop that comes out of its corner.
    pub corner: Body,
    pub symbol: Symbol,
    pub cursor: Cursor,
    pub notes: Vec<(u64, Callout)>, // each with the number of its mark
    /// Where LightTravel lives while nobody needs it, and where the person has just called it.
    pub nest: (f64, f64),
    pub called: Option<(f64, f64)>,
    /// How loud somebody speaks, and whether anything happens, for the light in the symbol.
    pub level: f64,
    pub awake: bool,
    angle: Spring,
    waits: Option<Look>, // the bar unfolds when the symbol is nearly there
    unfolds: bool,       // and has not come to rest yet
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
            corner: Body::new(0.30, 0.72, &[(Depth, 9.0 * k), (Bright, 0.0)]),
            symbol: Symbol::new(k),
            cursor: Cursor::new(k),
            notes: vec![],
            nest: (0.0, 0.0),
            called: None,
            level: 0.0,
            awake: false,
            angle: Spring::new(rest_light(), 0.9, 0.95),
            waits: None,
            unfolds: false,
            busy: false,
            driving: false,
            home_in: 0.0,
            fast: false,
        }
    }

    pub fn light(&self) -> (f64, f64) {
        (self.angle.x.cos(), self.angle.x.sin())
    }

    pub fn stone(&self) -> Stone {
        self.symbol.picture()
    }

    /// Only the slow light is moving, so half the frame rate is plenty.
    pub fn ambient(&self) -> bool {
        (self.busy || self.symbol.is_alive()) && !self.fast
    }

    /// The symbol goes there, and the bar takes this shape under it. When there is nothing yet, the symbol comes flying,
    /// and the bar unfolds from it as soon as it lands.
    pub fn come(&mut self, symbol: (f64, f64), look: Look) {
        let called = self.called.take();
        if !self.symbol.stays() {
            let k = self.scale;
            let folded = [(X, symbol.0), (Y, symbol.1 + 8.0 * k), (W, 30.0 * k), (H, 14.0 * k), (Radius, 7.0 * k)];
            self.bar.jump(&folded);
            self.bar.jump(&[(Opacity, 0.0)]);
            self.unfolds = true;
        }
        self.symbol.come(called.unwrap_or(self.nest), symbol);
        self.waits = Some(look);
        self.unfold();
    }

    /// The bar folds away into the symbol, and that flies home.
    pub fn leave(&mut self) {
        let k = self.scale;
        self.waits = None;
        if self.symbol.stays() {
            let (x, y) = self.symbol.at();
            self.bar.to(0.16, 0.95, &[(X, x), (Y, y + 8.0 * k), (W, 30.0 * k), (H, 14.0 * k), (Radius, 7.0 * k)]);
        }
        self.bar.to(0.13, 0.95, &[(Opacity, 0.0)]);
        self.show_corner(None);
        self.symbol.go(self.nest);
    }

    fn unfold(&mut self) {
        if !self.symbol.arrives() {
            return;
        }
        if let Some(look) = self.waits.take() {
            let Look { at, size, radius, frost, depth, tint } = look;
            self.bar.to(0.38, 0.80, &[(X, at.0), (Y, at.1), (W, size.0), (H, size.1)]);
            self.bar.to(0.30, 0.95, &[(Radius, radius), (Frost, frost), (Depth, depth), (Tint, tint)]);
            self.bar.to(0.12, 0.95, &[(Opacity, 1.0)]);
        }
    }

    /// How much of the bar is there for words to stand on, from 0 to 1. Only while it unfolds that is not all of it.
    pub fn unfolded(&self) -> f64 {
        match (self.unfolds, self.waits) {
            (false, _) => 1.0,
            (true, Some(_)) => 0.0,
            (true, None) => ((self.bar.arrived() - 0.55) / 0.35).clamp(0.0, 1.0),
        }
    }

    /// Lets the button at the corner come out as a drop of this size, or takes it back in.
    pub fn show_corner(&mut self, place: Option<((f64, f64), f64)>) {
        let (k, corner) = (self.scale, &mut self.corner);
        match place {
            Some(((x, y), side)) => {
                if corner[Opacity] < 0.05 {
                    let inside = [(X, x - 13.0 * k), (Y, y + 13.0 * k), (W, 8.0 * k), (H, 8.0 * k)];
                    corner.jump(&inside);
                }
                corner.to(0.30, 0.72, &[(X, x), (Y, y), (W, side), (H, side)]).to(0.08, 0.95, &[(Opacity, 1.0)]);
            }
            None if corner.goal(Opacity) != 0.0 => {
                let (x, y) = (corner.goal(X) - 13.0 * k, corner.goal(Y) + 13.0 * k);
                corner.to(0.20, 0.95, &[(X, x), (Y, y), (W, 8.0 * k), (H, 8.0 * k)]).to(0.16, 0.95, &[(Opacity, 0.0)]);
            }
            None => {}
        }
    }

    /// Whether there is nothing of it on the screen, and nothing comes.
    pub fn is_empty(&self) -> bool {
        !self.symbol.is_seen() && self.shapes().is_empty()
    }

    pub fn step(&mut self, dt: f64) -> bool {
        if self.home_in > 0.0 {
            self.home_in -= dt;
            if self.home_in <= 0.0 {
                self.cursor.go_home();
            }
        }
        let out = self.cursor.out.then(|| (self.cursor.body[X], self.cursor.body[Y]));
        self.symbol.point_at(out);
        self.symbol.feel(self.level, self.busy, self.awake || self.busy || self.driving, !self.cursor.away());
        let mut fast = self.symbol.step(dt);
        self.unfold();
        self.cursor.home = self.symbol.door();
        fast |= self.waits.is_some() | self.bar.step(dt) | self.corner.step(dt);
        self.unfolds &= self.unfolded() < 1.0;
        fast |= self.cursor.step(dt);
        for (_, note) in &mut self.notes {
            fast |= note.step(dt);
        }
        self.notes.retain(|(_, note)| !note.gone());
        self.fast = fast || self.home_in > 0.0;
        if self.busy || self.symbol.is_alive() {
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
        for body in [&self.bar, &self.corner] {
            if body[Opacity] > 0.01 {
                shapes.push(body.shape());
            }
        }
        shapes.extend(self.cursor.shapes());
        shapes
    }

    /// What carries text, so that its colour can follow the desktop behind it.
    fn surfaces(&mut self) -> impl Iterator<Item = &mut Body> {
        let notes = self.notes.iter_mut().flat_map(|(_, note)| [&mut note.card, &mut note.ring]);
        std::iter::once(&mut self.bar).chain(notes)
    }

    /// What of the bar's goals somebody wants to know.
    pub fn goal(&self, of: Of) -> f64 {
        self.bar.goal(of)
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
        self.corner.to(0.5, 0.95, &[(Bright, self.bar.goal(Bright))]);
        changed
    }

    /// Where light comes from: the cursor while it is out, else the symbol.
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
