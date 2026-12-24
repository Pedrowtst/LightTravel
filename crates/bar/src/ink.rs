// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Drawings and answers on the screen, placed beside what they are about, where there is room.
//!
//! A scene is one batch of up to twelve marks. Their places come in thousandths of the screen.

use std::rc::Rc;

use crate::area::{Area, Rect};
use crate::color::Color;
use crate::motion::{Callout, Of::Opacity, Place, Ring};
use crate::stage::Stage;
use crate::talk::Item;
use crate::text::{Fonts, Words};

const MOST: usize = 12;
const FULL: f64 = 20.0; // of a place with so much on it, somebody reads there. 255 is the most
const ANSWERS: f64 = 0.05; // how much each pixel counts that an answer is away from the bar
const ANSWER: u64 = 0; // the number of the mark with the answer, of which there is only one
const PER_S: f64 = 75.0; // letters that flow out of the pen in a second. It hurries when it has fallen behind

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Text,
    Answer,
    Point,
    Circle,
    Box,
    Underline,
    Line,
    Arrow,
}

impl Form {
    fn named(name: &str) -> Form {
        match name {
            "answer" => Form::Answer,
            "point" => Form::Point,
            "circle" => Form::Circle,
            "box" => Form::Box,
            "underline" => Form::Underline,
            "line" => Form::Line,
            "arrow" => Form::Arrow,
            _ => Form::Text,
        }
    }

    /// Marks that belong to a thing on the screen.
    pub fn is_around(self) -> bool {
        matches!(self, Form::Point | Form::Circle | Form::Box | Form::Underline)
    }
}

#[derive(Clone)]
pub struct Mark {
    pub id: u64,
    pub form: Form,
    pub rect: Area,
    pub text: String,
    pub color: Option<Color>, // one that somebody asked for. Else it is LightTravel's own light
    pub points: Vec<(f64, f64)>,
    pub started: f64,
    pub until: f64,
    pub note: Option<Area>,
    pub words: Option<Words>,
    pub seen: f64,    // how far its words have appeared
    pub written: f64, // and how many letters of them the light has written, in units of UTF-16
}

impl Mark {
    fn letters(&self) -> f64 {
        self.text.encode_utf16().count() as f64
    }

    /// The letter that is being written right now.
    pub fn pen(&self) -> Option<usize> {
        (self.words.is_some() && self.written < self.letters()).then_some(self.written as usize)
    }
}

pub struct Ink {
    fonts: Rc<Fonts>,
    pub room: Room,
    pub marks: Vec<Mark>,
    pub now: f64,
    ticked: f64,
    bar: Area, // where the bar is, with some space around it
    answer: String,
    answer_done: bool,
    last_id: u64,
}

impl Ink {
    pub fn new(fonts: Rc<Fonts>, screen: Rect) -> Ink {
        let (w, h) = (screen.w as f64, screen.h as f64);
        Ink {
            fonts,
            room: Room { width: w, height: h, full: None },
            marks: vec![],
            now: 0.0,
            ticked: 0.0,
            bar: Area::new(w / 2.0 - 180.0, 0.0, 360.0, 100.0),
            answer: String::new(),
            answer_done: true,
            last_id: ANSWER,
        }
    }

    fn point(&self, x: f64, y: f64) -> (f64, f64) {
        (self.room.width * x / 1000.0, self.room.height * y / 1000.0)
    }

    pub fn draw(&mut self, items: &[Item], seconds: f64, replace: bool, bar: Rect, stage: &mut Stage) {
        self.know(bar);
        if replace {
            self.marks.clear();
        }
        for item in items.iter().take(MOST) {
            let form = Form::named(&item.shape);
            self.last_id += 1;
            let mut mark = Mark {
                id: if form == Form::Answer { ANSWER } else { self.last_id },
                form,
                rect: Area::default(),
                text: item.text.trim().to_owned(),
                color: Color::named(&item.color),
                points: item.points.iter().take(80).map(|p| self.point(p.x, p.y)).collect(),
                started: self.now,
                until: self.now + seconds.min(90.0).max(2.0),
                note: None,
                words: None,
                seen: 0.0,
                written: 0.0,
            };
            let (w, h) = self.point(item.w, item.h);
            mark.rect = around(&mark.points).unwrap_or(Area::around(self.point(item.x, item.y), w, h));
            self.marks.push(mark);
        }
        let too_many = self.marks.len().saturating_sub(MOST);
        self.marks.drain(..too_many);
        self.lay_out();
        self.mold(stage);
    }

    /// Where the bar is. One that is hidden comes back to where it was.
    fn know(&mut self, bar: Rect) {
        if bar.w > 0 {
            self.bar = Area::new(bar.x as f64 - 20.0, bar.y as f64 - 12.0, bar.w as f64 + 40.0, bar.h as f64 + 30.0);
        }
    }

    /// An answer hangs on the bar. When a card opens there, it makes room, and afterwards it comes back.
    pub fn hang_on(&mut self, bar: Rect, stage: &mut Stage) {
        let before = self.bar;
        let Some(at) = self.marks.iter().position(|m| m.form == Form::Answer) else { return };
        self.know(bar);
        let Some(note) = self.marks[at].note.filter(|_| self.bar != before) else { return };
        let others = self.marks.iter().filter(|m| m.form != Form::Answer);
        let avoid: Vec<Area> =
            std::iter::once(self.bar).chain(others.flat_map(|m| std::iter::once(m.rect).chain(m.note))).collect();
        self.marks[at].note = Some(self.room.below(note.w, note.h, &avoid));
        self.mold(stage);
    }

    fn lay_out(&mut self) {
        let mut avoid = vec![self.bar];
        for m in &self.marks {
            if !matches!(m.form, Form::Text | Form::Answer) {
                avoid.push(m.rect.grown(if m.text.is_empty() { 0.0 } else { 20.0 }));
            }
        }
        for m in &mut self.marks {
            if m.text.is_empty() {
                continue;
            }
            let answer = m.form == Form::Answer;
            let limit = (self.room.width - 74.0).min(if answer { 440.0 } else { 300.0 });
            // A growing answer keeps its lines, so that they do not jump about while it is written.
            let Ok(words) = self.fonts.note(&m.text, limit, !answer) else { continue };
            let (w, h) = (words.width.max(40.0), (words.height + 4.0).min(self.room.height - 80.0));
            let (w, h) = (w + 32.0, h + 16.0);
            let note = match answer {
                true => self.room.below(w, h, &avoid),
                false => self.room.place(w, h, &avoid, Some(&m.rect)),
            };
            avoid.push(note);
            (m.words, m.note) = (Some(words), Some(note));
        }
    }

    pub fn append_answer(&mut self, text: &str, bar: Rect, stage: &mut Stage) {
        if self.answer_done {
            self.answer.clear();
        }
        self.answer_done = false;
        self.answer += text;
        let before = self.marks.iter().position(|m| m.form == Form::Answer).map(|i| self.marks.remove(i));
        let item = Item { shape: "answer".to_owned(), text: self.answer.clone(), ..Default::default() };
        let seconds = (self.answer.chars().count() as f64 * 0.07).max(12.0);
        self.draw(&[item], seconds, false, bar, stage);
        if let Some(before) = before
            && let Some(mut now) = self.marks.pop()
        {
            (now.started, now.seen, now.written) = (before.started, before.seen, before.written);
            if let (Some(old), Some(new)) = (before.note, now.note) {
                now.note = Some(self.keep_place(&old, new));
            }
            self.marks.push(now);
            self.mold(stage);
        }
    }

    /// A growing answer stays where it is while it fits there.
    fn keep_place(&self, before: &Area, new: Area) -> Area {
        let same = Area::around(before.center(), new.w, new.h);
        let frame = Area::new(10.0, 10.0, self.room.width - 20.0, self.room.height - 50.0);
        let free = |m: &Mark| !same.meets(&m.rect) && !m.note.is_some_and(|note| same.meets(&note));
        let fits = frame.contains(&same)
            && !self.bar.meets(&same)
            && self.marks.iter().all(free)
            && self.room.cost(&same) < FULL;
        if fits { same } else { new }
    }

    pub fn finish_answer(&mut self) {
        self.answer_done = true;
    }

    pub fn clear_answer(&mut self, stage: &mut Stage) {
        self.answer.clear();
        self.answer_done = true;
        self.marks.retain(|m| m.form != Form::Answer);
        self.mold(stage);
    }

    pub fn clear(&mut self, stage: &mut Stage) {
        self.marks.clear();
        self.answer_done = true;
        self.mold(stage);
        stage.cursor.go_home();
    }

    /// The display has another size now.
    pub fn follow(&mut self, screen: Rect, stage: &mut Stage) {
        (self.room.width, self.room.height) = (screen.w as f64, screen.h as f64);
        self.mold(stage);
    }

    /// Gives every mark its light and every note its glass card.
    fn mold(&mut self, stage: &mut Stage) {
        let k = stage.scale;
        let mut molded = vec![];
        for m in &self.marks {
            let ring = (m.form.is_around() && m.color.is_none()).then(|| ring(m, k));
            let card = m.note.map(|note| Place {
                x: note.center().0 * k,
                y: note.center().1 * k,
                w: note.w * k,
                h: note.h * k,
            });
            if ring.is_none() && card.is_none() {
                continue;
            }
            molded.push(m.id);
            let spark = stage.spark();
            let light = stage.bar.light;
            let callout = match stage.notes.iter().position(|(id, _)| *id == m.id) {
                Some(i) => &mut stage.notes[i].1,
                None => {
                    let mut new = Callout::new(k);
                    new.tone(light);
                    stage.notes.push((m.id, new));
                    &mut stage.notes.last_mut().unwrap().1
                }
            };
            callout.show(spark, ring, card);
        }
        for (id, callout) in &mut stage.notes {
            if !molded.contains(id) && !callout.leaving() {
                callout.leave();
            }
        }
    }

    /// Takes away what has been there long enough.
    pub fn tick(&mut self, stage: &mut Stage) {
        let before = self.marks.len();
        self.marks.retain(|m| m.until > self.now);
        if self.marks.len() != before {
            self.mold(stage);
        }
        for m in &mut self.marks {
            // The card opens first, then the words are there.
            if let Some((_, callout)) = stage.notes.iter().find(|(id, _)| *id == m.id) {
                let card = &callout.card;
                m.seen = m.seen.max((card[Opacity] * (card.arrived() - 0.80) / 0.16).min(1.0));
            }
        }
        let passed = (self.now - std::mem::replace(&mut self.ticked, self.now)).clamp(0.0, 0.1);
        for m in self.marks.iter_mut().filter(|m| m.seen > 0.2) {
            let all = m.letters();
            m.written = (m.written + passed * PER_S.max(3.0 * (all - m.written))).min(all);
        }
    }

    /// Whether something here appears or fades right now.
    pub fn moving(&self) -> bool {
        self.marks.iter().any(|m| self.now - m.started < 0.9 || m.until - self.now < 0.35 || m.pen().is_some())
    }

    /// When the next one begins to fade.
    pub fn due(&self) -> f64 {
        self.marks.iter().map(|m| m.until - 0.35).fold(f64::INFINITY, f64::min)
    }
}

/// The light around a thing, under it, or at the edge nearest to its note.
fn ring(m: &Mark, k: f64) -> Ring {
    let (r, c) = (m.rect, m.rect.center());
    let pixels = |x: f64, y: f64, w: f64, h: f64, radius: f64, tint| Ring {
        x: x * k,
        y: y * k,
        w: w * k,
        h: h * k,
        radius: radius * k,
        tint,
    };
    match m.form {
        Form::Point => {
            let at = m.note.map_or(c, |note| edge(&r, &note));
            pixels(at.0, at.1, 9.0, 9.0, 4.5, 1.0)
        }
        Form::Underline => pixels(c.0, r.bottom(), r.w, 3.2, 1.6, 1.0),
        _ => {
            let h = r.h.max(26.0);
            let radius = if m.form == Form::Circle { h / 2.0 } else { (h / 2.0).min(12.0) };
            pixels(c.0, c.1, r.w.max(26.0), h, radius, 0.0)
        }
    }
}

/// The point on the edge of a thing that is nearest to its note.
pub fn edge(thing: &Area, note: &Area) -> (f64, f64) {
    let (x, y) = note.center();
    (x.max(thing.x).min(thing.right()), y.max(thing.y).min(thing.bottom()))
}

fn around(points: &[(f64, f64)]) -> Option<Area> {
    let least = |of: fn(&(f64, f64)) -> f64| points.iter().map(of).fold(f64::INFINITY, f64::min);
    let most = |of: fn(&(f64, f64)) -> f64| points.iter().map(of).fold(f64::NEG_INFINITY, f64::max);
    let (x, y) = (least(|p| p.0), least(|p| p.1));
    (!points.is_empty()).then(|| Area::new(x, y, most(|p| p.0) - x, most(|p| p.1) - y))
}

const COLUMNS: usize = 96;
const ROWS: usize = 54;

/// Where on the screen there is room. A rectangle costs four lookups, whatever its size.
pub struct Room {
    pub width: f64,
    pub height: f64,
    full: Option<Vec<[i32; COLUMNS + 1]>>, // how much there is above and to the left of every cell
}

impl Room {
    /// One byte for each cell, from empty to full of text and edges.
    pub fn load(&mut self, encoded: &str) {
        let Some(cells) = decode(encoded).filter(|cells| cells.len() == COLUMNS * ROWS) else { return };
        let mut table = vec![[0; COLUMNS + 1]];
        for (y, row) in cells.chunks_exact(COLUMNS).enumerate() {
            let (mut sums, mut total) = ([0; COLUMNS + 1], 0);
            for (x, &v) in row.iter().enumerate() {
                total += v as i32;
                sums[x + 1] = table[y][x + 1] + total;
            }
            table.push(sums);
        }
        self.full = Some(table);
    }

    /// How full it is in this area, 0 to 255.
    pub fn cost(&self, a: &Area) -> f64 {
        let Some(full) = &self.full else { return 0.0 };
        let cells = |from: f64, size: f64, whole: f64, most: usize| {
            let (first, last) = (from * most as f64 / whole, ((from + size) * most as f64 / whole).ceil());
            ((first as i64).max(0) as usize, (last as i64).min(most as i64))
        };
        let ((x1, x2), (y1, y2)) = (cells(a.x, a.w, self.width, COLUMNS), cells(a.y, a.h, self.height, ROWS));
        let size = (x2 - x1 as i64) * (y2 - y1 as i64);
        let (x1, x2, y1, y2) = (x1.min(COLUMNS), x2.max(0) as usize, y1.min(ROWS), y2.max(0) as usize);
        (full[y2][x2] - full[y1][x2] - full[y2][x1] + full[y1][x1]) as f64 / size.max(1) as f64
    }

    /// How much text the thread between a thing and its note would run across.
    fn way(&self, thing: &Area, note: &Area) -> f64 {
        let sorted = |a: f64, b: f64| if a <= b { (a, b) } else { (b, a) };
        if note.x > thing.right() || note.right() < thing.x {
            let (left, right) = sorted(note.x.max(thing.x), note.right().min(thing.right()));
            let middle = note.center().1.max(thing.y).min(thing.bottom());
            return self.cost(&Area::new(left, middle - 8.0, right - left, 16.0));
        }
        let (top, bottom) = sorted(note.y.max(thing.y), note.bottom().min(thing.bottom()));
        let middle = note.center().0.max(thing.x).min(thing.right());
        self.cost(&Area::new(middle - 8.0, top, 16.0, bottom - top))
    }

    /// An answer belongs to the bar, where the person looks and writes. So it comes right below, unless there is much to
    /// read or something else already. The bar is the first thing to avoid.
    fn below(&self, w: f64, h: f64, avoid: &[Area]) -> Area {
        let bar = &avoid[0];
        let here = Area::new(bar.center().0 - w / 2.0, bar.bottom(), w, h);
        let is_free = avoid[1..].iter().all(|other| !here.meets(other)) && self.cost(&here) < FULL;
        if is_free { here } else { self.find(w, h, avoid, here.center(), ANSWERS, |_| 0.0) }
    }

    /// The nearest free room first, and never over a thing if there is any other place.
    pub fn place(&self, w: f64, h: f64, avoid: &[Area], thing: Option<&Area>) -> Area {
        match thing {
            Some(thing) => self.find(w, h, avoid, thing.center(), 0.11, |here| 0.4 * self.way(thing, here)),
            None => self.find(w, h, avoid, (self.width * 0.61, self.height * 0.64), 0.035, |_| 0.0),
        }
    }

    /// Where the least is covered. near and far: where it should be, and how much each pixel from there counts. A place full
    /// of text counts up to 255.
    fn find(&self, w: f64, h: f64, avoid: &[Area], near: (f64, f64), far: f64, besides: impl Fn(&Area) -> f64) -> Area {
        let taken: Vec<Area> = avoid.iter().map(|a| a.grown(12.0)).collect();
        let last_x = ((self.width - w - 12.0) as i32).max(12);
        let last_y = ((self.height - h - 40.0) as i32).max(12);
        let step = ((self.width / 58.0) as i32).max(18) as usize;
        let spots = |last: i32| (12..last).step_by(step).chain([last]);
        let (mut best, mut found) = (f64::INFINITY, Area::new(12.0, 12.0, w, h));
        for y in spots(last_y) {
            for x in spots(last_x) {
                let here = Area::new(x as f64, y as f64, w, h);
                let shared = |a: &Area| {
                    1000.0
                        + (here.right().min(a.right()) - here.x.max(a.x))
                            * (here.bottom().min(a.bottom()) - here.y.max(a.y))
                };
                let overlap: f64 = taken.iter().filter(|a| here.meets(a)).map(shared).sum();
                if overlap > best {
                    continue;
                }
                let (cx, cy) = here.center();
                let way = (cx - near.0).hypot(cy - near.1);
                let score = overlap + way * far + self.cost(&here) + besides(&here);
                if score < best {
                    (best, found) = (score, here);
                }
            }
        }
        found
    }
}

/// Base64, as it comes in a line of JSON.
fn decode(text: &str) -> Option<Vec<u8>> {
    let (mut out, mut bits, mut count) = (Vec::with_capacity(text.len() * 3 / 4), 0u32, 0);
    for c in text.bytes().filter(|c| *c != b'=') {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | value as u32;
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(bytes: &[u8]) -> String {
        let letters = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for three in bytes.chunks(3) {
            let bits = (0..3).fold(0, |bits, i| bits << 8 | *three.get(i).unwrap_or(&0) as u32);
            for i in 0..=three.len() {
                out.push(letters[(bits >> (18 - 6 * i) & 63) as usize] as char);
            }
        }
        out + ["", "==", "="][bytes.len() % 3]
    }

    fn ink(w: i32, h: i32) -> (Ink, Stage) {
        (Ink::new(Rc::new(Fonts::new().unwrap()), Rect::new(0, 0, w, h)), Stage::new(1.0))
    }

    #[test]
    fn notes_avoid_what_is_on_the_screen() {
        let (mut ink, _) = ink(960, 540);
        let row: Vec<u8> = [[0u8; 36].as_slice(), &[255; 60]].concat();
        ink.room.load(&encode(&row.repeat(54)));
        let quiet = ink.room.place(180.0, 60.0, &[], None);
        assert!(quiet.right() <= 360.0, "{quiet:?}");
        let other = ink.room.place(180.0, 60.0, &[quiet], None);
        assert!(!quiet.meets(&other));
    }

    #[test]
    fn ten_notes_find_room_beside_ten_things() {
        let (mut ink, mut stage) = ink(1366, 768);
        let item = |x, y| Item { x, y, shape: "point".into(), text: "Use this control".into(), ..Default::default() };
        let items: Vec<Item> =
            [100.0, 300.0, 500.0, 700.0, 900.0].iter().flat_map(|&x| [item(x, 250.0), item(x, 600.0)]).collect();
        ink.draw(&items, 14.0, true, Rect::new(523, 12, 320, 48), &mut stage);
        let screen = Area::new(0.0, 0.0, 1366.0, 768.0);
        for m in &ink.marks {
            let note = m.note.unwrap();
            assert!(screen.contains(&note) && !note.meets(&ink.bar));
            for other in &ink.marks {
                assert!(!other.rect.meets(&note));
                assert!(m.id == other.id || !other.note.unwrap().meets(&note));
            }
        }
        assert_eq!(stage.notes.len(), 10);
    }

    #[test]
    fn an_answer_grows_in_its_place() {
        let (mut ink, mut stage) = ink(1536, 864);
        let bar = Rect::new(608, 12, 320, 48);
        ink.append_answer("The file ", bar, &mut stage);
        let first = ink.marks[0].note.unwrap();
        ink.now = 1.0;
        ink.append_answer("is here. It lies beside the others, in the folder for this year.", bar, &mut stage);
        assert_eq!((ink.marks.len(), ink.marks[0].started), (1, 0.0));
        assert_eq!(ink.marks[0].text, "The file is here. It lies beside the others, in the folder for this year.");
        let grown = ink.marks[0].note.unwrap();
        assert!(grown.w > first.w && (grown.center().0 - first.center().0).abs() < 1.0);
        assert_eq!((grown.y, grown.center().0.round()), (78.0, 768.0), "right below the bar");
        assert_eq!(stage.notes.len(), 1, "still the same card");
        // A card opens in the bar, and is gone again.
        ink.hang_on(Rect::new(568, 12, 400, 180), &mut stage);
        assert_eq!(ink.marks[0].note.unwrap(), Area { y: 210.0, ..grown });
        ink.hang_on(Rect::default(), &mut stage);
        assert_eq!(ink.marks[0].note.unwrap().y, 210.0, "without a bar it stays");
        ink.hang_on(bar, &mut stage);
        assert_eq!(ink.marks[0].note.unwrap(), grown);
        ink.finish_answer();
        ink.append_answer("Another one", bar, &mut stage);
        assert_eq!(ink.marks[0].text, "Another one");
        ink.clear_answer(&mut stage);
        assert!(ink.marks.is_empty());
    }

    #[test]
    fn an_answer_covers_nothing_that_somebody_reads() {
        let (mut ink, mut stage) = ink(1536, 864);
        let bar = Rect::new(608, 12, 320, 48);
        // A page with text in the middle, and nothing on its right.
        let page: Vec<u8> = (0..COLUMNS * ROWS).map(|i| if i % COLUMNS < 60 { 140 } else { 0 }).collect();
        ink.room.load(&encode(&page));
        ink.append_answer("Canberra, and not Sydney.", bar, &mut stage);
        let note = ink.marks[0].note.unwrap();
        assert!(note.x >= 1536.0 * 60.0 / 96.0 - 1.0 && note.y < 200.0, "beside the text, and near the bar: {note:?}");
        assert!(ink.room.cost(&note) < 1.0);
        // On an empty one it is right below.
        ink.clear_answer(&mut stage);
        ink.room.load(&encode(&[0; COLUMNS * ROWS]));
        ink.append_answer("Canberra, and not Sydney.", bar, &mut stage);
        assert_eq!(ink.marks[0].note.unwrap().y, 78.0);
    }

    #[test]
    fn it_reads_base64() {
        for text in ["", "a", "ab", "abc", "LightTravel!"] {
            assert_eq!(decode(&encode(text.as_bytes())).unwrap(), text.as_bytes());
        }
        assert_eq!(decode("Zm9v*"), None);
    }
}
