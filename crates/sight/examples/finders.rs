// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! How long it takes to find something in a picture of 1920 x 1080.
//!
//!     cargo run --release -p lighttravel-sight --example finders [how often]

use std::hint::black_box;
use std::time::Instant;

use drawn::{BLUE, Canvas, Chance, RED};
use lighttravel_sight::*;

#[path = "../tests/drawn/mod.rs"]
mod drawn;

const SIZE: (usize, usize) = (1920, 1080);
const INK: Rgb = (31, 31, 31);

/// Shapes in four colours, some words, and a blue ball.
fn game(ball: usize) -> Canvas {
    let (mut canvas, mut chance) = (Canvas::new(SIZE.0, SIZE.1), Chance(5));
    for n in 0..90 {
        let (x, y) = (chance.below(SIZE.0), chance.below(SIZE.1));
        let color = chance.of(&[RED, (60, 200, 90), (250, 250, 250), (224, 161, 31)]);
        match n % 4 {
            0 => canvas.fill(x, y, 90, 24, color),
            1 => canvas.disc(x, y, 40, color),
            2 => canvas.ring(x, y, 60, 3, color),
            _ => canvas.words(x, y, 3, "SCORE: 1200", color),
        };
    }
    canvas.disc(ball, 500, 60, BLUE).grain();
    canvas
}

/// Dark words on white, as in most programs.
fn page() -> Canvas {
    let (mut canvas, mut chance) = (Canvas::new(SIZE.0, SIZE.1), Chance(6));
    canvas.fill(0, 0, SIZE.0, SIZE.1, (255, 255, 255));
    for y in (8..SIZE.1).step_by(22) {
        let mut x = 20;
        while x < SIZE.0 {
            let word = chance.of(&["THE", "QUARTERLY", "REPORT", "IS", "READY", "FOR", "MARINA"]);
            canvas.words(x, y, 2, word, INK);
            x += 8 * word.len() + 10;
        }
    }
    canvas.grain();
    canvas
}

fn main() {
    let often: usize = std::env::args().nth(1).and_then(|often| often.parse().ok()).unwrap_or(31);
    let table = |what: &str, does: &mut dyn FnMut()| {
        let mut times = vec![0.0; often];
        for time in &mut times {
            let began = Instant::now();
            does();
            *time = began.elapsed().as_secs_f64() * 1e3;
        }
        times.sort_by(f64::total_cmp);
        println!("{what:44}{:9.3} ms, at best {:.3} ms", times[often / 2], times[0]);
    };
    let (first, second, text) = (game(900), game(940), page());
    let (game, later, page, mut mask) = (first.view(), second.view(), text.view(), Mask::default());

    for (what, step) in [("a colour, every pixel", 1), ("a colour, every third pixel", 3)] {
        table(what, &mut || ColorMask::new(BLUE, 26).look(game, step, black_box(&mut mask)));
    }
    let mut finder = ColorFinder::new(BLUE, 26);
    table("the next thing of a colour", &mut || _ = black_box(finder.find(game, &mut vec![], 0.0)));
    for (what, picture, color) in [("patches of a colour", game, BLUE), ("patches in a page of text", page, INK)] {
        table(what, &mut || {
            ColorMask::new(color, 60).look(picture, 2, &mut mask);
            _ = black_box(patches(&mask, 5.0));
        });
    }
    let [ball, word] = [game.part(898, 498, 962, 562), page.part(20, 52, 90, 62)];
    for (what, sample, picture) in [("a small picture in a game", ball, game), ("a word in a page of text", word, page)]
    {
        let mut finder = ImageFinder::new(sample, 0.9).expect("no flat colour");
        table(what, &mut || _ = black_box(finder.find(picture, &mut vec![])));
        let mut look = Likeness::new(sample).expect("no flat colour");
        table("  and all that is a little like it", &mut || _ = black_box(look.places(picture, 0.5)));
    }
    table("main colours", &mut || _ = black_box(main_colors(game, 12)));
    table("main colours and their patches", &mut || _ = black_box(made_of(game, 16, 20.0)));
    table("  the same in a page of text", &mut || _ = black_box(made_of(page, 16, 20.0)));
    table("the nearest colour", &mut || _ = black_box(nearest_color(game, BLUE, 12)));
    table("what changed between two pictures", &mut || _ = black_box(changed(&[game, later], 24)));
    table("whether anything changed", &mut || _ = black_box(thumbnail(game)));
    table("where text and edges are", &mut || _ = black_box(edge_density(game, 1280)));
    let [before, after] = [game, later].map(Image::half_of);
    table("what moved between two pictures", &mut || {
        _ = black_box(Watcher::new(1.0).apart(before.view(), after.view()));
    });
}
