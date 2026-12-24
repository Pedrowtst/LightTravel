// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Clicks that need a thought: a quick model decides what the rule of the AI in charge calls for, by the words in an
//! area or by its picture.

use std::sync::Arc;

use lighttravel_eyes::Item;
use lighttravel_judge::{Apart, Choice, Judge, Map};
use lighttravel_sight::{Image, aim};

use crate::questions::{Question, Questions};
use crate::words::{Beside, lay_out};
use crate::{Act, Eye, Limits, Refused, Run, Until};

pub(crate) const SURE: f64 = 0.6; // below this the model hesitates between two things
const PATIENCE_S: f64 = 0.9; // a reply this late is probably lost, so the question is asked once more
pub(crate) const PATIENCE_LOOK_S: f64 = 1.6; // the same for a picture, which takes the model longer
const UNSURE_S: f64 = 0.6; // how long an unclear screen gets to become a clear one
const SILENT_S: f64 = 5.0; // how long the words may stay the same after a click that should change them
const STAYS_S: f64 = 0.25; // how long something clicked may take to go away
const MOST: usize = 255; // words in the area, so that a decision stays quick
const MOST_PAIRS: usize = 80;
const SHOWS_S: f64 = 0.06; // how long one pair may take to go before the next one is clicked
const RESTLESS: u32 = 20; // times that something may have moved when it was to be clicked

/// The words in an area, and where they are.
#[derive(Clone)]
struct Reading {
    image: Arc<Image>,
    appeared: f64,
    items: Vec<(String, Item)>,
    text: String,
}

impl Reading {
    /// An error of the reader ends the run.
    fn new(eye: &Eye, run: &mut Run) -> Reading {
        let found = eye.scene.read(eye.image.view()).unwrap_or_else(|why| {
            run.trouble = why;
            Vec::new()
        });
        let (items, text) = lay_out(&found);
        Reading { image: eye.image.clone(), appeared: eye.appeared, items, text }
    }

    fn item(&self, name: &str) -> Option<&Item> {
        self.items.iter().find(|(known, _)| known == name).map(|(_, item)| item)
    }

    /// Whether these are still where they were. The same words elsewhere are new ones.
    fn still_has(&self, before: &Reading, group: &[String]) -> bool {
        group.iter().all(|name| {
            let (Some(old), Some(new)) = (before.item(name), self.item(name)) else { return false };
            let ((x, y), (to_x, to_y)) = (old.middle(), new.middle());
            f64::from(x - to_x).hypot(f64::from(y - to_y)) < old.height
        })
    }
}

/// Words that need nothing more, unless they stay for too long.
struct Rest {
    text: String,
    until: f64,
    why: String, // what to say then
}

/// Reads the area, lets the model decide, clicks, and again whenever the words change.
///
/// With pairs, the model matches everything on screen at once. With guess, it clicks its favourite when it hesitates.
/// The model is shared, because an answer that is lost for long must not hold up the end.
pub fn by_rule(
    eye: &mut Eye,
    judge: &Arc<dyn Judge>,
    rule: &str,
    pairs: bool,
    guess: bool,
    act: Act,
    limits: Limits,
) -> Run {
    let (mut run, until) = (Run::default(), Until::new(&limits, eye));
    let model = Questions::new(judge, until.stop, until.end, PATIENCE_S);
    let mut apart = Apart::new(); // pairs that did not go together after all
    let mut done = Rest { text: String::new(), until: f64::INFINITY, why: String::new() };
    let mut known: Option<(String, Choice)> = None; // an answer that could not be carried out yet
    let (mut moved, mut last): (u32, Option<Reading>) = (0, None);
    while !until.is_over(&run, eye) && !eye.has_gone() && run.trouble.is_empty() {
        if eye.is_theirs() {
            // The person is busy in there, so wait and look again.
            eye.wait(|eye| until.is_over(&run, eye) || !eye.is_theirs());
            eye.blink();
            last = None;
            continue;
        }
        let mut now = last.take().unwrap_or_else(|| Reading::new(eye, &mut run));
        if now.text == done.text || now.items.len() < 2 {
            let is_late = |eye: &Eye| now.text == done.text && eye.now() > done.until;
            if eye.wait(|eye| until.is_over(&run, eye) || is_late(eye)) {
                now = Reading::new(eye, &mut run);
            } else if is_late(eye) && !until.is_over(&run, eye) {
                run.trouble = std::mem::take(&mut done.why);
                break;
            }
            last = Some(now);
            continue;
        }
        if now.items.len() > if pairs { MOST_PAIRS } else { MOST } {
            run.trouble = "There are too many words in that area. Choose a smaller one.".into();
            break;
        }

        let choice = match known.take().filter(|(text, _)| *text == now.text) {
            Some((_, choice)) => choice,
            None => {
                moved = 0;
                let question = about_words(rule, &now, pairs.then(|| apart.clone()));
                let mut fresh = now.clone();
                let mut has_moved_on = |eye: &mut Eye, run: &mut Run| {
                    if eye.blink() {
                        fresh = Reading::new(eye, run);
                    }
                    eye.has_gone() || fresh.text != now.text
                };
                let mut trouble = Run::default(); // of the reader, while the model thinks
                let choice = model.ask(eye, &mut run, &question, |eye, run| {
                    has_moved_on(eye, &mut trouble) || until.is_over(run, eye)
                });
                if !run.trouble.is_empty() {
                    break;
                }
                let past = has_moved_on(eye, &mut trouble);
                run.trouble = trouble.trouble;
                let Some(choice) = choice.filter(|_| !past) else {
                    last = Some(fresh);
                    continue;
                };
                now = Reading { appeared: now.appeared, ..fresh }; // the same words, seen last
                choice
            }
        };
        if choice.sure < SURE && !(guess && !choice.clicks.is_empty()) {
            done = Rest { text: now.text.clone(), until: eye.now() + UNSURE_S, why: doubt(judge.name(), &choice) };
            last = Some(now);
            continue;
        }

        let (mut clicked, mut is_steady): (Vec<&[String]>, bool) = (Vec::new(), true);
        for group in &choice.clicks {
            let items: Option<Vec<&Item>> = group.iter().map(|name| now.item(name)).collect();
            eye.blink();
            is_steady = !eye.has_gone() && !eye.is_theirs();
            is_steady &= items.as_ref().is_some_and(|items| items.iter().all(|item| eye.is_same(&now.image, item)));
            if until.is_over(&run, eye) || !is_steady {
                break;
            }
            for item in items.into_iter().flatten() {
                let (x, y) = item.middle();
                let (x, y) = eye.spot(f64::from(x), f64::from(y));
                is_steady = act(x, y, Some(item)).unwrap_or_else(|Refused(no)| {
                    run.trouble = no;
                    false
                });
                if !is_steady {
                    break;
                }
                run.clicks += 1;
            }
            if !is_steady {
                break;
            }
            if clicked.is_empty() {
                run.delays.push(eye.since(now.appeared));
            }
            clicked.push(group);
            if pairs {
                // See each pair take effect before the next.
                let limit = eye.now() + SHOWS_S;
                eye.wait(|eye| until.is_over(&run, eye) || eye.now() > limit);
            }
        }
        if !run.trouble.is_empty() {
            break;
        }
        if !is_steady && clicked.is_empty() {
            // It moved or changed colour, so look again.
            moved += 1;
            if moved > RESTLESS {
                run.trouble = format!("“{}” does not hold still.", choice.clicks[0][0]);
                break;
            }
            known = Some((now.text, choice));
            let pause = eye.now() + 0.05;
            eye.wait(|eye| until.is_over(&run, eye) || eye.now() > pause);
            continue;
        }
        if pairs && !clicked.is_empty() {
            let (before, limit) = (now, eye.now() + STAYS_S);
            now = Reading::new(eye, &mut run);
            while clicked.iter().any(|group| now.still_has(&before, group))
                && eye.wait(|eye| until.is_over(&run, eye) || eye.now() > limit)
            {
                now = Reading::new(eye, &mut run);
            }
            let stay = clicked.iter().filter(|group| now.still_has(&before, group));
            apart.extend(stay.map(|group| group.iter().cloned().collect()));
            last = Some(now);
            continue;
        }
        done = Rest { text: now.text.clone(), until: f64::INFINITY, why: String::new() };
        if let Some(group) = clicked.last() {
            done.until = eye.now() + SILENT_S;
            done.why = format!("Nothing there has changed since the click on “{}”.", group[0]);
        }
        last = Some(now);
    }
    until.finish(run, eye)
}

/// What the rule calls for among these words. With apart, all that belongs together.
fn about_words(rule: &str, now: &Reading, apart: Option<Apart>) -> Question {
    let (rule, screen) = (rule.to_string(), now.text.clone());
    let options: Vec<String> = now.items.iter().map(|(name, _)| name.clone()).collect();
    Arc::new(move |judge| match &apart {
        Some(apart) => judge.pairs(&rule, &screen, &options, apart),
        None => judge.pick(&rule, &screen, &options),
    })
}

fn doubt(name: &str, choice: &Choice) -> String {
    let Some(best) = choice.clicks.first() else {
        return format!("{name} could not tell what the rule means for this screen. Decide with act.");
    };
    let best = best.iter().map(|word| format!("“{word}”")).collect::<Vec<_>>().join(" with ");
    let other = if choice.rival.is_empty() { String::new() } else { format!(", or perhaps “{}”", choice.rival) };
    format!("{name} was not sure here. Its best guess is {best}{other}. Decide with act.")
}

/// Shows the model the area, clicks where it says, and again whenever the picture changes.
///
/// The text of the item that act gets is what stands beside that place, so that act can refuse what needs the person.
pub fn by_look(eye: &mut Eye, judge: &Arc<dyn Judge>, rule: &str, guess: bool, act: Act, limits: Limits) -> Run {
    let (mut run, until) = (Run::default(), Until::new(&limits, eye));
    let model = Questions::new(judge, until.stop, until.end, PATIENCE_LOOK_S);
    let mut clicked: Option<(Arc<Image>, Item)> = None; // the last place, as it looked before
    let (mut moved, mut words) = (0, Beside::default());
    // Until the picture changes. When that takes too long, the run ends with the reason.
    let rest = |eye: &mut Eye, run: &mut Run, limit: f64, reason: &str| {
        let end = eye.now() + limit;
        if !eye.wait(|eye| until.is_over(run, eye) || eye.now() > end) && !until.is_over(run, eye) {
            run.trouble = reason.into();
        }
    };
    while !until.is_over(&run, eye) && !eye.has_gone() && run.trouble.is_empty() {
        if eye.is_theirs() {
            eye.wait(|eye| until.is_over(&run, eye) || !eye.is_theirs());
            eye.blink();
            continue;
        }
        // Once it has changed, it may be clicked again.
        clicked = clicked.filter(|(before, place)| eye.is_same(before, place));
        let (image, appeared) = (eye.image.clone(), eye.appeared);
        let question = about_picture(rule, &image);
        let Some(choice) = model.ask(eye, &mut run, &question, |eye, run| eye.has_gone() || until.is_over(run, eye))
        else {
            continue;
        };
        if choice.sure < SURE && !(guess && !choice.clicks.is_empty()) {
            let reason = format!("{} was not sure here. Look at it and decide with act.", judge.name());
            rest(eye, &mut run, UNSURE_S, &reason);
            continue;
        }
        let Some(first) = choice.clicks.first() else {
            rest(eye, &mut run, f64::INFINITY, "");
            continue;
        };
        let (left, top, width, height) = choice.area.unwrap_or_else(|| Map::new(image.view()).field(&first[0]));
        let place = Item { kind: "place".into(), left, top, width, height, ..Item::default() };
        eye.blink();
        if until.is_over(&run, eye) || eye.has_gone() || eye.is_theirs() {
            continue;
        }
        if !eye.is_same(&image, &place) {
            // What was there has gone or moved, so look again.
            moved += 1;
            if moved > RESTLESS {
                run.trouble = "It does not hold still long enough to be clicked.".into();
            }
            continue;
        }
        if clicked.as_ref().is_some_and(|(_, last)| *last == place) {
            rest(eye, &mut run, SILENT_S, "Nothing there has changed since the last click.");
            continue;
        }
        // Who can point says exactly where it is. A field is only as exact as the ruler.
        let better = if choice.area.is_none() { aim(image.view(), (left, top, width, height)) } else { None };
        let (x, y) = better.unwrap_or_else(|| {
            let (x, y) = place.middle();
            (f64::from(x), f64::from(y))
        });
        let (to_x, to_y) = eye.spot(x, y);
        let done = words.read(eye.scene, eye.image.view(), x, y).and_then(|text| {
            let there = Item { text, ..place.clone() };
            act(to_x, to_y, Some(&there)).map_err(|Refused(no)| no)
        });
        match done {
            Ok(true) => {}
            Ok(false) => continue,
            Err(why) => {
                run.trouble = why;
                break;
            }
        }
        run.clicks += 1;
        run.delays.push(eye.since(appeared));
        moved = 0;
        let end = eye.now() + STAYS_S;
        // Until the click shows.
        while eye.is_same(&image, &place) && eye.wait(|eye| until.is_over(&run, eye) || eye.now() > end) {}
        clicked = Some((image, place));
    }
    until.finish(run, eye)
}

/// Where in the picture the thing is that the rule calls for. The ruler is drawn where nobody waits for it.
fn about_picture(rule: &str, image: &Arc<Image>) -> Question {
    let (rule, image) = (rule.to_string(), image.clone());
    Arc::new(move |judge| judge.find(&rule, &Map::new(image.view())))
}
