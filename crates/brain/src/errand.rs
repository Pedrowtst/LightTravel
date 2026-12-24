// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Carries one request through: think, do, look at what came of it, and on until it is reached.
//!
//! The first step begins while the model still writes the others. When the person says something meanwhile, that comes
//! before everything it had in mind.

use std::sync::mpsc::{Sender, channel};
use std::thread::{self, ScopedJoinHandle};

use serde_json::{Value, json};

use crate::{ANSWER, Call, DEEPER, Memory, Mind, Outcome, Part, SEEN, Said, Thought, Trouble, Used};

const ROUNDS: usize = 60; // of thinking for one request. Whoever needs more goes round in circles
const TRIES: usize = 6; // that somebody quick has, before somebody cleverer takes over,
const FAILS: usize = 2; // and how many of them may go wrong
const TALK: usize = 170; // letters. What is longer is an answer, and not only talk before a call
const TITLE: usize = 40; // letters, too
const KEPT: usize = 4000; // letters of what came of a call, in a record
const FEW: usize = 2; // steps, after which nobody has to look whether they worked. With more, one can go wrong without a word
/// For a model that takes its request for done. Measured on 24 December 2026 with 40 looks at real programs: it always went on
/// when something was missing, and never said a word when nothing was. Without this, it summed up in most cases what it had done.
const LOOK_AGAIN: &str = "(LightTravel: Did it work? Look closely at the picture. If not, go on, but never send anything \
                          twice. If yes, call seen, because they see it themselves.)";
/// For a model that has nothing to say to somebody who has just spoken to it.
const ANSWERS: &str = "You have done nothing yet, and they wait for you. Call answer, with a short friendly reply.";
const BREAKS: usize = 3; // times that a line may break while something is done

/// What it sees, and what it works with.
pub trait Hands: Sync {
    /// What is on the screen right now.
    fn look(&self) -> Vec<Part>;
    /// Does the steps of an act in their order, while they still come. Then it shows what that looks like, unless the last
    /// one only says {"finished": true}.
    fn act(&self, steps: &mut dyn Iterator<Item = Value>) -> Done;
    fn call(&self, tool: &str, args: &Value) -> Done;
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Done {
    pub parts: Vec<Part>,
    pub failed: bool,
    /// The person has paused or stopped it, or said no.
    pub halted: bool,
}

/// What the person gets to see of it.
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    /// What it is about now, in a few words.
    Title(String),
    /// What it thinks about right now.
    Ponders(String),
    /// More of an answer, or of a question.
    Words(String),
    /// It thinks again, or it does something again.
    Thinks,
    Acts,
    /// What it has thought and what came of it, word for word. For nobody but a record that the person has asked for.
    Detail(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum End {
    Done,
    /// It has said something, and now it is the person's turn.
    Answered,
    /// That was not meant for it.
    Nothing,
    /// That takes somebody who thinks for longer.
    TooHard,
    Stopped,
    /// It goes round in circles.
    Lost,
    Trouble(Trouble),
}

pub struct Errand<'a> {
    pub mind: &'a mut dyn Mind,
    pub memory: &'a mut Memory,
    /// Somebody cleverer can take over.
    pub has_better: bool,
    pub hands: &'a dyn Hands,
    pub tell: &'a (dyn Fn(News) + Sync),
    /// Whether the person has ended it.
    pub stopped: &'a (dyn Fn() -> bool + Sync),
    /// Whether they have said more, and what that is. Each comes only once.
    pub has_more: &'a (dyn Fn() -> bool + Sync),
    pub more: &'a (dyn Fn() -> Vec<String> + Sync),
    pub used: Used,
}

/// Holds the first words back until it is clear that they are an answer. Models like to announce what they do, and the
/// person sees that anyway.
#[derive(Default)]
struct Saying {
    held: String,
    answers: bool,
}

impl Saying {
    fn add(&mut self, more: &str, tell: &dyn Fn(News)) {
        self.held += more;
        if self.answers || self.held.trim_start().chars().count() > TALK {
            // A dash at the very end only says that this was all.
            let sure = self.held.trim_end_matches(is_rest).len();
            let rest = self.held.split_off(sure);
            let sure = std::mem::replace(&mut self.held, rest);
            let sure = if self.answers { &sure } else { sure.trim_start() };
            self.answers = true;
            if !sure.is_empty() {
                tell(News::Words(sure.to_owned()));
            }
        }
    }

    /// Now something is done instead.
    fn begins(&mut self) {
        *self = Saying::default();
    }

    /// Whether there was anything to say.
    fn ends(&mut self, tell: &dyn Fn(News)) -> bool {
        let held = std::mem::take(&mut self.held);
        let held = held.trim_start().trim_end_matches(is_rest);
        if held.is_empty() {
            return self.answers;
        }
        tell(News::Words(held.to_owned()));
        true
    }
}

/// A dash is how it says that there is nothing to say.
fn is_rest(sign: char) -> bool {
    sign.is_whitespace() || "-–—".contains(sign)
}

impl Errand<'_> {
    /// words: what the person wants. seen: what is on their screen, which goes before it.
    pub fn run(&mut self, words: &str, seen: Vec<Part>) -> End {
        self.mind.begins();
        let name = self.mind.name().to_owned();
        let before = self.memory.hears(&name, self.mind.remembers(), words);
        let hears = before.map(Part::Words).into_iter().chain(seen).chain([Part::Words(words.to_owned())]);
        self.mind.hear(hears.collect());
        let (mut breaks, mut acted, mut fails, mut looked, mut was_silent) = (0, false, 0, false, false);
        for round in 0..ROUNDS {
            if self.has_better && (round >= TRIES || fails >= FAILS) {
                return End::TooHard;
            }
            if (self.stopped)() {
                return End::Stopped;
            }
            (self.tell)(News::Thinks);
            let mut saying = Saying::default();
            let (thought, begun) = self.think(&mut saying);
            let thought = match thought {
                Ok(thought) => thought,
                Err(_) if (self.stopped)() => return End::Stopped,
                Err(Trouble::Stopped) => {
                    // They have said more, so it begins anew with that.
                    let mut hears = begun.map_or(vec![], |done| done.parts);
                    hears.extend(self.hears_more(&name));
                    self.mind.hear(hears);
                    continue;
                }
                Err(Trouble::Line(_)) if begun.is_some() && breaks < BREAKS => {
                    breaks += 1;
                    let mut hears = begun.map_or(vec![], |done| done.parts);
                    hears.push(Part::Words("(The line broke. This is what was done before that. Go on.)".into()));
                    self.mind.hear(hears);
                    continue;
                }
                Err(trouble) => return End::Trouble(trouble),
            };
            self.used += thought.used;
            self.memory.thinks(&name, &thought);
            if !thought.words.trim().is_empty() {
                (self.tell)(News::Detail(format!("{name} says: {}", thought.words.trim())));
            }
            for call in &thought.calls {
                let args = call.args.as_ref().map_or("(broken)".into(), Value::to_string);
                (self.tell)(News::Detail(format!("{name}: {} {args}", call.tool)));
            }
            if thought.calls.is_empty() {
                let has_said = saying.ends(&self.tell);
                let more = self.hears_more(&name);
                if more.is_empty() {
                    return match (has_said, acted) {
                        (true, _) => End::Answered,
                        (false, _) if thought.is_cut => End::Lost,
                        (false, true) => End::Done,
                        (false, false) => End::Nothing,
                    };
                }
                let hears = self.hands.look().into_iter().chain(more);
                self.mind.hear(hears.collect());
                continue;
            }
            if let [reply] = &thought.calls[..]
                && reply.tool == DEEPER
            {
                if self.has_better {
                    return End::TooHard;
                }
                let parts = vec![Part::Words("Nobody else is there. Do it yourself, as well as you can.".into())];
                let alone = Outcome { id: reply.id.clone(), tool: reply.tool.clone(), parts, failed: false };
                self.mind.learn(vec![alone], vec![]);
                continue;
            }
            if let [reply] = &thought.calls[..]
                && let Some(words) = said_in(reply)
            {
                // It has something to say, or nothing. Then it is their turn, unless they have said more meanwhile.
                let more = self.hears_more(&name);
                let is_silent = words.is_empty() && !acted && !std::mem::replace(&mut was_silent, true);
                if more.is_empty() && !is_silent {
                    return match (words.is_empty(), acted) {
                        (true, true) => End::Done,
                        (true, false) => End::Nothing,
                        (false, _) => {
                            (self.tell)(News::Words(words));
                            End::Answered
                        }
                    };
                }
                let what = if more.is_empty() { ANSWERS } else { "They have gone on before they could see that." };
                let parts = vec![Part::Words(what.into())];
                let outcome = Outcome { id: reply.id.clone(), tool: reply.tool.clone(), parts, failed: false };
                let hears = if more.is_empty() { vec![] } else { self.hands.look() };
                self.mind.learn(vec![outcome], hears.into_iter().chain(more).collect());
                continue;
            }
            acted = true;
            let finished = thought.calls.iter().any(finishes);
            // Whoever thinks for longer decides by themselves when to look.
            let looks_again = finished && self.has_better && !looked && !is_simple(&thought.calls);
            looked |= looks_again;
            let (mut outcomes, halted) = self.carry_out(thought.calls, begun);
            if let Some(last) = outcomes.last_mut().filter(|_| looks_again) {
                last.parts.push(Part::Words(LOOK_AGAIN.into()));
            }
            let failed = outcomes.iter().any(|outcome| outcome.failed);
            for part in outcomes.iter().flat_map(|outcome| &outcome.parts) {
                if let Part::Words(words) = part {
                    (self.tell)(News::Detail(format!("  {}", words.chars().take(KEPT).collect::<String>())));
                }
            }
            fails += usize::from(failed);
            let more = self.hears_more(&name);
            let is_over = halted || (self.stopped)();
            let is_done = finished && !failed && more.is_empty() && !looks_again;
            self.mind.learn(outcomes, more);
            if is_over {
                return End::Stopped;
            }
            if is_done {
                return End::Done;
            }
        }
        End::Lost
    }

    /// What they have said since.
    fn hears_more(&mut self, name: &str) -> Vec<Part> {
        let more = (self.more)();
        more.iter().for_each(|words| self.memory.hears_more(name, words));
        more.into_iter().map(Part::Words).collect()
    }

    /// Thinks once. The steps of its first act are done meanwhile, and what came of them is the second half.
    fn think(&mut self, saying: &mut Saying) -> (Result<Thought, Trouble>, Option<Done>) {
        let (hands, tell, stopped, has_more) = (self.hands, self.tell, self.stopped, self.has_more);
        let has_better = self.has_better;
        thread::scope(|scope| {
            let (mut steps, mut acting): (Option<Sender<Value>>, _) = (None, None);
            let (mut first_acts, mut has_failed) = (true, false);
            let thought = self.mind.think(&mut |said| {
                if stopped() {
                    return false;
                }
                // Nobody does the steps that are left, because one has failed or the person has said more. It has to hear of
                // that now, and not once it has written all the others.
                has_failed = acting.as_ref().is_some_and(|acting: &ScopedJoinHandle<Done>| acting.is_finished());
                if has_failed {
                    return false;
                }
                match said {
                    Said::Words(more) => saying.add(&more, tell),
                    Said::Begins => saying.begins(),
                    Said::About(about) => _ = short(&about).map(|title| tell(News::Title(title))),
                    Said::Ponders(about) => _ = short(&about).map(|title| tell(News::Ponders(title))),
                    Said::Step(0, number, step) if first_acts => {
                        if number == 0 {
                            let (give, get) = channel::<Value>();
                            steps = Some(give);
                            tell(News::Acts);
                            // What they say now counts more than the steps that are left.
                            let mut coming = get.into_iter().take_while(move |_| !has_more() && !stopped());
                            acting = Some(scope.spawn(move || hands.act(&mut coming)));
                        }
                        // It fails when a step has failed, and then the others do not count either.
                        first_acts = steps.as_ref().is_some_and(|steps| steps.send(step).is_ok());
                    }
                    Said::Step(..) | Said::Nothing => {}
                }
                !stopped() && (acting.is_some() || !has_more())
            });
            if let (Some(steps), Ok(Thought { calls, .. })) = (&steps, &thought)
                && let [only] = &calls[..]
                && finishes(only)
                && (!has_better || is_simple(calls))
            {
                // Then nobody needs to look at what came of them, and it is over sooner.
                let _ = steps.send(json!({"finished": true}));
            }
            drop(steps);
            let done = acting.map(|acting| acting.join().unwrap_or_else(|_| broke()));
            let is_cut = has_failed && !stopped() && thought == Err(Trouble::Stopped);
            let thought = if is_cut { self.mind.cut_short().ok_or(Trouble::Stopped) } else { thought };
            (thought, done)
        })
    }

    /// Everything that it wants done, one after the other. The first act has been done already while it was written.
    fn carry_out(&self, calls: Vec<Call>, mut begun: Option<Done>) -> (Vec<Outcome>, bool) {
        let (mut outcomes, mut skip, mut halted) = (vec![], false, false);
        for call in calls {
            let done = match (&call.args, begun.take()) {
                (args, Some(mut done)) => {
                    if args.is_none() {
                        done.failed = true;
                        done.parts.push(Part::Words("The end of this call did not arrive. Send what is left.".into()));
                    }
                    done
                }
                _ if skip => told("Not done, because something before it went wrong or the person said more.", true),
                (Some(_), None) if let Some(words) = said_in(&call) => {
                    if !words.is_empty() {
                        (self.tell)(News::Words(words));
                    }
                    told("They see it.", false)
                }
                (None, None) => told("INVALID_JSON: that call could not be read. Send it again.", true),
                (Some(args), None) => {
                    (self.tell)(News::Acts);
                    self.hands.call(&call.tool, args)
                }
            };
            halted |= done.halted;
            skip |= done.failed || done.halted || (self.stopped)() || (self.has_more)();
            outcomes.push(Outcome { id: call.id, tool: call.tool, parts: done.parts, failed: done.failed });
        }
        (outcomes, halted)
    }
}

/// As much of a title as fits into the bar, in whole words.
fn short(about: &str) -> Option<String> {
    let title = about.trim_matches(|sign: char| sign.is_whitespace() || ".:…".contains(sign));
    let cut: String = title.chars().take(TITLE).collect();
    if cut.len() == title.len() {
        return (!title.is_empty()).then_some(cut);
    }
    let is_whole = title[cut.len()..].starts_with(char::is_whitespace);
    let words = if is_whole { &cut } else { cut.rsplit_once(char::is_whitespace).map_or(&*cut, |(words, _)| words) };
    Some(format!("{}…", words.trim_end()))
}

fn finishes(call: &Call) -> bool {
    let Some(args) = &call.args else { return false };
    let steps = args["steps"].as_array().into_iter().flatten();
    args["finished"] == json!(true) || steps.last().is_some_and(|step| step["finished"] == json!(true))
}

/// Whether nothing can go wrong with these steps that would not be told as a failure.
fn is_simple(calls: &[Call]) -> bool {
    let steps = calls.iter().filter_map(|call| call.args.as_ref()?["steps"].as_array()).flatten();
    steps.filter(|step| !["wait", "wait_for"].contains(&step["do"].as_str().unwrap_or("wait"))).count() <= FEW
}

/// What the model says to them with this, which can be nothing. Nothing at all when it wants something done.
fn said_in(call: &Call) -> Option<String> {
    if call.tool == SEEN {
        return Some(String::new());
    }
    let text = call.args.as_ref().and_then(|args| args["text"].as_str()).unwrap_or_default();
    (call.tool == ANSWER).then(|| text.trim().to_owned())
}

fn told(words: &str, failed: bool) -> Done {
    Done { parts: vec![Part::Words(words.into())], failed, halted: false }
}

fn broke() -> Done {
    told("LightTravel hit a problem. Look at the screen again before going on.", true)
}
