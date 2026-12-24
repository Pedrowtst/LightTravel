// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Spring motion for the glass. Springs keep their speed when a goal changes mid-way.

use std::f64::consts::TAU;
use std::ops::Index;

use crate::glass::Shape;

const AT_REST: f64 = 0.15; // close and slow enough to stop drawing
const AT_ONCE: f64 = 0.01; // as short as a movement can be. With none at all, it would be nowhere from then on

#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub x: f64,
    pub v: f64,
    pub goal: f64,
    pub response: f64,
    pub damping: f64,
}

impl Spring {
    pub fn new(x: f64, response: f64, damping: f64) -> Spring {
        Spring { x, v: 0.0, goal: x, response, damping }
    }

    /// Advances exactly, whatever the frame rate. True while it is still moving.
    pub fn step(&mut self, dt: f64, rest: f64) -> bool {
        let d = self.x - self.goal;
        if d.abs() < rest && self.v.abs() < rest * 12.0 {
            (self.x, self.v) = (self.goal, 0.0);
            return false;
        }
        let (w, z) = (TAU / self.response.max(AT_ONCE), self.damping.min(0.999));
        let wd = w * (1.0 - z * z).sqrt();
        let (fade, c, s) = ((-z * w * dt).exp(), (wd * dt).cos(), (wd * dt).sin());
        let v = self.v;
        self.x = self.goal + fade * (d * c + (v + z * w * d) / wd * s);
        self.v = fade * (v * c - (w * w * d + z * w * v) / wd * s);
        true
    }
}

/// What of a piece of glass is on a spring.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Of {
    X,
    Y,
    W,
    H,
    Radius,
    Depth,
    Frost,
    Opacity,
    Bright,
    Tint,
}
use Of::*;

/// One piece of glass whose place, size and material all move on springs. x and y are its centre.
#[derive(Clone, Debug)]
pub struct Body {
    pub light: bool, // whether its text should be dark
    springs: [Spring; 10],
}

impl Body {
    pub fn new(response: f64, damping: f64, values: &[(Of, f64)]) -> Body {
        let usual = [0.0, 0.0, 0.0, 0.0, 400.0, 18.0, 6.0, 0.0, 1.0, 1.0]; // in the order of Of
        let mut body = Body { light: true, springs: usual.map(|x| Spring::new(x, response, damping)) };
        body.jump(values);
        body
    }

    pub fn spring(&self, of: Of) -> &Spring {
        &self.springs[of as usize]
    }

    pub fn spring_mut(&mut self, of: Of) -> &mut Spring {
        &mut self.springs[of as usize]
    }

    pub fn goal(&self, of: Of) -> f64 {
        self.spring(of).goal
    }

    pub fn to(&mut self, response: f64, damping: f64, goals: &[(Of, f64)]) -> &mut Body {
        for &(of, goal) in goals {
            let spring = self.spring_mut(of);
            (spring.goal, spring.response, spring.damping) = (goal, response, damping);
        }
        self
    }

    /// New goals, as fast as it was going anyway.
    pub fn aim(&mut self, goals: &[(Of, f64)]) {
        for &(of, goal) in goals {
            self.spring_mut(of).goal = goal;
        }
    }

    pub fn jump(&mut self, values: &[(Of, f64)]) {
        for &(of, value) in values {
            let spring = self.spring_mut(of);
            (spring.x, spring.goal, spring.v) = (value, value, 0.0);
        }
    }

    pub fn step(&mut self, dt: f64) -> bool {
        let mut moving = false;
        for (i, spring) in self.springs.iter_mut().enumerate() {
            moving |= spring.step(dt, if i <= Frost as usize { AT_REST } else { 0.004 });
        }
        moving
    }

    /// How much of the place it is going to is covered already, 0 to 1.
    pub fn arrived(&self) -> f64 {
        let mut covered = 1.0;
        for (middle, size) in [(X, W), (Y, H)] {
            let (a, b, goal, side) = (self[middle], self[size], self.goal(middle), self.goal(size));
            let both = (a + b / 2.0).min(goal + side / 2.0) - (a - b / 2.0).max(goal - side / 2.0);
            covered *= (both / side.max(1.0)).clamp(0.0, 1.0);
        }
        covered
    }

    pub fn shape(&self) -> Shape {
        self.shape_grown(1.0)
    }

    pub fn shape_grown(&self, grow: f64) -> Shape {
        let (w, h) = (self[W].max(1.0) * grow, self[H].max(1.0) * grow);
        Shape {
            x: self[X] - w / 2.0,
            y: self[Y] - h / 2.0,
            w,
            h,
            radius: self[Radius].max(0.0),
            opacity: self[Opacity].clamp(0.0, 1.0),
            bright: self[Bright].clamp(0.0, 1.0),
            depth: self[Depth].max(1.0),
            tint: self[Tint].clamp(0.0, 1.5),
            frost: self[Frost].max(0.0),
            ..Default::default()
        }
    }
}

impl Index<Of> for Body {
    type Output = f64;

    fn index(&self, of: Of) -> &f64 {
        &self.spring(of).x
    }
}

/// Where the light around a thing goes: its centre, its size, and how much light fills it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ring {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub radius: f64,
    pub tint: f64,
}

/// A place by its centre and its size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// A note beside the thing it is about, all of it made of the same light and glass.
///
/// A spark leaves the symbol, opens into a ring of light around the thing, and a glass card
/// condenses beside it. A thread of light keeps the two together.
#[derive(Clone, Debug)]
pub struct Callout {
    scale: f64,
    pub ring: Body,
    pub card: Body,
    open: Option<Place>, // where the card will be
    goal: Option<Ring>,
    far: f64,
}

impl Callout {
    const SPARK: f64 = 11.0;

    pub fn new(k: f64) -> Callout {
        Callout {
            scale: k,
            ring: Body::new(0.30, 0.82, &[(Tint, 0.0), (Frost, 0.0), (Depth, 10.0 * k)]),
            card: Body::new(0.36, 0.82, &[(Tint, 1.35), (Frost, 11.0), (Depth, 16.0 * k), (Radius, 20.0 * k)]),
            open: None,
            goal: None,
            far: 1.0,
        }
    }

    pub fn gone(&self) -> bool {
        let over = |b: &Body| b[Opacity] <= 0.01 && b.goal(Opacity) == 0.0;
        self.open.is_none() && over(&self.ring) && over(&self.card)
    }

    /// Start light or dark, like the rest of the glass on this desktop.
    pub fn tone(&mut self, light: bool) {
        for body in [&mut self.ring, &mut self.card] {
            body.light = light;
            body.jump(&[(Bright, light as u8 as f64)]);
        }
    }

    /// start: where the spark comes from. ring and card: their goals, in pixels.
    pub fn show(&mut self, start: (f64, f64), ring: Option<Ring>, card: Option<Place>) {
        let (k, r) = (self.scale, &mut self.ring);
        self.open = card;
        if let Some(ring) = ring {
            if r[Opacity] < 0.05 {
                let side = Self::SPARK * k;
                r.jump(&[(X, start.0), (Y, start.1), (W, side), (H, side), (Radius, side / 2.0), (Tint, 1.0)]);
            }
            self.far = (ring.x - r[X]).hypot(ring.y - r[Y]).max(1.0);
            r.to(0.30, 0.90, &[(X, ring.x), (Y, ring.y)]).to(0.1, 0.95, &[(Opacity, 1.0)]);
            self.goal = Some(ring);
        } else if let Some(card) = card
            && self.card[Opacity] < 0.05
        {
            self.card.jump(&[(X, card.x), (Y, card.y), (W, 26.0 * k), (H, 26.0 * k)]);
        }
    }

    pub fn leaving(&self) -> bool {
        self.open.is_none() && self.ring.goal(Opacity) == 0.0 && self.card.goal(Opacity) == 0.0
    }

    pub fn leave(&mut self) {
        self.open = None;
        for body in [&mut self.ring, &mut self.card] {
            body.to(0.2, 0.95, &[(Opacity, 0.0)]);
        }
    }

    pub fn step(&mut self, dt: f64) -> bool {
        let (r, c) = (&mut self.ring, &mut self.card);
        let mut near = true;
        if r.goal(Opacity) != 0.0 {
            let left = (r.goal(X) - r[X]).hypot(r.goal(Y) - r[Y]);
            near = left < (0.18 * self.far).max(12.0 * self.scale);
            if let (true, Some(g)) = (near, self.goal) {
                r.to(0.30, 0.76, &[(W, g.w), (H, g.h), (Radius, g.radius), (Tint, g.tint)]);
            }
        }
        if near && let Some(open) = self.open.take() {
            if c[Opacity] < 0.05 && r.goal(Opacity) != 0.0 {
                let side = 26.0 * self.scale;
                c.jump(&[(X, r[X]), (Y, r[Y]), (W, side), (H, side)]);
            }
            c.to(0.16, 0.95, &[(Opacity, 1.0)]);
            c.to(0.36, 0.82, &[(X, open.x), (Y, open.y), (W, open.w), (H, open.h)]);
        }
        r.step(dt) | c.step(dt) || self.open.is_some()
    }

    pub fn shapes(&self) -> Vec<Shape> {
        let (r, c) = (&self.ring, &self.card);
        let mut shapes = vec![];
        if r[Opacity] > 0.01 {
            let ring = Shape { glow: 1.0, ..r.shape() };
            shapes.push(ring);
            if c[Opacity] > 0.01 {
                shapes.extend(self.thread(&ring, &c.shape()));
            }
        }
        if c[Opacity] > 0.01 {
            shapes.push(c.shape());
        }
        shapes
    }

    /// The shortest calm line between them, from side to side and never from a corner.
    fn thread(&self, ring: &Shape, card: &Shape) -> Option<Shape> {
        let k = self.scale;
        let between = |value: f64, low: f64, high: f64| {
            if low < high { low.max(high.min(value)) } else { (low + high) / 2.0 }
        };
        let beside = (card.x - ring.x - ring.w).max(ring.x - card.x - card.w);
        let under = (card.y - ring.y - ring.h).max(ring.y - card.y - card.h);
        if beside.max(under) < 3.0 * k {
            return None;
        }
        let round = ring.radius.min(ring.w / 2.0).min(ring.h / 2.0);
        let (a, b) = if under >= 0.6 * beside {
            let x = between(card.x + card.w / 2.0, ring.x + round, ring.x + ring.w - round);
            let to = between(x, card.x + 24.0 * k, card.x + card.w - 24.0 * k);
            let down = card.y > ring.y;
            ((x, if down { ring.y + ring.h } else { ring.y }), (to, if down { card.y } else { card.y + card.h }))
        } else {
            let y = between(card.y + card.h / 2.0, ring.y + round, ring.y + ring.h - round);
            let to = between(y, card.y + 20.0 * k, card.y + card.h - 20.0 * k);
            let right = card.x > ring.x;
            ((if right { ring.x + ring.w } else { ring.x }, y), (if right { card.x } else { card.x + card.w }, to))
        };
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let (length, thick) = (dx.hypot(dy), 2.6 * k);
        Some(Shape {
            x: (a.0 + b.0 - length) / 2.0,
            y: (a.1 + b.1 - thick) / 2.0,
            w: length,
            h: thick,
            opacity: ring.opacity.min(card.opacity),
            bright: ring.bright,
            depth: thick,
            frost: 0.0,
            angle: dy.atan2(dx),
            glow: 1.0,
            ..Default::default()
        })
    }
}

/// The AI's pointer: the light from the symbol, which melts into what the moment needs.
///
/// To click, a ring of glass grows from its tip and wraps the control. To type, it melts
/// into a caret. To scroll, it becomes a bead that rolls with the page.
#[derive(Clone, Debug)]
pub struct Cursor {
    scale: f64,
    pub body: Body,
    form: Spring, // 1 arrow, 0 the plain shape
    size: Spring,
    lean: Spring,
    dip: Spring,
    pub ring: Body,
    pub home: (f64, f64),
    pub out: bool,
    wrap: Option<Place>,
    reach: f64,
    press_in: f64,
}

impl Cursor {
    const SIZE: f64 = 34.0;
    const SMALL: f64 = 13.0; // its size in the symbol
    const STREAK: (f64, f64) = (0.020, 420.0); // how long the eye keeps it, in seconds, and the most pixels of it
    const TIP: f64 = 0.42 + 0.06; // from the middle of the arrow to its tip, as a share of its size

    pub fn new(k: f64) -> Cursor {
        Cursor {
            scale: k,
            body: Body::new(0.17, 0.92, &[(Depth, 9.0 * k), (Tint, 0.9), (Frost, 1.5), (Bright, 0.0)]),
            form: Spring::new(1.0, 0.22, 0.9),
            size: Spring::new(0.0, 0.22, 0.75),
            lean: Spring::new(0.0, 0.26, 0.55),
            dip: Spring::new(0.0, 0.17, 0.5),
            ring: Body::new(0.24, 0.78, &[(Tint, 0.0), (Frost, 0.0), (Depth, 11.0 * k), (Bright, 0.5)]),
            home: (0.0, 0.0),
            out: false,
            wrap: None,
            reach: 1.0,
            press_in: 0.0,
        }
    }

    /// True while the light is out on the screen, so the symbol has to be dark.
    pub fn away(&self) -> bool {
        self.out || self.body.goal(Opacity) > 0.0
    }

    fn leave_home(&mut self) {
        if !self.out {
            self.out = true;
            self.body.jump(&[(X, self.home.0), (Y, self.home.1), (Opacity, 1.0)]);
            (self.size.x, self.size.goal) = (Self::SMALL * self.scale, Self::SIZE * self.scale);
        }
    }

    fn go(&mut self, x: f64, y: f64, glide: f64) {
        self.leave_home();
        let b = &mut self.body;
        self.reach = (x - b[X]).hypot(y - b[Y]).max(1.0);
        b.to(glide * 0.85, 0.95, &[(X, x), (Y, y)]).to(0.1, 0.95, &[(Opacity, 1.0)]);
    }

    /// Glide to a control. With its size, glass wraps it on arrival.
    pub fn aim(&mut self, x: f64, y: f64, w: f64, h: f64, glide: f64) {
        self.unwrap();
        let k = self.scale;
        let known = w > 2.0 && h > 2.0;
        // Rest beside the middle of the control, so its label stays readable.
        let aside = if known { ((w * 0.30).min(30.0 * k), (h * 0.22).min(10.0 * k)) } else { (0.0, 0.0) };
        self.go(x + aside.0, y + aside.1, glide);
        self.form.goal = 1.0;
        let pad = 7.0 * k;
        self.wrap = known.then(|| Place { x, y, w: (w + 2.0 * pad).max(34.0 * k), h: (h + 2.0 * pad).max(30.0 * k) });
    }

    fn press(&mut self) {
        self.dip.v = 15.0;
    }

    pub fn press_after(&mut self, seconds: f64) {
        self.press_in = seconds;
    }

    /// Melt into a caret, where the text goes when that is known.
    pub fn type_here(&mut self, x: Option<f64>, y: Option<f64>) {
        let k = self.scale;
        self.unwrap();
        self.go(x.unwrap_or(self.body.goal(X)), y.unwrap_or(self.body.goal(Y)), 0.12);
        self.body.to(0.2, 0.9, &[(W, 6.0 * k), (H, 28.0 * k), (Radius, 3.0 * k)]);
        self.form.goal = 0.0;
    }

    /// Become a bead that moves the way the page is pushed.
    pub fn roll(&mut self, x: f64, y: f64, down: bool) {
        let k = self.scale;
        self.unwrap();
        self.go(x, y, 0.12);
        self.body.to(0.2, 0.9, &[(W, 20.0 * k), (H, 30.0 * k), (Radius, 10.0 * k)]);
        self.body.spring_mut(Y).v += if down { 900.0 } else { -900.0 } * k;
        self.form.goal = 0.0;
    }

    /// The ring flows back into the arrow's tip.
    pub fn unwrap(&mut self) {
        self.wrap = None;
        if self.ring.goal(Opacity) != 0.0 {
            let (b, k) = (&self.body, self.scale);
            let tip = [(X, b[X]), (Y, b[Y]), (W, 12.0 * k), (H, 12.0 * k), (Opacity, 0.0)];
            self.ring.to(0.16, 0.95, &tip);
        }
    }

    pub fn go_home(&mut self) {
        if self.out {
            self.out = false;
            self.unwrap();
            self.form.goal = 1.0;
            self.size.goal = Self::SMALL * self.scale;
            self.body.to(0.30, 0.9, &[(X, self.home.0), (Y, self.home.1)]);
        }
    }

    pub fn step(&mut self, dt: f64) -> bool {
        let k = self.scale;
        if self.press_in > 0.0 {
            self.press_in -= dt;
            if self.press_in <= 0.0 {
                self.press();
            }
        }
        let (sx, sy) = (*self.body.spring(X), *self.body.spring(Y));
        let left = (sx.goal - sx.x).hypot(sy.goal - sy.x);
        if left < (0.22 * self.reach).max(26.0 * k)
            && let Some(wrap) = self.wrap.take()
        {
            let ring = &mut self.ring;
            if ring[Opacity] < 0.05 {
                ring.jump(&[(X, sx.x), (Y, sy.x), (W, 14.0 * k), (H, 14.0 * k), (Radius, 7.0 * k)]);
            }
            let radius = (13.0 * k).min(wrap.h / 2.0);
            ring.to(0.26, 0.76, &[(X, wrap.x), (Y, wrap.y), (W, wrap.w), (H, wrap.h), (Radius, radius)]);
            ring.aim(&[(Depth, (11.0 * k).min(wrap.h * 0.2))]); // flat where the label is
            ring.to(0.1, 0.95, &[(Opacity, 1.0)]);
        }
        let b = &mut self.body;
        if !self.out && left < 8.0 * k && b.goal(Opacity) != 0.0 {
            b.to(0.16, 0.95, &[(Opacity, 0.0)]);
        }
        self.lean.goal = (sx.v / (5200.0 * k)).clamp(-0.42, 0.42);
        let mut moving = b.step(dt) | self.ring.step(dt) | self.form.step(dt, 0.004);
        moving |= self.size.step(dt, AT_REST) | self.lean.step(dt, 0.004);
        moving | self.dip.step(dt, 0.004) || self.press_in > 0.0
    }

    pub fn shapes(&self) -> Vec<Shape> {
        let (mut shapes, dip) = (vec![], self.dip.x.clamp(-1.0, 1.0));
        if self.ring[Opacity] > 0.01 {
            shapes.push(self.ring.shape_grown(1.0 - 0.05 * dip));
        }
        let b = &self.body;
        if b[Opacity] > 0.01 {
            let size = self.size.x * (1.0 - 0.16 * dip);
            let form = self.form.x.clamp(0.0, 1.0);
            let mut s = b.shape();
            // The tip stays on the spot, whatever the size and the lean.
            let (c, n) = (self.lean.x.cos(), self.lean.x.sin());
            let away = Self::TIP * size * form;
            (s.x, s.y) = (b[X] + away * (c - n) - s.w / 2.0, b[Y] + away * (c + n) - s.h / 2.0);
            (s.angle, s.arrow, s.arrow_size) = (self.lean.x * form, form, size.max(1.0));
            s.pointer = 1.0;
            let (vx, vy) = (b.spring(X).v, b.spring(Y).v);
            let (seconds, most) = Self::STREAK;
            let keep = seconds.min(most * self.scale / vx.hypot(vy).max(1.0));
            s.trail = (-vx * keep, -vy * keep);
            shapes.push(s);
        }
        shapes
    }
}
