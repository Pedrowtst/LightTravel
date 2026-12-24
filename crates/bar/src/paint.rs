// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What the bar and the notes look like, apart from their glass.

use crate::area::{Area, Rect};
use crate::bar::{BAR, Bar, Button, CARD, Control, FIELD_EDGE, LABEL, PILL, ROW, View, WORDS, step_text};
use crate::color::{BLACK, Color, NIGHT, WHITE};
use crate::field;
use crate::ink::{Form, Ink, Mark, edge};
use crate::pen::Pen;
use crate::stage::Stage;
use crate::text::{Font, Wrap};

const PAPER: Color = Color::of(0x10161E); // what stands on white
const LIGHT: Color = Color::of(0x00BFF3); // the light, a little deeper than on glass so that it shows on white
const TICK: [(f64, f64); 3] = [(-4.0, 0.0), (-1.0, 3.0), (5.0, -4.0)];
const BLINK: f64 = 0.53; // seconds that a caret is there, and then not
const GLEAM: f64 = 1.7; // seconds between two gleams that run over the words while something is going on

/// Everything of the bar but its glass.
pub fn bar(pen: &Pen, bar: &Bar) {
    if bar.view == View::Hidden {
        return;
    }
    pen.from(bar.place, |pen| {
        let all = bar.bar.area();
        let brush = Brush { pen, bar };
        pen.faded(bar.veil(), all.grown(60.0), |_| {
            brush.view();
            for button in &bar.shown {
                match button.control {
                    Control::Field => brush.field(button.area),
                    Control::Stop => brush.stop(button.area),
                    _ => brush.button(button),
                }
            }
        });
        brush.tip();
    });
}

struct Brush<'a> {
    pen: &'a Pen,
    bar: &'a Bar,
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Left,
    Middle,
}

impl Brush<'_> {
    fn ink(&self) -> Color {
        if self.bar.light { NIGHT } else { WHITE }
    }

    /// One line in the middle of a row. What does not fit is cut off.
    fn line(&self, text: &str, font: Font, row: Rect, side: Side, color: Color) {
        let Ok(words) = self.bar.fonts.lay_out(text, font, Wrap::No, 1e5) else { return };
        let row = row.area();
        let x = if side == Side::Middle { row.x + (row.w - words.advance) / 2.0 } else { row.x };
        let at = (x, row.y + (row.h - words.height) / 2.0);
        if words.advance > row.w {
            self.pen.within(row, |pen| pen.words(&words, at, color));
        } else {
            self.pen.words(&words, at, color);
        }
    }

    fn lines(&self, text: &str, font: Font, area: Rect, color: Color) {
        let area = area.area();
        if let Ok(words) = self.bar.fonts.lay_out(text, font, Wrap::Words, area.w) {
            self.pen.within(area, |pen| pen.words(&words, (area.x, area.y), color));
        }
    }

    fn view(&self) {
        let (bar, r, ink) = (self.bar, self.bar.bar, self.ink());
        match bar.view {
            View::Busy | View::Plan => {
                self.gleam(bar.name(), self.label(), ink);
                if bar.view == View::Plan {
                    self.plan();
                }
            }
            View::Voice => self.line(bar.name(), LABEL, self.label(), Side::Left, ink.at(0.92)),
            View::Done => {
                let c = r.area().center();
                let c = (c.0.round(), c.1.round());
                let tick = [(-6.0, 0.0), (-2.0, 5.0), (7.0, -5.0)].map(|(x, y)| (c.0 + x, c.1 + y));
                self.pen.stroke(&[&tick], 2.2, ink.at(0.96));
            }
            View::Paused | View::Trouble => {
                let text = if bar.view == View::Paused { bar.title() } else { bar.trouble.clone() };
                let row = Rect::new(r.x + 18, r.y, r.w - 60, BAR);
                self.line(&text, Font::Text(15), row, Side::Left, ink.at(0.96));
            }
            view if view.is_card() => {
                let (x, width) = (r.x + WORDS, CARD - 2 * WORDS);
                let height = bar.measure(&bar.title(), Font::Title);
                self.lines(&bar.title(), Font::Title, Rect::new(x, r.y + 22, width, height + 4), ink.at(0.96));
                self.lines(&bar.detail(), Font::Text(14), Rect::new(x, r.y + 27 + height, width, 110), ink.at(0.72));
                if view == View::Apps {
                    self.apps();
                } else if view == View::Key {
                    self.pen.fill(Rect::new(x - 6, r.y + bar.words(), width + 12, 38).area(), 19.0, ink.at(0.10));
                }
            }
            _ => {}
        }
    }

    fn apps(&self) {
        let (bar, ink) = (self.bar, self.ink().at(0.96));
        for (i, app) in bar.apps.iter().enumerate() {
            let row = Rect::new(bar.bar.x + WORDS, bar.bar.y + bar.words() + i as i32 * ROW, 200, ROW);
            self.line(&app.name, Font::Text(15), row, Side::Left, ink);
            if app.on {
                let x = row.x + bar.fonts.advance(&app.name, Font::Text(15)) + 14;
                self.tick((x as f64, (row.center().1 + 1) as f64), 1.9, ink);
            }
        }
    }

    fn tick(&self, at: (f64, f64), width: f64, color: Color) {
        self.pen.stroke(&[&TICK.map(|(x, y)| (at.0 + x, at.1 + y))], width, color);
    }

    fn plan(&self) {
        let (bar, ink) = (self.bar, self.ink());
        let (x, y, at) = (bar.bar.x + 18, bar.bar.y + PILL + 6, bar.drive.at);
        for (i, step) in bar.drive.steps.iter().enumerate() {
            let top = y + i as i32 * 28;
            let row = Rect::new(x + 22, top, bar.bar.w - 52, 28);
            let strong = if i == at {
                0.98
            } else if i < at {
                0.7
            } else {
                0.82
            };
            self.line(&step_text(step), Font::Text(15), row, Side::Left, ink.at(strong));
            let middle = ((x + 6) as f64, (top + 14) as f64);
            if i < at {
                self.tick(middle, 1.7, ink.at(0.7));
            } else if i == at {
                self.pen.dot(middle, 4.0, ink.at(0.98));
            } else {
                self.pen.dot(middle, 2.0, ink.at(0.4));
            }
        }
    }

    /// Where the words of a label go, between its round end and the first button.
    fn label(&self) -> Rect {
        let r = self.bar.label();
        let buttons = self.bar.shown.iter().filter(|button| button.control != Control::Close);
        let end = buttons.map(|button| button.area.x).min().unwrap_or(r.right());
        Rect::new(r.x + 15, r.y - 1, end - r.x - 21, PILL)
    }

    /// Words that a soft gleam runs over, so that everybody sees that something is going on.
    fn gleam(&self, text: &str, row: Rect, color: Color) {
        let Ok(words) = self.bar.fonts.lay_out(text, LABEL, Wrap::No, 1e5) else { return };
        let row = row.area();
        let at = (row.x, row.y + (row.h - words.height) / 2.0);
        let wide = words.advance.min(row.w);
        let where_ = (self.bar.now / GLEAM).fract() * (wide + 120.0) - 60.0;
        self.pen.within(row, |pen| pen.gleaming(&words, at, color, row.x + where_));
    }

    fn stop(&self, area: Rect) {
        let c = area.area().center();
        let strong = if self.bar.under == Some(Control::Stop) || self.has_keyboard(Control::Stop) { 1.0 } else { 0.92 };
        self.pen.dot(c, area.w.min(26) as f64 / 2.0, self.ink().at(strong));
        let inside = if self.bar.light { WHITE } else { PAPER };
        self.pen.fill(Area::around(c, 8.0, 8.0), 2.0, inside);
    }

    fn has_keyboard(&self, control: Control) -> bool {
        self.bar.active && self.bar.focus == Some(control)
    }

    fn button(&self, button: &Button) {
        let (bar, control, area) = (self.bar, button.control, button.area);
        let pressed = bar.down == Some(control) && (bar.under == Some(control) || self.has_keyboard(control));
        let near = bar.works(control) && (bar.under == Some(control) || self.has_keyboard(control));
        let soft = |alpha: f64| self.ink().at(alpha / 255.0);
        let plain = if pressed {
            soft(60.0)
        } else if near {
            soft(34.0)
        } else {
            soft(0.0)
        };
        let quiet = if near { soft(58.0) } else { soft(30.0) };
        let solid = match (near, bar.light) {
            (false, _) => self.ink(),
            (true, true) => Color::of(0x2A333D),
            (true, false) => Color::of(0xDDE3E9),
        };
        let (font, radius, ground, color): (_, f64, _, _) = match control {
            Control::Mic if bar.hears() => (Font::Icon(16), 16.0, solid, if bar.light { WHITE } else { PAPER }),
            Control::Mode if bar.view == View::Voice => (Font::Icon(13), 12.0, plain, self.ink()),
            Control::Close if bar.corner().is_some() => (Font::Icon(9), 12.0, plain, self.ink()),
            Control::Mic | Control::Mode => (Font::Icon(16), 16.0, plain, self.ink()),
            Control::Close => (Font::Icon(12), 16.0, plain, self.ink()),
            Control::Allow => (Font::Text(14), 17.0, solid, if bar.light { WHITE } else { PAPER }),
            Control::Resume => (Font::Text(14), 15.0, solid, if bar.light { WHITE } else { PAPER }),
            Control::Reveal => (Font::Text(13), 13.0, quiet, self.ink()),
            Control::App(i) => (Font::Text(14), 15.0, if bar.apps[i].on { plain } else { quiet }, self.ink()),
            _ => (Font::Text(14), 17.0, quiet, self.ink()),
        };
        if ground.a > 0.0 {
            self.pen.fill(self.pen.sharp(area.area()), radius.min(area.h as f64 / 2.0), ground);
        }
        self.line(&button.says, font, area, Side::Middle, color);
    }

    fn field(&self, area: Rect) {
        let (bar, field, ink) = (self.bar, &self.bar.field, self.ink());
        let Ok(line) = field::lay_out("x", &bar.fonts) else { return };
        let high = line.height - 1.0; // of a line, without what rounding adds between two of them
        let row = area.area();
        let (x, y) = (row.x + FIELD_EDGE, row.y + ((row.h - high + 1.0) / 2.0).floor());
        let inside = Area::new(x, row.y, row.w - 2.0 * FIELD_EDGE, row.h);
        let (text, caret) = field.shown();
        self.pen.within(inside.grown(1.0), |pen| {
            if text.is_empty() {
                if let Ok(words) = field::lay_out(&field.placeholder, &bar.fonts) {
                    pen.words(&words, (x, y), ink.at(0.62));
                }
            }
            let Ok(words) = field::lay_out(&text, &bar.fonts) else { return };
            let place = |at| x - field.scroll + field::caret_at(&words, at);
            let (from, to) = field.selection();
            if from != to && field.draft.is_none() {
                let (left, right) = (place(from), place(to));
                pen.fill(Area::new(left, y, right - left, high), 0.0, ink.at(60.0 / 255.0));
            }
            pen.words(&words, (x - field.scroll, y), ink.at(0.96));
            if let Some((from, to)) = field.draft_range() {
                let (left, right) = (place(from), place(to));
                pen.fill(Area::new(left, y + high - 1.5, right - left, 1.0), 0.0, ink.at(0.96));
            }
            let there = (bar.now - bar.caret_from) % (2.0 * BLINK) < BLINK;
            if self.has_keyboard(Control::Field) && there {
                pen.fill(Area::new(place(caret).round(), y, 1.0, high), 0.0, ink);
            }
        });
    }

    fn tip(&self) {
        let (Some(text), Some(control)) = (self.bar.tip(), self.bar.under) else { return };
        let (Some(area), Ok(words)) =
            (self.bar.rect_of(control), self.bar.fonts.lay_out(&text, Font::Text(13), Wrap::No, 1e4))
        else {
            return;
        };
        let (w, h) = (words.advance + 20.0, words.height + 10.0);
        let bottom = self.bar.bar.y + self.bar.bar.h;
        let ground = Area::around((area.center().0 as f64, bottom as f64 + 8.0 + h / 2.0), w, h);
        self.pen.fill(ground.grown(1.0), 7.0, BLACK.at(0.25));
        self.pen.fill(ground, 6.0, Color::of(0x1A1D25));
        self.pen.words(&words, (ground.x + 10.0, ground.y + 5.0), Color::of(0xF4F6FA));
    }
}

/// When a caret that blinks changes next after this moment, if there is one.
pub fn next_blink(bar: &Bar, after: f64) -> f64 {
    if !bar.active || bar.focus != Some(Control::Field) || bar.rect_of(Control::Field).is_none() {
        return f64::INFINITY;
    }
    bar.caret_from + (((after - bar.caret_from) / BLINK).floor() + 1.0) * BLINK
}

/// Where the caret is on the screen, in units: for input methods and magnifiers.
pub fn caret_on_screen(bar: &Bar) -> Option<Area> {
    let area = bar.rect_of(Control::Field)?.moved(bar.place).area();
    let (text, caret) = bar.field.shown();
    let words = field::lay_out(&text, &bar.fonts).ok()?;
    let x = area.x + FIELD_EDGE - bar.field.scroll + field::caret_at(&words, caret);
    Some(Area::new(x, area.y + 8.0, 1.0, words.height))
}

/// What the notes are drawn with, apart from their glass and their light.
pub fn notes(pen: &Pen, ink: &Ink, stage: &Stage) {
    for m in &ink.marks {
        let age = (ink.now - m.started).max(0.0);
        let progress = 1.0 - (1.0 - (age / 0.19).min(1.0)).powi(3);
        let fade = (age / 0.08).min((m.until - ink.now) / 0.28).clamp(0.0, 1.0);
        if m.color.is_some() || !m.form.is_around() {
            outline(pen, m, m.color.unwrap_or(LIGHT), progress, fade);
        }
        note(pen, m, stage, fade);
    }
}

fn note(pen: &Pen, m: &Mark, stage: &Stage, fade: f64) {
    let (Some(r), Some(words)) = (m.note, &m.words) else { return };
    let light = stage.notes.iter().find(|(id, _)| *id == m.id).is_none_or(|(_, callout)| callout.card.light);
    let (color, seen) = (if light { NIGHT } else { WHITE }, fade * m.seen);
    if seen <= 0.0 {
        return;
    }
    let (at, color) = ((r.x + 16.0, r.y + 10.0), color.at(seen));
    pen.within(r, |pen| {
        let Some(letter) = m.pen() else { return pen.words(words, at, color) };
        // The lines above are written. In this one, the light is as far as this letter.
        let (x, y, high) = words.letter(letter);
        pen.within(Area::new(r.x, r.y, r.w, 10.0 + y), |pen| pen.words(words, at, color));
        pen.within(Area::new(r.x, at.1 + y, 16.0 + x, high), |pen| pen.words(words, at, color));
        let tip = (at.0 + x + 4.0, at.1 + y + 0.56 * high);
        for (size, alpha) in [(9.0, 0.14), (6.0, 0.30), (3.4, 1.0)] {
            pen.dot(tip, size, if size < 4.0 && !light { WHITE } else { LIGHT }.at(alpha * seen));
        }
    });
}

/// The shape of a mark as a line of light, as far as it has been drawn.
fn outline(pen: &Pen, m: &Mark, color: Color, progress: f64, fade: f64) {
    let r = m.rect;
    let path = match m.form {
        Form::Circle => arc(r.center(), r.w / 2.0, r.h / 2.0, 0.0, 360.0),
        Form::Box => {
            let (e, w, h) = (8f64.min(r.w / 2.0).min(r.h / 2.0), r.right(), r.bottom());
            let corner = |x: f64, y: f64, from: f64| arc((x, y), e, e, from, 90.0);
            let corners = [
                corner(r.x + e, r.y + e, 180.0),
                corner(w - e, r.y + e, 270.0),
                corner(w - e, h - e, 0.0),
                corner(r.x + e, h - e, 90.0),
            ];
            let mut path = corners.concat();
            path.push(path[0]);
            path
        }
        Form::Underline => vec![(r.x, r.bottom()), (r.right(), r.bottom())],
        _ => curve(&m.points),
    };
    stroke(pen, &path, color, progress, fade, m.form == Form::Arrow);
    if let Some(note) = m.note
        && m.form.is_around()
    {
        let end = edge(&r, &note);
        let start =
            (end.0.max(note.x + 12.0).min(note.right() - 12.0), end.1.max(note.y + 12.0).min(note.bottom() - 12.0));
        stroke(pen, &[start, end], color, progress, fade, false);
    }
}

/// A line of light: a soft glow, a bright edge, and the colour inside.
fn stroke(pen: &Pen, path: &[(f64, f64)], color: Color, progress: f64, fade: f64, arrow: bool) {
    if path.len() < 2 {
        return;
    }
    let path = trimmed(path, progress);
    let (tip, before) = (path[path.len() - 1], *trimmed(&path, 0.965).last().unwrap());
    let angle = (tip.1 - before.1).atan2(tip.0 - before.0);
    let wing = |offset: f64| [tip, (tip.0 - (angle + offset).cos() * 14.0, tip.1 - (angle + offset).sin() * 14.0)];
    let wings = [wing(-0.50), wing(0.50)];
    let mut lines: Vec<&[(f64, f64)]> = vec![&path];
    if arrow && progress > 0.8 {
        lines.extend(wings.iter().map(|w| w.as_slice()));
    }
    for (shade, alpha, width) in [(color, 30.0, 12.0), (color, 60.0, 7.5), (WHITE, 225.0, 4.6), (color, 255.0, 2.7)] {
        pen.stroke(&lines, width, shade.at(alpha / 255.0 * fade));
    }
}

fn arc(c: (f64, f64), rx: f64, ry: f64, from: f64, sweep: f64) -> Vec<(f64, f64)> {
    let steps = (sweep / 4.0) as usize;
    let at = |i: usize| (from + sweep * i as f64 / steps as f64).to_radians();
    (0..=steps).map(|i| (c.0 + rx * at(i).cos(), c.1 + ry * at(i).sin())).collect()
}

/// A soft line that goes by all these points.
fn curve(points: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let Some(&first) = points.first() else { return vec![] };
    let mut path = vec![first];
    for i in 1..points.len().saturating_sub(1) {
        let (a, b, next) = (path[path.len() - 1], points[i], points[i + 1]);
        let c = ((b.0 + next.0) / 2.0, (b.1 + next.1) / 2.0);
        for step in 1..=16 {
            let t = step as f64 / 16.0;
            let mix = |a: f64, b: f64, c: f64| (1.0 - t) * (1.0 - t) * a + 2.0 * t * (1.0 - t) * b + t * t * c;
            path.push((mix(a.0, b.0, c.0), mix(a.1, b.1, c.1)));
        }
    }
    path.extend(points.last());
    path
}

/// The first part of a line.
fn trimmed(path: &[(f64, f64)], share: f64) -> Vec<(f64, f64)> {
    let length = |a: &(f64, f64), b: &(f64, f64)| (b.0 - a.0).hypot(b.1 - a.1);
    let mut left = path.windows(2).map(|w| length(&w[0], &w[1])).sum::<f64>() * share;
    let mut out = vec![path[0]];
    for w in path.windows(2) {
        let one = length(&w[0], &w[1]);
        if one > left {
            let t = left / one;
            out.push((w[0].0 + (w[1].0 - w[0].0) * t, w[0].1 + (w[1].1 - w[0].1) * t));
            return out;
        }
        left -= one;
        out.push(w[1]);
    }
    out
}

/// How far down the words of the bar can reach, in units from the top of its stage.
pub fn reach(bar: &Bar) -> Rect {
    if bar.view == View::Hidden {
        return Rect::default();
    }
    let (whole, tip) = (bar.whole(), if bar.tip().is_some() { 40 } else { 0 });
    Rect::new(whole.x - 40, 0, whole.w + 80, whole.bottom() + 8 + tip).moved(bar.place)
}
