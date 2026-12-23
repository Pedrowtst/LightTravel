// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What was read in a picture: which words belong together, and which of them somebody means. From vision.py, with
//! _norm() from app_launcher.py and meant() from uia.py.

use std::collections::HashMap;
use std::sync::LazyLock;

use lightsuit_sight::Picture;

/// A word that was read, with its place in thousandths of the picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Label {
    /// Left, top, right and bottom of all of them together.
    fn around(labels: &[&Label]) -> [f64; 4] {
        let least = |side: fn(&Label) -> f64| labels.iter().map(|label| side(label)).fold(f64::INFINITY, f64::min);
        let most = |side: fn(&Label) -> f64| labels.iter().map(|label| side(label)).fold(f64::NEG_INFINITY, f64::max);
        [least(|k| k.x - k.w / 2.0), least(|k| k.y - k.h / 2.0), most(|k| k.x + k.w / 2.0), most(|k| k.y + k.h / 2.0)]
    }
}

/// Something that can be named: a control or a phrase. The place is in pixels of the picture it was read from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub kind: String,
    pub text: String,
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    /// Each with how far it is from the left, and its width.
    pub words: Vec<(String, f64, f64)>,
}

impl Item {
    /// Rounded as Python does it: a half goes to the even one.
    pub fn middle(&self) -> (i32, i32) {
        (
            (self.left + self.width / 2.0).round_ties_even() as i32,
            (self.top + self.height / 2.0).round_ties_even() as i32,
        )
    }

    pub fn holds(&self, x: f64, y: f64) -> bool {
        self.left <= x && x <= self.left + self.width && self.top <= y && y <= self.top + self.height
    }

    /// Where a text stands in it. What is read as one phrase can be a number and the button beside it.
    pub fn parts(&self, text: &str) -> Vec<Item> {
        let wanted: String = split(text).map(folded).collect();
        let words: Vec<String> = self.words.iter().map(|(word, ..)| folded(word)).collect();
        let (mut found, mut first) = (Vec::new(), 0);
        for last in 0..words.len() {
            if !words[first..=last].concat().contains(&wanted) {
                continue;
            }
            while first < last && words[first + 1..=last].concat().contains(&wanted) {
                first += 1;
            }
            let (left, end) = (self.words[first].1, self.words[last].1 + self.words[last].2);
            let read: Vec<&str> = self.words[first..=last].iter().map(|(word, ..)| word.as_str()).collect();
            found.push(Item {
                kind: self.kind.clone(),
                text: read.join(" "),
                left: self.left + left,
                width: end - left,
                words: Vec::new(),
                ..*self
            });
            first = last + 1;
        }
        found
    }
}

/// Words that belong together. A wide gap separates two labels on one line.
pub fn phrases(rows: &[Vec<Label>], image: Picture) -> Vec<Item> {
    let (wide, high) = (image.width as f64, image.height as f64);
    let close = |last: &&Label, word: &&Label| {
        let gap = (word.x - word.w / 2.0 - last.x - last.w / 2.0) * wide;
        gap <= 0.9 * word.h.max(last.h) * high
    };
    let phrase = |words: &[&Label]| {
        let [left, top, right, bottom] = Label::around(words);
        let (left, right) = (left * wide / 1000.0, right * wide / 1000.0);
        let (top, bottom) = (top * high / 1000.0, bottom * high / 1000.0);
        let place = |k: &&Label| (k.text.clone(), (k.x - k.w / 2.0) * wide / 1000.0 - left, k.w * wide / 1000.0);
        Item {
            kind: "text".into(),
            text: words.iter().map(|k| k.text.as_str()).collect::<Vec<_>>().join(" "),
            left,
            top,
            width: right - left,
            height: bottom - top,
            words: words.iter().map(place).collect(),
        }
    };
    let mut items = Vec::new();
    for row in rows {
        let mut row: Vec<&Label> = row.iter().collect();
        row.sort_by(|a, b| a.x.total_cmp(&b.x));
        items.extend(row.chunk_by(close).map(phrase));
    }
    items
}

/// find() in vision.py: the labels that a target means.
pub fn labels_of(rows: &[Vec<Label>], target: &str) -> Vec<Label> {
    let wanted = norm(target);
    let wanted: Vec<&str> = wanted.split_terminator(' ').collect();
    let mut found = Vec::new();
    for row in rows.iter().filter(|_| !wanted.is_empty()) {
        let row: Vec<(&Label, String)> = row.iter().map(|label| (label, norm(&label.text))).collect();
        for some in row.windows(wanted.len()).filter(|some| some.iter().map(|(_, text)| text).eq(&wanted)) {
            let [left, top, right, bottom] = Label::around(&some.iter().map(|(label, _)| *label).collect::<Vec<_>>());
            let (x, y) = ((left + right) / 2.0, (top + bottom) / 2.0);
            found.push(Label { text: target.into(), x, y, w: right - left, h: bottom - top });
        }
    }
    found
}

/// Which of these names a title means, or a part of one. The whole name comes first.
pub fn meant(title: &str, names: &[String]) -> Option<usize> {
    let wanted = title.trim_matches(is_space).to_lowercase();
    let names: Vec<String> = names.iter().map(|name| name.to_lowercase()).collect();
    let first = |fits: &dyn Fn(&String) -> bool| names.iter().position(fits).filter(|_| !wanted.is_empty());
    first(&|name| *name == wanted)
        .or_else(|| first(&|name| name.starts_with(&wanted)))
        .or_else(|| first(&|name| name.contains(&wanted)))
}

/// _norm() in app_launcher.py: how two names are compared, without accents, capitals and signs.
pub fn norm(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' => plain.push(c.to_ascii_lowercase()),
            '\0'..='\x7f' => plain.push(' '),
            _ => plain.push_str(LETTERS.get(&c).unwrap_or(&" ")),
        }
    }
    plain.split_ascii_whitespace().collect::<Vec<_>>().join(" ")
}

/// What is left of a character without its accents. Those that are not in here part two words.
static LETTERS: LazyLock<HashMap<char, &str>> = LazyLock::new(|| {
    let mut letters = HashMap::new();
    for line in include_str!("letters.txt").lines().skip(1) {
        let (plain, all) = line.split_once('\t').expect("a tab");
        for some in all.split(' ') {
            let (first, last) = some.split_once('-').unwrap_or((some, some));
            let [first, last] = [first, last].map(|code| u32::from_str_radix(code, 16).expect("a number"));
            letters.extend((first..=last).filter_map(char::from_u32).map(|c| (c, plain)));
        }
    }
    letters
});

/// What Python takes for a space: the same as Rust, and four more.
pub(crate) fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\x1c'..='\x1f').contains(&c)
}

/// split() in Python.
pub(crate) fn split(text: &str) -> impl Iterator<Item = &str> {
    text.split(is_space).filter(|part| !part.is_empty())
}

/// casefold() in Python: for comparing words, whatever their capitals are.
fn folded(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            'ı' => plain.push(c), // its capital is that of an i
            'ẞ' => plain.push_str("ss"),
            _ => plain.extend(c.to_uppercase().flat_map(char::to_lowercase)),
        }
    }
    plain
}
