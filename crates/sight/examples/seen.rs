// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Answers questions about pictures from a file, for tests/compare_sight.py.
//!
//!     seen.exe pictures [how often]
//!
//! The questions come on stdin, one in each line, and so do the answers on stdout. With a number, each question is
//! asked that often, and the answer is how long it took, in seconds.

use std::fmt::Write;
use std::hint::black_box;
use std::io::Read;
use std::sync::Arc;
use std::time::Instant;

use lightsuit_sight::*;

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
            let one = |p: &Place| format!("{} {} {:?} {}", p.x, p.y, p.score, colors(p));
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

/// The median and the quickest, without what is done only once for each finder.
fn how_long(line: &str, all: &[Arc<Image>], times: usize) -> (f64, f64) {
    let mut q = Question { parts: line.split_whitespace(), all };
    let mut run: Box<dyn FnMut()> = match q.parts.next().expect("a question") {
        "find" => {
            let (mut finder, picture) = (ColorFinder::new(q.color(), q.whole() as u8), q.picture());
            Box::new(move || drop(black_box(finder.find(picture, &mut Vec::new(), 0.0))))
        }
        "image" => {
            let (mut finder, picture) = (ImageFinder::new(q.part(), q.number()).expect("no flat colour"), q.picture());
            Box::new(move || drop(black_box(finder.find(picture, &mut Vec::new()))))
        }
        "like" => {
            let (mut finder, least, picture) =
                (Likeness::new(q.part()).expect("no flat colour"), q.number(), q.picture());
            Box::new(move || drop(black_box(finder.places(picture, least))))
        }
        "apart" => {
            let (scale, [before, after]) = (q.number(), [q.picture(), q.picture()].map(Image::half_of));
            Box::new(move || drop(black_box(Watcher::new(scale).apart(before.view(), after.view()))))
        }
        "mask" => {
            let (picture, mask, step) = (q.picture(), ColorMask::new(q.color(), q.whole() as u8), q.whole());
            let mut there = Mask::default();
            Box::new(move || mask.look(picture, step, black_box(&mut there)))
        }
        _ => Box::new(|| drop(black_box(answer(line, all)))),
    };
    let mut took: Vec<f64> = (0..times)
        .map(|_| {
            let began = Instant::now();
            run();
            began.elapsed().as_secs_f64()
        })
        .collect();
    took.sort_by(f64::total_cmp);
    (took[times / 2], took[0])
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let file = std::fs::read(&args[1]).expect("a file with pictures");
    let times: Option<usize> = args.get(2).map(|times| times.parse().expect("how often"));
    let (mut all, mut rest) = (Vec::new(), &file[..]);
    while let [a, b, c, d, e, f, g, h, more @ ..] = rest {
        let (width, height) =
            (u32::from_le_bytes([*a, *b, *c, *d]) as usize, u32::from_le_bytes([*e, *f, *g, *h]) as usize);
        let (pixels, others) = more.split_at(width * height * 4);
        all.push(Arc::new(Image::new(pixels.to_vec(), width, height)));
        rest = others;
    }
    let mut questions = String::new();
    std::io::stdin().read_to_string(&mut questions).expect("questions");
    for line in questions.lines() {
        match times {
            Some(times) => {
                let (median, quickest) = how_long(line, &all, times);
                println!("{median} {quickest}");
            }
            None => println!("{}", answer(line, &all)),
        }
    }
}
