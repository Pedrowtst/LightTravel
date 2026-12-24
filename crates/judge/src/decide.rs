// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Models that weigh the options of a question in one go, instead of writing an answer.
//!
//! A choice always names something, even when nothing fits, and can be very sure of it. So whether anything fits is a
//! question of its own, answered in the same moment.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use lighttravel_eyes::{base64, jpeg};
use lighttravel_web::{Client, Reply};
use serde::Serialize;

use crate::map::{Map, PLAIN_PIXELS};
use crate::question::*;
use crate::{Apart, Choice, Judge, TIMEOUT, Trouble};

const GOOGLE: &str = "https://generativelanguage.googleapis.com/v1beta";

pub struct Decider {
    name: String,
    model: String,
    web: Client,
    kind: Kind,
}

enum Kind {
    Gemini {
        used: Mutex<Option<Instant>>,
    },
    /// An open decision model behind /v1/systemone: llama.cpp, vLLM and the servers of its makers.
    ///
    /// The smallest fit on a person's own graphics card. Then nothing that is on the screen leaves the computer, and
    /// nobody counts the questions.
    Local {
        points: AtomicBool, // whether it can say by itself where something is
    },
}

/// What a question is about.
#[derive(Clone, Copy)]
enum Seen<'a> {
    Words(&'a str),
    View(&'a Map),
}

#[derive(Serialize)]
struct ToGemini<'a> {
    model: &'a str,
    input: Input<'a>,
    questions: &'a Questions,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Input<'a> {
    Words(String),
    Picture([Shared<'a>; 2]),
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Shared<'a> {
    Text { text: String },
    Image { mime_type: &'a str, resolution: &'a str, data: String },
}

#[derive(Serialize)]
struct ToLocal<'a> {
    state: String,
    questions: &'a Questions,
    #[serde(skip_serializing_if = "str::is_empty")]
    model: &'a str,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    images: Vec<String>,
}

impl Decider {
    pub fn gemini(key: &str, model: &str) -> Decider {
        Decider::gemini_at(GOOGLE, key, model)
    }

    pub(crate) fn gemini_at(base: &str, key: &str, model: &str) -> Decider {
        let web = Client::new(base, &[("x-goog-api-key", key)], TIMEOUT);
        Decider { name: "Gemini".into(), model: model.into(), web, kind: Kind::Gemini { used: Mutex::new(None) } }
    }

    pub fn local(url: &str, model: &str, key: &str) -> Decider {
        let bearer = format!("Bearer {key}");
        let headers: &[(&str, &str)] = if key.is_empty() { &[] } else { &[("Authorization", &bearer)] };
        let name = if model.is_empty() { "The quick model on this computer" } else { model };
        let web = Client::chosen(url, headers, Duration::from_secs(60));
        Decider { name: name.into(), model: model.into(), web, kind: Kind::Local { points: AtomicBool::new(true) } }
    }

    fn ask(&self, rule: &str, seen: Seen, questions: &Questions) -> Result<InOrder<Answer>, Trouble> {
        Ok(checked::<Answers>(&self.reply(rule, seen, questions)?)?.answers)
    }

    fn reply(&self, rule: &str, seen: Seen, questions: &Questions) -> Result<Reply, Trouble> {
        let words = |words| format!("Rule: {rule}\nWords on the screen now, row by row:\n{words}");
        match &self.kind {
            Kind::Gemini { used } => {
                let input = match seen {
                    Seen::Words(screen) => Input::Words(words(screen)),
                    Seen::View(view) => Input::Picture([
                        Shared::Text { text: format!("Rule: {rule}\n") },
                        // WebP would be smaller, but Windows does not make it.
                        Shared::Image { mime_type: "image/jpeg", resolution: "low", data: view.packed() },
                    ]),
                };
                let reply = post(&self.web, "/decisions", &ToGemini { model: &self.model, input, questions })?;
                *used.lock().unwrap() = Some(Instant::now());
                Ok(reply)
            }
            Kind::Local { .. } => {
                let (state, images) = match seen {
                    Seen::Words(screen) => (words(screen), Vec::new()),
                    Seen::View(view) => {
                        let points = questions.0.iter().any(|(_, question)| matches!(question, Question::Box { .. }));
                        let picture = if points { view.small(PLAIN_PIXELS) } else { view.sheet() };
                        let file = base64(&jpeg(picture.view(), 90));
                        (format!("Rule: {rule}"), vec![format!("data:image/jpeg;base64,{file}")])
                    }
                };
                post(&self.web, "", &ToLocal { state, questions, model: &self.model, images })
            }
        }
    }

    /// The place itself, from a model that can point. Nothing when it cannot.
    fn point(&self, rule: &str, view: &Map, points: &AtomicBool) -> Result<Option<Choice>, Trouble> {
        let instructions = format!("Where is the thing to click? Rule: {rule}");
        let where_ = Questions::from_iter([("where", Question::Box { instructions })]);
        let reply = self.reply(rule, Seen::View(view), &where_)?;
        if reply.status == 400 {
            points.store(false, Ordering::Relaxed); // so it gets a ruler from now on
            return Ok(None);
        }
        let answers = checked::<Answers>(&reply)?.answers;
        let answer = needed(answers.get("where"))?;
        let found = needed(answer.found)?;
        let Some(sides) = answer.area else { return Ok(Some(Choice::nothing(1.0 - found))) };
        let (left, right) = (sides.left * view.width(), sides.right * view.width());
        let (top, bottom) = (sides.top * view.height(), sides.bottom * view.height());
        let area = Some((left, top, right - left, bottom - top));
        Ok(Some(Choice { area, ..Choice::of([[""]], found) }))
    }
}

/// How sure it is that nothing fits, if nothing does.
fn nothing_fits(answers: &InOrder<Answer>) -> Result<Option<Choice>, Trouble> {
    let fits = needed(answers.get("fits").and_then(|answer| answer.noul))?;
    Ok((fits < 0.5).then(|| Choice::nothing(1.0 - fits)))
}

fn likely_in<'a>(answers: &'a InOrder<Answer>, name: &str) -> Result<&'a Likely, Trouble> {
    needed(answers.get(name).and_then(|answer| answer.probabilities.as_ref()))
}

/// The likeliest option, and what else it could have been.
fn likeliest(likely: &Likely) -> Result<Choice, Trouble> {
    let mut all: Vec<&(String, f64)> = likely.0.iter().collect();
    all.sort_by(|a, b| b.1.total_cmp(&a.1)); // equal ones stay in their order
    let first = all.first().ok_or_else(|| Trouble::NoAnswer("ValueError".into()))?;
    let rival = all.get(1).map(|other| other.0.clone()).unwrap_or_default();
    Ok(Choice { rival, ..Choice::of([[first.0.as_str()]], first.1) })
}

impl Judge for Decider {
    fn name(&self) -> &str {
        &self.name
    }

    fn warm(&self) {
        _ = self.ready();
    }

    fn ready(&self) -> Result<(), Trouble> {
        match &self.kind {
            Kind::Gemini { used } => {
                // The line to Google is open for a while.
                let open = used.lock().unwrap().is_some_and(|used| used.elapsed() < Duration::from_secs(60));
                if open { Ok(()) } else { self.web.get(&format!("/models/{}", self.model)).map(drop).map_err(lost) }
            }
            Kind::Local { .. } => {
                let ready = Questions::from_iter([("ready", Question::yes_or_no("Is this ready?"))]);
                self.ask("Say yes.", Seen::Words("ready"), &ready).map(drop)
            }
        }
    }

    fn pick(&self, rule: &str, screen: &str, options: &[String]) -> Result<Choice, Trouble> {
        let fits = Question::yes_or_no("Is there something on the screen now that the rule says to click?");
        let pick = Question::choice("Which words does the rule say to click now?".into(), options);
        let answers = self.ask(rule, Seen::Words(screen), &Questions::from_iter([("fits", fits), ("pick", pick)]))?;
        match nothing_fits(&answers)? {
            Some(nothing) => Ok(nothing),
            None => likeliest(likely_in(&answers, "pick")?),
        }
    }

    fn pairs(&self, rule: &str, screen: &str, options: &[String], apart: &Apart) -> Result<Choice, Trouble> {
        let fits = Question::yes_or_no("Do some of the words on the screen now belong together, as the rule says?");
        let (mut questions, mut likely) = (Questions::from_iter([("fits", fits)]), InOrder::<Likely>::default());
        for (i, option) in options.iter().enumerate() {
            let rest = || options.iter().filter(|other| *other != option && !were_apart(apart, option, other));
            match rest().count() {
                0 => {}
                // Nothing to choose from, and Google accepts no question about it.
                1 => likely.set(option, InOrder(rest().map(|only| (only.clone(), 1.0)).collect())),
                _ => {
                    let question = format!("Which words belong with \"{option}\"?");
                    questions.set(&format!("q{i}"), Question::choice(question, rest()));
                }
            }
        }
        let answers = self.ask(rule, Seen::Words(screen), &questions)?;
        if let Some(nothing) = nothing_fits(&answers)? {
            return Ok(nothing);
        }
        for (i, option) in options.iter().enumerate() {
            let name = format!("q{i}");
            if answers.get(&name).is_some() {
                likely.set(option, likely_in(&answers, &name)?.clone());
            }
        }
        together(&likely)
    }

    fn find(&self, rule: &str, view: &Map) -> Result<Choice, Trouble> {
        if let Kind::Local { points } = &self.kind
            && points.load(Ordering::Relaxed)
            && let Some(choice) = self.point(rule, view, points)?
        {
            return Ok(choice);
        }
        let fits = Question::yes_or_no("Does the picture show something now that the rule says to click?");
        let mut questions = Questions::from_iter([("fits", fits)]);
        let lines = [("column", "letter", &view.columns), ("row", "number", &view.rows)];
        for (line, mark, names) in lines.iter().filter(|(.., names)| names.len() > 1) {
            let question = format!("Which {mark} marks the {line} of the thing that the rule says to click?");
            questions.set(line, Question::choice(question, *names));
        }
        let answers = self.ask(rule, Seen::View(view), &questions)?;
        if let Some(nothing) = nothing_fits(&answers)? {
            return Ok(nothing);
        }
        let (mut field, mut sure) = (String::new(), 1.0f64);
        for (line, _, names) in lines {
            let only = InOrder(vec![(names[0].clone(), 1.0)]);
            let likely = if answers.get(line).is_some() { likely_in(&answers, line)? } else { &only };
            let place = best(&likely.0).and_then(|(name, _)| names.iter().position(|other| other == name));
            let place = place.ok_or_else(|| Trouble::NoAnswer("ValueError".into()))?;
            // Something large lies in several fields, so its neighbours speak for it too.
            let near = &names[place.saturating_sub(1)..names.len().min(place + 2)];
            sure = sure.min(near.iter().map(|name| likely.get(name).unwrap_or(&0.0)).sum());
            field += &names[place];
        }
        Ok(Choice::of([[field.as_str()]], sure))
    }

    fn answer(&self, question: &str, options: &[String], view: &Map) -> Result<Choice, Trouble> {
        let asked = Questions::from_iter([("pick", Question::choice(question.into(), options))]);
        let answers = self.ask("Answer from what the picture shows.", Seen::View(view), &asked)?;
        likeliest(likely_in(&answers, "pick")?)
    }
}

/// Everything that belongs together, from how likely each option finds each other one.
fn together(likely: &InOrder<Likely>) -> Result<Choice, Trouble> {
    let mut wants = InOrder::<&str>::default();
    for (option, others) in &likely.0 {
        let wanted = best(&others.0).ok_or_else(|| Trouble::NoAnswer("ValueError".into()))?;
        wants.set(option, &wanted.0);
    }
    let each_other = |(option, wanted): &&(String, &str)| wants.get(wanted).is_some_and(|back| back == option);
    let both: Vec<[&str; 2]> = wants.0.iter().filter(each_other).map(|(a, b)| [a.as_str(), *b]).collect();
    if !both.is_empty() {
        // Each names the other, which is a check in itself.
        let once = both.iter().enumerate().filter(|(i, [a, b])| !both[..*i].contains(&[*b, *a]));
        return Ok(Choice::of(once.map(|(_, pair)| *pair), 1.0));
    }
    let mut mutual = Vec::new();
    for (option, others) in &likely.0 {
        for (wanted, share) in &others.0 {
            let back = needed(likely.get(wanted))?.get(option).unwrap_or(&0.0);
            mutual.push(([option.as_str(), wanted.as_str()], share * back));
        }
    }
    Ok(best(&mutual).map_or(Choice::nothing(0.0), |(pair, sure)| Choice::of([*pair], *sure)))
}

impl<'a> FromIterator<(&'a str, Question)> for Questions {
    fn from_iter<I: IntoIterator<Item = (&'a str, Question)>>(all: I) -> Self {
        InOrder(all.into_iter().map(|(name, question)| (name.to_owned(), question)).collect())
    }
}
