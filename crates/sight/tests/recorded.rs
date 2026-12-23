// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Questions about drawn pictures, a line for each, and what was seen in them. The Python version of commit RECORDED
//! gave the same answers, to the last digit.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::Arc;

use lightsuit_sight::*;

mod drawn;

struct Question<'a> {
    parts: std::str::SplitWhitespace<'a>,
    all: &'a [Arc<Image>],
}

impl<'a> Question<'a> {
    fn number(&mut self) -> f64 {
        self.parts.next().expect("a number").parse().expect("a number")
    }
    fn whole(&mut self) -> usize {
        self.number() as usize
    }
    fn color(&mut self) -> Rgb {
        (self.whole() as u8, self.whole() as u8, self.whole() as u8)
    }
    fn picture(&mut self) -> Picture<'a> {
        let which = self.whole();
        self.all[which].view()
    }
    fn part(&mut self) -> Picture<'a> {
        self.picture().part(self.whole(), self.whole(), self.whole(), self.whole())
    }
    /// All pictures that are still named.
    fn rest(&mut self) -> Vec<Picture<'a>> {
        let mut found = Vec::new();
        while self.parts.clone().next().is_some() {
            found.push(self.picture());
        }
        found
    }
}

/// A number for many bytes, so that the answer stays short.
fn digest(bytes: impl IntoIterator<Item = u8>) -> String {
    let (mut hash, mut many) = (0xcbf2_9ce4_8422_2325u64, 0);
    for byte in bytes {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
        many += 1;
    }
    format!("{many} {hash:016x}")
}

fn shown(patches: &[Patch]) -> String {
    let one = |p: &Patch| format!("{} {} {} {} {} {:?} {:?}", p.left, p.top, p.right, p.bottom, p.size, p.x, p.y);
    patches.iter().map(one).collect::<Vec<_>>().join("; ")
}

fn thing(thing: &Thing) -> String {
    let Thing { left, top, width, height, spot, .. } = thing;
    format!("{left} {top} {width} {height} {} {}", spot.0, spot.1)
}

/// Clicks whatever is found, as often as there is something, in one picture after the other. Each comes with its time.
fn clicks(mut find: impl FnMut(Picture, &mut Vec<Thing>, f64) -> Option<Thing>, question: &mut Question) -> String {
    let (mut out, mut done) = (String::new(), Vec::new());
    while question.parts.clone().next().is_some() {
        let (picture, now) = (question.picture(), question.number());
        for _ in 0..20 {
            let found = find(picture, &mut done, now);
            let still = done.iter().map(thing).collect::<Vec<_>>().join(", ");
            let _ = write!(out, "[{}: {still}] ", found.as_ref().map_or("nothing".into(), thing));
            let Some(mut found) = found else { break };
            found.clicked = now;
            done.push(found);
        }
    }
    out
}

fn change(change: &Change) -> String {
    let patch = |p: &Patch| shown(std::slice::from_ref(p));
    let moved = change
        .moved
        .iter()
        .map(|t| format!("{} {:?} {:?} {} -> {}", name(t.color), t.size, t.by, patch(&t.was), patch(&t.now)));
    let others = [&change.gone, &change.new].map(|there| {
        there.iter().map(|(color, p)| format!("{} {}", name(*color), patch(p))).collect::<Vec<_>>().join(", ")
    });
    format!("moved {}; gone {}; new {}", moved.collect::<Vec<_>>().join(", "), others[0], others[1])
}

/// Where something is in the picture that the AI knows, for tests.
fn there(x: f64, y: f64) -> (f64, f64) {
    (2.0 * x + 1.0, 2.0 * y + 1.0)
}

/// Reads nothing, but says that there are two texts in each picture, of which one depends on its pixels.
fn read(picture: Picture) -> Vec<Item> {
    let sum: usize = picture.all().map(|pixel| usize::from(pixel[1])).sum();
    let (wide, high) = (picture.width as f64, picture.height as f64);
    let one = |text: String, left, top| Item { text, left, top, width: wide / 4.0, height: high / 8.0 };
    vec![one("Score".into(), 0.0, 0.0), one(format!("{}", sum % 7), wide / 2.0, high / 2.0)]
}

fn answer(line: &str, all: &[Arc<Image>]) -> String {
    let mut q = Question { parts: line.split_whitespace(), all };
    match q.parts.next().expect("a question") {
        "mask" => {
            let (picture, color, tolerance, step, mut mask) =
                (q.picture(), q.color(), q.whole(), q.whole(), Mask::default());
            ColorMask::new(color, tolerance as u8).look(picture, step, &mut mask);
            format!("{} {} {}", mask.width, mask.height, digest(mask.cells))
        }
        "patches" => {
            let (picture, color, tolerance, step, mut mask) =
                (q.picture(), q.color(), q.whole(), q.whole(), Mask::default());
            ColorMask::new(color, tolerance as u8).look(picture, step, &mut mask);
            shown(&patches(&mask, q.number()))
        }
        "main" => main_colors(q.picture(), q.whole())
            .iter()
            .map(|(color, share)| format!("{} {share:?}", name(*color)))
            .collect::<Vec<_>>()
            .join(" "),
        "made" => made_of(q.picture(), q.whole() as u8, q.number())
            .iter()
            .map(|(color, all)| format!("{}: {}", name(*color), shown(all)))
            .collect::<Vec<_>>()
            .join(" | "),
        "nearest" => nearest_color(q.picture(), q.color(), q.whole() as u32).map_or("none".into(), name),
        "changed" => {
            let (more, pictures) = (q.whole(), q.rest());
            let mask = changed(&pictures, more as u8);
            format!("{} {} {}", mask.width, mask.height, digest(mask.cells))
        }
        "thumbnail" => digest(thumbnail(q.picture()).iter().flat_map(|light| light.to_le_bytes())),
        "density" => digest(edge_density(q.picture(), q.whole())),
        "color" => name(q.picture().color(q.whole(), q.whole())),
        "spot" => {
            format!("{}", same_spot(q.picture(), (q.number(), q.number()), q.picture(), (q.number(), q.number())))
        }
        "like" => {
            let (sample, least, picture) = (q.part(), q.number(), q.picture());
            let Some(mut look) = Likeness::new(sample) else { return "flat".into() };
            let same = SameColors::new(sample);
            let colors = |p: &Place| (p.x + p.y).is_multiple_of(8) && same.at(picture, p.x, p.y); // there can be very many
            let one = |p: &Place| format!("{} {} {:.7} {}", p.x, p.y, p.score, colors(p));
            look.places(picture, least).iter().map(one).collect::<Vec<_>>().join("; ")
        }
        "apart" => {
            let (mut watch, [before, after]) =
                (Watcher::new(q.number()), [q.picture(), q.picture()].map(Image::half_of));
            let found = watch.apart(before.view(), after.view());
            format!("{} = {}", change(&found), what_changed(&watch, &found, &there))
        }
        "effect" => {
            let (mut watch, quiet, during) = (Watcher::new(q.number()), q.number(), q.number());
            let all: Vec<Image> = q.rest().into_iter().map(Image::half_of).collect();
            let [a, b, c, d] = [0, 1, 2, 3].map(|n| all[n].view());
            let (once, again) = (watch.effect([a, b, c], quiet, during), watch.effect([b, c, d], quiet, during));
            let both = in_both(&once.moved, &again.moved);
            let by_itself = watch.rest(c, d);
            let words = [what_moved(&both, 0.0, None, 2), what_moved(&by_itself, during, Some(&there), 3)];
            format!(
                "{} | {} | {} {} | {}",
                change(&once),
                change(&again),
                watch.doubtful(&once.moved),
                watch.doubtful(&both),
                words.join(" | ")
            )
        }
        "steps" => {
            let (mut watch, area) = (Watcher::new(q.number()), (q.whole(), q.whole(), q.whole(), q.whole()));
            let mut steps = Steps::new(area);
            while let Some(what) = q.parts.next() {
                match (what, q.whole()) {
                    ("rest", which) => steps.rest(&all[which]),
                    (key, which) => steps.add(key, &all[which]),
                }
            }
            let lines = steps.tell(&mut watch, |watch, found| what_changed(watch, found, &there), read);
            format!("{} {} {}", steps.is_empty(), steps.is_waiting(), lines.join(" / "))
        }
        "settle" => {
            let (limit, first) = (q.number(), q.whole());
            let mut settling = Settling::new(all[first].view(), first as u64, limit, 0.0);
            let mut said = Vec::new();
            while q.parts.clone().next().is_some() {
                let (which, answers, asked, known, now) =
                    (q.whole(), q.whole() == 1, q.number(), q.number(), q.number());
                settling.answered(answers, asked, known);
                said.push(format!("{}", settling.saw(all[which].view(), which as u64, now)));
            }
            said.join(" ")
        }
        "find" => {
            let mut finder = ColorFinder::new(q.color(), q.whole() as u8);
            clicks(|picture, done, now| finder.find(picture, done, now), &mut q)
        }
        "image" => {
            let (sample, threshold) = (q.part(), q.number());
            let Some(mut finder) = ImageFinder::new(sample, threshold) else { return "flat".into() };
            clicks(|picture, done, _| finder.find(picture, done), &mut q)
        }
        other => panic!("{other} is not known"),
    }
}

/// How much a place looks like the sample may differ by a millionth, so that one right at the limit can be missing.
fn alike(question: &str, said: &str, wanted: &str) -> bool {
    if said == wanted || !question.starts_with("like") {
        return said == wanted;
    }
    let least: f64 = question.split(' ').nth(6).unwrap().parse().unwrap();
    let places = |said: &str| -> BTreeMap<String, (f64, String)> {
        let parts = said
            .split("; ")
            .filter(|place| !place.is_empty())
            .map(|place| place.split(' ').map(str::to_owned).collect::<Vec<_>>());
        parts.map(|part| (format!("{} {}", part[0], part[1]), (part[2].parse().unwrap(), part[3].clone()))).collect()
    };
    let (ours, theirs) = (places(said), places(wanted));
    ours.keys().chain(theirs.keys()).all(|place| match (ours.get(place), theirs.get(place)) {
        (Some(a), Some(b)) => (a.0 - b.0).abs() < 1e-6 && a.1 == b.1,
        (a, b) => (a.or(b).unwrap().0 - least).abs() < 1e-6,
    })
}

#[test]
fn every_question_gets_the_same_answer() {
    let all: Vec<Vec<[String; 2]>> = serde_json::from_str(include_str!("expected/answers.json")).unwrap();
    let (mut asked, mut different) = (0, vec![]);
    for (seed, questions) in (1..).zip(&all) {
        let pictures = drawn::pictures(seed);
        for [question, wanted] in questions {
            let said = answer(question, &pictures);
            asked += 1;
            if !alike(question, &said, wanted) {
                different.push(format!("{seed}: {question}\n  says {said}\n  and should say {wanted}"));
            }
        }
    }
    let some = different[..different.len().min(9)].join("\n");
    assert!(asked > 600 && different.is_empty(), "{} of {asked}\n{some}", different.len());
}
