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
use crate::errands::tools;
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
    lines: Mutex<Vec<Arc<Wire>>>,
    tells: Mutex<Option<Hears>>,
    played: Mutex<Vec<u8>>,
    plays: AtomicBool,
    warmed: AtomicU32,
    /// An AI app works with them through the bar.
    has_partner: AtomicBool,
    says: Mutex<Option<Says>>,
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
}

struct Model(Arc<World>);

impl Mind for Model {
    fn hear(&mut self, parts: Vec<Part>) {
        let words = parts.into_iter().filter_map(|part| if let Part::Words(words) = part { Some(words) } else { None });
        lock(&self.0.heard).extend(words);
    }
    fn learn(&mut self, outcomes: Vec<Outcome>, more: Vec<Part>) {
        outcomes.into_iter().for_each(|outcome| self.hear(outcome.parts));
        self.hear(more);
    }
    fn think(&mut self, tell: &mut dyn FnMut(Said) -> bool) -> Result<Thought, Trouble> {
        let thinks = lock(&self.0.thoughts).pop_front();
        thinks.unwrap_or_else(|| says("?"))(tell)
    }
    fn tidy(&mut self) {}
    fn name(&self) -> &str {
        "made-up"
    }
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
                let one = || Box::new(Model(model.clone())) as Box<dyn Mind>;
                (0..usize::from(!settings.claude_key.is_empty()) + 1).map(|_| one()).collect()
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

    /// Somebody says something for so many blocks of 40 ms, in a quiet room.
    fn speaks(&self, blocks: usize) {
        for i in 0..blocks + 10 {
            let level = if i < blocks { 0.3 } else { 0.003 };
            self.door.send(News::Heard(Ear::Sound(vec![i as u8; 4], level))).unwrap();
        }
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
    assert_eq!(lock(&scene.world.heard)[1], "(LightTravel has just done this for them: Open Paint!)");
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
    scene.speaks(20);
    let sent = scene.sentence(&line);
    assert_eq!((sent[0].as_str(), sent.last().unwrap().as_str()), (live::BEGINS, live::ENDS));
    assert!((20..=30).contains(&sent.len()), "nothing goes out while nobody speaks: {}", sent.len());
    assert_eq!(scene.world.warmed.load(SeqCst), 1);
    line.says(json!({"serverContent": {"interimInputTranscription": {"text": "Draw a"}}}));
    line.hears("Draw a circle.");
    line.says(json!({"voiceActivity": {"type": "ACTIVITY_END"}}));
    let did = scene.did_until("finish true");
    assert_eq!(did, ["wants \"\"", "look", "wants \"Draw a circle.\"", "title Circle", "click Brush", "finish true"]);
    scene.until_state("LISTENING");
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
        scene.sentence(&line);
        line.says(json!({"serverContent": {"interimInputTranscription": {"text": draft}}}));
        line.says(json!({"voiceActivity": {"type": "ACTIVITY_END"}}));
        scene.until(draft, |_| scene.wrote() == answer);
        scene.until_state("LISTENING");
    }
    // Only a noise, and a hum. The next real words are the only ones that anybody thinks about.
    scene.speaks(10);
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
    let second = scene.line(2);
    let sent = scene.sentence(&second);
    second.breaks("1006 ");
    let third = scene.line(3);
    assert_eq!(scene.sentence(&third), sent);
    third.hears("Is it raining?");
    scene.until("an answer", |_| scene.wrote() == "Yes.");
    // A key that is not good any more is said once, and not tried again.
    scene.speaks(20);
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
    scene.line(1).hears("with a red roof");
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
    let tools = tools();
    let names: Vec<_> = tools.as_array().unwrap().iter().map(|tool| tool["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["look", "act", "react", "show"]);
    let act = &tools[1]["inputSchema"];
    assert_eq!(act["required"], json!(["about", "steps", "finished"]));
    assert!(
        act["required"].as_array().unwrap().iter().all(|name| act["properties"][name.as_str().unwrap()].is_object())
    );
    assert!(tools[2]["inputSchema"]["properties"]["program"]["description"].as_str().unwrap().len() > 1000);
}
