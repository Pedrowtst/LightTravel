// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Short requests to circle, underline or write something on the screen, which need no model. From vision.py. The marks
//! are the items of draw_on_screen, as an AI writes them.

use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;

use lightsuit_sight::Picture;
use serde_json::{Value, json};

use crate::shot::Shot;
use crate::words::{Label, is_space, labels_of};
use crate::{now, read_labels};

const READING: Duration = Duration::from_millis(650); // after that the AI finds the place itself
const FRESH_S: f64 = 5.0;

/// Local path for explicit, short label lists. Nothing for a complex request, which is for a model.
pub fn named_marks(text: &str) -> Vec<Value> {
    let text = text.trim_matches(is_space);
    if let Some(note) = note_in(text) {
        return vec![json!({"shape": "text", "x": 500, "y": 500, "text": note})];
    }
    let Some((shape, names)) = request_in(text) else { return Vec::new() };
    let low = text.to_lowercase();
    let color = if low.contains("in red") || low.contains("em vermelho") { "#FF3941" } else { "" };
    let names = parted(names);
    if names.len() > 12 || names.iter().any(|name| name.is_empty() || name.chars().count() > 48) {
        return Vec::new();
    }
    let mark = |name: &&str| json!({"shape": shape, "target": plain(name), "color": color});
    names.iter().map(mark).collect()
}

/// What is left after one of these beginnings, whatever its capitals are.
fn after<'a>(text: &'a str, beginnings: &[&str]) -> Option<&'a str> {
    beginnings.iter().find_map(|beginning| {
        let mut rest = text.chars();
        let same =
            beginning.chars().all(|c| rest.next().is_some_and(|other| other.to_lowercase().eq(c.to_lowercase())));
        same.then_some(rest.as_str())
    })
}

/// What is left before one of these ends.
fn before<'a>(text: &'a str, ends: &[&str]) -> Option<&'a str> {
    ends.iter().find_map(|end| {
        let at = text.char_indices().rev().nth(end.chars().count().checked_sub(1)?)?.0;
        after(&text[at..], &[end]).map(|_| &text[..at])
    })
}

/// What is left after some space, of which there has to be some.
fn spaced(text: &str) -> Option<&str> {
    text.starts_with(is_space).then(|| text.trim_start_matches(is_space))
}

/// Such as: write "Hello" on the screen
fn note_in(text: &str) -> Option<&str> {
    let rest = spaced(after(text, &["write", "put", "escreva", "coloque"])?)?.strip_prefix(['"', '“', '\''])?;
    let rest = before(rest.strip_suffix(['.', '!']).unwrap_or(rest), &["on screen", "on the screen", "na tela"])?;
    let note = rest.ends_with(is_space).then(|| rest.trim_end_matches(is_space))?.strip_suffix(['"', '”', '\''])?;
    ((1..=200).contains(&note.chars().count()) && !note.contains('\n')).then_some(note)
}

const VERBS: [&str; 12] = [
    "circle",
    "underline",
    "circule",
    "sublinhe",
    "where is",
    "where are",
    "onde fica",
    "onde ficam",
    "onde esta",
    "onde estas",
    "onde está",
    "onde estão",
];

/// Such as: circle both Save and Export in red. Gives the shape, and what stands between that and the colour.
fn request_in(text: &str) -> Option<(&'static str, &str)> {
    let text = after(text, &["please ", "por favor ", ""])?;
    let (verb, names) = VERBS.iter().find_map(|verb| Some((*verb, spaced(after(text, &[verb])?)?)))?;
    let names = after(names, &["both ", "os dois ", ""])?;
    let whole = names.strip_suffix(['.', '!', '?']).filter(|names| !names.is_empty()).unwrap_or(names);
    let without = before(whole, &["in red", "em vermelho"]).filter(|names| names.ends_with(is_space));
    let without = without.map(|names| names.trim_end_matches(is_space)).filter(|names| !names.is_empty());
    let names = without.unwrap_or(whole);
    let shape = if ["underline", "sublinhe"].contains(&verb) { "underline" } else { "circle" };
    (!names.is_empty() && !names.contains('\n')).then_some((shape, names))
}

/// Cuts at commas and at "and" or "e", also at both together.
fn parted(names: &str) -> Vec<&str> {
    let (mut parts, mut begin, mut at) = (Vec::new(), 0, 0);
    while let Some(c) = names[at..].chars().next() {
        let word = names[at + c.len_utf8()..].trim_start_matches(is_space);
        let next = ["and", "e"].iter().find_map(|and| spaced(after(word, &[and])?));
        match if c == ',' { next.or(Some(word)) } else { next.filter(|_| is_space(c)) } {
            Some(next) => {
                parts.push(&names[begin..at]);
                begin = names.len() - next.len();
                at = begin;
            }
            None => at += c.len_utf8(),
        }
    }
    parts.push(&names[begin..]);
    parts
}

/// A name without "the" and "button".
fn plain(name: &str) -> &str {
    let name = name.trim_matches(is_space);
    let name = after(name, &["the ", "o ", "a ", "os ", "as ", ""]).unwrap_or(name);
    let name = after(name, &["botão ", "botao ", ""]).unwrap_or(name);
    let name = before(name, &[" button"]).filter(|name| !name.is_empty()).unwrap_or(name);
    name.trim_matches(['\'', '"', ' '])
}

// --- the words of the last picture -----------------------------------------------------------------------------------

type Rows = Vec<Vec<Label>>;

/// Only the last picture is kept. Its words are read once, for everything that a request asks for.
pub struct FrameLabels {
    last: Mutex<Option<(Shot, Arc<OnceLock<Rows>>)>>,
    read: fn(Picture) -> Result<Rows, String>,
}

impl Default for FrameLabels {
    fn default() -> Self {
        FrameLabels { last: Mutex::new(None), read: read_labels }
    }
}

impl FrameLabels {
    pub fn update(&self, shot: Option<Shot>) {
        *self.last.lock().unwrap() = shot.map(|shot| (shot, Arc::default()));
    }

    pub fn is_fresh(&self) -> bool {
        self.fresh().is_some()
    }

    fn fresh(&self) -> Option<(Shot, Arc<OnceLock<Rows>>)> {
        self.last.lock().unwrap().clone().filter(|(shot, _)| now() - shot.at <= FRESH_S)
    }

    /// Nothing when there is no fresh picture, or when reading it takes too long. Then the next call may have it.
    pub fn rows(&self) -> Rows {
        let Some((shot, rows)) = self.fresh() else { return Rows::new() };
        let (read, (done, wait)) = (self.read, channel());
        thread::spawn(move || done.send(rows.get_or_init(|| read(shot.view()).unwrap_or_default()).clone()));
        wait.recv_timeout(READING).unwrap_or_default()
    }

    /// Lays each mark that has a target around the one label that it means. Nothing at all when that is not clear.
    pub fn snap(&self, items: &[Value], all_have_to_be_there: bool) -> Vec<Value> {
        let shape =
            self.last.lock().unwrap().as_ref().map_or(1.0, |(shot, _)| shot.height() as f64 / shot.width() as f64);
        if !items.iter().all(Value::is_object) {
            return Vec::new();
        }
        let target = |mark: &Value| mark["target"].as_str().unwrap_or_default().to_owned();
        let rows = if items.iter().all(|mark| target(mark).is_empty()) { Rows::new() } else { self.rows() };
        let mut marks = items.to_vec();
        for mark in &mut marks {
            let found = labels_of(&rows, &target(mark));
            if let [label] = &found[..] {
                let pad = if mark["shape"] == "circle" { 1.0 } else { 0.38 };
                mark["x"] = label.x.into();
                mark["y"] = label.y.into();
                mark["w"] = (label.w + 2.0 * pad * label.h * shape).clamp(24.0, 1000.0).into();
                mark["h"] = (label.h * (1.0 + pad * 1.35)).min(1000.0).into();
                continue;
            }
            let lost = all_have_to_be_there && !target(mark).is_empty();
            let placed = mark.get("x").is_some() && mark.get("y").is_some();
            let line = mark["shape"] == "line" || mark["shape"] == "arrow";
            if (lost || !found.is_empty() || !placed) && !line {
                return Vec::new();
            }
        }
        marks
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread::sleep;

    use lightsuit_sight::Image;

    use super::*;

    fn shot(width: usize, height: usize) -> Option<Shot> {
        Some(Shot::new(Image::new(vec![0; width * height * 4], width, height), 0, 0))
    }

    #[test]
    fn marks_lie_where_they_do_in_python() {
        let expected: Value = serde_json::from_str(include_str!("../tests/expected/words.json")).unwrap();
        for case in expected["snaps"].as_array().unwrap() {
            let row = |row: &Value| {
                let of = |k: &Value, i: usize| k[i].as_f64().unwrap();
                let label = |k: &Value| Label {
                    text: k[0].as_str().unwrap().into(),
                    x: of(k, 1),
                    y: of(k, 2),
                    w: of(k, 3),
                    h: of(k, 4),
                };
                row.as_array().unwrap().iter().map(label).collect()
            };
            let rows: Rows = case["rows"].as_array().unwrap().iter().map(row).collect();
            let labels = FrameLabels::default();
            labels.update(shot(1280, 720));
            labels.last.lock().unwrap().as_mut().unwrap().1 = Arc::new(rows.into());
            let marks = labels.snap(case["items"].as_array().unwrap(), case["all"].as_bool().unwrap());
            let wanted = case["marks"].as_array().unwrap();
            let alike = |a: &Value, b: &Value| match (a.as_f64(), b.as_f64()) {
                (Some(a), Some(b)) => (a - b).abs() < 1e-9,
                _ => a == b,
            };
            let same = |a: &Value, b: &Value| {
                let (a, b) = (a.as_object().unwrap(), b.as_object().unwrap());
                a.len() == b.len() && a.iter().all(|(name, value)| alike(value, &b[name]))
            };
            assert!(
                marks.len() == wanted.len() && marks.iter().zip(wanted).all(|(a, b)| same(a, b)),
                "{case}\n{marks:?}"
            );
        }
    }

    static READ: AtomicUsize = AtomicUsize::new(0);

    fn save_twice(_: Picture) -> Result<Rows, String> {
        READ.fetch_add(1, Ordering::Relaxed);
        sleep(Duration::from_millis(20));
        Ok(vec![vec![Label { text: "Save".into(), x: 80.0, y: 50.0, w: 40.0, h: 20.0 }; 2]])
    }

    #[test]
    fn twice_the_same_word_is_not_clear_and_an_old_picture_says_nothing() {
        let labels = FrameLabels { read: save_twice, ..FrameLabels::default() };
        labels.update(shot(128, 72));
        assert!(labels.snap(&[json!({"shape": "circle", "target": "Save", "x": 250, "y": 500})], false).is_empty());
        assert!(labels.snap(&named_marks("circle missing"), true).is_empty());
        assert_eq!((labels.rows()[0].len(), READ.load(Ordering::Relaxed)), (2, 1), "it is read only once");
        labels.last.lock().unwrap().as_mut().unwrap().0.at -= 6.0;
        assert!(!labels.is_fresh() && labels.rows().is_empty());
    }
}
