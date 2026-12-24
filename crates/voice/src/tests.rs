// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The assistant with a made-up bar, desk, model, microphone and line, so that every way a request can go is gone once.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use lighttravel_bar::talk::{Command, Event};
use lighttravel_brain::{Call, Mind, Outcome, Part, Said, Thought, Trouble};
use lighttravel_host::Halt;
use lighttravel_settings::Settings;
use serde_json::{Value, json};

use crate::agent::{Agent, News, Outside};
use crate::around::{Around, Bar, Desk, Diary};
use crate::errands::{Ears, Wits, tools};
use crate::line::{In, Line};
use crate::live;
use crate::lock;
use crate::sound::{Ear, Hears, Sound};

const PATIENCE: Duration = Duration::from_secs(20); // with a computer that is busy

/// One thought of the made-up model.
type Thinks = Box<dyn FnOnce(&mut dyn FnMut(Said) -> bool) -> Result<Thought, Trouble> + Send>;

#[derive(Default)]
struct World {
    seen: Mutex<Vec<Command>>,
    did: Mutex<Vec<String>>,
    /// The step that does not work.
    fails: Mutex<Option<&'static str>>,
    halted: AtomicBool,
    thoughts: Mutex<VecDeque<Thinks>>,
    /// What the model has heard, without pictures.
    heard: Mutex<Vec<String>>,
    /// The same for the one that takes its time.
    deep_thoughts: Mutex<VecDeque<Thinks>>,
    deep_heard: Mutex<Vec<String>>,
    /// What the one beside the work makes of what they say, and what that was. Without anything, it is for LightTravel.
    asides: Mutex<VecDeque<&'static str>>,
    overheard: Mutex<Vec<String>>,
    /// Whom they talk to, and what they have said. Without anything, that is LightTravel, too.
    whom: Mutex<VecDeque<&'static str>>,
    judged: Mutex<Vec<String>>,
    lines: Mutex<Vec<Arc<Wire>>>,
    tells: Mutex<Option<Hears>>,
    played: Mutex<Vec<u8>>,
    plays: AtomicBool,
    warmed: AtomicU32,
    /// An AI app works with them through the bar.
    has_partner: AtomicBool,
    says: Mutex<Option<Says>>,
    /// For whoever wants to know what was said and done.
    records: Mutex<Vec<String>>,
}

type Says = Box<dyn Fn(&str) -> bool + Send + Sync>;

impl Bar for World {
    fn send(&self, command: Command) {
        lock(&self.seen).push(command);
    }
}

impl World {
    fn does(&self, what: String) {
        lock(&self.did).push(what);
    }

    /// Half a second goes by until it is known whom somebody has spoken to. By then, another one has begun to think about it.
    fn lets_the_other_begin(&self) {
        let (asked, began) = (lock(&self.judged).last().cloned().unwrap_or_default(), Instant::now());
        while !lock(&self.heard).iter().any(|heard| asked.contains(&format!("“{heard}”"))) && began.elapsed() < PATIENCE
        {
            thread::sleep(Duration::from_millis(1));
        }
    }
}

impl Desk for World {
    fn wants(&self, words: &str) {
        self.halted.store(false, SeqCst);
        self.does(format!("wants {words:?}"));
    }
    fn wants_more(&self, words: &str) {
        self.does(format!("wants more {words:?}"));
    }
    fn set_title(&self, title: &str) {
        self.does(format!("title {title}"));
    }
    fn act(&self, steps: &mut dyn Iterator<Item = Value>) -> Result<(Vec<Value>, bool), Halt> {
        for step in steps {
            if self.is_stopped() {
                return Err(Halt("The person stopped you.".into()));
            }
            if step["finished"] == true {
                return Ok((vec![json!({"type": "text", "text": "Finished."})], true));
            }
            let what = format!("{} {}", step["do"].as_str().unwrap(), step["target"].as_str().unwrap_or_default());
            if lock(&self.fails).is_some_and(|fails| what.contains(fails)) {
                return Ok((vec![json!({"type": "text", "text": format!("1. Not done: {what}.\nMore")})], false));
            }
            self.does(what);
        }
        Ok((vec![json!({"type": "text", "text": "Done."}), json!({"type": "image", "data": "AAAA"})], true))
    }
    fn call(&self, tool: &str, _: &Value) -> Result<Vec<Value>, Halt> {
        self.does(tool.to_owned());
        Ok(vec![json!({"type": "text", "text": "Screenshot"}), json!({"type": "image", "data": "AAAA"})])
    }
    fn is_stopped(&self) -> bool {
        self.halted.load(SeqCst)
    }
    fn halt(&self) {
        self.halted.store(true, SeqCst);
        self.does("halt".into());
    }
    fn finish(&self, done: bool) {
        self.does(format!("finish {done}"));
    }
    fn minimize_all(&self) {
        self.does("minimize all".into());
    }
    fn pass_on(&self, request: &str, said: &str) -> bool {
        let has_partner = self.has_partner();
        if has_partner {
            self.does(format!("passes on {request:?} for {said:?}"));
        }
        has_partner
    }
    fn has_partner(&self) -> bool {
        self.has_partner.load(SeqCst)
    }
    fn on_say(&self, says: Says) {
        *lock(&self.says) = Some(says);
    }
}

impl Diary for World {
    fn begin(&self, _: &str, _: &str) -> String {
        "today".into()
    }
    fn end(&self, session: &str, status: &str) {
        self.does(format!("{session} is {status}"));
    }
    fn record(&self, what: &str) {
        lock(&self.records).push(what.to_owned());
    }
}

struct Model(Arc<World>, Who);

#[derive(Clone, Copy, PartialEq)]
enum Who {
    Quick,
    Deep,
    Aside,
    Whom,
}

impl Mind for Model {
    fn hear(&mut self, parts: Vec<Part>) {
        let words = parts.into_iter().filter_map(|part| if let Part::Words(words) = part { Some(words) } else { None });
        let is_no_clock = |words: &String| !words.starts_with("(Here it is ");
        let heard = match self.1 {
            Who::Quick => &self.0.heard,
            Who::Deep => &self.0.deep_heard,
            Who::Aside => &self.0.overheard,
            Who::Whom => &self.0.judged,
        };
        lock(heard).extend(words.filter(is_no_clock));
    }
    fn learn(&mut self, outcomes: Vec<Outcome>, more: Vec<Part>) {
        outcomes.into_iter().for_each(|outcome| self.hear(outcome.parts));
        self.hear(more);
    }
    fn think(&mut self, tell: &mut dyn FnMut(Said) -> bool) -> Result<Thought, Trouble> {
        let thinks = match self.1 {
            Who::Quick => lock(&self.0.thoughts).pop_front(),
            Who::Deep => lock(&self.0.deep_thoughts).pop_front(),
            Who::Aside => Some(calls(lock(&self.0.asides).pop_front().unwrap_or("interrupt"), json!({}))),
            Who::Whom => match lock(&self.0.whom).pop_front() {
                Some("no key") => return Err(Trouble::Key("it is a day old".into())),
                Some(kind) => {
                    self.0.lets_the_other_begin();
                    Some(calls(kind, json!({})))
                }
                None => Some(calls("for_it", json!({}))),
            },
        };
        thinks.unwrap_or_else(|| says("?"))(tell)
    }
    fn begins(&mut self) {}
    fn cut_short(&mut self) -> Option<Thought> {
        None
    }
    fn undo(&mut self) {
        self.0.does(format!("{} takes it back", self.name()));
    }
    fn tidy(&mut self) {}
    fn forget(&mut self) {}
    fn remembers(&self) -> bool {
        self.1 == Who::Deep && !lock(&self.0.deep_heard).is_empty()
    }
    fn name(&self) -> &str {
        if self.1 == Who::Deep { "made-up, high" } else { "made-up" }
    }
}

fn calls(tool: &'static str, args: Value) -> Thinks {
    Box::new(move |tell| {
        tell(Said::Begins);
        if let Some(about) = args["about"].as_str() {
            tell(Said::About(about.into()));
        }
        Ok(Thought { calls: vec![Call { id: "1".into(), tool: tool.into(), args: Some(args) }], ..Thought::default() })
    })
}

fn says(words: &'static str) -> Thinks {
    Box::new(move |tell| {
        tell(Said::Words(words.into()));
        Ok(Thought { words: words.into(), ..Thought::default() })
    })
}

fn acts(about: &'static str, targets: &'static [&'static str], finished: bool) -> Thinks {
    Box::new(move |tell| {
        let steps: Vec<_> = targets.iter().map(|target| json!({"do": "click", "target": target})).collect();
        tell(Said::Begins);
        tell(Said::About(about.into()));
        for (i, step) in steps.iter().enumerate() {
            if !tell(Said::Step(0, i, step.clone())) {
                return Err(Trouble::Stopped);
            }
        }
        let args = Some(json!({"about": about, "steps": steps, "finished": finished}));
        Ok(Thought { calls: vec![Call { id: "1".into(), tool: "act".into(), args }], ..Thought::default() })
    })
}

/// So many steps, each a little later than the one before.
fn slowly(about: &'static str, many: usize) -> Thinks {
    Box::new(move |tell| {
        tell(Said::Begins);
        tell(Said::About(about.into()));
        let step = |i: usize| json!({"do": "click", "target": i.to_string()});
        for i in 0..many {
            if !tell(Said::Step(0, i, step(i))) {
                return Err(Trouble::Stopped);
            }
            thread::sleep(Duration::from_millis(5));
        }
        let args = Some(json!({"about": about, "steps": (0..many).map(step).collect::<Vec<_>>(), "finished": true}));
        Ok(Thought { calls: vec![Call { id: "1".into(), tool: "act".into(), args }], ..Thought::default() })
    })
}

/// Thinks until somebody ends it.
fn ponders() -> Thinks {
    Box::new(|tell| {
        while tell(Said::Words(String::new())) {
            thread::sleep(Duration::from_millis(2));
        }
        Err(Trouble::Stopped)
    })
}

struct Wire {
    /// Its first message.
    setup: Value,
    sent: Mutex<Vec<String>>,
    tells: Mutex<Box<dyn Fn(In) + Send>>,
    closed: AtomicBool,
}

impl Line for Wire {
    fn send(&self, words: String) {
        lock(&self.sent).push(words);
    }
    fn close(&self) {
        self.closed.store(true, SeqCst);
    }
}

struct Speaker(Arc<World>);

impl Sound for Speaker {
    fn mute(&self, _: bool) {}
    fn play(&self, sound: Vec<u8>) {
        lock(&self.0.played).extend(sound);
        self.0.plays.store(true, SeqCst);
    }
    fn clear(&self) {
        self.0.plays.store(false, SeqCst);
    }
    fn is_playing(&self) -> bool {
        self.0.plays.load(SeqCst)
    }
    fn loudness(&self) -> f64 {
        0.7
    }
}

/// The assistant at work, until this is dropped.
struct Scene {
    world: Arc<World>,
    door: Sender<News>,
    runs: Option<thread::JoinHandle<()>>,
}

impl Scene {
    fn new(settings: Settings, thoughts: Vec<Thinks>) -> Scene {
        let world = Arc::new(World { thoughts: Mutex::new(thoughts.into()), ..World::default() });
        let around = Around { bar: world.clone(), desk: world.clone(), diary: world.clone() };
        let (model, dials, sound, warm) = (world.clone(), world.clone(), world.clone(), world.clone());
        let outside = Outside {
            dials: Box::new(move |_, setup, tell| {
                tell(In::Ready);
                let (setup, sent, closed) =
                    (serde_json::from_str(&setup).unwrap(), Mutex::default(), AtomicBool::new(false));
                let wire = Arc::new(Wire { setup, sent, tells: Mutex::new(tell), closed });
                lock(&dials.lines).push(wire.clone());
                wire
            }),
            opens_sound: Box::new(move |_, hears| {
                *lock(&sound.tells) = Some(hears);
                Ok(Box::new(Speaker(sound.clone())))
            }),
            minds: Box::new(move |settings| {
                let one = |who| Box::new(Model(model.clone(), who)) as Box<dyn Mind>;
                let ears = || Ears { whom: one(Who::Whom), aside: one(Who::Aside) };
                let all = || Wits { quick: one(Who::Quick), deep: Some(one(Who::Deep)), ears: ears() };
                (0..usize::from(!settings.claude_key.is_empty()) + 1).map(|_| all()).collect()
            }),
            warms_up: Box::new(move || _ = warm.warmed.fetch_add(1, SeqCst)),
        };
        let agent = Agent::new(around, &settings, outside);
        Scene { world, door: agent.door(), runs: Some(thread::spawn(move || agent.run(vec![]))) }
    }

    fn presses(&self, event: Event) {
        self.door.send(News::Bar(event)).unwrap();
    }

    fn types(&self, text: &str) {
        self.presses(Event::UserText { text: text.into() });
    }

    /// So many blocks of 40 ms from the microphone. For LightTravel, time passes with them, and not by the clock.
    fn hears(&self, blocks: usize, level: f64) {
        for i in 0..blocks {
            self.door.send(News::Heard(Ear::Sound(vec![i as u8; 4], level))).unwrap();
        }
    }

    /// Somebody says something for as many blocks.
    fn speaks(&self, blocks: usize) {
        self.hears(blocks, 0.3);
    }

    /// And then nothing, in a quiet room.
    fn pauses(&self, seconds: f64) {
        self.hears((seconds / 0.04).round() as usize, 0.003);
    }

    /// Until a model has thought about these words.
    fn thinks_about(&self, words: &str) {
        self.until(words, |world| lock(&world.heard).iter().any(|heard| heard == words));
    }

    /// Until LightTravel has been told so many times whom that was for.
    fn knows(&self, times: usize, whom: &str) {
        let is_it = |record: &&String| record.ends_with(&format!("That was for: {whom}"));
        self.until(whom, |world| lock(&world.records).iter().filter(is_it).count() == times);
    }

    /// The newest line, once there are so many.
    fn line(&self, number: usize) -> Arc<Wire> {
        self.until("a line", |world| lock(&world.lines).len() >= number);
        lock(&self.world.lines)[number - 1].clone()
    }

    /// Everything that has gone out for a sentence, once it is over.
    fn sentence(&self, line: &Wire) -> Vec<String> {
        self.until("a sentence", |_| lock(&line.sent).last().is_some_and(|last| last == live::ENDS));
        std::mem::take(&mut lock(&line.sent))
    }

    fn until(&self, what: &str, is_so: impl Fn(&World) -> bool) {
        let began = Instant::now();
        while !is_so(&self.world) {
            assert!(
                began.elapsed() < PATIENCE,
                "{what}: did {:?}, seen {:?}",
                lock(&self.world.did),
                lock(&self.world.seen)
            );
            thread::sleep(Duration::from_millis(2));
        }
    }

    /// What the desk was asked for, up to this.
    fn did_until(&self, last: &str) -> Vec<String> {
        self.until(last, |world| lock(&world.did).iter().any(|did| did == last));
        let mut did = lock(&self.world.did);
        let at = did.iter().position(|did| did == last).unwrap();
        did.drain(..=at).collect()
    }

    fn until_state(&self, state: &str) {
        self.until(state, |world| {
            let seen = lock(&world.seen);
            let last =
                seen.iter().rev().find_map(|c| if let Command::Status { state, .. } = c { Some(state) } else { None });
            last.is_some_and(|last| last == state)
        });
    }

    /// All that it has written.
    fn wrote(&self) -> String {
        let seen = lock(&self.world.seen);
        seen.iter()
            .filter_map(|c| if let Command::AssistantChunk { text } = c { Some(text.as_str()) } else { None })
            .collect()
    }
}

impl Drop for Scene {
    fn drop(&mut self) {
        let _ = self.door.send(News::Bar(Event::Close));
        let ended = self.runs.take().unwrap().join();
        assert!(ended.is_ok() || thread::panicking());
    }
}

impl Wire {
    fn says(&self, message: Value) {
        lock(&self.tells)(In::Message(message.to_string().into_bytes()));
    }
    fn hears(&self, words: &str) {
        self.says(json!({"serverContent": {"inputTranscription": {"text": words}}}));
    }
    /// What it has written down so far, while they still speak.
    fn drafts(&self, words: &str) {
        self.says(json!({"serverContent": {"interimInputTranscription": {"text": words}}}));
    }
    fn breaks(&self, why: &str) {
        lock(&self.tells)(In::Gone(why.into()));
    }
}

/// With a key, and nothing on the disk of whoever runs the tests.
fn settings() -> Settings {
    let data = std::env::temp_dir().join("lighttravel-no-such-folder");
    Settings { data, gemini_key: "made-up".into(), may_hear: true, ..Settings::default() }
}

/// Somebody has switched the microphone on.
fn heard(settings: Settings, thoughts: Vec<Thinks>) -> Scene {
    let scene = Scene::new(settings, thoughts);
    scene.presses(Event::ToggleMic);
    scene.until_state("LISTENING");
    scene
}

#[test]
fn a_question_is_answered_in_writing() {
    let scene = Scene::new(settings(), vec![says("Canberra.")]);
    scene.types(" What is the capital of Australia? ");
    let did = scene.did_until("finish false");
    assert_eq!(did, ["wants \"What is the capital of Australia?\"", "look", "finish false"]);
    scene.until_state("READY");
    assert_eq!(scene.wrote(), "Canberra.");
    assert_eq!(lock(&scene.world.seen).iter().filter(|c| **c == Command::AssistantDone).count(), 1);
    assert_eq!(*lock(&scene.world.heard), ["Screenshot", "What is the capital of Australia?"]);
    assert!(lock(&scene.world.lines).is_empty(), "nobody needs Google for that");
}

#[test]
fn a_request_is_done_and_not_talked_about() {
    let scene = Scene::new(settings(), vec![acts("Read the news", &["Chrome", "News"], true)]);
    scene.types("show me the news");
    let did = scene.did_until("finish true");
    assert_eq!(did[1..], ["look", "title Read the news", "click Chrome", "click News", "finish true"]);
    scene.until_state("READY");
    assert_eq!(scene.wrote(), "");
}

#[test]
fn what_needs_no_thought_gets_none() {
    let scene = Scene::new(settings(), vec![says("It is open.")]);
    scene.types("Open Paint!");
    let did = scene.did_until("finish true");
    assert_eq!(did, ["wants \"Open Paint!\"", "title Open Paint", "open paint", "finish true"]);
    scene.types("minimize everything");
    scene.did_until("minimize all");
    assert!(lock(&scene.world.heard).is_empty());
    scene.types("is it open?");
    scene.did_until("finish false");
    assert_eq!(lock(&scene.world.heard)[0], "What was before:\nThe person: Open Paint!\nYou did: Open Paint!");
}

#[test]
fn what_does_not_work_by_itself_gets_a_thought() {
    let scene = Scene::new(settings(), vec![acts("Open Paint", &["Photopea"], true)]);
    *lock(&scene.world.fails) = Some("open paint");
    scene.types("open paint");
    let did = scene.did_until("finish true");
    assert_eq!(did[2..], ["look", "title Open Paint", "click Photopea", "finish true"]);
    assert_eq!(
        lock(&scene.world.heard)[1..3],
        ["(LightTravel has tried “open paint” by itself. 1. Not done: open paint.)", "open paint"]
    );
}

#[test]
fn a_sentence_is_heard_understood_and_done() {
    let scene = heard(settings(), vec![acts("Circle", &["Brush"], true)]);
    let line = scene.line(1);
    assert_eq!(line.setup["setup"]["model"], "models/gemini-transcribe-live-1");
    scene.pauses(1.0);
    scene.speaks(20);
    line.drafts("Draw a");
    scene.pauses(0.5);
    line.drafts("Draw a circle.");
    scene.pauses(0.5);
    let did = scene.did_until("finish true");
    assert_eq!(did, ["wants \"\"", "look", "wants \"Draw a circle.\"", "title Circle", "click Brush", "finish true"]);
    assert_eq!(scene.world.warmed.load(SeqCst), 1);
    scene.until_state("LISTENING");
    // The line hears on for a while, because it loses words when it is cut too early.
    assert!(!lock(&line.sent).iter().any(|sent| sent == live::ENDS));
    scene.pauses(20.0);
    let sent = scene.sentence(&line);
    assert_eq!((sent[0].as_str(), sent.last().unwrap().as_str()), (live::BEGINS, live::ENDS));
    assert!((80..=95).contains(&sent.len()), "nothing goes out while nobody speaks: {}", sent.len());
    line.hears("Draw a circle.");
    line.says(json!({"voiceActivity": {"type": "ACTIVITY_END"}}));
    scene.speaks(10);
    scene.until("the next sentence", |_| lock(&line.sent).first().is_some_and(|first| first == live::BEGINS));
    assert_eq!(lock(&scene.world.did).len(), 0, "nothing is done twice");
}

#[test]
fn whoever_pauses_in_a_sentence_is_not_interrupted() {
    let scene = heard(
        settings(),
        vec![
            acts("A circle", &["Circle"], true),
            says("Of what?"),
            acts("Both", &["Both"], true),
            says("Canberra."),
            says("It rains."),
        ],
    );
    let line = scene.line(1);
    // It has an idea already, and nobody sees that, because they go on.
    scene.speaks(20);
    line.drafts("Draw a circle.");
    scene.pauses(0.7);
    scene.thinks_about("Draw a circle.");
    scene.until_state("LISTENING");
    scene.speaks(20);
    line.drafts("Draw a circle. What is the capital?");
    scene.pauses(1.2);
    scene.thinks_about("Draw a circle. What is the capital?");
    scene.speaks(20);
    line.drafts("Draw a circle and a house.");
    scene.pauses(1.0);
    let did = scene.did_until("finish true");
    assert!(did.contains(&"click Both".to_owned()) && !did.contains(&"click Circle".to_owned()), "{did:?}");
    assert!(did.contains(&"made-up takes it back".to_owned()), "it has never said what nobody has seen: {did:?}");
    assert_eq!(scene.wrote(), "");
    // What was done does not come again, and what comes after it does.
    scene.speaks(20);
    line.drafts("Draw a circle and a house. And what is the capital of Australia?");
    scene.pauses(1.0);
    scene.thinks_about("And what is the capital of Australia?");
    scene.pauses(0.2);
    assert_eq!(scene.wrote(), "", "nobody wants to read while they may go on");
    scene.pauses(0.4);
    scene.until("the answer", |_| scene.wrote() == "Canberra.");
}

#[test]
fn whoever_says_good_night_gets_an_answer() {
    let scene = heard(settings(), vec![says("Good night!")]);
    scene.speaks(20);
    scene.line(1).drafts("Good night.");
    scene.pauses(1.5);
    scene.until("the answer", |_| scene.wrote() == "Good night!");
    assert_eq!(*lock(&scene.world.judged), ["They say: “Good night.”"]);
    scene.until_state("LISTENING");
    let is_theirs = |c: &Command| matches!(c, Command::Status { detail, .. } if detail.contains("night"));
    assert!(!lock(&scene.world.seen).iter().any(is_theirs), "their words stand nowhere in the bar");
}

#[test]
fn half_a_sentence_gets_time() {
    let scene = heard(
        settings(),
        vec![says("What shall I do?"), acts("Find it", &["Andrew"], true), says("What shall I send him?")],
    );
    // The second one is wrong, but a full stop stands behind that sentence.
    lock(&scene.world.whom).extend(["breaks_off", "breaks_off", "breaks_off"]);
    let line = scene.line(1);
    scene.speaks(20);
    line.drafts("I want you to");
    scene.pauses(2.0);
    assert!(lock(&scene.world.heard).is_empty(), "nobody has to think about that yet");
    scene.pauses(0.5);
    scene.thinks_about("I want you to");
    scene.pauses(0.5);
    scene.speaks(20);
    line.drafts("I want you to find the mail from Andrew.");
    scene.pauses(1.0);
    let did = scene.did_until("finish true");
    assert!(did.contains(&"click Andrew".to_owned()), "all of it was heard once more: {did:?}");
    assert_eq!(scene.wrote(), "", "and nobody has interrupted them");
    // But when nothing more comes, it asks for the rest.
    scene.speaks(20);
    line.drafts("I want you to find the mail from Andrew. And send him the");
    scene.pauses(3.0);
    scene.thinks_about("And send him the");
    assert_eq!(scene.wrote(), "");
    scene.pauses(1.0);
    scene.until("the question", |_| scene.wrote() == "What shall I send him?");
}

#[test]
fn an_answer_to_its_question_is_for_it() {
    let scene = heard(settings(), vec![says("Which Andrew?"), says("Done."), says("Yes.")]);
    lock(&scene.world.whom).extend(["for_it", "for_somebody_else"]);
    let line = scene.line(1);
    scene.speaks(20);
    line.drafts("Write to Andrew.");
    scene.pauses(1.5);
    scene.until("the question", |_| scene.wrote() == "Which Andrew?");
    scene.speaks(20);
    line.drafts("Write to Andrew. Andrew Hanly.");
    scene.pauses(1.5);
    scene.until("that it goes on", |_| scene.wrote() == "Which Andrew?Done.");
    assert_eq!(lock(&scene.world.judged).len(), 1, "nobody has to ask whom that was for");
    // And then nothing is asked any more.
    scene.speaks(20);
    line.drafts("Write to Andrew. Andrew Hanly. Dinner is ready!");
    scene.pauses(1.5);
    scene.knows(1, "Others");
    scene.until_state("LISTENING");
    assert_eq!(scene.wrote(), "Which Andrew?Done.");
}

#[test]
fn nobody_is_interrupted_who_tells_what_they_think() {
    let scene = heard(settings(), vec![says("Oh."), says("I see."), says("I am sorry.")]);
    lock(&scene.world.whom).extend(["only_a_remark", "only_a_remark", "only_a_remark"]);
    let line = scene.line(1);
    let mut all = String::new();
    for (i, more) in ["It is not smart.", "It does not listen.", "Others are better."].iter().enumerate() {
        scene.speaks(20);
        all = format!("{all} {more}").trim().to_owned();
        line.drafts(&all);
        scene.pauses(2.2);
        scene.knows(i + 1, "Remark");
        assert_eq!(scene.wrote(), "", "they may have more to say");
    }
    scene.pauses(1.0);
    scene.until("one answer to all of it", |_| scene.wrote() == "I am sorry.");
}

#[test]
fn what_is_for_somebody_else_gets_no_answer() {
    let scene = heard(settings(), vec![says("I do not eat."), acts("The letter", &["Letter"], true)]);
    lock(&scene.world.whom).push_back("for_somebody_else");
    let line = scene.line(1);
    scene.speaks(20);
    line.drafts("No mum, I am eating later.");
    scene.pauses(1.0);
    scene.knows(1, "Others");
    // What comes next stands for itself, and nobody believes that LightTravel has said something.
    scene.speaks(20);
    line.drafts("No mum, I am eating later. Show me the letter to Ana.");
    scene.pauses(1.0);
    scene.did_until("finish true");
    assert_eq!(scene.wrote(), "");
    let heard = lock(&scene.world.heard).clone();
    assert!(heard.contains(&"What was before:\nThe person: No mum, I am eating later.".to_owned()), "{heard:?}");
    assert!(heard.contains(&"Show me the letter to Ana.".to_owned()), "{heard:?}");
}

#[test]
fn what_needs_no_thought_does_not_wait_for_the_rest() {
    let scene = heard(settings(), vec![acts("A circle", &["Circle"], true)]);
    let line = scene.line(1);
    scene.speaks(20);
    line.drafts("Open Paint.");
    scene.pauses(0.7);
    assert_eq!(scene.did_until("finish true").last().unwrap(), "finish true");
    scene.speaks(20);
    line.drafts("Open Paint and draw a circle.");
    scene.pauses(1.0);
    scene.did_until("click Circle");
    let heard = lock(&scene.world.heard).join("\n");
    assert!(heard.contains("You did: Open Paint.\n"), "{heard}");
    assert!(heard.contains("\nand draw a circle.") && !heard.contains("\nOpen Paint"), "{heard}");
}

/// The quick one says that this is too hard for it.
fn hard(about: &'static str) -> Thinks {
    calls("take_time", json!({"about": about}))
}

/// What the bar says that it is at.
fn shown(scene: &Scene) -> Vec<String> {
    let seen = lock(&scene.world.seen);
    let mut shown: Vec<_> = seen
        .iter()
        .filter_map(|c| match c {
            Command::Status { state, detail } if state == "ACTING" => Some(detail.clone()),
            _ => None,
        })
        .collect();
    shown.dedup();
    shown
}

#[test]
fn what_is_hard_goes_to_one_that_takes_its_time() {
    let scene = Scene::new(settings(), vec![hard("Draw a cow"), acts("Save", &["Save"], true)]);
    lock(&scene.world.deep_thoughts).push_back(Box::new(|tell| {
        tell(Said::Ponders("Planning the outline".into()));
        acts("Cow", &["Brush", "Black"], true)(tell)
    }));
    scene.types("draw a cow");
    let did = scene.did_until("finish true");
    let all =
        ["wants \"draw a cow\"", "look", "title Draw a cow", "title Cow", "click Brush", "click Black", "finish true"];
    assert_eq!(did, all, "one look is enough for both");
    assert_eq!(*lock(&scene.world.deep_heard), ["Screenshot", "draw a cow", "Finished."]);
    let records = lock(&scene.world.records).join("\n");
    for part in [
        "They say: draw a cow\nmade-up: take_time {",
        "\nmade-up, high: act {\"about\":\"Cow\"",
        "\n  Finished.\n  Done",
    ] {
        assert!(records.contains(part), "{part}: {records}");
    }
    scene.until_state("READY");
    assert_eq!(shown(&scene), ["", "Draw a cow", "Planning the outline", "Cow"]);
    // Both know what the other one has done.
    scene.types("save it");
    scene.did_until("finish true");
    let before = "What was before:\nThe person: draw a cow\nYou did: Cow";
    assert!(lock(&scene.world.heard).contains(&before.to_owned()));
    lock(&scene.world.thoughts).push_back(hard("Another cow"));
    lock(&scene.world.deep_thoughts).push_back(says("Here it is."));
    scene.types("and another one");
    scene.until("the answer", |_| scene.wrote() == "Here it is.");
    let meanwhile = "Meanwhile:\nThe person: save it\nYou did: Save".to_owned();
    let heard = lock(&scene.world.deep_heard).clone();
    assert!(heard.contains(&meanwhile), "it was there when the cow was drawn");
    assert_eq!(heard.iter().filter(|heard| *heard == "Screenshot").count(), 2, "one picture for each request");
}

#[test]
fn a_question_gets_an_answer_and_no_thoughts() {
    let thinks: Thinks = Box::new(|tell| {
        tell(Said::Ponders("Checking what the user complains about".into()));
        says("Two.")(tell)
    });
    let scene = Scene::new(settings(), vec![thinks]);
    scene.types("how many mails are there?");
    scene.until("the answer", |_| scene.wrote() == "Two.");
    scene.until_state("READY");
    assert_eq!(shown(&scene), [""]);
}

#[test]
fn it_takes_its_time_only_once_they_have_finished() {
    let scene = heard(settings(), vec![hard("A cow"), hard("A brown cow")]);
    lock(&scene.world.deep_thoughts).push_back(acts("Brown cow", &["Brown"], true));
    let line = scene.line(1);
    scene.speaks(20);
    line.drafts("Draw a cow.");
    scene.pauses(0.6);
    scene.thinks_about("Draw a cow.");
    scene.speaks(20);
    line.drafts("Draw a cow. A brown one.");
    scene.pauses(0.6);
    scene.thinks_about("Draw a cow. A brown one.");
    assert!(lock(&scene.world.deep_heard).is_empty(), "that costs more, and they may still go on");
    scene.pauses(0.6);
    let did = scene.did_until("finish true");
    assert!(did.contains(&"click Brown".to_owned()), "{did:?}");
    assert!(lock(&scene.world.deep_heard).contains(&"Draw a cow. A brown one.".to_owned()));
}

#[test]
fn a_remark_does_not_stop_its_hand() {
    let scene = heard(settings(), vec![slowly("Write", 60), acts("Then", &["Sun"], true)]);
    lock(&scene.world.asides).extend(["ignore", "queue"]);
    let line = scene.line(1);
    scene.speaks(20);
    line.drafts("Write a book.");
    scene.pauses(1.0);
    scene.did_until("click 0");
    scene.speaks(20);
    line.drafts("Write a book. Wow, look at that.");
    scene.pauses(1.0);
    scene.until("the remark", |world| lock(&world.overheard).len() == 1);
    scene.speaks(20);
    line.drafts("Write a book. Wow, look at that. And then add a sun.");
    scene.pauses(1.0);
    let did = scene.did_until("finish true");
    let at = |what: &str| did.iter().position(|did| did == what).unwrap_or_else(|| panic!("{what}: {did:?}"));
    assert!(at("click 59") < at("click Sun"), "first what it was at, and then the rest");
    assert!(
        did.contains(&"wants more \"And then add a sun.\"".to_owned()) && !did.iter().any(|did| did.contains("Wow"))
    );
    let overheard = lock(&scene.world.overheard).join("\n");
    assert!(
        overheard.contains("They have asked: “Write a book.”\nMeanwhile they say: “Wow, look at that.”"),
        "{overheard}"
    );
    assert!(!lock(&scene.world.heard).iter().any(|heard| heard.contains("Wow")));
}

#[test]
fn what_they_say_at_the_very_end_is_not_lost() {
    let scene = heard(settings(), vec![acts("Paint", &["Paint"], true), acts("Red", &["Red"], true)]);
    let line = scene.line(1);
    scene.speaks(20);
    line.drafts("Show me Paint.");
    // Its request is over before anybody has judged the next words.
    let (go, wait) = std::sync::mpsc::channel::<()>();
    lock(&scene.world.thoughts).push_front(Box::new(move |tell| {
        tell(Said::Begins);
        tell(Said::Step(0, 0, json!({"do": "click", "target": "Start"})));
        wait.recv_timeout(PATIENCE).unwrap();
        acts("Start", &["Start"], true)(tell)
    }));
    scene.pauses(1.0);
    scene.did_until("click Start");
    scene.speaks(20);
    line.drafts("Show me Paint. Take the red one.");
    scene.pauses(1.0);
    go.send(()).unwrap();
    scene.until("the red one", |world| lock(&world.heard).iter().any(|heard| heard.contains("Take the red one.")));
}

#[test]
fn more_words_go_to_what_is_being_done() {
    let scene = heard(settings(), vec![slowly("Write", 40), acts("To Marta", &["Marta"], true)]);
    let line = scene.line(1);
    scene.speaks(20);
    line.drafts("Write to Andrew.");
    scene.pauses(1.0);
    scene.did_until("click 0");
    scene.speaks(20);
    line.drafts("Write to Andrew. No, to Marta.");
    scene.pauses(1.0);
    let did = scene.did_until("finish true");
    assert!(
        did.contains(&"wants more \"No, to Marta.\"".to_owned()) && did.contains(&"click Marta".to_owned()),
        "{did:?}"
    );
    assert!(!did.contains(&"click 39".to_owned()), "the other steps do not count any more");
    scene.speaks(5);
    line.drafts("Write to Andrew. No, to Marta. Stop!");
    scene.until_state("LISTENING");
}

#[test]
fn stop_is_heard_in_the_middle_of_everything() {
    let scene = heard(settings(), vec![slowly("Write", 400)]);
    let line = scene.line(1);
    scene.speaks(20);
    line.drafts("Write a book.");
    scene.pauses(1.0);
    scene.did_until("click 0");
    scene.speaks(5);
    line.drafts("Write a book. Stop.");
    scene.did_until("halt");
    scene.until_state("LISTENING");
}

#[test]
fn a_new_sentence_waits_until_the_last_one_is_written_down() {
    let scene = heard(settings(), vec![says("Yes."), says("No.")]);
    let line = scene.line(1);
    scene.speaks(20);
    scene.pauses(3.0);
    scene.sentence(&line);
    scene.speaks(20);
    scene.pauses(1.0);
    scene.until_state("LISTENING");
    assert!(lock(&line.sent).is_empty(), "or Google would lose it");
    line.hears("Is it raining?");
    line.says(json!({"voiceActivity": {"type": "ACTIVITY_END"}}));
    scene.until("the rest", |_| lock(&line.sent).first().is_some_and(|first| first == live::BEGINS));
    line.drafts("And tomorrow?");
    scene.pauses(1.0);
    scene.thinks_about("Is it raining? And tomorrow?");
}

#[test]
fn the_light_follows_voices_and_no_noise() {
    let scene = heard(Settings { talks: true, ..settings() }, vec![]);
    let levels = || -> Vec<f64> {
        let seen = lock(&scene.world.seen);
        seen.iter().filter_map(|c| if let Command::AudioLevel { level } = c { Some(*level) } else { None }).collect()
    };
    let hears = |level: f64| scene.door.send(News::Heard(Ear::Sound(vec![0; 4], level))).unwrap();
    for level in [0.004, 0.012, 0.3, 0.004, 0.006] {
        hears(level); // the room, and somebody who puts a cup on the table
    }
    scene.speaks(20);
    scene.pauses(1.0);
    scene.sentence(&scene.line(1));
    scene.until("silence", |_| levels().last() == Some(&0.0));
    assert_eq!(levels(), [0.3, 0.003, 0.0], "from the first word to the end of the last one");
    scene.line(1).says(json!({"serverContent": {"modelTurn": {"parts": [{"inlineData": {"data": "AAE="}}]}}}));
    scene.until_state("SPEAKING");
    hears(0.0);
    scene.until("its own voice", |_| levels().last() == Some(&0.7));
}

#[test]
fn the_last_draft_counts_when_the_whole_sentence_never_comes() {
    let scene = heard(settings(), vec![says("Yes.")]);
    let line = scene.line(1);
    for (draft, answer) in [("Is it raining", "Yes."), ("And tomorrow", "Yes.?")] {
        scene.speaks(10);
        scene.pauses(3.0);
        scene.sentence(&line);
        line.drafts(draft);
        line.says(json!({"voiceActivity": {"type": "ACTIVITY_END"}}));
        scene.until(draft, |_| scene.wrote() == answer);
        scene.until_state("LISTENING");
    }
    // Only a noise, and a hum. The next real words are the only ones that anybody thinks about.
    scene.speaks(10);
    scene.pauses(3.0);
    scene.sentence(&line);
    line.says(json!({"voiceActivity": {"type": "ACTIVITY_END"}}));
    line.hears("Hmm...");
    line.hears("Thanks");
    scene.until("thanks", |_| scene.wrote() == "Yes.??");
}

#[test]
fn a_line_that_breaks_hears_it_all_once_more() {
    let scene = heard(settings(), vec![says("Yes.")]);
    let first = scene.line(1);
    first.breaks("1000 bye"); // nobody has said anything, so nobody notices
    scene.speaks(20);
    scene.pauses(3.0);
    let second = scene.line(2);
    let sent = scene.sentence(&second);
    second.breaks("1006 ");
    let third = scene.line(3);
    assert_eq!(scene.sentence(&third), sent);
    third.hears("Is it raining?");
    scene.until("an answer", |_| scene.wrote() == "Yes.");
    // A key that is not good any more is said once, and not tried again.
    scene.speaks(20);
    scene.pauses(3.0);
    scene.sentence(&third);
    third.breaks("401 UNAUTHENTICATED \"your key\"");
    scene.until("the reason", |_| scene.wrote().contains("does not know your key"));
    assert_eq!(lock(&scene.world.lines).len(), 3);
}

#[test]
fn more_words_change_what_is_being_done() {
    let scene = Scene::new(settings(), vec![ponders(), acts("Write to Marta", &["Marta"], true)]);
    scene.types("write to Andrew");
    scene.did_until("look");
    scene.types("no, to Marta");
    let did = scene.did_until("finish true");
    assert_eq!(did, ["wants more \"no, to Marta\"", "title Write to Marta", "click Marta", "finish true"]);
    assert_eq!(lock(&scene.world.heard).last().unwrap(), "Finished.");
}

#[test]
fn stop_means_now() {
    let ends: [fn(&Scene); 4] = [
        |scene| scene.types("Stop!"),
        |scene| scene.presses(Event::DriveStop),
        |scene| scene.presses(Event::StopAction),
        |scene| scene.door.send(News::Escaped).unwrap(),
    ];
    for end in ends {
        let scene = Scene::new(settings(), vec![ponders(), says("Yes.")]);
        scene.types("write a book");
        scene.did_until("look");
        end(&scene);
        scene.did_until("halt");
        scene.until_state("READY");
        scene.types("are you there?");
        scene.until("the next answer", |_| scene.wrote() == "Yes.");
    }
}

#[test]
fn it_talks_when_they_want_that() {
    let scene = heard(
        Settings { talks: true, ..settings() },
        vec![says("Two from Marta."), acts("Close it", &["Close"], true)],
    );
    let line = scene.line(1);
    assert_eq!(line.setup["setup"]["model"], "models/gemini-live-1");
    scene.speaks(20);
    scene.pauses(1.0);
    scene.sentence(&line);
    line.hears("Do I have new");
    line.hears(" mails?");
    line.says(json!({"toolCall": {"functionCalls": [{"id": "a", "name": "do", "args": {"request": "Are there new mails?"}}]}}));
    scene.until("the answer", |_| lock(&line.sent).len() == 1);
    let answer: Value = serde_json::from_str(&std::mem::take(&mut *lock(&line.sent))[0]).unwrap();
    let answer = &answer["toolResponse"]["functionResponses"][0];
    assert_eq!((&answer["id"], &answer["response"]["result"]), (&json!("a"), &json!("Two from Marta.")));
    assert_eq!(answer["scheduling"], "WHEN_IDLE");
    assert_eq!(
        scene.did_until("finish false")[0],
        "wants \"Do I have new mails?\"",
        "only their own words are their yes"
    );
    assert_eq!(scene.wrote(), "", "it is said, and not written as well");
    // It says that, until somebody speaks.
    line.says(json!({"serverContent": {"modelTurn": {"parts": [{"inlineData": {"data": "AAE="}}]}}}));
    scene.until_state("SPEAKING");
    assert_eq!(*lock(&scene.world.played), [0, 1]);
    scene.speaks(20);
    scene.until_state("LISTENING");
    assert!(!scene.world.plays.load(SeqCst));
    // And back to writing, on another line.
    scene.presses(Event::ToggleTalk);
    assert_eq!(scene.line(2).setup["setup"]["model"], "models/gemini-transcribe-live-1");
    assert!(lock(&scene.world.seen).contains(&Command::Talks { on: false }));
}

#[test]
fn an_ai_app_gets_what_they_say() {
    let scene = heard(settings(), vec![says("It is me.")]);
    let says = |words: &str| lock(&scene.world.says).as_ref().unwrap()(words);
    scene.world.has_partner.store(true, SeqCst);
    scene.types("draw a house");
    scene.speaks(20);
    scene.line(1).drafts("with a red roof");
    scene.pauses(2.0);
    let did = scene.did_until("passes on \"with a red roof\" for \"with a red roof\"");
    assert_eq!(did.len(), 2, "and nobody looks at the screen for it: {did:?}");
    assert_eq!(did[0], "passes on \"draw a house\" for \"draw a house\"");
    assert_eq!(scene.world.warmed.load(SeqCst), 0, "nobody else has to think");
    assert!(!says("Done."), "it writes, so the bar has to show it");
    scene.until_state("LISTENING");
    // As soon as that app has gone, LightTravel thinks for itself again.
    scene.world.has_partner.store(false, SeqCst);
    scene.types("who are you?");
    scene.until("its own answer", |_| scene.wrote() == "It is me.");
}

#[test]
fn it_says_aloud_what_an_ai_app_has_to_say() {
    let scene = heard(Settings { talks: true, ..settings() }, vec![]);
    let says = |words: &str| lock(&scene.world.says).as_ref().unwrap()(words);
    scene.world.has_partner.store(true, SeqCst);
    let line = scene.line(1);
    let result = |words: &str, call: &str| {
        scene.until(words, |_| lock(&line.sent).last().is_some_and(|last| last.contains(words)));
        let answer: Value = serde_json::from_str(&lock(&line.sent).pop().unwrap()).unwrap();
        assert_eq!(answer["toolResponse"]["functionResponses"][0]["id"], call);
    };
    let wants = |call: &str| {
        scene.speaks(20);
        scene.pauses(1.0);
        scene.sentence(&line);
        line.hears("Open, uh, Paint");
        let call = json!({"id": call, "name": "do", "args": {"request": "Open Paint"}});
        line.says(json!({"toolCall": {"functionCalls": [call]}}));
        scene.did_until("passes on \"Open Paint\" for \"Open, uh, Paint\"");
    };
    wants("a");
    assert!(says("Paint is open."));
    result("Paint is open.", "a");
    wants("b");
    assert!(says(""));
    result("they have seen it", "b");
    wants("c");
    scene.presses(Event::DriveStop);
    result("has stopped it", "c");
    assert!(says("What now?"), "nobody has asked for that, so it is written");
    scene.until("the question", |_| scene.wrote() == "What now?");
}

#[test]
fn it_hears_nobody_without_their_yes() {
    let scene = Scene::new(Settings { may_hear: false, ..settings() }, vec![]);
    scene.presses(Event::ToggleMic);
    let asks = |c: &Command| matches!(c, Command::ApprovalRequest { id, .. } if id == "microphone");
    scene.until("the question", |world| lock(&world.seen).iter().any(asks));
    assert!(lock(&scene.world.tells).is_none() && lock(&scene.world.lines).is_empty());
    scene.presses(Event::ApprovalResponse { id: "microphone".into(), approved: false });
    scene.presses(Event::ApprovalResponse { id: "microphone".into(), approved: true });
    scene.until_state("LISTENING");
    for (settings, says) in [
        (Settings { gemini_key: String::new(), claude_key: "made-up".into(), ..settings() }, "needs a key from Google"),
        (Settings { text_only: true, ..settings() }, "Voice is off"),
    ] {
        let scene = Scene::new(settings, vec![]);
        scene.presses(Event::ToggleMic);
        scene.until(says, |_| scene.wrote().contains(says));
        assert!(lock(&scene.world.tells).is_none());
    }
}

#[test]
fn another_model_helps_out() {
    let no: fn() -> Thinks = || Box::new(|_| Err(Trouble::Limit("no credits".into())));
    let both = Settings { claude_key: "made-up".into(), ..settings() };
    let scene = Scene::new(both, vec![no(), says("Yes."), says("Still."), no()]);
    scene.types("is it raining?");
    scene.until("the other one", |_| scene.wrote() == "Yes.");
    scene.until_state("READY");
    scene.types("and now?");
    scene.until("the other one again", |_| scene.wrote() == "Yes.Still.");
    scene.until_state("READY");
    scene.types("and now?");
    scene.until("what is wrong", |_| scene.wrote().contains("The limit of your key is reached"));
}

#[test]
fn what_was_begun_aloud_ends_without_a_word_when_they_write_again() {
    let thoughts = vec![slowly("Tidy up", 40), calls("seen", json!({}))];
    let scene = heard(Settings { talks: true, ..settings() }, thoughts);
    let tidy_up = json!({"id": "a", "name": "do", "args": {"request": "Tidy up"}});
    scene.line(1).says(json!({"toolCall": {"functionCalls": [tidy_up]}}));
    scene.did_until("click 2");
    scene.presses(Event::ToggleTalk);
    scene.did_until("finish true");
    scene.until("the end", |world| {
        let is_through = |c: &Command| *c == Command::Status { state: "LISTENING".into(), detail: String::new() };
        lock(&world.seen).last().is_some_and(is_through)
    });
    assert_eq!(scene.wrote(), "", "they see that it is done");
}

#[test]
fn they_hear_once_that_a_key_has_run_out() {
    let no: fn(Trouble) -> Thinks = |why| Box::new(|_| Err(why));
    let both = Settings { claude_key: "made-up".into(), ..settings() };
    let thoughts = vec![no(Trouble::Spent), says("Which street?"), says("It is dry."), says("Yes.")];
    let scene = Scene::new(both, thoughts);
    scene.types("is it raining there?");
    scene.until("the question", |_| scene.wrote() == "Which street?");
    scene.until_state("READY");
    scene.types("mine");
    // A question has to be answered first, so it comes below the next answer.
    let notice = "It is dry.\n\nThe credit of your key for Claude is used up, so another model thinks for me now.";
    scene.until("the notice", |_| scene.wrote().contains(notice));
    scene.until_state("READY");
    scene.types("and now?");
    scene.until("only the answer", |_| scene.wrote().ends_with("“Change key”.Yes."));
}

#[test]
fn other_ears_help_out_as_well() {
    let scene = heard(Settings { claude_key: "made-up".into(), ..settings() }, vec![says("Hello, mum!"), says("Yes.")]);
    lock(&scene.world.whom).extend(["no key", "for_somebody_else"]);
    let line = scene.line(1);
    scene.speaks(20);
    line.drafts("Hello, mum.");
    scene.pauses(1.5);
    scene.knows(1, "Others");
    assert_eq!((lock(&scene.world.judged).len(), scene.wrote().as_str()), (2, ""));
    // And nobody asks the first one again and again.
    scene.speaks(20);
    line.drafts("Hello, mum. Is it raining?");
    scene.pauses(1.5);
    scene.until("the answer", |_| scene.wrote() == "Yes.");
    assert_eq!(lock(&scene.world.judged).len(), 3);
}

#[test]
fn a_conversation_that_is_not_understood_begins_anew() {
    let no: fn() -> Thinks = || Box::new(|_| Err(Trouble::Senseless("400".into())));
    let scene = Scene::new(settings(), vec![acts("Save it", &["Save"], false), no(), says("It is saved.")]);
    scene.types("save it");
    scene.until("the answer", |_| scene.wrote() == "It is saved.");
    let heard = lock(&scene.world.heard).join("\n");
    assert!(
        heard.ends_with("(Some of this is done already. Look at the screen, and go on from there.)\nsave it"),
        "{heard}"
    );
    scene.until_state("READY");
    // But not for ever.
    let scene = Scene::new(settings(), vec![no(), no(), says("Never.")]);
    scene.types("save it");
    scene.until("what is wrong", |_| scene.wrote().contains("Please say it again."));
}

#[test]
fn what_a_model_can_call_makes_sense() {
    let names = |tools: &Value| -> Vec<String> {
        tools.as_array().unwrap().iter().map(|tool| tool["name"].as_str().unwrap().to_owned()).collect()
    };
    let (tools, more) = (tools(false), tools(true));
    assert_eq!(names(&tools), ["look", "act", "react", "show", "answer", "seen"]);
    assert_eq!(names(&more)[..6], names(&tools)[..]);
    assert_eq!(names(&more)[6], "take_time");
    let act = &tools[1]["inputSchema"];
    assert_eq!(act["required"], json!(["about", "steps", "finished"]));
    assert!(
        act["required"].as_array().unwrap().iter().all(|name| act["properties"][name.as_str().unwrap()].is_object())
    );
    assert!(tools[2]["inputSchema"]["properties"]["program"]["description"].as_str().unwrap().len() > 1000);
}
