// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Which quick model decides best, and how soon? Every model gets the same questions.
//!
//!     cargo run --release -p lighttravel-judge --example models                        the model from your settings
//!     cargo run --release -p lighttravel-judge --example models -- gemini-decision-2 claude-sonnet-5-6
//!     cargo run --release -p lighttravel-judge --example models -- qwen3.5:4b@http://127.0.0.1:11434/v1
//!
//! cards    find the one card out of 24 that belongs with another one, such as France and Paris
//! boards   match 24 cards at once
//! squares  look at a picture and say which of 256 squares is lit
//!
//! The questions are drawn here, so nothing of your screen is sent. Behind an address other than Google's, the key is
//! LIGHTTRAVEL_QUICK_KEY. A model that asks for a pause gets it, and the pause does not count. Please share what you
//! measure: https://github.com/Pedrowtst/LightTravel/issues

use std::collections::BTreeSet;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::process::exit;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use lighttravel_judge::{Judge, Map, Trouble, is_claude, judge_at};
use lighttravel_settings::Settings;
use lighttravel_sight::Image;

const ONE: &str = "The first line is a card. Click the other card that belongs with it.";
const BOARD: &str = "Every card belongs with exactly one other card. Click the two that belong together.";
const SQUARE: &str = "Click the lit square.";

const COLUMNS: usize = 6;
const CARDS: usize = 24;

/// The cards of the race for people (pairs.rs in lighttravel).
const POOL: [(&str, &str); 5] = [
    (
        "opposite",
        "hot-cold day-night up-down big-small fast-slow rich-poor wet-dry open-closed \
         first-last above-below win-lose push-pull full-empty early-late love-hate north-south \
         black-white hard-soft strong-weak happy-sad war-peace before-after arrive-depart \
         laugh-cry sweet-sour true-false begin-end deep-shallow expensive-cheap ancient-modern",
    ),
    (
        "capital",
        "France-Paris Japan-Tokyo Italy-Rome Spain-Madrid Germany-Berlin Egypt-Cairo \
         Portugal-Lisbon Greece-Athens Russia-Moscow China-Beijing Cuba-Havana Peru-Lima \
         Canada-Ottawa Austria-Vienna Ireland-Dublin Norway-Oslo Kenya-Nairobi Poland-Warsaw \
         Hungary-Budapest Thailand-Bangkok England-London Turkey-Ankara Iraq-Baghdad \
         Sweden-Stockholm Nepal-Kathmandu Colombia-Bogota Chile-Santiago Iran-Tehran",
    ),
    (
        "young",
        "dog-puppy cat-kitten cow-calf horse-foal sheep-lamb pig-piglet goat-kid \
         duck-duckling hen-chick deer-fawn frog-tadpole swan-cygnet goose-gosling owl-owlet",
    ),
    (
        "Portuguese",
        "house-casa book-livro milk-leite window-janela cheese-queijo street-rua \
         green-verde blue-azul friend-amigo city-cidade school-escola door-porta fish-peixe \
         snow-neve fire-fogo rain-chuva chair-cadeira table-mesa sea-mar star-estrela \
         flower-flor strawberry-morango butter-manteiga shoe-sapato",
    ),
    (
        "together",
        "lock-key needle-thread hammer-nail salt-pepper sun-moon king-queen \
         doctor-hospital teacher-classroom pilot-airplane bee-honey spider-web bird-nest \
         baker-bread farmer-tractor thunder-lightning toothbrush-toothpaste camera-photo \
         author-novel judge-court chef-recipe sailor-boat tailor-suit",
    ),
];

type Pair = [String; 2];

fn pool() -> Vec<(&'static str, Pair)> {
    let pairs = POOL.iter().flat_map(|(kind, pairs)| pairs.split(' ').map(move |pair| (*kind, pair)));
    pairs.filter_map(|(kind, pair)| pair.split_once('-').map(|(a, b)| (kind, [a.into(), b.into()]))).collect()
}

/// A Mersenne Twister (MT19937), used just as in the first version of this tool. So a seed still means the same questions.
#[derive(Clone)]
pub struct Random {
    state: [u32; 624],
    at: usize,
}

impl Random {
    pub fn new(seed: i64) -> Random {
        let seed = seed.unsigned_abs();
        let key = [seed as u32, (seed >> 32) as u32];
        let key = if key[1] == 0 { &key[..1] } else { &key[..] };
        let mut state = [19_650_218u32; 624];
        let mix = |last: u32, by: u32| (last ^ (last >> 30)).wrapping_mul(by);
        for i in 1..624 {
            state[i] = mix(state[i - 1], 1_812_433_253).wrapping_add(i as u32);
        }
        let (mut i, mut j) = (1, 0);
        for step in 0..624 + 623 {
            state[i] ^= mix(state[i - 1], if step < 624 { 1_664_525 } else { 1_566_083_941 });
            state[i] = if step < 624 {
                state[i].wrapping_add(key[j]).wrapping_add(j as u32)
            } else {
                state[i].wrapping_sub(i as u32)
            };
            (i, j) = (i + 1, (j + 1) % key.len());
            if i == 624 {
                (state[0], i) = (state[623], 1);
            }
        }
        state[0] = 0x8000_0000;
        Random { state, at: 624 }
    }

    fn next(&mut self) -> u32 {
        if self.at == 624 {
            for i in 0..624 {
                let both = (self.state[i] & 0x8000_0000) | (self.state[(i + 1) % 624] & 0x7FFF_FFFF);
                let odd = if both & 1 == 1 { 0x9908_B0DF } else { 0 };
                self.state[i] = self.state[(i + 397) % 624] ^ (both >> 1) ^ odd;
            }
            self.at = 0;
        }
        let mut y = self.state[self.at];
        self.at += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9D2C_5680;
        y ^= (y << 15) & 0xEFC6_0000;
        y ^ (y >> 18)
    }

    /// random()
    fn share(&mut self) -> f64 {
        let (a, b) = (self.next() >> 5, self.next() >> 6);
        (f64::from(a) * 67_108_864.0 + f64::from(b)) / 9_007_199_254_740_992.0
    }

    /// randrange()
    fn below(&mut self, many: usize) -> usize {
        loop {
            let number = (self.next() >> (32 - (usize::BITS - many.leading_zeros()))) as usize;
            if number < many {
                return number;
            }
        }
    }

    fn choice<'a, T>(&mut self, all: &'a [T]) -> &'a T {
        &all[self.below(all.len())]
    }

    fn shuffle<T>(&mut self, all: &mut [T]) {
        (1..all.len()).rev().for_each(|last| all.swap(last, self.below(last + 1)));
    }

    fn sample<T: Clone>(&mut self, all: &[T], many: usize) -> Vec<T> {
        let mut large = 1; // from here on it is quicker to remember what was drawn. This, too, decides what a seed means
        while many > 5 && large < many * 3 {
            large *= 4;
        }
        if all.len() <= 21 + if many > 5 { large } else { 0 } {
            let mut left = all.to_vec();
            return (0..many).map(|_| left.swap_remove(self.below(left.len()))).collect();
        }
        let (mut taken, mut some) = (BTreeSet::new(), Vec::new());
        while some.len() < many {
            let at = self.below(all.len());
            if taken.insert(at) {
                some.push(all[at].clone());
            }
        }
        some
    }
}

fn sum(rng: &mut Random) -> Pair {
    let (a, b) = (rng.below(10) + 3, rng.below(10) + 3);
    let all = [
        (format!("{a} times {b}"), a * b),
        (format!("{} plus {}", a * 3, b * 2), a * 3 + b * 2),
        (format!("{} minus {b}", a * 4 + b), a * 4),
    ];
    let (question, answer) = rng.choice(&all);
    [question.clone(), answer.to_string()]
}

/// A question, its answer, and 24 cards of which exactly one is the answer. A seed always lays them out the same way.
fn deal_one(rng: &mut Random) -> (String, String, Vec<String>) {
    let pool = pool();
    let (question, answer, mut cards);
    if rng.share() < 0.25 {
        let [asked, right] = sum(rng);
        let n: i64 = right.parse().unwrap();
        let near = [-10, -4, -3, -2, -1, 1, 2, 3, 4, 10].map(|far| n + far);
        let near: Vec<String> = near.iter().filter(|other| **other > 0).map(i64::to_string).collect();
        cards = rng.sample(&near, 6);
        (question, answer) = (asked, right);
    } else {
        let (kind, mut pair) = rng.choice(&pool).clone();
        rng.shuffle(&mut pair);
        [question, answer] = pair;
        // Several cards of the same sort, so knowing the topic is not enough.
        let side = usize::from(pool.iter().any(|(_, pair)| pair[1] == answer));
        let same = pool.iter().filter(|(other, pair)| *other == kind && !pair.contains(&question));
        cards = rng.sample(&same.map(|(_, pair)| pair[side].clone()).collect::<Vec<_>>(), 8);
    }
    let others = pool.iter().map(|(_, pair)| pair);
    let others = others.filter(|pair| !pair.contains(&question) && !pair.iter().any(|word| cards.contains(word)));
    for pair in rng.sample(&others.collect::<Vec<_>>(), CARDS - 1 - cards.len()) {
        cards.push(rng.choice(pair).clone());
    }
    cards.push(answer.clone());
    rng.shuffle(&mut cards);
    (question, answer, cards)
}

/// Twelve pairs, and all of their cards.
fn deal_board(rng: &mut Random) -> (Vec<Pair>, Vec<String>) {
    let mut pairs: Vec<Pair> = rng.sample(&pool(), 9).into_iter().map(|(_, pair)| pair).collect();
    while pairs.len() < CARDS / 2 {
        let new = sum(rng);
        if !pairs.iter().flatten().any(|card| new.contains(card)) {
            pairs.push(new);
        }
    }
    let mut dealt: Vec<String> = [0, 1].iter().flat_map(|side| pairs.iter().map(|pair| pair[*side].clone())).collect();
    rng.shuffle(&mut dealt);
    (pairs, dealt)
}

fn table(cards: &[String]) -> String {
    cards.chunks(COLUMNS).map(|row| row.join(" | ")).collect::<Vec<_>>().join("\n")
}

/// A picture of 16 x 16 squares, and the name of the one that is lit.
pub fn lit_square(rng: &mut Random) -> (Image, String) {
    const SIDE: usize = 640;
    let (column, row, field) = (rng.below(16), rng.below(16), SIDE / 16);
    let color = |x: usize, y: usize| match (
        x.is_multiple_of(field) || y.is_multiple_of(field),
        (x / field, y / field) == (column, row),
    ) {
        (true, _) => [0x5E, 0x3D, 0x2C, 255],
        (_, true) => [0xF5, 0xD5, 0x00, 255],
        _ => [0x33, 0x1C, 0x12, 255],
    };
    let pixels = (0..SIDE).flat_map(|y| (0..SIDE).flat_map(move |x| color(x, y))).collect();
    (Image::new(pixels, SIDE, SIDE), format!("{}{}", char::from(b'A' + column as u8), row + 1))
}

/// Asks one question, and counts how much of the answer is right.
type Test = fn(&dyn Judge, &mut Random) -> Result<usize, Trouble>;

/// Each with how much can be right in one answer, and how many questions there are when nobody says.
const TESTS: [(&str, Test, usize, usize); 3] =
    [("cards", cards, 1, 40), ("boards", boards, CARDS / 2, 5), ("squares", squares, 1, 20)];

fn cards(judge: &dyn Judge, rng: &mut Random) -> Result<usize, Trouble> {
    let (question, answer, mut dealt) = deal_one(rng);
    let screen = format!("{question}\n{}", table(&dealt));
    dealt.push(question);
    let choice = judge.pick(ONE, &screen, &dealt)?;
    Ok(usize::from(choice.clicks == [[answer]]))
}

fn boards(judge: &dyn Judge, rng: &mut Random) -> Result<usize, Trouble> {
    let (pairs, dealt) = deal_board(rng);
    let choice = judge.pairs(BOARD, &table(&dealt), &dealt, &BTreeSet::new())?;
    let belong =
        |click: &&Vec<String>| pairs.iter().any(|pair| click.iter().eq(pair) || click.iter().eq(pair.iter().rev()));
    Ok(choice.clicks.iter().filter(belong).count())
}

fn squares(judge: &dyn Judge, rng: &mut Random) -> Result<usize, Trouble> {
    let (picture, field) = lit_square(rng);
    let view = Map::new(picture.view());
    let choice = judge.find(SQUARE, &view)?;
    let Some(click) = choice.clicks.first() else { return Ok(0) };
    let (left, top, width, height) = choice.area.unwrap_or_else(|| view.field(&click[0]));
    let ((x, y), (l, t, w, h)) = ((left + width / 2.0, top + height / 2.0), view.field(&field));
    Ok(usize::from(l < x && x < l + w && t < y && y < t + h))
}

fn said(trouble: Trouble) -> String {
    match trouble {
        Trouble::NoAnswer(why) => why.status.map_or_else(|| why.to_string(), |status| status.to_string()),
        Trouble::Busy(_) => "Busy".into(),
    }
}

/// Why the model cannot be used, if it cannot. A pause it asks for is granted twice.
fn trouble_with(judge: &dyn Judge, wait: &dyn Fn(f64)) -> Option<String> {
    for _ in 0..3 {
        match judge.ready() {
            Ok(()) => return None,
            Err(Trouble::Busy(seconds)) => wait(seconds + 0.5),
            Err(no) => return Some(format!("cannot be reached ({})", said(no))),
        }
    }
    Some("is busy".into())
}

fn measure(judge: &dyn Judge, (test, most): (Test, usize), count: usize, seed: i64, wait: &dyn Fn(f64)) -> String {
    let (mut rng, mut right, mut spent, mut pauses) = (Random::new(seed), 0, Vec::new(), 0);
    while spent.len() < count {
        let (before, began) = (rng.clone(), Instant::now());
        match test(judge, &mut rng) {
            Ok(one) => {
                right += one;
                spent.push(began.elapsed().as_secs_f64() * 1000.0);
            }
            Err(Trouble::Busy(_)) if pauses == 12 => {
                return format!("asks for too many pauses, after {} answers", spent.len());
            }
            Err(Trouble::Busy(seconds)) => {
                pauses += 1;
                wait(seconds + 0.5);
                rng = before; // the same question again
            }
            Err(no) => return format!("does not work ({})", said(no)),
        }
    }
    spent.sort_by(f64::total_cmp);
    let middle = (spent[count / 2] + spent[(count - 1) / 2]) / 2.0;
    let late = spent[(0.95 * count as f64).ceil() as usize - 1];
    let share = right as f64 / (most * count) as f64;
    format!("{:.1} % right, {middle:.0} ms, p95 {late:.0} ms", 100.0 * share)
}

fn judge_for(name: &str, settings: &Settings) -> Arc<dyn Judge> {
    let (model, url) = name.split_once('@').unwrap_or((name, ""));
    let mine = url.is_empty() && name == settings.quick_model;
    let url = if mine { &settings.quick_url } else { url };
    let google = url.is_empty() || url.contains("googleapis.com") && !url.ends_with("/systemone");
    let key = match google {
        _ if url.is_empty() && is_claude(model) => &settings.claude_key,
        true => &settings.gemini_key,
        false => &settings.quick_key,
    };
    judge_at(url, model, key)
}

/// What was asked for: the models, how many of each question, and the seed.
pub struct Wish {
    models: Vec<String>,
    counts: [usize; 3],
    seed: i64,
}

impl Wish {
    pub fn of(words: impl Iterator<Item = String>) -> Result<Wish, String> {
        let by_chance = RandomState::new().build_hasher().finish() % 1_000_000;
        let mut wish = Wish { models: vec![], counts: TESTS.map(|(.., usual)| usual), seed: by_chance as i64 };
        let mut words = words.peekable();
        while let Some(word) = words.next() {
            let Some(option) = word.strip_prefix("--") else {
                wish.models.push(word);
                continue;
            };
            let (option, value) = option.split_once('=').map_or((option, None), |(a, b)| (a, Some(b.to_owned())));
            let count = TESTS.iter().position(|(name, ..)| *name == option);
            if count.is_none() && option != "seed" {
                return Err(format!("unrecognized arguments: {word}"));
            }
            let value = value.or_else(|| words.next()).ok_or(format!("argument --{option}: expected one argument"))?;
            let wrong = || format!("argument --{option}: invalid int value: '{value}'");
            match count {
                Some(at) => wish.counts[at] = value.parse().map_err(|_| wrong())?,
                None => wish.seed = value.parse().map_err(|_| wrong())?,
            }
        }
        Ok(wish)
    }
}

pub fn run(wish: &Wish, settings: &Settings, say: &mut dyn FnMut(String), wait: &dyn Fn(f64)) {
    let seed = wish.seed;
    say(format!("Questions number {seed}. Use --seed {seed} to ask the same ones again."));
    let mine = [settings.quick_model.clone()];
    for name in if wish.models.is_empty() { &mine[..] } else { &wish.models } {
        let judge = judge_for(name, settings);
        say(format!("\n{name}"));
        if let Some(why) = trouble_with(&*judge, wait) {
            say(format!("  {why}"));
            continue;
        }
        for ((name, test, most, _), count) in TESTS.into_iter().zip(wish.counts).filter(|(_, count)| *count > 0) {
            say(format!("  {name:<8} {}", measure(&*judge, (test, most), count, seed, wait)));
        }
    }
}

fn main() {
    const USAGE: &str =
        "usage: models [-h] [--cards CARDS] [--boards BOARDS] [--squares SQUARES] [--seed SEED] [models ...]";
    let words: Vec<String> = std::env::args().skip(1).collect();
    if words.iter().any(|word| word == "-h" || word == "--help") {
        println!("{USAGE}\n\nWhich quick model decides best, and how soon? Every model gets the same questions.\n");
        println!("A model is a name, or name@address. Without one, it is that of your settings.");
        return;
    }
    let wish = Wish::of(words.into_iter()).unwrap_or_else(|why| {
        eprintln!("{USAGE}\nmodels: error: {why}");
        exit(2)
    });
    let wait = |seconds: f64| thread::sleep(Duration::from_secs_f64(seconds));
    run(&wish, &Settings::load(), &mut |line| println!("{line}"), &wait);
}
