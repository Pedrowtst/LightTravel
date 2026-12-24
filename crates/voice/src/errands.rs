// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Works off what the person wants, one request after the other, on a thread of its own: a model thinks, and the desk does
//! it. What needs no thought is done without a model.
//!
//! A request can begin before the person has finished. Then a model thinks about it already, and all that it wants done waits
//! at a gate, until they have finished or go on.

use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use lighttravel_brain::{self as brain, Done, End, Errand, Hands, Mind, News, Part, Trouble, Used};
use lighttravel_host::Halt;
use lighttravel_settings::log::{note, today};
use serde_json::{Value, json};

use crate::around::Desk;
use crate::lock;
use crate::texts;

const FRESH: Duration = Duration::from_millis(2500); // so long a look at the screen is still right
const RESTS: Duration = Duration::from_secs(600); // for a model that has no more to give, until it is asked again

pub type Minds = Vec<Box<dyn Mind>>;

/// What comes of a request.
#[derive(Debug, PartialEq)]
pub enum What {
    News(News),
    Ends(End, Used),
}

/// Something that the person wants. Whoever holds it can add to it and end it, while somebody else works on it.
pub struct Request {
    pub number: u64,
    words: String,
    /// What it takes, if that is clear without a thought.
    steps: Vec<Value>,
    /// What they have really said, which is their yes, and whether the desk has heard it.
    wish: Mutex<(String, bool)>,
    more: Mutex<Vec<String>>,
    stopped: AtomicBool,
    gate: Mutex<Gate>,
    opens: Condvar,
}

/// In front of everything that the person could see.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Gate {
    Closed,
    Open,
    /// Something has gone through.
    Passed,
}

impl Request {
    /// is_sure: they have finished, so that it may happen at once.
    pub fn new(number: u64, words: &str, wish: &str, steps: Vec<Value>, is_sure: bool) -> Arc<Request> {
        let (words, wish) = (words.to_owned(), Mutex::new((wish.to_owned(), false)));
        let gate = Mutex::new(if is_sure { Gate::Open } else { Gate::Closed });
        let (more, stopped, opens) = Default::default();
        Arc::new(Request { number, words, steps, wish, more, stopped, gate, opens })
    }

    /// They have finished, or go on after all. What has begun already goes on in both cases.
    pub fn is_sure(&self, sure: bool) {
        let mut gate = lock(&self.gate);
        if *gate != Gate::Passed {
            *gate = if sure { Gate::Open } else { Gate::Closed };
        }
        self.opens.notify_all();
    }

    /// Whether they may have seen something of it.
    pub fn has_begun(&self) -> bool {
        *lock(&self.gate) == Gate::Passed
    }

    /// Waits until it may happen. False when nobody wants it any more.
    fn may_begin(&self) -> bool {
        let mut gate = lock(&self.gate);
        while *gate == Gate::Closed && !self.is_stopped() {
            let waited = self.opens.wait_timeout(gate, Duration::from_millis(100));
            gate = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
        if self.is_stopped() {
            return false;
        }
        *gate = Gate::Passed;
        true
    }

    /// They want something else, or something more.
    pub fn add(&self, words: &str) {
        lock(&self.more).push(words.to_owned());
    }

    /// Something that they have really said themselves.
    pub fn means(&self, desk: &dyn Desk, words: &str) {
        let mut wish = lock(&self.wish);
        if wish.1 {
            desk.wants_more(words);
        } else {
            wish.0 = format!("{}\n{words}", wish.0);
        }
    }

    pub fn stop(&self) {
        self.stopped.store(true, SeqCst);
        self.opens.notify_all();
    }

    /// What was added and nobody has heard.
    pub fn rest(&self) -> Vec<String> {
        std::mem::take(&mut lock(&self.more))
    }

    fn is_stopped(&self) -> bool {
        self.stopped.load(SeqCst)
    }
}

enum Order {
    Look,
    Do(Arc<Request>),
    Minds(Minds),
}

/// The door to the thread. It ends when nobody holds this any more.
pub struct Errands(Sender<Order>);

impl Errands {
    /// minds: the one that is asked first, and those that help out when it cannot. tell: the number of a request, and what
    /// comes of it.
    pub fn new(minds: Minds, desk: Arc<dyn Desk>, tell: impl Fn(u64, What) + Send + Sync + 'static) -> Errands {
        let (door, orders) = channel();
        let minds = awake(minds);
        thread::spawn(move || Worker { minds, desk, tell: Box::new(tell), seen: None, before: vec![] }.run(orders));
        Errands(door)
    }

    /// Somebody has just finished a sentence. Until its words are there, the look at the screen is done.
    pub fn look(&self) {
        let _ = self.0.send(Order::Look);
    }

    pub fn begin(&self, request: Arc<Request>) {
        let _ = self.0.send(Order::Do(request));
    }

    pub fn change(&self, minds: Minds) {
        let _ = self.0.send(Order::Minds(minds));
    }
}

/// A mind, and until when it is of no use.
type Resting = (Box<dyn Mind>, Option<Instant>);

fn awake(minds: Minds) -> Vec<Resting> {
    minds.into_iter().map(|mind| (mind, None)).collect()
}

struct Worker {
    minds: Vec<Resting>,
    desk: Arc<dyn Desk>,
    tell: Box<dyn Fn(u64, What) + Send + Sync>,
    seen: Option<(Vec<Part>, Instant)>,
    /// What was done without a model since one has thought the last time.
    before: Vec<String>,
}

impl Worker {
    fn run(mut self, orders: Receiver<Order>) {
        for order in orders {
            match order {
                Order::Minds(minds) => self.minds = awake(minds),
                Order::Look => {
                    self.desk.wants(""); // nobody knows yet what it is about
                    self.seen = Some((look(&*self.desk), Instant::now()));
                }
                Order::Do(request) => {
                    let (end, used) = self.work_off(&request);
                    self.seen.take_if(|_| request.has_begun()); // it looks different now
                    (self.tell)(request.number, What::Ends(end, used));
                }
            }
        }
    }

    fn work_off(&mut self, request: &Request) -> (End, Used) {
        if request.is_stopped() {
            return (End::Stopped, Used::default());
        }
        {
            let mut wish = lock(&request.wish);
            self.desk.wants(&wish.0);
            wish.1 = true;
        }
        // It stays for the next thought, when nothing comes of this one.
        self.seen.take_if(|(_, at)| at.elapsed() >= FRESH);
        let mut seen = self.seen.as_ref().map(|(seen, _)| seen.clone());
        let mut acted = false;
        if !request.steps.is_empty() {
            match self.by_hand(request) {
                Ok(end) => return (end, Used::default()),
                Err(why) => {
                    self.before.push(format!("LightTravel has tried “{}” by itself. {why}", request.words));
                    seen = None;
                }
            }
        }
        let (mut all, mut anew) = (Used::default(), false);
        loop {
            let now = Instant::now();
            let at = self.minds.iter().position(|(_, rests)| rests.is_none_or(|until| until < now)).unwrap_or(0);
            let Some((mind, _)) = self.minds.get_mut(at) else {
                return (End::Trouble(Trouble::Key("there is none".into())), all);
            };
            let mut parts = seen.take().unwrap_or_else(|| {
                let seen = look(&*self.desk);
                self.seen = Some((seen.clone(), Instant::now()));
                seen
            });
            parts.insert(0, Part::Words(format!("({})", today())));
            parts.extend(std::mem::take(&mut self.before).into_iter().map(|what| Part::Words(format!("({what})"))));
            if acted {
                parts.push(Part::Words(
                    "(Some of this is done already. Look at the screen, and go on from there.)".into(),
                ));
            }
            let hands = AtTheDesk { desk: &*self.desk, request, acted: AtomicBool::new(acted) };
            let mut errand = Errand {
                mind: &mut **mind,
                hands: &hands,
                tell: &|news| {
                    if let News::Title(title) = &news {
                        self.desk.set_title(title);
                    }
                    (self.tell)(request.number, What::News(news));
                },
                stopped: &|| request.is_stopped(),
                has_more: &|| !lock(&request.more).is_empty(),
                more: &|| request.rest(),
                used: Used::default(),
            };
            let end = errand.run(&request.words, parts);
            all += errand.used;
            acted = hands.acted.load(SeqCst);
            mind.tidy();
            match end {
                End::Trouble(why @ (Trouble::Key(_) | Trouble::Limit(_)))
                    if self.minds.len() > 1 && self.other_is_awake(at) =>
                {
                    let (mind, rests) = &mut self.minds[at];
                    *rests = Some(Instant::now() + RESTS);
                    note(&format!("{} cannot help for a while, so another model does: {why}", mind.name()));
                }
                // The model does not understand the conversation any more. Once, it begins a new one, from what is there now.
                End::Trouble(why @ Trouble::Senseless(_)) if !std::mem::replace(&mut anew, true) => {
                    note(&format!("The conversation begins anew, because {why}"));
                }
                end => {
                    self.desk.finish(acted && matches!(end, End::Done | End::Answered));
                    return (end, all);
                }
            }
        }
    }

    fn other_is_awake(&self, but: usize) -> bool {
        let now = Instant::now();
        self.minds.iter().enumerate().any(|(i, (_, rests))| i != but && rests.is_none_or(|until| until < now))
    }

    /// Does what needs no thought. The error says what went wrong, and then a model has to find another way.
    fn by_hand(&mut self, request: &Request) -> Result<End, String> {
        self.desk.set_title(request.words.trim_end_matches(['.', '!', ' ']));
        if !request.may_begin() {
            return Ok(End::Stopped);
        }
        (self.tell)(request.number, What::News(News::Acts));
        let steps = request.steps.iter().cloned().chain([json!({"finished": true})]);
        let done = self.desk.act(&mut steps.take_while(|_| !request.is_stopped()));
        let end = match done {
            Ok((_, true)) => {
                self.before.push(format!("LightTravel has just done this for them: {}", request.words));
                End::Done
            }
            Err(_) if self.desk.is_stopped() => End::Stopped,
            Ok((content, false)) => {
                let words = content.iter().find_map(|part| part["text"].as_str()).unwrap_or_default();
                return Err(words.lines().next().unwrap_or_default().to_owned());
            }
            Err(Halt(why)) => return Err(why),
        };
        self.desk.finish(end == End::Done);
        Ok(end)
    }
}

/// What a model gets to see of the desk, and how it works there.
struct AtTheDesk<'a> {
    desk: &'a dyn Desk,
    request: &'a Request,
    acted: AtomicBool,
}

impl AtTheDesk<'_> {
    fn stopped(&self) -> Done {
        Done { parts: vec![], failed: true, halted: true }
    }

    fn no(&self, Halt(why): Halt) -> Done {
        Done { parts: vec![Part::Words(why)], failed: true, halted: self.desk.is_stopped() }
    }
}

impl Hands for AtTheDesk<'_> {
    fn look(&self) -> Vec<Part> {
        look(self.desk)
    }

    fn act(&self, steps: &mut dyn Iterator<Item = Value>) -> Done {
        if !self.request.may_begin() {
            return self.stopped();
        }
        self.acted.store(true, SeqCst);
        match self.desk.act(steps) {
            Ok((content, well)) => Done { parts: parts(content), failed: !well, halted: false },
            Err(why) => self.no(why),
        }
    }

    fn call(&self, tool: &str, args: &Value) -> Done {
        if tool == "act" {
            let finished = (args["finished"] == true).then(|| json!({"finished": true}));
            let steps = args["steps"].as_array().into_iter().flatten().cloned();
            return self.act(&mut steps.chain(finished));
        }
        if tool != "look" && !self.request.may_begin() {
            return self.stopped();
        }
        self.acted.fetch_or(tool == "react", SeqCst);
        match self.desk.call(tool, args) {
            Ok(content) => Done { parts: parts(content), failed: false, halted: false },
            Err(why) => self.no(why),
        }
    }
}

fn look(desk: &dyn Desk) -> Vec<Part> {
    desk.call("look", &json!({"window": "screen"})).map_or_else(|Halt(why)| vec![Part::Words(why)], parts)
}

fn parts(content: Vec<Value>) -> Vec<Part> {
    let mut take = |mut part: Value| {
        let mut text = |name: &str| match part[name].take() {
            Value::String(text) => Some(text),
            _ => None,
        };
        match text("type")?.as_str() {
            "text" => text("text").map(Part::Words),
            "image" => text("data").map(Part::Picture),
            _ => None,
        }
    };
    content.into_iter().filter_map(&mut take).collect()
}

/// What a model can call: the same that AI apps get, and with an act it says what that is about and whether it is the last.
/// Besides, it can answer, or say that there is nothing to do.
pub fn tools() -> Value {
    let mut tools: Value = serde_json::from_str(texts::TOOLS).expect("a test reads them");
    if let Some(all) = tools.as_array_mut() {
        all.retain(|tool| tool["name"] != "listen"); // it hears them anyway
        all.extend(brain::replies());
    }
    for tool in tools.as_array_mut().into_iter().flatten() {
        let name = tool["name"].take();
        let schema = &mut tool["inputSchema"];
        if name == "act" {
            schema["properties"]["about"] = json!({
                "type": "string",
                "description": "What this is about, in 2 to 4 words of the person's language, such as \"Draw a circle\". It stands in the bar.",
            });
            schema["required"] = json!(["about", "steps", "finished"]);
        } else if name == "react" {
            schema["properties"]["program"]["description"] = texts::PROGRAM.into();
        }
        tool["name"] = name;
    }
    tools
}

/// What to tell the person when nothing came of it. They know best what to do about it.
pub fn excuse(end: &End) -> Option<String> {
    Some(match end {
        End::Lost => "I could not get this done. Tell me how you would do it, and I try that.".into(),
        End::Trouble(Trouble::Refused) => "That is something I cannot do.".into(),
        End::Trouble(Trouble::Key(_)) => {
            "The key for the model does not work any more. Right-click my symbol beside the clock, choose “Connect AI \
             apps”, and then “Add a key”."
                .into()
        }
        End::Trouble(Trouble::Limit(_)) => {
            "The limit of your key is reached. With another key, or a little later, it goes on.".into()
        }
        End::Trouble(Trouble::Line(_)) => "There is no connection to the model right now. Please try it again.".into(),
        End::Trouble(Trouble::Senseless(_)) => {
            "Something went wrong between me and the model. Please say it again.".into()
        }
        End::Done | End::Answered | End::Nothing | End::Stopped | End::Trouble(Trouble::Stopped) => return None,
    })
}

/// For the log, without a word of what was said.
pub fn summary(end: &End, used: &Used, took: Duration, first: Option<Duration>) -> String {
    let seconds = |time: Duration| format!("{:.1} s", time.as_secs_f64());
    let first = first.map_or(String::new(), |first| format!(", the first step after {}", seconds(first)));
    let how = match end {
        End::Trouble(why) => format!("ended with trouble ({why})"),
        other => format!("{other:?}").to_lowercase(),
    };
    let brain::Used { read, again, written } = used;
    format!(
        "A request: {how} after {}{first}. Tokens: {read} read, {again} read again, {written} written.",
        seconds(took)
    )
}
