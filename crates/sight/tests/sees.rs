// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Finding colours, small pictures and what has moved. tests/compare_sight.py asks the Python version the same.

use std::sync::Arc;

use lightsuit_sight::*;

const GROUND: Rgb = (20, 20, 20);
const BLUE: Rgb = (51, 153, 255);
const RED: Rgb = (220, 40, 40);

/// A picture of one colour, to draw on.
struct Canvas {
    pixels: Vec<u8>,
    width: usize,
    height: usize,
}

impl Canvas {
    fn new(width: usize, height: usize) -> Self {
        let mut canvas = Canvas { pixels: vec![255; width * height * 4], width, height };
        canvas.fill(0, 0, width, height, GROUND);
        canvas
    }

    fn dot(&mut self, x: usize, y: usize, (r, g, b): Rgb) {
        if x < self.width && y < self.height {
            self.pixels[(y * self.width + x) * 4..][..3].copy_from_slice(&[b, g, r]);
        }
    }

    fn fill(&mut self, x: usize, y: usize, wide: usize, high: usize, color: Rgb) -> &mut Self {
        (0..wide * high).for_each(|n| self.dot(x + n % wide, y + n / wide, color));
        self
    }

    fn disc(&mut self, x: usize, y: usize, side: usize, color: Rgb) -> &mut Self {
        for n in 0..side * side {
            let far = |at: usize| (2 * at as i64 + 1 - side as i64).pow(2);
            if far(n % side) + far(n / side) <= (side * side) as i64 {
                self.dot(x + n % side, y + n / side, color);
            }
        }
        self
    }

    /// Every pixel a little lighter or darker, always in the same way.
    fn grain(&mut self) -> &mut Self {
        let mut chance = 1u32;
        for channel in &mut self.pixels {
            chance = chance.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *channel ^= (chance >> 30) as u8;
        }
        self
    }

    fn view(&self) -> Picture<'_> {
        Picture::new(&self.pixels, self.width, self.height)
    }

    fn image(&self) -> Arc<Image> {
        Arc::new(Image::new(self.pixels.clone(), self.width, self.height))
    }
}

/// What gets a click, when these pictures follow each other so fast.
fn clicked(pictures: &[&Canvas], seconds: f64) -> Vec<(usize, usize)> {
    let (mut finder, mut done, mut spots) = (ColorFinder::new(BLUE, 26), Vec::new(), Vec::new());
    for (n, picture) in pictures.iter().enumerate() {
        while let Some(mut thing) = finder.find(picture.view(), &mut done, n as f64 * seconds) {
            spots.push(thing.spot);
            thing.clicked = n as f64 * seconds;
            done.push(thing);
        }
    }
    spots
}

// --- colours -------------------------------------------------------------------------------------------------------

#[test]
fn everything_in_sight_gets_one_click_and_it_lands_on_the_thing() {
    let mut picture = Canvas::new(400, 300);
    picture.fill(20, 20, 16, 16, BLUE).disc(200, 100, 40, BLUE).fill(300, 200, 60, 8, BLUE).fill(100, 200, 50, 50, RED);
    let spots = clicked(&[&picture, &picture, &picture], 0.03);
    assert_eq!(spots.len(), 3);
    assert!(spots.iter().all(|(x, y)| picture.view().color(*x, *y) == BLUE), "{spots:?}");
}

#[test]
fn a_ring_is_clicked_on_the_ring() {
    let mut picture = Canvas::new(300, 300);
    picture.disc(50, 50, 120, BLUE).disc(60, 60, 100, GROUND);
    let spots = clicked(&[&picture], 0.03);
    assert_eq!(spots.len(), 1);
    assert_eq!(picture.view().color(spots[0].0, spots[0].1), BLUE);
}

#[test]
fn what_moves_gets_one_click_and_what_comes_new_gets_its_own() {
    let mut pictures: Vec<Canvas> = (0..8).map(|_| Canvas::new(400, 300)).collect();
    for (n, picture) in pictures.iter_mut().enumerate() {
        picture.disc(50 + 9 * n, 200 - 9 * n, 34, BLUE);
        if n > 3 {
            picture.disc(300, 20, 34, BLUE);
        }
    }
    let spots = clicked(&pictures.iter().collect::<Vec<_>>(), 0.03);
    assert_eq!(spots.iter().map(|(x, _)| *x > 290).collect::<Vec<_>>(), [false, true]);
}

#[test]
fn what_is_drawn_in_two_halves_gets_one_click() {
    let (mut half, mut whole) = (Canvas::new(300, 300), Canvas::new(300, 300));
    half.fill(100, 100, 40, 14, BLUE);
    whole.fill(100, 100, 40, 40, BLUE);
    assert_eq!(clicked(&[&half, &whole, &whole], 0.03).len(), 1);
}

#[test]
fn the_same_place_counts_again_when_it_had_gone() {
    let (mut there, empty) = (Canvas::new(300, 300), Canvas::new(300, 300));
    there.fill(100, 100, 40, 40, BLUE);
    assert_eq!(clicked(&[&there, &there, &empty, &there], 0.3).len(), 2);
}

#[test]
fn patches_are_connected_also_across_a_corner() {
    let mut mask = Mask { cells: vec![0; 48], width: 8, height: 6 };
    for (x, y) in [(1, 0), (2, 1), (3, 0), (6, 3), (7, 3), (6, 4), (0, 5)] {
        mask.cells[y * 8 + x] = 1;
    }
    let found = patches(&mask, 1.0);
    let sides: Vec<_> = found.iter().map(|p| (p.left, p.top, p.right, p.bottom, p.size)).collect();
    assert_eq!(sides, [(1, 0, 4, 2, 3), (6, 3, 8, 5, 3), (0, 5, 1, 6, 1)]);
    assert_eq!((found[0].x, found[0].y), (2.0, 1.0 / 3.0));
    assert_eq!(patches(&mask, 2.0).len(), 2);
}

#[test]
fn a_mask_looks_at_every_pixel_or_at_every_third_one() {
    let mut picture = Canvas::new(10, 7);
    picture.fill(3, 3, 4, 4, BLUE).dot(9, 6, (51 + 25, 153 - 25, 255 - 25));
    let mut mask = Mask::default();
    ColorMask::new(BLUE, 26).look(picture.view(), 1, &mut mask);
    assert_eq!((mask.width, mask.height, mask.cells.iter().filter(|cell| **cell == 1).count()), (10, 7, 17));
    ColorMask::new(BLUE, 25).look(picture.view(), 3, &mut mask);
    assert_eq!((mask.width, mask.height, &mask.cells[..]), (4, 3, &[0, 0, 0, 0, 0, 1, 1, 0, 0, 1, 1, 0][..]));
}

#[test]
fn what_a_picture_is_made_of() {
    let mut picture = Canvas::new(200, 100);
    picture.fill(10, 10, 30, 30, BLUE).fill(50, 10, 30, 20, (53, 150, 250)).fill(100, 50, 40, 10, RED).dot(
        0,
        99,
        (255, 255, 0),
    );
    let main = main_colors(picture.view(), 12);
    assert_eq!(
        main.iter().map(|(color, _)| *color).collect::<Vec<_>>(),
        [GROUND, BLUE, RED],
        "nearly the same blue is no colour of its own"
    );
    assert_eq!(main[1].1, 1500.0 / 20000.0);
    let made = made_of(picture.view(), 16, 20.0);
    assert_eq!(made[1].1.iter().map(|p| (p.left, p.size)).collect::<Vec<_>>(), [(10, 900), (50, 600)]);
    assert_eq!(nearest_color(picture.view(), (60, 140, 240), 12), Some((53, 150, 250)));
    assert_eq!(nearest_color(picture.view(), (120, 255, 120), 12), None, "that is far from all of them");
}

#[test]
fn what_changed_from_one_picture_to_the_next() {
    let (mut before, mut after) = (Canvas::new(101, 60), Canvas::new(101, 60));
    before.fill(10, 10, 10, 10, (30, 30, 30));
    after.fill(10, 10, 10, 10, (30, 30, 30)).fill(100, 0, 1, 1, RED).fill(20, 40, 4, 4, (44, 20, 20)).fill(
        40,
        40,
        4,
        4,
        (45, 20, 20),
    );
    let there = changed(&[before.view(), after.view(), Canvas::new(5, 5).view()][..2], 24);
    assert_eq!((there.width, there.height), (51, 30));
    let where_: Vec<_> =
        there.cells.iter().enumerate().filter(|(_, cell)| **cell == 1).map(|(at, _)| (at % 51, at / 51)).collect();
    assert_eq!(where_, [(50, 0), (20, 20), (21, 20), (20, 21), (21, 21)]);
}

// --- small pictures ----------------------------------------------------------------------------------------------------

#[test]
fn a_small_picture_is_found_wherever_it_is() {
    let mut picture = Canvas::new(500, 300);
    picture
        .disc(40, 50, 40, BLUE)
        .fill(55, 60, 10, 20, RED)
        .disc(350, 200, 40, BLUE)
        .fill(365, 210, 10, 20, RED)
        .disc(200, 100, 40, BLUE)
        .grain();
    let mut look = Likeness::new(picture.view().part(36, 46, 84, 94)).expect("no flat colour");
    let places = look.places(picture.view(), 0.95);
    assert_eq!((places[0].x, places[0].y), (36, 46));
    assert!((places[0].score - 1.0).abs() < 1e-6);
    let at = |x, y| places.iter().find(|place| (place.x, place.y) == (x, y)).map_or(0.0, |place| place.score);
    assert!(at(346, 196) > 0.999 && at(196, 96) < 0.99, "without its middle it is less alike");
    assert!(Likeness::new(picture.view().part(100, 10, 120, 30)).is_none(), "one flat colour looks like nothing");
}

/// The upper limits may only leave out what is really below. So every place is worked out the slow way, too.
#[test]
fn nothing_is_left_out_that_should_be_there() {
    for (wide, high, side) in [(90, 40, (17, 9)), (64, 64, (4, 4)), (70, 33, (31, 30)), (40, 100, (5, 40))] {
        let mut picture = Canvas::new(wide, high);
        picture.disc(8, 3, 30, BLUE).fill(20, 10, 3, 20, RED).disc(35, 5, 20, (200, 200, 90)).grain();
        let top = 8.min(high - side.1);
        let sample = picture.view().part(18, top, 18 + side.0, top + side.1);
        let light = |picture: Picture| {
            picture
                .all()
                .map(|p| 0.114 * f64::from(p[0]) + 0.587 * f64::from(p[1]) + 0.299 * f64::from(p[2]))
                .collect::<Vec<_>>()
        };
        let from_average = |all: Vec<f64>| {
            let average = all.iter().sum::<f64>() / all.len() as f64;
            all.into_iter().map(|light| light - average).collect::<Vec<_>>()
        };
        let want = from_average(light(sample));
        let mut slow = Vec::new();
        for y in 0..=high - side.1 {
            for x in 0..=wide - side.0 {
                let there = from_average(light(picture.view().part(x, y, x + side.0, y + side.1)));
                let sum = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>();
                let score = sum(&want, &there) / (sum(&want, &want) * sum(&there, &there).max(1.0)).sqrt();
                if score >= 0.4 {
                    slow.push((x, y, score));
                }
            }
        }
        let mut quick = Likeness::new(sample).expect("no flat colour").places(picture.view(), 0.4);
        assert!(quick.windows(2).all(|both| both[0].score >= both[1].score), "the most alike first");
        quick.sort_by_key(|place| (place.y, place.x));
        assert_eq!(
            quick.iter().map(|place| (place.x, place.y)).collect::<Vec<_>>(),
            slow.iter().map(|(x, y, _)| (*x, *y)).collect::<Vec<_>>()
        );
        assert!(quick.iter().zip(&slow).all(|(place, (.., score))| (place.score - score).abs() < 1e-6));
    }
}

#[test]
fn the_same_shape_in_another_colour_is_another_thing() {
    let mut picture = Canvas::new(400, 200);
    picture.disc(50, 50, 40, (200, 60, 60)).disc(250, 50, 40, (60, 131, 60)).grain(); // both are equally light
    let mut finder = ImageFinder::new(picture.view().part(46, 46, 94, 94), 0.9).expect("no flat colour");
    let mut done = Vec::new();
    let first = finder.find(picture.view(), &mut done).expect("the red one");
    assert_eq!(first.spot, (70, 70));
    done.push(first);
    assert!(finder.find(picture.view(), &mut done).is_none(), "the green one does not count");
    assert_eq!(done.len(), 1, "the red one is still there");
}

#[test]
fn the_same_spot_even_when_it_has_moved() {
    let (mut before, mut after) = (Canvas::new(300, 200), Canvas::new(300, 200));
    before.disc(100, 100, 40, BLUE);
    after.disc(130, 90, 40, BLUE);
    assert!(same_spot(before.view(), (120.0, 120.0), after.view(), (150.0, 110.0)));
    assert!(!same_spot(before.view(), (120.0, 120.0), after.view(), (120.0, 120.0)));
    assert!(!same_spot(before.view(), (400.0, 120.0), after.view(), (150.0, 110.0)), "outside of the picture");
}

// --- what moves when ---------------------------------------------------------------------------------------------------------

fn game(figure: (usize, usize), ball: (usize, usize)) -> Canvas {
    let mut picture = Canvas::new(400, 300);
    picture.fill(figure.0, figure.1, 60, 40, BLUE).fill(ball.0, ball.1, 30, 30, RED);
    picture
}

fn there(x: f64, y: f64) -> (f64, f64) {
    (2.0 * x + 1.0, 2.0 * y + 1.0)
}

#[test]
fn what_a_key_did_is_told_apart_from_what_moves_by_itself() {
    let pictures = [game((100, 200), (50, 50)), game((100, 200), (70, 50)), game((140, 200), (90, 50))];
    let half = pictures.map(|picture| Image::half_of(picture.view()));
    let mut watch = Watcher::new(1.0);
    let change = watch.effect([half[0].view(), half[1].view(), half[2].view()], 0.25, 0.25);
    assert_eq!(
        change.moved.iter().map(|thing| (thing.color, thing.size, thing.by)).collect::<Vec<_>>(),
        [(BLUE, (60, 40), (40, 0))]
    );
    assert_eq!(what_changed(&watch, &change, &there), "#3399ff 60x40 went right by 40 to 170,220");
    let by_itself = watch.rest(half[0].view(), half[1].view());
    assert_eq!(what_moved(&by_itself, 0.25, None, 3), "#dc2828 30x30 goes right 80 a second");
    assert!(watch.doubtful(&by_itself) && !watch.doubtful(&change.moved));
    assert_eq!(in_both(&change.moved, &change.moved), change.moved);
}

#[test]
fn what_comes_and_what_goes() {
    let (before, mut after) = (game((100, 200), (50, 50)), Canvas::new(400, 300));
    after.fill(100, 200, 60, 40, BLUE).fill(300, 100, 40, 40, (250, 250, 0));
    let [before, after] = [before, after].map(|picture| Image::half_of(picture.view()));
    let mut watch = Watcher::new(1.0);
    let change = watch.apart(before.view(), after.view());
    assert_eq!(what_changed(&watch, &change, &there), "#dc2828 30x30 is gone; #fafa00 40x40 is new at 320,120");
}

#[test]
fn each_of_a_few_keys_is_told() {
    let pictures: Vec<_> = [100, 140, 180, 180].iter().map(|x| game((*x, 200), (50, 50)).image()).collect();
    let mut steps = Steps::new((0, 0, 400, 300));
    for (key, n) in [("right", 0), ("right", 1), ("up", 2)] {
        steps.add(key, &pictures[n]);
        assert!(steps.is_waiting());
        steps.rest(&pictures[n + 1]);
    }
    let lines = steps.tell(&mut Watcher::new(1.0), |watch, change| what_changed(watch, change, &there), |_| Vec::new());
    assert_eq!(
        lines,
        [
            "right: #3399ff 60x40 went right by 40 to 170,220.",
            "right: #3399ff 60x40 went right by 40 to 210,220.",
            "up: no change."
        ]
    );
}

#[test]
fn a_new_number_is_told_with_its_name() {
    let (before, mut after) = (game((100, 200), (50, 50)), game((100, 200), (50, 50)));
    after.fill(300, 20, 12, 12, (255, 255, 255));
    let mut steps = Steps::new((0, 0, 400, 300));
    steps.add("space", &before.image());
    steps.rest(&after.image());
    let mut score = 0;
    let read = |_: Picture| {
        score += 10;
        vec![Item { text: format!("Score {score}"), left: 200.0, top: 18.0, width: 30.0, height: 16.0 }]
    };
    let lines = steps.tell(&mut Watcher::new(1.0), |watch, change| what_changed(watch, change, &there), read);
    assert_eq!(lines, ["space: nothing moved; it now says “Score 20”."]);
}

#[test]
fn a_reflex_is_too_much_to_tell() {
    let picture = game((100, 200), (50, 50)).image();
    let mut steps = Steps::new((0, 0, 400, 300));
    (0..50).for_each(|_| steps.add("space", &picture));
    assert!(steps.is_empty());
}

#[test]
fn a_screen_has_settled_when_it_stands_still_after_a_reaction() {
    let (before, after) = (Canvas::new(400, 300), game((100, 200), (50, 50)));
    let mut settling = Settling::new(before.view(), 1, 1.6, 0.0);
    let mut look = |picture: &Canvas, id, now: f64, answers| {
        settling.answered(answers, now - 0.01, now - 0.009);
        settling.saw(picture.view(), id, now)
    };
    assert!(!look(&before, 1, 0.2, true), "some apps need a moment to respond");
    assert!(!look(&after, 2, 0.3, true));
    assert!(!look(&after, 2, 0.4, true));
    assert!(look(&after, 2, 0.45, true));
    let mut busy = Settling::new(before.view(), 1, 0.5, 0.0);
    busy.answered(false, 0.4, 0.45); // it took long to say that it has no time
    assert!(!busy.saw(before.view(), 1, 0.6), "an app that is busy gets more time");
}

#[test]
fn a_thumbnail_and_the_edges_have_their_size() {
    let picture = game((100, 200), (50, 50));
    let small = thumbnail(picture.view());
    assert_eq!(small.len(), 96 * 54);
    assert!(differ(&small, &thumbnail(Canvas::new(400, 300).view())) > 0.002 && differ(&small, &small) == 0.0);
    let edges = edge_density(picture.view(), 1280);
    assert_eq!(edges.len(), 96 * 54);
    assert!(edges[0] == 0 && edges.iter().any(|edge| *edge > 100));
}

/// Also a part without any pixels, such as the area of a reflex whose window has become smaller meanwhile.
#[test]
fn a_part_of_a_picture_comes_out_the_same() {
    let pixel = |x: usize, y: usize| ((y * 30 + x) as u32).wrapping_mul(0x9E37_79B1).to_le_bytes(); // no two are the same
    let pixels: Vec<Pixel> = (0..30 * 20).map(|n| pixel(n % 30, n / 30)).collect();
    let picture = Picture::new(pixels.as_flattened(), 30, 20);
    for ((left, top, right, bottom), (wide, high)) in [
        ((0, 0, 30, 20), (30, 20)),
        ((7, 3, 20, 14), (13, 11)),
        ((25, 16, 99, 99), (5, 4)),
        ((7, 3, 7, 14), (0, 11)),
        ((40, 3, 50, 14), (0, 11)),
        ((7, 3, 20, 3), (13, 0)),
    ] {
        let part = picture.part(left, top, right, bottom);
        for (copy, step) in [(Image::of(part), 1), (Image::half_of(part), 2)] {
            let [wide, high] = [wide, high].map(|side: usize| side.div_ceil(step));
            assert_eq!((copy.width, copy.height), (wide, high));
            let want = (0..wide * high).map(|n| pixel(left + step * (n % wide), top + step * (n / wide)));
            assert!(copy.view().all().copied().eq(want), "from {left},{top} to {right},{bottom}, every {step}. pixel");
        }
    }
}

/// Pictures come from windows of every size, also from one that is just being closed.
#[test]
fn tiny_pictures_are_no_problem() {
    for (wide, high) in [(0, 0), (1, 1), (1, 9), (9, 1), (2, 3), (5, 5)] {
        let picture = Canvas::new(wide, high);
        let view = picture.view();
        assert!(ColorFinder::new(GROUND, 26).find(view, &mut Vec::new(), 0.0).is_none() || wide * high > 5);
        let mut mask = Mask::default();
        (1..4).for_each(|step| ColorMask::new(GROUND, 26).look(view, step, &mut mask));
        patches(&mask, 1.0);
        main_colors(view, 12);
        made_of(view, 16, 1.0);
        nearest_color(view, BLUE, 1);
        changed(&[view, view], 24);
        Watcher::new(1.0).apart(view, view);
        assert!(!same_spot(view, (0.0, 0.0), view, (0.0, 0.0)));
        if wide * high > 0 {
            thumbnail(view);
            edge_density(view, 1280);
        }
    }
    let mut look = Likeness::new(game((100, 200), (50, 50)).view().part(90, 190, 130, 230)).expect("no flat colour");
    assert!(look.places(Canvas::new(5, 5).view(), 0.5).is_empty());
}
