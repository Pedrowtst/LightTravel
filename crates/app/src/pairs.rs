// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! A race for anyone who can use a computer: people, LightTravel, or any other AI.
//!
//! Every click needs a thought: find the card that belongs with another one. Nothing can be prepared, because each deal is
//! drawn from the system's randomness, and nothing can be read except pixels, because the window tells accessibility tools
//! nothing. The window keeps its own time and score. A wrong click counts against you, so guessing loses.
//!
//! These are the rules, without the window.

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::{Tell, sys, table};

pub const COLUMNS: usize = 6;
pub const ROWS: usize = 4;
pub const CARDS: usize = COLUMNS * ROWS;

const POOL: [(&str, &str); 5] = [
    // No "buy": LightTravel asks a person before clicking that word, wherever it is.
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

type Pair = (&'static str, [&'static str; 2]);

fn pool() -> Vec<Pair> {
    let pairs = POOL.iter().flat_map(|(kind, pairs)| pairs.split(' ').map(|pair| (*kind, pair)));
    pairs.filter_map(|(kind, pair)| Some((kind, <[&str; 2]>::from(pair.split_once('-')?)))).collect()
}

/// Where everything comes from that nobody can know before.
pub trait Chance {
    fn next(&mut self) -> u64;

    /// One of so many, each as often as the others.
    fn below(&mut self, many: usize) -> usize {
        let many = many as u64;
        loop {
            let number = self.next();
            if number < u64::MAX - u64::MAX % many {
                return (number % many) as usize;
            }
        }
    }

    fn shuffle<T>(&mut self, all: &mut [T])
    where
        Self: Sized,
    {
        for last in (1..all.len()).rev() {
            all.swap(last, self.below(last + 1));
        }
    }

    /// Some of them, none twice.
    fn some<T: Clone>(&mut self, all: &[T], many: usize) -> Vec<T>
    where
        Self: Sized,
    {
        let mut all = all.to_vec();
        self.shuffle(&mut all);
        all.truncate(many);
        all
    }
}

/// The randomness of Windows, which has no beginning that anybody could know.
pub struct Windows;

impl Chance for Windows {
    fn next(&mut self) -> u64 {
        u64::from_ne_bytes(sys::random().expect("Windows has no randomness"))
    }
}

fn sum(chance: &mut impl Chance) -> (String, u32) {
    let (a, b) = (chance.below(10) as u32 + 3, chance.below(10) as u32 + 3);
    match chance.below(3) {
        0 => (format!("{a} times {b}"), a * b),
        1 => (format!("{} plus {}", a * 3, b * 2), a * 3 + b * 2),
        _ => (format!("{} minus {b}", a * 4 + b), a * 4),
    }
}

/// A question, its answer, and 24 cards of which exactly one is the answer.
fn deal_one(chance: &mut impl Chance) -> (String, String, Vec<String>) {
    let pool = pool();
    let (question, answer, mut cards): (String, String, BTreeSet<String>);
    if chance.below(4) == 0 {
        let (asked, n) = sum(chance);
        let near: Vec<i64> = [-10, -4, -3, -2, -1, 1, 2, 3, 4, 10].map(|d| i64::from(n) + d).into();
        let near: Vec<i64> = near.into_iter().filter(|other| *other > 0).collect();
        cards = chance.some(&near, 6).iter().map(i64::to_string).collect();
        (question, answer) = (asked, n.to_string());
    } else {
        let (kind, pair) = pool[chance.below(pool.len())];
        let side = chance.below(2); // where the answer stands in its pair
        (question, answer) = (pair[1 - side].into(), pair[side].into());
        // Several cards of the same sort, so knowing the topic is not enough.
        let same: Vec<&str> = pool.iter().filter(|p| p.0 == kind && p.1 != pair).map(|p| p.1[side]).collect();
        cards = chance.some(&same, 8).into_iter().map(String::from).collect();
    }
    let others =
        pool.iter().map(|p| p.1).filter(|pair| pair.iter().all(|word| *word != question && !cards.contains(*word)));
    for pair in chance.some(&others.collect::<Vec<_>>(), CARDS - 1 - cards.len()) {
        cards.insert(pair[chance.below(2)].into());
    }
    let mut dealt: Vec<String> = cards.into_iter().chain([answer.clone()]).collect();
    chance.shuffle(&mut dealt);
    (question, answer, dealt)
}

/// Twelve pairs.
fn deal_board(chance: &mut impl Chance) -> (Vec<[String; 2]>, Vec<String>) {
    let mut pairs: Vec<[String; 2]> = chance.some(&pool(), 9).iter().map(|pair| pair.1.map(String::from)).collect();
    while pairs.len() < CARDS / 2 {
        let (question, answer) = sum(chance);
        let new = [question, answer.to_string()];
        if !pairs.iter().flatten().any(|card| new.contains(card)) {
            pairs.push(new);
        }
    }
    let mut dealt: Vec<String> = pairs.iter().flatten().cloned().collect();
    chance.shuffle(&mut dealt);
    (pairs, dealt)
}

#[derive(Default)]
pub struct Score {
    pub right: u32,
    pub wrong: u32,
    /// Milliseconds from a deal to its first hit.
    pub thoughts: Vec<f64>,
}

impl Score {
    pub fn report(&self, mode: &str, seconds: f64) -> Value {
        let round = |number: f64, to: f64| (number * to).round() / to;
        let (mut t, mut middle) = (self.thoughts.clone(), None);
        t.sort_by(f64::total_cmp);
        if !t.is_empty() {
            middle = Some((t[t.len() / 2] + t[(t.len() - 1) / 2]) / 2.0);
        }
        let average = middle.map(|_| t.iter().sum::<f64>() / t.len() as f64);
        let late = middle.map(|_| t[(0.95 * t.len() as f64) as usize]);
        json!({
            "mode": mode,
            "seconds": round(seconds, 100.0),
            "right": self.right,
            "wrong": self.wrong,
            "right_per_minute": round(60.0 * f64::from(self.right) / seconds, 10.0),
            "net_per_minute": round(60.0 * (f64::from(self.right) - f64::from(self.wrong)) / seconds, 10.0),
            "deals": t.len(),
            "think_ms_average": average.map(|ms| round(ms, 10.0)),
            "think_ms_median": middle.map(|ms| round(ms, 10.0)),
            "think_ms_p95": late.map(|ms| round(ms, 10.0)),
        })
    }
}

pub struct Game<C> {
    pub board: bool,
    pub score: Score,
    pub question: String,
    pub cards: Vec<Option<String>>,
    pub picked: Option<usize>,
    /// When the person could first see this deal.
    pub shown: Option<f64>,
    pairs: Vec<[String; 2]>,
    fresh: bool,
    chance: C,
}

impl<C: Chance> Game<C> {
    pub fn new(board: bool, chance: C) -> Game<C> {
        let (score, question, cards, pairs) = Default::default();
        let mut game = Game { board, score, question, cards, picked: None, shown: None, pairs, fresh: true, chance };
        game.deal();
        game
    }

    fn deal(&mut self) {
        (self.picked, self.shown, self.fresh) = (None, None, true);
        let cards;
        if self.board {
            (self.pairs, cards) = deal_board(&mut self.chance);
        } else {
            let (question, answer, all) = deal_one(&mut self.chance);
            (self.pairs, cards) = (vec![[question.clone(), answer]], all);
            self.question = question;
        }
        self.cards = cards.into_iter().map(Some).collect();
    }

    fn belong(&self, one: &str, other: &str) -> bool {
        self.pairs.iter().any(|[a, b]| (a == one && b == other) || (a == other && b == one))
    }

    /// A click on a card, or beside them all. now is in seconds.
    pub fn click(&mut self, index: Option<usize>, now: f64) {
        let card = index.and_then(|index| Some((index, self.cards[index].clone()?)));
        let (Some((index, card)), Some(shown)) = (card, self.shown) else {
            self.score.wrong += 1;
            return;
        };
        if !self.board {
            self.count(self.belong(&self.question, &card), 1, now - shown);
            return self.deal();
        }
        let Some(first) = self.picked.take() else {
            self.picked = Some(index);
            return;
        };
        let hit = first != index && self.cards[first].as_ref().is_some_and(|other| self.belong(other, &card));
        self.count(hit, 2, now - shown);
        if hit {
            (self.cards[first], self.cards[index]) = (None, None);
            if self.cards.iter().all(Option::is_none) {
                self.deal();
            }
        }
    }

    fn count(&mut self, hit: bool, clicks: u32, took: f64) {
        if !hit {
            self.score.wrong += clicks;
            return;
        }
        self.score.right += clicks;
        if self.fresh {
            self.score.thoughts.push(took * 1000.0);
            self.fresh = false;
        }
    }
}

/// How a race is run.
pub struct Race {
    pub board: bool,
    pub seconds: f64,
    /// Where the result goes. Then the window closes by itself.
    pub out: Option<PathBuf>,
    /// For tests: beyond the edge of the last screen.
    pub unseen: bool,
}

const HELP: &str = "usage: lighttravel pairs [--board] [--seconds NUMBER] [--out FILE]

Find the card that belongs with another one. Every click needs a thought, and a wrong one counts against you.

  --board    match a full board of pairs
  --seconds  how long the race takes, 60 if nothing is said
  --out      save the result here, then close";

pub fn main(words: &[String], say: Tell) -> u8 {
    let (mut race, mut words) = (Race { board: false, seconds: 60.0, out: None, unseen: false }, words.iter());
    while let Some(word) = words.next() {
        match word.as_str() {
            "--board" => race.board = true,
            "--unseen" => race.unseen = true,
            "--out" => race.out = words.next().map(PathBuf::from),
            "--seconds" => race.seconds = words.next().and_then(|number| number.parse().ok()).unwrap_or(60.0),
            "-h" | "--help" => {
                say(HELP);
                return 0;
            }
            other => {
                say(&format!("{HELP}\n\nlighttravel pairs: error: not known: {other}"));
                return 2;
            }
        }
    }
    match table::open(race) {
        Ok(()) => 0,
        Err(why) => {
            say(&format!("The window could not be opened: {why}"));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    /// The same numbers each time, from the number that it begins with. This is xorshift64*.
    struct Known(u64);

    impl Chance for Known {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }
    }

    fn all_different(cards: &[String]) -> bool {
        cards.len() == CARDS && cards.iter().collect::<BTreeSet<_>>().len() == CARDS
    }

    #[test]
    fn no_word_belongs_to_two_pairs() {
        let words: Vec<String> = pool().iter().flat_map(|pair| pair.1).map(str::to_lowercase).collect();
        assert_eq!(words.len(), 236);
        assert_eq!(words.iter().collect::<BTreeSet<_>>().len(), words.len());
    }

    #[test]
    fn every_deal_has_exactly_one_answer() {
        let mut chance = Known(1);
        let mut partner = HashMap::new();
        pool().iter().for_each(|(_, [a, b])| partner.extend([(*a, *b), (*b, *a)]));
        let mut sums = 0;
        for _ in 0..3000 {
            let (question, answer, cards) = deal_one(&mut chance);
            assert!(all_different(&cards), "{cards:?}");
            assert_eq!(cards.iter().filter(|card| **card == answer).count(), 1);
            assert!(!cards.contains(&question));
            match partner.get(question.as_str()) {
                Some(partner) => assert_eq!(*partner, answer),
                None => sums += 1,
            }
        }
        assert!((600..900).contains(&sums), "a quarter of them are sums, not {sums}");
    }

    #[test]
    fn the_answer_can_be_anywhere() {
        let (mut chance, mut places) = (Known(2), [0; CARDS]);
        for _ in 0..12_000 {
            let (_, answer, cards) = deal_one(&mut chance);
            places[cards.iter().position(|card| *card == answer).unwrap()] += 1;
        }
        let (most, fewest) = (*places.iter().max().unwrap(), *places.iter().min().unwrap());
        assert!(f64::from(most) / f64::from(fewest) < 1.4, "{places:?}");
    }

    #[test]
    fn boards_are_complete_pairs() {
        let mut chance = Known(3);
        for _ in 0..2000 {
            let (pairs, cards) = deal_board(&mut chance);
            assert!(all_different(&cards) && pairs.len() == CARDS / 2);
            assert!(cards.iter().all(|card| pairs.iter().filter(|pair| pair.contains(card)).count() == 1));
        }
    }

    #[test]
    fn a_real_game_cannot_be_predicted() {
        assert_ne!(Game::new(true, Windows).cards, Game::new(true, Windows).cards);
    }

    fn play(board: bool, clicks: usize, mut choose: impl FnMut(&Game<Known>) -> usize) -> Value {
        let mut game = Game::new(board, Known(4));
        for _ in 0..clicks {
            game.shown = game.shown.or(Some(1.0));
            let index = choose(&game);
            game.click(Some(index), 1.5);
        }
        game.score.report("", 60.0)
    }

    #[test]
    fn random_clicks_lose() {
        for board in [false, true] {
            let mut chance = Known(5);
            let result = play(board, 6000, |game| {
                let full: Vec<usize> = (0..CARDS).filter(|i| game.cards[*i].is_some()).collect();
                full[chance.below(full.len())]
            });
            assert!(result["net_per_minute"].as_f64().unwrap() < 0.0);
            let (right, wrong) = (result["right"].as_f64().unwrap(), result["wrong"].as_f64().unwrap());
            assert!(right / (right + wrong) < 0.12, "{result}");
        }
    }

    #[test]
    fn a_fixed_path_loses() {
        for board in [false, true] {
            let mut steps = 0..;
            let result = play(board, 6000, |game| {
                steps.by_ref().map(|step| step % CARDS).find(|i| game.cards[*i].is_some()).unwrap()
            });
            assert!(result["net_per_minute"].as_f64().unwrap() < 0.0);
        }
    }

    #[test]
    fn knowing_wins() {
        let answer = |game: &Game<Known>| {
            let card = |card: &Option<String>| card.as_ref().is_some_and(|card| game.belong(&game.question, card));
            game.cards.iter().position(card).unwrap()
        };
        let result = play(false, 100, answer);
        assert_eq!((&result["right"], &result["wrong"], &result["deals"]), (&json!(100), &json!(0), &json!(100)));
        assert_eq!((&result["think_ms_median"], &result["think_ms_p95"]), (&json!(500.0), &json!(500.0)));
        // On a board: always a card and then its partner.
        let result = play(true, 96, |game| {
            let there = |i: &usize| game.cards[*i].is_some();
            let Some(first) = game.picked else { return (0..CARDS).find(there).unwrap() };
            let word = game.cards[first].as_ref().unwrap();
            (0..CARDS).filter(there).find(|i| game.belong(word, game.cards[*i].as_ref().unwrap())).unwrap()
        });
        assert_eq!((&result["right"], &result["wrong"], &result["deals"]), (&json!(96), &json!(0), &json!(4)));
    }

    #[test]
    fn a_click_that_nobody_could_have_thought_about_is_wrong() {
        let mut game = Game::new(false, Known(6));
        game.click(Some(0), 1.0); // before it was shown
        game.shown = Some(1.0);
        game.click(None, 2.0); // beside the cards
        assert_eq!((game.score.right, game.score.wrong), (0, 2));
        let report = Score::default().report("one", 30.004);
        assert_eq!((&report["seconds"], &report["think_ms_average"]), (&json!(30.0), &Value::Null));
    }
}
