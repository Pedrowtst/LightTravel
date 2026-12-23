// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Reflexes: what they click, and above all what they do not click. From test_reflex.py.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use lightsuit_eyes::{Item, Part, Shot, Unseen};
use lightsuit_judge::{Choice, Judge, Trouble};
use lightsuit_sight::{Image, Picture, Thing};

use super::made_up::{CORNER, Clock, Oracle, THINKS_S, choice};
use crate::words::lay_out;
use crate::{Eye, Limits, Refused, Run, Scene, by_look, by_rule, on_sight};

type Rows = &'static [&'static [&'static str]];
type Hook = Box<dyn FnMut(&Pages)>;

const PAGES: &[(u8, Rows)] = &[
    (1, &[&["hot"], &["cold", "Paris", "Send"]]),
    (2, &[&["France"], &["cold", "Paris", "Send"]]),
    (3, &[&["hot"], &["Paris", "Send"]]),
    (4, &[&["hot", "Paris"], &["France", "cold"]]),
    (5, &[&["France", "cold"], &["Paris", "hot"]]),
    (101, &[&["hot"], &["cold", "Paris", "Send"]]), // the words of page 1 in another light
];

/// A window with numbered pages. Each number stands for some words, or for which of nine fields is lit.
#[derive(Clone)]
struct Pages(Rc<State>);

struct State {
    clock: Rc<Clock>,
    is_lit: bool,
    number: Cell<u8>,
    count: Cell<u64>,
    why: RefCell<String>,
    corner: Cell<(i32, i32)>,
    beside: RefCell<Vec<((f64, f64), &'static str)>>, // what is written where, for fields
    asked: Cell<usize>,
    thinks: RefCell<Vec<f64>>, // how long the model takes for the next questions, if not as usual
    on_ask: RefCell<Option<Hook>>,
    on_read: RefCell<Option<Hook>>,
}

impl Pages {
    fn new(number: u8, is_lit: bool) -> Pages {
        Pages(Rc::new(State {
            clock: Rc::default(),
            is_lit,
            number: number.into(),
            count: 1.into(),
            why: RefCell::default(),
            corner: CORNER.into(),
            beside: RefCell::default(),
            asked: 0.into(),
            thinks: RefCell::default(),
            on_ask: RefCell::default(),
            on_read: RefCell::default(),
        }))
    }

    fn turn(&self, number: u8) {
        self.0.number.set(number);
        self.0.count.set(self.0.count.get() + 1);
    }

    fn turn_after(&self, seconds: f64, number: u8) {
        let page = self.clone();
        self.0.clock.after(seconds, move || page.turn(number));
    }

    /// What happens while the model thinks.
    fn when_asked(self, hook: impl FnMut(&Pages) + 'static) -> Pages {
        *self.0.on_ask.borrow_mut() = Some(Box::new(hook));
        self
    }

    fn when_read(self, hook: impl FnMut(&Pages) + 'static) -> Pages {
        *self.0.on_read.borrow_mut() = Some(Box::new(hook));
        self
    }

    fn happens(&self, hook: &RefCell<Option<Hook>>) {
        if let Some(mut now) = hook.take() {
            now(self);
            *hook.borrow_mut() = Some(now);
        }
    }

    fn picture(&self) -> Image {
        let number = self.0.number.get();
        if !self.0.is_lit {
            return Image::new(vec![number; 300 * 100 * 4], 300, 100);
        }
        let lit = |x: usize, y: usize| usize::from(number) == y / 100 * 3 + x / 100 + 1;
        let pixels = (0..300 * 300).flat_map(|at| [if lit(at % 300, at / 300) { 200 } else { 0 }; 4]);
        Image::new(pixels.collect(), 300, 300)
    }
}

impl Scene for Pages {
    fn grab(&self) -> Result<Shot, Unseen> {
        Ok(Shot { image: self.picture().into(), left: 0, top: 0, number: 0, at: self.now() })
    }

    fn watch(&self, _: Part, seen: u64) -> Result<Option<(Image, f64, u64)>, Unseen> {
        if !self.0.why.borrow().is_empty() {
            return Err(Unseen { text: self.0.why.borrow().clone(), hint: String::new() });
        }
        let count = self.0.count.get();
        Ok((seen != count).then(|| (self.picture(), self.now(), count)))
    }

    fn corner(&self) -> (i32, i32) {
        self.0.corner.get()
    }

    fn read(&self, picture: Picture) -> Result<Vec<Item>, String> {
        self.happens(&self.0.on_read);
        let item = |text: &str, left: f64, top: f64| Item {
            kind: "text".into(),
            text: text.into(),
            left,
            top,
            width: 30.0,
            height: 12.0,
            words: vec![],
        };
        if self.0.is_lit {
            return Ok(self.0.beside.borrow().iter().map(|((x, y), text)| item(text, *x, *y)).collect());
        }
        let number = picture.row(0)[0][0];
        let rows = PAGES.iter().find(|(known, _)| *known == number).unwrap().1;
        let rows =
            rows.iter().enumerate().flat_map(|(r, row)| row.iter().enumerate().map(move |(c, word)| (r, c, word)));
        Ok(rows.map(|(r, c, word)| item(word, 30.0 + 90.0 * c as f64, 14.0 + 40.0 * r as f64)).collect())
    }

    fn now(&self) -> f64 {
        self.0.clock.now()
    }

    fn sleep(&self, seconds: f64) {
        self.0.clock.sleep(seconds);
    }

    fn aside(&self, work: Box<dyn FnOnce() + Send>) {
        self.0.asked.set(self.0.asked.get() + 1);
        self.happens(&self.0.on_ask);
        let thinks = &mut self.0.thinks.borrow_mut();
        self.0.clock.after(if thinks.is_empty() { THINKS_S } else { thinks.remove(0) }, work);
    }
}

type Clicks<'a> = Box<dyn FnMut(i32, i32, &str) -> Result<bool, Refused> + 'a>;

/// How a reflex is started, if not in the usual way, and what it clicks.
struct How<'a> {
    times: u32,
    seconds: f64,
    pairs: bool,
    guess: bool,
    act: Clicks<'a>,
    theirs: Box<dyn Fn() -> bool + 'a>,
    judge: Arc<Oracle>,
}

fn oracle(hot: Choice) -> Arc<Oracle> {
    let answers = [("hot", hot), ("France", choice(&[&["Paris"]], 0.98))];
    let answers = answers.map(|(about, choice)| (about.to_string(), choice)).into_iter().collect();
    let pairs = [("hot", "cold"), ("Paris", "France")].map(|(a, b)| (a.to_string(), b.to_string())).to_vec();
    Arc::new(Oracle { answers: Mutex::new(answers), pairs, ..Oracle::default() })
}

impl Default for How<'_> {
    fn default() -> Self {
        How {
            times: 1,
            seconds: 9.0,
            pairs: false,
            guess: false,
            act: Box::new(|_, _, _| Ok(true)),
            theirs: Box::new(|| false),
            judge: oracle(choice(&[&["cold"]], 0.99)),
        }
    }
}

impl How<'_> {
    /// What it did, and the words that it clicked.
    fn rule(mut self, page: &Pages) -> (Run, Vec<String>) {
        let (stop, mut clicked) = (AtomicBool::new(false), Vec::new());
        let mut act = |x: i32, y: i32, item: Option<&Item>| {
            let text = &item.unwrap().text;
            let done = (self.act)(x, y, text)?;
            clicked.extend(done.then(|| text.clone()));
            Ok(done)
        };
        let mut eye = Eye::new(page, (0, 0, 300, 100), Box::new(|| Ok((self.theirs)()))).unwrap();
        let judge: Arc<dyn Judge> = self.judge.clone();
        let limits = Limits { stop: &stop, times: self.times, seconds: self.seconds };
        let run = by_rule(&mut eye, &judge, "rule", self.pairs, self.guess, &mut act, limits);
        (run, clicked)
    }

    /// The same for the lit field, which the model finds by itself.
    fn look(mut self, page: &Pages) -> (Run, Vec<(i32, i32, String)>) {
        let (stop, mut clicked) = (AtomicBool::new(false), Vec::new());
        let mut act = |x: i32, y: i32, item: Option<&Item>| {
            let text = &item.unwrap().text;
            clicked.push((x - CORNER.0, y - CORNER.1, text.clone()));
            (self.act)(x, y, text)
        };
        let mut eye = Eye::new(page, (0, 0, 300, 300), Box::new(|| Ok((self.theirs)()))).unwrap();
        let judge: Arc<dyn Judge> = self.judge.clone();
        let limits = Limits { stop: &stop, times: self.times, seconds: self.seconds };
        let run = by_look(&mut eye, &judge, "r", self.guess, &mut act, limits);
        (run, clicked)
    }
}

// --- by the words ---------------------------------------------------------------------------------------------------

#[test]
fn each_new_page_gets_its_own_decision() {
    let page = Pages::new(1, false);
    let act = Box::new(|_, _, _: &str| {
        page.turn(2);
        Ok(true)
    });
    let (run, clicked) = How { act, times: 2, ..How::default() }.rule(&page);
    assert_eq!((clicked, run.clicks, page.0.asked.get()), (vec!["cold".into(), "Paris".into()], 2, 2));
    assert!((run.delays[0] - 1000.0 * THINKS_S).abs() < 1.0, "{:?}", run.delays);
}

#[test]
fn an_answer_about_an_old_page_is_thrown_away() {
    let page = Pages::new(1, false).when_asked(|page| {
        if page.0.number.get() == 1 {
            page.turn(2)
        }
    });
    let (_, clicked) = How::default().rule(&page);
    assert_eq!((clicked, page.0.asked.get()), (vec!["Paris".into()], 2), "never the answer to the page before");
}

#[test]
fn a_change_during_the_last_reading_is_noticed() {
    // The page changes twice in a row, and the answer comes while the first change is read.
    let mut reads = 0;
    let page = Pages::new(1, false)
        .when_asked(|page| {
            if page.0.number.get() == 1 {
                page.turn_after(0.29, 101)
            }
        })
        .when_read(move |page| {
            reads += 1;
            if reads == 2 {
                page.turn(2); // only the light has changed, and now the words do, too
                page.sleep(0.05);
            }
        });
    assert_eq!(How::default().rule(&page).1, ["Paris"]);
}

#[test]
fn hesitation_goes_back_to_the_ai_in_charge() {
    let judge = oracle(Choice { rival: "Paris".into(), ..choice(&[&["cold"]], 0.41) });
    let page = Pages::new(1, false);
    let (run, _) = How { judge, ..How::default() }.rule(&page);
    assert_eq!((run.clicks, page.0.asked.get()), (0, 1));
    assert_eq!(run.trouble, "Test was not sure here. Its best guess is “cold”, or perhaps “Paris”. Decide with act.");
    assert!(run.seconds < 1.0);
    let (run, _) = How { judge: oracle(choice(&[], 0.5)), ..How::default() }.rule(&Pages::new(1, false));
    assert_eq!(run.trouble, "Test could not tell what the rule means for this screen. Decide with act.");
}

#[test]
fn an_unclear_screen_may_become_clear() {
    let page = Pages::new(1, false).when_asked(|page| {
        if page.0.number.get() == 1 {
            page.turn_after(0.5, 2)
        }
    });
    let (run, clicked) = How { judge: oracle(choice(&[], 0.5)), ..How::default() }.rule(&page);
    assert_eq!((clicked, &*run.trouble), (vec!["Paris".into()], ""));
}

#[test]
fn in_a_game_it_may_guess() {
    let how = How { judge: oracle(choice(&[&["cold"]], 0.41)), guess: true, ..How::default() };
    assert_eq!(how.rule(&Pages::new(1, false)).0.clicks, 1);
}

#[test]
fn when_nothing_fits_it_waits_quietly() {
    let page = Pages::new(3, false);
    let (run, _) = How { judge: oracle(choice(&[], 1.0)), ..How::default() }.rule(&page);
    assert_eq!((run.clicks, &*run.trouble, page.0.asked.get()), (0, "", 1));
    assert!(run.seconds > 8.9);
}

#[test]
fn a_click_that_changes_nothing_is_reported() {
    let page = Pages::new(1, false);
    let (run, clicked) = How { times: 5, ..How::default() }.rule(&page);
    assert_eq!((clicked, page.0.asked.get()), (vec!["cold".into()], 1));
    assert_eq!(run.trouble, "Nothing there has changed since the click on “cold”.");
    assert!((5.3..5.4).contains(&run.seconds), "{}", run.seconds);
}

#[test]
fn too_many_words_need_a_smaller_area() {
    let judge = Arc::new(Oracle::default());
    let page = Pages::new(0, true);
    *page.0.beside.borrow_mut() = (0..256).map(|n| ((f64::from(n % 16), f64::from(n)), "a")).collect();
    let mut how = How { judge, ..How::default() };
    how.pairs = false;
    let (run, _) = how.rule(&page);
    assert_eq!((run.clicks, page.0.asked.get()), (0, 0));
    assert_eq!(run.trouble, "There are too many words in that area. Choose a smaller one.");
}

#[test]
fn the_same_words_in_another_light_need_no_new_answer() {
    let page = Pages::new(1, false).when_asked(|page| page.turn(101));
    assert_eq!((How::default().rule(&page).0.clicks, page.0.asked.get()), (1, 1));
    // It flickers, and to read it takes a moment. So it often looks different from what was read.
    let page = Pages::new(1, false).when_read(|page| page.sleep(0.03));
    (0..40).for_each(|n| page.turn_after(f64::from(n) * 0.02, if n % 2 == 0 { 101 } else { 1 }));
    let (run, _) = How::default().rule(&page);
    assert_eq!((run.clicks, page.0.asked.get()), (1, 1));
}

#[test]
fn a_refusal_ends_the_run_and_says_why() {
    let act = Box::new(|_, _, _: &str| Err(Refused("“Send” needs the person's OK.".into())));
    let (run, _) = How { act, times: 5, ..How::default() }.rule(&Pages::new(1, false));
    assert_eq!((run.clicks, &*run.trouble), (0, "“Send” needs the person's OK."));
}

#[test]
fn a_pair_that_stays_is_not_tried_again() {
    let judge = oracle(choice(&[], 1.0));
    let (run, clicked) =
        How { judge: judge.clone(), pairs: true, times: 9, ..How::default() }.rule(&Pages::new(4, false));
    assert_eq!(clicked, ["hot", "cold", "Paris", "France"]);
    assert_eq!(judge.apart.lock().unwrap().iter().map(|apart| apart.len()).collect::<Vec<_>>(), [0, 1, 2]);
    assert_eq!(run.trouble, "", "nothing is left to match, so it waits");
}

#[test]
fn a_matched_pair_may_come_back_on_the_next_board() {
    let (page, count, judge) = (Pages::new(4, false), Cell::new(0), oracle(choice(&[], 1.0)));
    let act = Box::new(|_, _, _: &str| {
        count.set(count.get() + 1);
        if count.get() == 2 {
            page.turn(5); // the same two words, dealt anew
        }
        Ok(true)
    });
    let (_, clicked) = How { act, judge: judge.clone(), pairs: true, times: 4, ..How::default() }.rule(&page);
    assert_eq!(clicked, ["hot", "cold", "hot", "cold"]);
    assert!(judge.apart.lock().unwrap().iter().all(|apart| apart.is_empty()));
}

#[test]
fn a_pair_that_came_too_late_at_first_is_not_tried_for_ever() {
    // In Python, the old answer stays in use here, and the same two are clicked until the time is up.
    let tries = Cell::new(0);
    let act = Box::new(|_, _, _: &str| {
        tries.set(tries.get() + 1);
        Ok(tries.get() > 1)
    });
    let (_, clicked) = How { act, pairs: true, times: 9, ..How::default() }.rule(&Pages::new(4, false));
    assert_eq!(clicked, ["hot", "cold", "Paris", "France"]);
}

#[test]
fn a_window_that_goes_away_ends_the_run_and_says_why() {
    let page = Pages::new(1, false).when_asked(|page| *page.0.why.borrow_mut() = "“Pairs” was closed.".into());
    let (run, clicked) = How::default().rule(&page);
    assert_eq!((clicked.len(), &*run.trouble), (0, "“Pairs” was closed."));
    assert!(run.seconds < 0.1);
}

#[test]
fn it_lets_the_person_finish_in_that_window_first() {
    // They click something in there, and that changes the page.
    let page = Pages::new(1, false);
    page.turn_after(0.15, 2);
    let judge = oracle(choice(&[&["cold"]], 0.99));
    let theirs = Box::new(|| page.now() < 0.15);
    let (run, clicked) = How { theirs, judge: judge.clone(), ..How::default() }.rule(&page);
    assert_eq!((clicked, &*run.trouble), (vec!["Paris".into()], ""));
    assert_eq!(*judge.asked.lock().unwrap(), ["France"], "nothing is read meanwhile");
}

#[test]
fn it_does_not_click_while_the_person_does() {
    let page = Pages::new(1, false);
    let at = Cell::new(0.0);
    let act = Box::new(|_, _, _: &str| {
        at.set(page.now());
        Ok(true)
    });
    let (_, clicked) = How { act, theirs: Box::new(|| (0.1..0.5).contains(&page.now())), ..How::default() }.rule(&page);
    assert_eq!((clicked, page.0.asked.get()), (vec!["cold".into()], 1), "the same words need no second answer");
    assert!(at.get() >= 0.5);
}

#[test]
fn a_click_that_came_too_late_is_made_again() {
    let (page, tries) = (Pages::new(1, false), Cell::new(0));
    // The first time, the hands had to wait for the person.
    let act = Box::new(|_, _, _: &str| {
        tries.set(tries.get() + 1);
        Ok(tries.get() > 1)
    });
    let (run, clicked) = How { act, ..How::default() }.rule(&page);
    assert_eq!((tries.get(), clicked, run.clicks, page.0.asked.get()), (2, vec!["cold".into()], 1, 1));
}

#[test]
fn it_clicks_where_the_window_is_now() {
    let page = Pages::new(1, false).when_asked(|page| page.0.corner.set((40, 30))); // it is dragged away
    let at = Cell::new((0, 0));
    let act = Box::new(|x, y, _: &str| {
        at.set((x, y));
        Ok(true)
    });
    How { act, ..How::default() }.rule(&page);
    assert_eq!(at.get(), (40 + 45, 30 + 60));
}

#[test]
fn a_lost_reply_is_asked_for_again_only_once() {
    let page = Pages::new(1, false);
    page.0.thinks.borrow_mut().push(8.0);
    let (run, _) = How::default().rule(&page);
    assert_eq!((run.clicks, page.0.asked.get()), (1, 2));
    assert!((1.2..1.21).contains(&run.seconds), "{}", run.seconds);
}

#[test]
fn no_more_than_three_questions_are_open() {
    // The model is so slow that every page has gone before it says anything.
    let page = Pages::new(1, false);
    *page.0.thinks.borrow_mut() = vec![20.0; 9];
    (1..9).for_each(|n| page.turn_after(f64::from(n) * 0.5, 1 + n as u8 % 2));
    How::default().rule(&page);
    assert_eq!(page.0.asked.get(), 3);
}

#[test]
fn a_pause_the_provider_asks_for_is_kept() {
    let judge = oracle(choice(&[&["cold"]], 0.99));
    judge.troubles.lock().unwrap().push(Trouble::Busy(1.5));
    let (run, _) = How { judge, ..How::default() }.rule(&Pages::new(1, false));
    assert_eq!(run.clicks, 1);
    assert!((run.paused - 1.5).abs() < 1e-6 && run.seconds > 2.0);
}

#[test]
fn a_model_that_fails_ends_it() {
    let judge = oracle(choice(&[&["cold"]], 0.99));
    judge.troubles.lock().unwrap().push(Trouble::NoAnswer("ConnectError".into()));
    let (run, _) = How { judge, ..How::default() }.rule(&Pages::new(1, false));
    assert_eq!((run.clicks, &*run.trouble), (0, "Test did not answer (ConnectError)."));
}

// --- by the picture: nine fields of 100 pixels, of which one can be lit -----------------------------------------------

/// A model that finds the lit field.
fn finder(page: &Pages, sure: f64) -> Arc<Oracle> {
    let judge = Arc::new(Oracle::default());
    let (asked, state) = (judge.clone(), page.clone());
    *page.0.on_ask.borrow_mut() = Some(Box::new(move |_| {
        let found = match state.0.number.get() {
            0 => choice(&[], sure),
            lit => {
                let (x, y) = (f64::from((lit - 1) % 3 * 100), f64::from((lit - 1) / 3 * 100));
                Choice { area: Some((x, y, 100.0, 100.0)), ..choice(&[&["there"]], sure) }
            }
        };
        asked.answers.lock().unwrap().insert("r".into(), found);
    }));
    judge
}

#[test]
fn every_new_picture_gets_its_own_look() {
    let page = Pages::new(5, true);
    let act = Box::new(|_, _, _: &str| {
        page.turn(if page.0.number.get() == 5 { 1 } else { 9 });
        Ok(true)
    });
    let (run, clicked) = How { act, judge: finder(&page, 0.99), times: 3, ..How::default() }.look(&page);
    assert_eq!(clicked.iter().map(|(x, y, _)| (*x, *y)).collect::<Vec<_>>(), [(150, 150), (50, 50), (250, 250)]);
    assert_eq!((run.clicks, page.0.asked.get(), &*run.trouble), (3, 3, ""));
}

#[test]
fn a_model_can_name_a_place_on_the_ruler() {
    let (page, ruler) = (Pages::new(5, true), Arc::new(Oracle::default()));
    ruler.answers.lock().unwrap().insert("r".into(), choice(&[&["H8"]], 0.99));
    let (_, clicked) = How { judge: ruler, ..How::default() }.look(&page);
    // 16 fields on 300 pixels, of which this is the eighth: from 131.25 to 150.
    assert_eq!(clicked, [(141, 141, String::new())]);
}

#[test]
fn what_has_gone_meanwhile_is_not_clicked() {
    let page = Pages::new(5, true);
    page.turn_after(0.1, 1);
    let (run, clicked) = How { judge: finder(&page, 0.99), ..How::default() }.look(&page);
    assert_eq!((clicked, run.clicks, page.0.asked.get()), (vec![(50, 50, String::new())], 1, 2));
}

#[test]
fn one_click_for_what_stays() {
    let page = Pages::new(5, true);
    let (run, clicked) = How { judge: finder(&page, 0.99), times: 3, ..How::default() }.look(&page);
    assert_eq!((run.clicks, clicked.len()), (1, 1));
    assert_eq!(run.trouble, "Nothing there has changed since the last click.");
}

#[test]
fn the_same_place_may_light_up_again() {
    let page = Pages::new(5, true);
    let act = Box::new(|_, _, _: &str| {
        page.turn(0);
        page.turn_after(0.02, 5);
        Ok(true)
    });
    assert_eq!(How { act, judge: finder(&page, 0.99), times: 3, ..How::default() }.look(&page).0.clicks, 3);
}

#[test]
fn with_nothing_to_click_it_waits_quietly() {
    let page = Pages::new(0, true);
    let (run, _) = How { judge: finder(&page, 0.99), ..How::default() }.look(&page);
    assert_eq!((run.clicks, page.0.asked.get(), &*run.trouble), (0, 1, ""));
}

#[test]
fn hesitation_goes_back_unless_it_may_guess() {
    let page = Pages::new(5, true);
    let (run, _) = How { judge: finder(&page, 0.4), ..How::default() }.look(&page);
    assert_eq!((run.clicks, &*run.trouble), (0, "Test was not sure here. Look at it and decide with act."));
    assert_eq!(How { judge: finder(&page, 0.4), guess: true, ..How::default() }.look(&page).0.clicks, 1);
}

#[test]
fn the_words_beside_it_can_forbid_the_click() {
    let page = Pages::new(5, true);
    // The reader gets only the part around that place, which begins at 0, 94.
    *page.0.beside.borrow_mut() = vec![((135.0, 50.0), "Delete"), ((5.0, 100.0), "Far away")];
    let act = Box::new(|_, _, text: &str| Err(Refused(format!("“{text}” needs the person's OK."))));
    let (run, clicked) = How { act, judge: finder(&page, 0.99), ..How::default() }.look(&page);
    assert_eq!((clicked[0].2.as_str(), run.clicks), ("Delete", 0));
    assert_eq!(run.trouble, "“Delete” needs the person's OK.");
}

#[test]
fn it_does_not_click_by_its_looks_while_the_person_does() {
    let page = Pages::new(5, true);
    let how = How { judge: finder(&page, 0.99), theirs: Box::new(|| page.now() > 0.1), seconds: 2.0, ..How::default() };
    let (run, clicked) = how.look(&page);
    assert_eq!((run.clicks, clicked.len()), (0, 0));
}

// --- on sight: page 9 is blue -------------------------------------------------------------------------------------------

fn thing(left: usize) -> Thing {
    let mut thing = Thing::default();
    (thing.left, thing.spot) = (left, (left + 10, 10));
    thing
}

fn sight(
    page: &Pages,
    times: u32,
    theirs: &dyn Fn() -> bool,
    act: &mut dyn FnMut(i32, i32) -> Result<bool, Refused>,
) -> Run {
    let mut eye = Eye::new(page, (0, 0, 300, 100), Box::new(|| Ok(theirs()))).unwrap();
    let mut find = |picture: Picture, done: &mut Vec<Thing>, _: f64| {
        if picture.row(0)[0][0] != 9 {
            done.clear();
            return None;
        }
        done.is_empty().then(|| thing(10))
    };
    let stop = AtomicBool::new(false);
    on_sight(
        &mut eye,
        &mut find,
        &mut |x, y, _| act(x - CORNER.0, y - CORNER.1),
        Limits { stop: &stop, times, seconds: 2.0 },
    )
}

#[test]
fn once_for_each_appearance() {
    let (page, mut clicks) = (Pages::new(9, false), Vec::new());
    let run = sight(&page, 3, &|| false, &mut |x, y| {
        clicks.push((x, y));
        page.turn(1);
        page.turn_after(0.03, 9);
        Ok(true)
    });
    assert_eq!((run.clicks, clicks), (3, vec![(20, 10); 3]));
    assert_eq!(sight(&Pages::new(9, false), 3, &|| false, &mut |_, _| Ok(true)).clicks, 1, "it stays");
}

#[test]
fn the_next_thing_does_not_wait_for_a_change() {
    let page = Pages::new(9, false);
    let mut find = |_: Picture, done: &mut Vec<Thing>, _: f64| {
        [10, 60, 90].map(thing).into_iter().find(|new| done.iter().all(|old| old.left != new.left))
    };
    let (mut eye, stop) = (Eye::new(&page, (0, 0, 300, 100), Box::new(|| Ok(false))).unwrap(), AtomicBool::new(false));
    let (mut clicks, limits) = (Vec::new(), Limits { stop: &stop, times: 9, seconds: 0.4 });
    let run = on_sight(
        &mut eye,
        &mut find,
        &mut |x, _, _| {
            clicks.push(x - CORNER.0);
            Ok(true)
        },
        limits,
    );
    assert_eq!((run.clicks, clicks), (3, vec![20, 70, 100]));
}

#[test]
fn a_refusal_on_sight_ends_it_and_says_why() {
    let run = sight(&Pages::new(9, false), 3, &|| false, &mut |_, _| Err(Refused("“App” is minimized.".into())));
    assert_eq!((run.clicks, &*run.trouble), (0, "“App” is minimized."));
}

#[test]
fn it_waits_for_the_person_and_tries_again_when_late() {
    let (page, mut tries) = (Pages::new(9, false), Vec::new());
    let clock = page.0.clock.clone();
    let run = sight(&page, 3, &|| clock.now() < 0.1, &mut |_, _| {
        tries.push(clock.now());
        Ok(tries.len() > 1)
    });
    assert_eq!((run.clicks, tries.len()), (1, 2));
    assert!(tries[0] >= 0.1);
}

#[test]
fn nobody_clicks_in_a_window_that_has_gone() {
    let page = Pages::new(9, false);
    let gone = Unseen { text: "“App” was closed.".into(), hint: String::new() };
    let mut eye = Eye::new(&page, (0, 0, 300, 100), Box::new(move || Err(gone.clone()))).unwrap();
    let (stop, mut clicks) = (AtomicBool::new(false), 0);
    let mut act = |_, _, _: Option<&Item>| {
        clicks += 1;
        Ok(true)
    };
    let mut find = |_: Picture, _: &mut Vec<Thing>, _: f64| Some(Thing::default());
    let run = on_sight(&mut eye, &mut find, &mut act, Limits { stop: &stop, times: 1, seconds: 1.0 });
    assert_eq!((clicks, &*run.trouble), (0, "“App” was closed."));
}

// --- names ----------------------------------------------------------------------------------------------------------------

fn item(text: &str, left: f64, top: f64) -> Item {
    Item { kind: "text".into(), text: text.into(), left, top, width: 40.0, height: 10.0, words: vec![] }
}

#[test]
fn equal_words_get_names_of_their_own() {
    let items: Vec<Item> =
        [(0.0, 10.0), (90.0, 10.0), (0.0, 40.0), (90.0, 40.0)].map(|(x, y)| item("Open", x, y)).to_vec();
    let (names, text) = lay_out(&items);
    assert_eq!(text, "Open (1) | Open (2)\nOpen (3) | Open (4)");
    assert_eq!(names[2], ("Open (3)".into(), items[2].clone()));
}

#[test]
fn names_are_plain_and_short() {
    let long = format!("2\u{202f}310,00\u{a0}EUR {} y", "x".repeat(88));
    assert_eq!(lay_out(&[item(&long, 0.0, 0.0)]).0[0].0, format!("2 310,00 EUR {}", "x".repeat(87)));
}
