// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Works off what the person wants, one request after the other, on a thread of its own: a model thinks, and the desk does
//! it. What needs no thought is done without a model.
//!
//! There are two of them, because nobody is quick and clever at once. The quick one hears everything first. It does what a few
//! clicks settle, and hands on the rest to one that takes its time.
//!
//! A request can begin before the person has finished. Then a model thinks about it already, and all that it wants done waits
//! at a gate, until they have finished or go on.

use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use lighttravel_brain::{
    self as brain, Aside, Done, End, Errand, Hands, Memory, Mind, News, Part, Trouble, Used, Whom,
};
use lighttravel_host::Halt;
use lighttravel_settings::log::{note, today};
use serde_json::{Value, json};

use crate::around::{Desk, Diary};
use crate::lock;
use crate::texts;

const FRESH: Duration = Duration::from_millis(2500); // so long a look at the screen is still right
const RESTS: Duration = Duration::from_secs(600); // for a model that has no more to give, until it is asked again

/// Who thinks with the key of one maker.
pub struct Wits {
    /// Hears everything, and does what a few clicks settle.
    pub quick: Box<dyn Mind>,
    /// Takes over what is harder.
    pub deep: Option<Box<dyn Mind>>,
    pub ears: Ears,
}

/// Those that only listen, and need a moment for it.
pub struct Ears {
    /// Hears whom somebody talks to.
    pub whom: Box<dyn Mind>,
    /// Hears what they say while something is being done for them.
    pub aside: Box<dyn Mind>,
}

/// Those that are asked first, and those that help out when they cannot.
pub type Minds = Vec<Wits>;

/// What comes of a request.
#[derive(Debug, PartialEq)]
pub enum What {
    News(News),
    /// Something else that they should know. It can wait until this is done.
    Notice(String),
    /// Also whether somebody took their time for it.
    Ends(End, Used, bool),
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
    /// The same, but it can wait until the steps that are under way are done.
    later: Mutex<Vec<String>>,
    stopped: AtomicBool,
    /// Nobody has seen anything of it, and nobody will.
    forgotten: AtomicBool,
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
        let (more, later, stopped, forgotten, opens) = Default::default();
        Arc::new(Request { number, words, steps, wish, more, later, stopped, forgotten, gate, opens })
    }

    pub fn words(&self) -> &str {
        &self.words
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

    /// They want something more, once this is done.
    pub fn add_later(&self, words: &str) {
        lock(&self.later).push(words.to_owned());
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

    /// It was only a thought, and it is not wanted any more.
    pub fn forget(&self) {
        self.forgotten.store(true, SeqCst);
        self.stop();
    }

    /// What was added and nobody has heard.
    pub fn rest(&self) -> Vec<String> {
        let more = std::mem::take(&mut *lock(&self.more));
        more.into_iter().chain(std::mem::take(&mut *lock(&self.later))).collect()
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped.load(SeqCst)
    }
}

enum Order {
    Look,
    Do(Arc<Request>),
    Minds(Vec<Resting>),
}

enum Remark {
    /// Something that may be meant for LightTravel, or for somebody else.
    New(Arc<Request>),
    /// Something that they have said while a request was worked on.
    Meanwhile(Arc<Request>, String),
    Ears(Vec<Ears>),
}

/// What the ears make of it.
pub enum Judged {
    Whom(Arc<Request>, Whom),
    /// The words, and whether they are for that request.
    Aside(Arc<Request>, String, Aside),
}

type Judge = Box<dyn Fn(Judged) + Send>;

/// The doors to the thread that works and to the one that listens beside it. Both end when nobody holds this any more.
pub struct Errands {
    work: Sender<Order>,
    beside: Sender<Remark>,
}

impl Errands {
    /// tell: the number of a request, and what comes of it.
    pub fn new(
        minds: Minds,
        desk: Arc<dyn Desk>,
        diary: Arc<dyn Diary>,
        tell: impl Fn(u64, What) + Send + Sync + 'static,
        judge: Judge,
    ) -> Errands {
        let ((work, orders), (beside, remarks)) = (channel(), channel());
        let ((minds, ears), its) = (awake(minds), diary.clone());
        let (seen, before, memory, last) = Default::default();
        let worker = Worker { minds, desk, diary, tell: Box::new(tell), seen, before, memory, last, told: false };
        thread::spawn(move || worker.run(orders));
        thread::spawn(move || listen_beside(ears, &*its, &remarks, &judge));
        Errands { work, beside }
    }

    /// Somebody has just finished a sentence. Until its words are there, the look at the screen is done.
    pub fn look(&self) {
        let _ = self.work.send(Order::Look);
    }

    pub fn begin(&self, request: Arc<Request>) {
        let _ = self.work.send(Order::Do(request));
    }

    /// Somebody has said this, and nobody knows yet whom they have said it to.
    pub fn ask_whom(&self, request: Arc<Request>) {
        let _ = self.beside.send(Remark::New(request));
    }

    /// They say something while this is worked on, and nobody knows yet whether it is meant for LightTravel.
    pub fn overhear(&self, request: Arc<Request>, words: &str) {
        let _ = self.beside.send(Remark::Meanwhile(request, words.to_owned()));
    }

    pub fn change(&self, minds: Minds) {
        let (minds, ears) = awake(minds);
        let _ = self.beside.send(Remark::Ears(ears));
        let _ = self.work.send(Order::Minds(minds));
    }
}

/// Asks the first of them. When it has no more to give, the next one becomes the first. Nothing when nobody can say it.
fn ask<T>(ears: &mut [Ears], ask: impl Fn(&mut Ears) -> Result<T, Trouble>) -> Option<T> {
    for _ in 0..ears.len() {
        match ask(ears.first_mut()?) {
            Err(why) if why.is_of_the_key() => ears.rotate_left(1),
            said => return said.ok(),
        }
    }
    None
}

fn listen_beside(mut ears: Vec<Ears>, diary: &dyn Diary, remarks: &Receiver<Remark>, judge: &Judge) {
    for remark in remarks {
        match remark {
            Remark::Ears(others) => ears = others,
            Remark::New(request) if request.is_stopped() => {} // they have gone on speaking meanwhile
            Remark::New(request) => {
                let is_over = || request.is_stopped();
                let whom = ask(&mut ears, |ears| Whom::of(&mut *ears.whom, &request.words, &is_over));
                let whom = whom.unwrap_or(Whom::It); // better an answer too many than none
                diary.record(&format!("  That was for: {whom:?}"));
                judge(Judged::Whom(request, whom));
            }
            Remark::Meanwhile(request, words) => {
                let aside = ask(&mut ears, |ears| Aside::of(&mut *ears.aside, &request.words, &words));
                let aside = aside.unwrap_or(Aside::Now);
                diary.record(&format!("Meanwhile they say: {words} ({aside:?})"));
                judge(Judged::Aside(request, words, aside));
            }
        }
    }
}

/// Who thinks, and until when they are of no use.
struct Resting {
    quick: Box<dyn Mind>,
    deep: Option<Box<dyn Mind>>,
    until: Option<Instant>,
}

/// Those that work, and those that listen beside.
fn awake(minds: Minds) -> (Vec<Resting>, Vec<Ears>) {
    minds.into_iter().map(|Wits { quick, deep, ears }| (Resting { quick, deep, until: None }, ears)).unzip()
}

struct Worker {
    minds: Vec<Resting>,
    desk: Arc<dyn Desk>,
    diary: Arc<dyn Diary>,
    tell: Box<dyn Fn(u64, What) + Send + Sync>,
    seen: Option<(Vec<Part>, Instant)>,
    /// What went wrong without a model since one has thought the last time.
    before: Vec<String>,
    memory: Memory,
    /// The last request, how much the memory held before it, and which of the minds has heard it.
    last: Option<(Arc<Request>, u64, usize)>,
    /// Whether they know that one of their keys is of no use any more.
    told: bool,
}

impl Worker {
    fn run(mut self, orders: Receiver<Order>) {
        for order in orders {
            match order {
                Order::Minds(minds) => (self.minds, self.told) = (minds, false),
                Order::Look => {
                    self.desk.wants(""); // nobody knows yet what it is about
                    let remembers = self.minds.get(self.first_awake()).is_some_and(|minds| minds.quick.remembers());
                    self.seen = Some((look(&*self.desk, remembers), Instant::now()));
                }
                Order::Do(request) => {
                    if let Some((_, before, at)) = self.last.take_if(|(last, ..)| last.forgotten.load(SeqCst)) {
                        self.memory.forgets(before);
                        self.minds.get_mut(at).into_iter().for_each(|minds| minds.quick.undo());
                    }
                    self.last = Some((request.clone(), self.memory.count(), 0));
                    self.diary.record(&format!("They say: {}", request.words));
                    let (end, used, took_time) = self.work_off(&request);
                    self.diary.record(&format!("  {end:?}"));
                    self.seen.take_if(|_| request.has_begun()); // it looks different now
                    (self.tell)(request.number, What::Ends(end, used, took_time));
                }
            }
        }
    }

    /// What came of it, what it took, and whether somebody took their time for it.
    fn work_off(&mut self, request: &Request) -> (End, Used, bool) {
        if request.is_stopped() {
            return (End::Stopped, Used::default(), false);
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
                Ok(end) => return (end, Used::default(), false),
                Err(why) => {
                    self.before.push(format!("LightTravel has tried “{}” by itself. {why}", request.words));
                    seen = None;
                }
            }
        }
        let (mut all, mut anew, mut is_hard, mut words) = (Used::default(), false, false, request.words.clone());
        loop {
            let at = self.first_awake();
            self.last.iter_mut().for_each(|last| last.2 = at);
            let Some(Resting { quick, deep, .. }) = self.minds.get_mut(at) else {
                return (End::Trouble(Trouble::Key("there is none".into())), all, is_hard);
            };
            // That takes a while and costs more, so it begins only once they have finished.
            if is_hard && !request.may_begin() {
                return (End::Stopped, all, is_hard);
            }
            let has_better = !is_hard && deep.is_some();
            let mind = deep.as_mut().filter(|_| is_hard).unwrap_or(quick);
            if is_hard
                && mind.remembers()
                && let Ok(last) = self.desk.call("look", &json!({"window": "last"}))
            {
                // It goes on with what it has made there. Never two pictures at once, because each has places of its own, and
                // it would mix them up.
                seen = Some(parts(last));
            }
            let mut parts = seen.take().unwrap_or_else(|| {
                let seen = look(&*self.desk, mind.remembers());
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
                memory: &mut self.memory,
                has_better,
                hands: &hands,
                tell: &|news| match news {
                    News::Detail(words) => self.diary.record(&words),
                    news => {
                        if let News::Title(title) = &news {
                            self.desk.set_title(title);
                        }
                        (self.tell)(request.number, What::News(news));
                    }
                },
                stopped: &|| request.is_stopped(),
                has_more: &|| !lock(&request.more).is_empty(),
                more: &|| request.rest(),
                used: Used::default(),
            };
            let end = errand.run(&words, parts);
            all += errand.used;
            acted = hands.acted.load(SeqCst);
            match end {
                // They have gone on speaking before anything of it could be seen.
                End::Stopped if !request.has_begun() => mind.undo(),
                End::Lost | End::Trouble(_) => mind.forget(),
                _ => mind.tidy(),
            }
            match end {
                End::TooHard => {
                    is_hard = true;
                    words = [words].into_iter().chain(request.rest()).collect::<Vec<_>>().join("\n");
                    // Nothing looks different yet, so it can begin at once.
                    let is_fresh = |(_, at): &&(_, Instant)| !acted && at.elapsed() < FRESH;
                    seen = self.seen.as_ref().filter(is_fresh).map(|(seen, _)| seen.clone());
                }
                End::Trouble(why) if why.is_of_the_key() && self.minds.len() > 1 && self.other_is_awake(at) => {
                    let minds = &mut self.minds[at];
                    minds.until = Some(Instant::now() + RESTS);
                    note(&format!("{} cannot help for a while, so another model does: {why}", minds.quick.name()));
                    if let Some(notice) = takes_over(minds.quick.name(), &why)
                        && !std::mem::replace(&mut self.told, true)
                    {
                        (self.tell)(request.number, What::Notice(notice));
                    }
                }
                // The model does not understand the conversation any more. Once, it begins a new one, from what is there now.
                End::Trouble(why @ Trouble::Senseless(_)) if !std::mem::replace(&mut anew, true) => {
                    note(&format!("The conversation begins anew, because {why}"));
                }
                end => {
                    self.desk.finish(acted && matches!(end, End::Done | End::Answered));
                    return (end, all, is_hard);
                }
            }
        }
    }

    /// Who is asked first: whoever has something to give.
    fn first_awake(&self) -> usize {
        let now = Instant::now();
        self.minds.iter().position(|minds| minds.until.is_none_or(|until| until < now)).unwrap_or(0)
    }

    fn other_is_awake(&self, but: usize) -> bool {
        let now = Instant::now();
        self.minds.iter().enumerate().any(|(i, minds)| i != but && minds.until.is_none_or(|until| until < now))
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
                self.memory.did(&request.words);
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
        look(self.desk, true)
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

/// What a mind gets to see before it thinks. One that remembers its last conversation goes on in the window that it has worked
/// in, as long as the person looks at that one, too. All others see the whole screen.
fn look(desk: &dyn Desk, remembers: bool) -> Vec<Part> {
    let see = |window: &str| desk.call("look", &json!({"window": window}));
    let last = remembers.then(|| see("last").ok()).flatten();
    last.map_or_else(|| see("screen").map_or_else(|Halt(why)| vec![Part::Words(why)], parts), parts)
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
/// Besides, it can answer, or say that there is nothing to do. has_better: or hand it over.
pub fn tools(has_better: bool) -> Value {
    let mut tools: Value = serde_json::from_str(texts::TOOLS).expect("a test reads them");
    if let Some(all) = tools.as_array_mut() {
        all.retain(|tool| tool["name"] != "listen"); // it hears them anyway
        all.extend(brain::replies(has_better));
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

/// What to tell the person when another model has to take over until they do something about it. They would only notice that
/// LightTravel is not the same any more, and not why.
fn takes_over(name: &str, why: &Trouble) -> Option<String> {
    let maker = if name.starts_with("gemini") { "Google" } else { "Claude" };
    let what = match why {
        Trouble::Key(_) => format!("Your key for {maker} does not work any more"),
        Trouble::Spent => format!("The credit of your key for {maker} is used up"),
        _ => return None,
    };
    Some(format!(
        "{what}, so another model thinks for me now. For a new one, right-click my symbol beside the clock, choose “Connect \
         AI apps”, and then “Change key”."
    ))
}

/// What to tell the person when nothing came of it. They know best what to do about it.
pub fn excuse(end: &End) -> Option<String> {
    Some(match end {
        End::Lost => "I could not get this done. Tell me how you would do it, and I try that.".into(),
        End::Trouble(Trouble::Refused) => "That is something I cannot do.".into(),
        End::Trouble(Trouble::Key(_)) => {
            "The key for the model does not work any more. For a new one, right-click my symbol beside the clock, choose \
             “Connect AI apps”, and then “Change key”."
                .into()
        }
        End::Trouble(Trouble::Spent) => {
            "The credit of your key is used up. With some more, or with another key, it goes on.".into()
        }
        End::Trouble(Trouble::Limit(_)) => {
            "The limit of your key is reached. With another key, or a little later, it goes on.".into()
        }
        End::Trouble(Trouble::Line(_)) => "There is no connection to the model right now. Please try it again.".into(),
        End::Trouble(Trouble::Senseless(_)) => {
            "Something went wrong between me and the model. Please say it again.".into()
        }
        End::Done | End::Answered | End::Nothing | End::TooHard | End::Stopped | End::Trouble(Trouble::Stopped) => {
            return None;
        }
    })
}

/// For the log, without a word of what was said.
pub fn summary(end: &End, used: &Used, took: Duration, first: Option<Duration>, took_time: bool) -> String {
    let seconds = |time: Duration| format!("{:.1} s", time.as_secs_f64());
    let first = first.map_or(String::new(), |first| format!(", the first step after {}", seconds(first)));
    let how = match end {
        End::Trouble(why) => format!("ended with trouble ({why})"),
        other => format!("{other:?}").to_lowercase(),
    };
    let brain::Used { read, again, written } = used;
    let kind = if took_time { "A hard request" } else { "A request" };
    let took = seconds(took);
    format!("{kind}: {how} after {took}{first}. Tokens: {read} read, {again} read again, {written} written.")
}
