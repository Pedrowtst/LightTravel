// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Asks the same as expected/make.py has asked the Python version, and compares the answers.

use lightsuit_eyes::*;
use lightsuit_sight::{Image, Picture};
use serde_json::Value;

fn read(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn list(v: &Value) -> &[Value] {
    v.as_array().unwrap()
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap()
}

fn number(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

fn whole(v: &Value) -> usize {
    v.as_u64().unwrap() as usize
}

fn label(v: &Value) -> Label {
    Label { text: text(&v[0]).into(), x: number(&v[1]), y: number(&v[2]), w: number(&v[3]), h: number(&v[4]) }
}

fn item(v: &Value) -> Item {
    let words = list(&v[6]).iter().map(|word| (text(&word[0]).into(), number(&word[1]), number(&word[2]))).collect();
    let (kind, words_in) = (text(&v[0]).into(), text(&v[1]).into());
    let [left, top, width, height] = [2, 3, 4, 5].map(|i| number(&v[i]));
    Item { kind, text: words_in, left, top, width, height, words }
}

fn rows(v: &Value) -> Vec<Vec<Label>> {
    list(v).iter().map(|row| list(row).iter().map(label).collect()).collect()
}

/// The last digit of a number may get lost on its way through a file.
fn alike(a: &[Item], b: &[Item]) -> bool {
    let numbers = |i: &Item| {
        let words = i.words.iter().flat_map(|(_, left, width)| [*left, *width]);
        [i.left, i.top, i.width, i.height].into_iter().chain(words).collect::<Vec<_>>()
    };
    let words =
        |i: &Item| (i.kind.clone(), i.text.clone(), i.words.iter().map(|word| word.0.clone()).collect::<Vec<_>>());
    let close = |a: &Item, b: &Item| numbers(a).iter().zip(numbers(b)).all(|(a, b)| (a - b).abs() < 1e-9);
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| words(a) == words(b) && close(a, b))
}

/// A picture of that size, of which nobody looks at the pixels.
fn empty(size: &Value) -> Image {
    let (width, height) = (whole(&size[0]), whole(&size[1]));
    Image::new(vec![0; width * height * 4], width, height)
}

#[test]
fn names_are_compared_alike() {
    for case in list(&read(include_str!("expected/words.json"))["names"]) {
        assert_eq!(norm(text(&case["name"])), text(&case["norm"]), "{}", case["name"]);
    }
}

#[test]
fn a_title_means_the_same() {
    for case in list(&read(include_str!("expected/words.json"))["meanings"]) {
        let names: Vec<String> = list(&case["names"]).iter().map(|name| text(name).into()).collect();
        assert_eq!(meant(text(&case["title"]), &names), case["means"].as_u64().map(|i| i as usize), "{case}");
    }
}

#[test]
fn the_same_words_belong_together() {
    for case in list(&read(include_str!("expected/words.json"))["reading"]) {
        let rows = rows(&case["rows"]);
        let items = phrases(&rows, empty(&case["size"]).view());
        let of = |v: &Value| list(v).iter().map(item).collect::<Vec<_>>();
        assert!(alike(&items, &of(&case["items"])), "{items:?}\n{}", case["items"]);
        for asked in list(&case["parts"]) {
            for (item, wanted) in items.iter().zip(list(&asked[1])) {
                let parts = item.parts(text(&asked[0]));
                assert!(alike(&parts, &of(wanted)), "{} in {item:?}\n{parts:?}\n{wanted}", asked[0]);
            }
        }
        for asked in list(&case["found"]) {
            // As things, because those can be compared.
            let thing = |k: &Label| Item {
                text: k.text.clone(),
                left: k.x,
                top: k.y,
                width: k.w,
                height: k.h,
                ..Item::default()
            };
            let found: Vec<Item> = labels_of(&rows, text(&asked[0])).iter().map(thing).collect();
            let wanted: Vec<Item> = list(&asked[1]).iter().map(|v| thing(&label(v))).collect();
            assert!(alike(&found, &wanted), "{} in {}\n{found:?}\n{wanted:?}", asked[0], case["rows"]);
        }
    }
}

#[test]
fn short_requests_mean_the_same() {
    for case in list(&read(include_str!("expected/words.json"))["asked"]) {
        assert_eq!(Value::Array(named_marks(text(&case["text"]))), case["marks"], "{}", case["text"]);
    }
}

/// The same picture as noise() in make.py.
fn noise(width: usize, height: usize) -> Image {
    let every = 0..(width * height * 4) as u64;
    Image::new(every.map(|n| ((n * 2_654_435_761 % (1 << 32)) >> 24) as u8).collect(), width, height)
}

fn digest(picture: &Image) -> Value {
    let colors = picture.view().all().flat_map(|[b, g, r, _]| [*r, *g, *b]);
    let sum = colors.zip(1u64..).fold(0u64, |sum, (color, n)| sum.wrapping_add(u64::from(color) * n));
    serde_json::json!([picture.width, picture.height, sum % (1 << 61)])
}

#[test]
fn pictures_get_smaller_to_the_last_bit() {
    for case in list(&read(include_str!("expected/pictures.json"))["pictures"]) {
        let (width, height) = (whole(&case["size"][0]), whole(&case["size"][1]));
        let shot = Shot::new(noise(width, height), 0, 0);
        for asked in list(&case["small"]) {
            assert_eq!(digest(&shot.small(whole(&asked[0]))), asked[1], "{width}x{height}");
        }
        for asked in list(&case["square"]) {
            assert_eq!(digest(&shot.in_square(whole(&asked[0]))), asked[1], "{width}x{height}");
        }
        for (name, way) in [("soft", Way::Soft), ("average", Way::Average)] {
            for wanted in list(&case[name]) {
                let made = resized(shot.view(), whole(&wanted[0]), whole(&wanted[1]), way);
                assert_eq!(digest(&made), *wanted, "{width}x{height}, {name}");
            }
        }
        for asked in list(&case["reduced"]) {
            let made = reduced(shot.view(), whole(&asked[1][0]), whole(&asked[1][1]));
            assert_eq!(digest(&made), asked[1], "{width}x{height}");
        }
        let turned: Vec<u8> = shot.view().rows().flat_map(|row| row.iter().rev().flatten().copied()).collect();
        let row = [shot.view(), Picture::new(&turned, width, height), shot.view()];
        assert_eq!(digest(&side_by_side(&row, 120, 8)), case["row"], "{width}x{height}");
    }
}

#[test]
fn nothing_can_be_made_of_nothing() {
    let (nothing, one) = (Image::new(vec![], 0, 0), noise(1, 1));
    for (picture, width, height) in [(&nothing, 5, 4), (&one, 0, 4), (&one, 5, 0)] {
        let [a, b] = [resized(picture.view(), width, height, Way::Soft), reduced(picture.view(), width, height)];
        assert_eq!([(a.width, a.height), (b.width, b.height)], [(width, height); 2]);
    }
    let row = side_by_side(&[], 10, 8);
    assert_eq!((row.width, row.height), (0, 0));
    let square = Shot::new(nothing, 0, 0).in_square(3);
    assert_eq!((square.width, square.view().color(2, 2)), (3, (128, 128, 128)));
}

#[test]
fn base64_is_that_of_everybody() {
    for (data, wanted) in [("", ""), ("a", "YQ=="), ("ab", "YWI="), ("abc", "YWJj"), ("Straße?>", "U3RyYcOfZT8+")] {
        assert_eq!(base64(data.as_bytes()), wanted);
    }
}

#[test]
fn a_part_of_a_row_that_was_read_as_one() {
    let words = [("Points:", 10.0, 70.0), ("3", 85.0, 10.0), ("Play", 105.0, 40.0), ("again", 150.0, 50.0)];
    let label = |(text, left, wide): (&str, f64, f64)| Label {
        text: text.into(),
        x: left + wide / 2.0,
        y: 100.0,
        w: wide,
        h: 40.0,
    };
    let [phrase] = &phrases(&[words.map(label).to_vec()], empty(&serde_json::json!([1000, 500])).view())[..] else {
        panic!()
    };
    assert_eq!((phrase.text.as_str(), phrase.left, phrase.width), ("Points: 3 Play again", 10.0, 190.0));
    let places = |text| phrase.parts(text).iter().map(|p| (p.text.clone(), p.left, p.width)).collect::<Vec<_>>();
    assert_eq!(places("play again"), [("Play again".into(), 105.0, 95.0)]);
    assert_eq!(places("Points:3"), [("Points: 3".into(), 10.0, 85.0)]);
    assert_eq!(places("again play"), []);
    let far = [("Points:", 10.0, 70.0), ("3", 85.0, 10.0), ("Play", 300.0, 40.0)].map(label).to_vec();
    let apart = phrases(&[far], empty(&serde_json::json!([1000, 500])).view());
    assert_eq!(
        apart.iter().map(|p| p.text.as_str()).collect::<Vec<_>>(),
        ["Points: 3", "Play"],
        "a wide gap separates them"
    );
}
