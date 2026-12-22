// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The one field for text: what is in it, and where its caret and its selection are.
//!
//! Places count in UTF-16, as everything in Windows does that has to do with text.

use windows::Win32::Graphics::DirectWrite::{DWRITE_CLUSTER_METRICS, DWRITE_HIT_TEST_METRICS};
use windows::core::BOOL;

use crate::text::{Font, Fonts, Words, Wrap};

pub const LETTERS: Font = Font::Text(17);
const MOST: usize = 32767; // letters
const STEPS: usize = 200; // that can be taken back

#[derive(Clone, Default, PartialEq, Debug)]
struct Moment {
    text: Vec<u16>,
    anchor: usize,
    caret: usize,
}

/// What the last change was, so that a word that is typed is taken back in one step.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Change {
    #[default]
    Other,
    Typed,
    Erased,
}

#[derive(Default)]
pub struct Field {
    now: Moment,
    before: Vec<Moment>,
    after: Vec<Moment>,
    last: Change,
    pub secret: bool,
    pub placeholder: String,
    /// What an input method is still writing, and where its own caret is in that.
    pub draft: Option<(Vec<u16>, usize)>,
    pub scroll: f64, // how far a long text has moved to the left
}

/// Where the caret goes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Go {
    Left,
    Right,
    WordLeft,
    WordRight,
    Start,
    End,
}

impl Field {
    pub fn new(placeholder: &str, secret: bool) -> Field {
        Field { placeholder: placeholder.to_owned(), secret, ..Default::default() }
    }

    pub fn text(&self) -> String {
        String::from_utf16_lossy(&self.now.text)
    }

    pub fn is_empty(&self) -> bool {
        self.now.text.is_empty()
    }

    pub fn clear(&mut self) {
        *self = Field::new(&self.placeholder, self.secret);
    }

    pub fn selection(&self) -> (usize, usize) {
        (self.now.anchor.min(self.now.caret), self.now.anchor.max(self.now.caret))
    }

    pub fn selected(&self) -> String {
        let (from, to) = self.selection();
        String::from_utf16_lossy(&self.now.text[from..to])
    }

    /// The text as it is shown, with what an input method is writing, and the place of the caret.
    pub fn shown(&self) -> (String, usize) {
        let mut text = if self.secret { vec![0x25CF; self.now.text.len()] } else { self.now.text.clone() };
        for unit in &mut text {
            if *unit < 0x20 || matches!(*unit, 0x2028 | 0x2029) {
                *unit = b' ' as u16; // one line, whatever was pasted
            }
        }
        let mut caret = self.now.caret;
        if let Some((draft, at)) = &self.draft {
            text.splice(caret..caret, draft.iter().copied());
            caret += at;
        }
        (String::from_utf16_lossy(&text), caret)
    }

    /// Where the draft of an input method begins and ends in the text that is shown.
    pub fn draft_range(&self) -> Option<(usize, usize)> {
        self.draft.as_ref().map(|(draft, _)| (self.now.caret, self.now.caret + draft.len()))
    }

    pub fn insert(&mut self, text: &str) {
        let mut new: Vec<u16> = text.encode_utf16().collect();
        let (from, to) = self.selection();
        new.truncate(MOST - (self.now.text.len() - (to - from)));
        if new.is_empty() && from == to {
            return;
        }
        let one = text.chars().count() == 1 && from == to;
        self.remember(if one { Change::Typed } else { Change::Other });
        self.now.text.splice(from..to, new.iter().copied());
        self.now.caret = from + new.len();
        self.now.anchor = self.now.caret;
        if one && text == " " {
            self.last = Change::Other; // the next word is a step of its own
        }
    }

    /// Takes away what is selected, or else everything up to where the caret would go.
    pub fn erase(&mut self, go: Go, fonts: &Fonts) {
        let (mut from, mut to) = self.selection();
        let single = from == to;
        if single {
            let there = self.place(go, fonts);
            (from, to) = (from.min(there), to.max(there));
        }
        if from == to {
            return;
        }
        let letter = single && matches!(go, Go::Left | Go::Right);
        self.remember(if letter { Change::Erased } else { Change::Other });
        self.now.text.drain(from..to);
        (self.now.anchor, self.now.caret) = (from, from);
    }

    pub fn go(&mut self, go: Go, select: bool, fonts: &Fonts) {
        let (from, to) = self.selection();
        self.now.caret = match go {
            Go::Left if from != to && !select => from,
            Go::Right if from != to && !select => to,
            _ => self.place(go, fonts),
        };
        if !select {
            self.now.anchor = self.now.caret;
        }
        self.last = Change::Other;
    }

    pub fn select_all(&mut self) {
        (self.now.anchor, self.now.caret) = (0, self.now.text.len());
        self.last = Change::Other;
    }

    /// The caret goes where the mouse points, and with select the selection grows up to there.
    pub fn point(&mut self, x: f64, select: bool, fonts: &Fonts) {
        self.now.caret = self.under(x, fonts);
        if !select {
            self.now.anchor = self.now.caret;
        }
        self.last = Change::Other;
    }

    /// The word the mouse points at.
    pub fn select_word(&mut self, x: f64, fonts: &Fonts) {
        if self.secret {
            return self.select_all();
        }
        let (text, at) = (&self.now.text, self.under(x, fonts).min(self.now.text.len().saturating_sub(1)));
        let Some(&here) = text.get(at) else { return };
        let kind = kind_of(here);
        let from = text[..at].iter().rposition(|&c| kind_of(c) != kind).map_or(0, |i| i + 1);
        let to = text[at..].iter().position(|&c| kind_of(c) != kind).map_or(text.len(), |i| at + i);
        (self.now.anchor, self.now.caret) = (from, to);
        self.last = Change::Other;
    }

    pub fn undo(&mut self) {
        if let Some(moment) = self.before.pop() {
            self.after.push(std::mem::replace(&mut self.now, moment));
            self.last = Change::Other;
        }
    }

    pub fn redo(&mut self) {
        if let Some(moment) = self.after.pop() {
            self.before.push(std::mem::replace(&mut self.now, moment));
            self.last = Change::Other;
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.before.is_empty()
    }

    fn remember(&mut self, change: Change) {
        if change == Change::Other || change != self.last {
            self.before.push(self.now.clone());
            if self.before.len() > STEPS {
                self.before.remove(0);
            }
        }
        self.after.clear();
        self.last = change;
    }

    fn place(&self, go: Go, fonts: &Fonts) -> usize {
        let (text, caret) = (&self.now.text, self.now.caret);
        let secret = self.secret; // where the words in it begin is nobody's business
        match go {
            Go::Start => 0,
            Go::End => text.len(),
            Go::WordLeft if secret => 0,
            Go::WordRight if secret => text.len(),
            Go::Left => self.stops(fonts).into_iter().rev().find(|&s| s < caret).unwrap_or(0),
            Go::Right => self.stops(fonts).into_iter().find(|&s| s > caret).unwrap_or(text.len()),
            Go::WordLeft => {
                let mut at = caret;
                while at > 0 && kind_of(text[at - 1]) == Kind::Space {
                    at -= 1;
                }
                let Some(&last) = text[..at].last() else { return 0 };
                text[..at].iter().rposition(|&c| kind_of(c) != kind_of(last)).map_or(0, |i| i + 1)
            }
            Go::WordRight => {
                let Some(&first) = text.get(caret) else { return text.len() };
                let rest = |at: usize, kind| {
                    text[at..].iter().position(|&c| kind_of(c) != kind).map_or(text.len(), |i| at + i)
                };
                let end = if kind_of(first) == Kind::Space { caret } else { rest(caret, kind_of(first)) };
                rest(end, Kind::Space)
            }
        }
    }

    /// Where the caret can stand: between letters as people see them, never inside one.
    fn stops(&self, fonts: &Fonts) -> Vec<usize> {
        if self.secret {
            return (0..=self.now.text.len()).collect();
        }
        let mut stops = vec![0];
        let Ok(words) = lay_out(&self.text(), fonts) else { return stops };
        let mut count = 0;
        let mut clusters = vec![DWRITE_CLUSTER_METRICS::default(); self.now.text.len()];
        // Safe: Windows writes no more of them than there is room for.
        let done = unsafe { words.layout.GetClusterMetrics(Some(&mut clusters), &mut count) };
        if done.is_ok() {
            for cluster in &clusters[..count as usize] {
                stops.push(stops[stops.len() - 1] + cluster.length as usize);
            }
        }
        stops
    }

    /// The place in the text that is nearest to where the mouse is.
    fn under(&self, x: f64, fonts: &Fonts) -> usize {
        let Ok(words) = lay_out(&self.shown().0, fonts) else { return 0 };
        let (mut after, mut inside, mut hit) = (BOOL(0), BOOL(0), DWRITE_HIT_TEST_METRICS::default());
        let x = (x + self.scroll) as f32;
        let done = unsafe { words.layout.HitTestPoint(x, 1.0, &mut after, &mut inside, &mut hit) };
        let at = hit.textPosition + if after.as_bool() { hit.length } else { 0 };
        if done.is_ok() { (at as usize).min(self.now.text.len()) } else { 0 }
    }

    /// Moves a long text so that its caret can be seen in a field of this width.
    pub fn follow_caret(&mut self, width: f64, fonts: &Fonts) {
        let (text, caret) = self.shown();
        let Ok(words) = lay_out(&text, fonts) else { return };
        let x = caret_at(&words, caret);
        if x - self.scroll > width - 1.0 {
            self.scroll = x - width + 1.0;
        }
        self.scroll = self.scroll.min(x).min((words.advance + 1.0 - width).max(0.0)).max(0.0);
    }
}

pub fn lay_out(text: &str, fonts: &Fonts) -> windows::core::Result<Words> {
    fonts.lay_out(text, LETTERS, Wrap::No, 1e5)
}

/// How far from the left a place in the text is.
pub fn caret_at(words: &Words, place: usize) -> f64 {
    let (mut x, mut y, mut hit) = (0.0, 0.0, DWRITE_HIT_TEST_METRICS::default());
    let done = unsafe { words.layout.HitTestTextPosition(place as u32, false, &mut x, &mut y, &mut hit) };
    if done.is_ok() { x as f64 } else { 0.0 }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Space,
    Word,
    Sign,
}

fn kind_of(unit: u16) -> Kind {
    match char::from_u32(unit as u32) {
        Some(c) if c.is_whitespace() || c.is_control() => Kind::Space,
        Some(c) if c.is_alphanumeric() || c == '_' => Kind::Word,
        Some(_) => Kind::Sign,
        None => Kind::Word, // half of a letter that takes two units
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(text: &str) -> (Field, Fonts) {
        let mut field = Field::new("", false);
        for c in text.chars() {
            field.insert(&c.to_string());
        }
        (field, Fonts::new().unwrap())
    }

    #[test]
    fn words_are_taken_back_one_by_one() {
        let (mut f, _) = typed("bom dia você");
        f.undo();
        assert_eq!(f.text(), "bom dia ");
        f.undo();
        assert_eq!(f.text(), "bom ");
        f.redo();
        f.redo();
        assert_eq!(f.text(), "bom dia você");
        f.insert("!");
        f.redo();
        assert_eq!(f.text(), "bom dia você!", "after something new there is nothing to bring back");
        while f.can_undo() {
            f.undo();
        }
        assert!(f.is_empty());
    }

    #[test]
    fn the_caret_goes_over_whole_letters_and_words() {
        let (mut f, fonts) = typed("Olá 👨‍👩‍👧, ação e\u{301}!");
        let stops = f.stops(&fonts);
        assert!(!stops.contains(&5), "never into the middle of a family: {stops:?}");
        f.go(Go::Left, false, &fonts);
        f.go(Go::Left, false, &fonts);
        f.insert("|");
        assert_eq!(f.text(), "Olá 👨‍👩‍👧, ação |e\u{301}!");
        f.undo();
        f.go(Go::WordLeft, true, &fonts);
        assert_eq!(f.selected(), "ação ");
        f.insert("");
        assert_eq!(f.text(), "Olá 👨‍👩‍👧, e\u{301}!");
        f.go(Go::Start, false, &fonts);
        f.go(Go::WordRight, true, &fonts);
        assert_eq!(f.selected(), "Olá ");
        f.erase(Go::Right, &fonts);
        f.go(Go::End, false, &fonts);
        f.erase(Go::WordLeft, &fonts);
        assert!(!f.text().ends_with('!'));
    }

    #[test]
    fn the_mouse_finds_places_and_words() {
        let (mut f, fonts) = typed("open the calendar");
        let words = lay_out("open the calendar", &fonts).unwrap();
        for place in [0, 4, 9, 17] {
            f.point(caret_at(&words, place) + 0.3, false, &fonts);
            assert_eq!(f.selection(), (place, place));
        }
        f.select_word(caret_at(&words, 6), &fonts);
        assert_eq!(f.selected(), "the");
        f.point(caret_at(&words, 9), false, &fonts);
        f.point(1e4, true, &fonts);
        assert_eq!(f.selected(), "calendar");
    }

    #[test]
    fn a_secret_shows_dots_and_no_words() {
        let (mut f, fonts) = typed("AIza Sy");
        f.secret = true;
        assert_eq!(f.shown().0, "●●●●●●●");
        f.go(Go::WordLeft, false, &fonts);
        assert_eq!(f.selection(), (0, 0));
        f.clear();
        assert!(f.secret && f.is_empty() && !f.can_undo(), "nothing of it can be brought back");
    }

    #[test]
    fn a_long_text_follows_its_caret() {
        let (mut f, fonts) = typed(&"word ".repeat(30));
        f.follow_caret(200.0, &fonts);
        assert!(f.scroll > 500.0);
        f.go(Go::Start, false, &fonts);
        f.follow_caret(200.0, &fonts);
        assert_eq!(f.scroll, 0.0);
    }

    #[test]
    fn an_input_method_writes_into_the_text() {
        let (mut f, fonts) = typed("ab");
        f.go(Go::Left, false, &fonts);
        f.draft = Some(("にほ".encode_utf16().collect(), 1));
        assert_eq!(f.shown(), ("aにほb".to_owned(), 2));
        f.draft = None;
        f.insert("日本");
        assert_eq!((f.text().as_str(), f.selection()), ("a日本b", (3, 3)));
    }
}
