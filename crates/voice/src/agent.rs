// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The assistant itself: it hears or reads what the person wants, has it done, and answers.
//!
//! It answers in one of two ways, and the person chooses which. Either it writes: then a model only writes down what they say,
//! and the one that works answers on the screen, where it is quiet. Or it talks: then a model that speaks has the
//! conversation, and passes on what has to be done.
//!
//! When the person works with an AI app through the bar, that app gets what they say, and this only hears and speaks for it.
//!
//! While they speak, every pause is weighed: a breath, or the end? LightTravel thinks ahead in it, and shows nothing until they
//! have finished. See turn.rs for how it knows.
//!
//! Everything that happens comes through one door and is worked off one after the other. So nothing in here has to be locked,
//! and nothing waits where it could not be stopped.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use lighttravel_bar::talk::{Command, Event};
use lighttravel_brain::{Aside, End, News as Tells, Used, Whom};
use lighttravel_eyes::{norm, now};
use lighttravel_policy::{STOP_WORDS, Simple, simple_request};
use lighttravel_settings::Settings;
use lighttravel_settings::log::note;
use serde_json::{Value, json};

use crate::around::Around;
use crate::errands::{Errands, Judged, Minds, Request, What, excuse, summary};
use crate::line::{In, Line};
use crate::live::{self, from_base64};
use crate::sound::{Ear, OpensSound, Silence, Sound};
use crate::speech::{BLOCK_S, Heard, LISTENS, Speech, TALKS, is_unfinished, is_whole};
use crate::turn::{
    ANSWERS, ASKS, FADES, LOOKS, NO_WORD, PASSES_ON, REMARKS, SLOW, Turn, WRITES, is_enough, is_the_same, patience,
};

const CONNECT_S: f64 = 12.0;
const WORDS_S: f64 = 1.5; // after a sentence, until its last words have to be there
const LONG_AGO_S: f64 = 8.0; // after that much quiet, they begin with something else
const SPOKEN_S: f64 = 0.1; // between two looks whether it still speaks
const TRIES: u32 = 3; // to get a sentence through on a line that breaks
const MICROPHONE: &str = "microphone"; // the number of the question whether LightTravel may hear the person
const SEEN: &str = "Done, and they have seen it."; // for the model that talks
/// What people say while they think, as norm() writes it.
const HUMS: [&str; 12] = ["hm", "hmm", "hum", "uh", "uhm", "um", "ah", "eh", "er", "oh", "mm", "mhm"];

pub enum News {
    Bar(Event),
    /// Escape was held.
    Escaped,
    /// 40 ms from the microphone, and how loud they are.
    Heard(Ear),
    Line(u64, In),
    Errand(u64, What),
    /// Whom they have said something to.
    Judged(Judged),
    /// What the AI app has to say that they work with.
    Says(String),
}

/// Opens a line with the key and the first message. The function hears what comes of it, on another thread.
pub type Dials = Box<dyn Fn(&str, String, Box<dyn Fn(In) + Send>) -> Arc<dyn Line> + Send>;

/// Where it hears and thinks. The tests have something else in its place.
pub struct Outside {
    pub dials: Dials,
    pub opens_sound: OpensSound,
    /// The models that think, for the keys and the choice in these settings.
    pub minds: Box<dyn Fn(&Settings) -> Minds + Send>,
    /// Somebody begins to speak, so a model is asked soon.
    pub warms_up: Box<dyn Fn() + Send>,
}

enum Phase {
    Nothing,
    Opening(f64, Arc<dyn Line>),
    Open(Arc<dyn Line>),
}

/// What is being done for the person.
struct Work {
    request: Arc<Request>,
    /// The number under which the model that talks waits for it.
    call: Option<String>,
    said: String,
    /// What it is about, and what it thinks about right now, in a few words.
    title: String,
    ponders: String,
    since: Instant,
    /// How long it took until something happened.
    first: Option<Duration>,
    /// Nothing when they have typed it.
    heard: Option<Said>,
    /// It is over, but they have not seen its answer yet.
    over: Option<(End, Used, bool)>,
}

/// What somebody has said out loud, and it was thought about before anybody knew whether that was all.
struct Said {
    /// As norm() writes it.
    plain: String,
    /// Everything from the beginning of their sentence, word for word.
    all: Vec<String>,
    /// They have finished.
    is_sure: bool,
    /// It takes so long that they want to know whether it goes on. Before that, the bar says nothing of a mere thought.
    is_slow: bool,
    /// They have seen something of it, so it cannot be forgotten any more.
    is_seen: bool,
    /// Whom they have said it to, once that is known.
    whom: Option<Whom>,
}

impl Said {
    /// Whether they wait for something to come of it, after so many seconds without a word.
    fn is_for_it(&self, quiet: f64) -> bool {
        match self.whom {
            Some(Whom::It) => true,
            Some(Whom::Remark) => quiet >= REMARKS,
            Some(Whom::Others) => false,
            // It was only half a sentence, and the rest of it does not come. Then anybody would ask for it.
            Some(Whom::Nobody) | None => quiet >= ASKS,
        }
    }

    fn is_shown(&self) -> bool {
        self.is_seen || self.is_slow
    }
}

impl Work {
    /// Nobody has seen anything of it, so they can still change their mind.
    fn is_only_a_thought(&self) -> bool {
        self.heard.as_ref().is_some_and(|heard| !heard.is_seen) && !self.request.has_begun()
    }
}

pub struct Agent {
    around: Around,
    settings: Settings,
    outside: Outside,
    errands: Errands,
    sound: Option<Box<dyn Sound>>,
    news: Receiver<News>,
    tell: Sender<News>,
    record: String,

    /// Whether the microphone is on.
    hears: bool,
    speech: Speech,
    /// What they say right now, for the model that only writes it down.
    turn: Turn,
    /// Seconds of sound since the microphone went on, and how many there were at their last sound.
    clock: f64,
    spoke: f64,
    /// It has looked at the screen in this pause.
    looked: bool,
    /// What they say while the last sentence is still being written down. Nothing would hear it now.
    waiting: Vec<String>,
    silence: Silence,
    /// When it has asked them something, in seconds of sound.
    asked: f64,
    /// How loud the bar thinks that somebody speaks, and what they say.
    level: f64,
    hearing: String,
    speaks: bool,

    phase: Phase,
    lines: u64,
    /// Of the conversation with the model that talks, so that another line can go on with it.
    handle: Option<String>,
    /// All that went out for the sentence that nobody has understood yet, for the case that the line breaks.
    sentence: Vec<String>,
    ended_at: Option<f64>,
    tries: u32,
    /// Google wants to close this line soon.
    leaves: bool,
    /// What they say, as far as it is known.
    words: String,

    work: Option<Work>,
    numbers: u64,
    /// The number under which the model that talks waits for what an AI app does.
    passed_on: Option<String>,
    /// Whether it says aloud what that AI app has to say.
    aloud: Arc<AtomicBool>,
    stopped: bool,
}

/// What the person is told when trying again is of no use.
fn fatal(words: &str) -> Option<&'static str> {
    let low = words.to_lowercase();
    let says = |tokens: &[&str]| tokens.iter().any(|token| low.contains(token));
    if says(&["api_key_invalid", "invalid api key", "api key not valid", "401", "unauthenticated"]) {
        Some("Google does not know your key any more, so I cannot hear you. You can still type.")
    } else if says(&["429", "quota", "resource_exhausted"]) {
        Some("The limit of your Google key is reached, so I cannot hear you for a while. You can still type.")
    } else if says(&["403", "permission_denied"]) {
        Some("Your Google key may not be used for this, so I cannot hear you. You can still type.")
    } else {
        None
    }
}

impl Work {
    fn plain(&self) -> &str {
        self.heard.as_ref().map_or("", |heard| &heard.plain)
    }

    /// What the bar says of it.
    fn about(&self) -> &str {
        if self.ponders.is_empty() { &self.title } else { &self.ponders }
    }
}

fn open(name: &str) -> Vec<Value> {
    vec![json!({"do": "open", "target": name})]
}

impl Agent {
    pub fn new(around: Around, settings: &Settings, outside: Outside) -> Agent {
        let (tell, news) = channel();
        let door = tell.clone();
        let told = move |number, what| _ = door.send(News::Errand(number, what));
        let door = tell.clone();
        let judge = move |judged| _ = door.send(News::Judged(judged));
        let (minds, desk, diary) = ((outside.minds)(settings), around.desk.clone(), around.diary.clone());
        let errands = Errands::new(minds, desk, diary, told, Box::new(judge));
        let record = around.diary.begin(&settings.brain_model, &settings.ears_model);
        let (aloud, door) = (Arc::new(AtomicBool::new(false)), tell.clone());
        let speaks = aloud.clone();
        let says = move |words: &str| speaks.load(SeqCst) && door.send(News::Says(words.to_owned())).is_ok();
        around.desk.on_say(Box::new(says));
        Agent {
            around,
            settings: settings.clone(),
            outside,
            errands,
            sound: None,
            news,
            tell,
            record,
            hears: false,
            speech: Speech::new(LISTENS),
            turn: Turn::default(),
            clock: 0.0,
            spoke: f64::NEG_INFINITY,
            looked: false,
            waiting: vec![],
            silence: Silence::default(),
            asked: f64::NEG_INFINITY,
            level: 0.0,
            hearing: String::new(),
            speaks: false,
            phase: Phase::Nothing,
            lines: 0,
            handle: None,
            sentence: vec![],
            ended_at: None,
            tries: 0,
            leaves: false,
            words: String::new(),
            work: None,
            numbers: 0,
            passed_on: None,
            aloud,
            stopped: false,
        }
    }

    /// Where everything goes that the assistant has to know.
    pub fn door(&self) -> Sender<News> {
        self.tell.clone()
    }

    /// Until the person closes it.
    pub fn run(mut self, early: Vec<Event>) {
        self.around.status("READY", "");
        self.around.bar.send(Command::Talks { on: self.settings.talks });
        self.around.bar.send(Command::MicState { active: false });
        if self.settings.voice_start && !self.settings.text_only {
            self.toggle_voice();
        }
        early.into_iter().for_each(|event| self.on_bar(event));
        while !self.stopped {
            let news = match self.next_look() {
                None => self.news.recv().map_err(|_| RecvTimeoutError::Disconnected),
                Some(at) => self.news.recv_timeout(Duration::from_secs_f64((at - now()).max(0.0))),
            };
            if let Ok(news) = news {
                self.on(news);
            }
            self.look();
        }
        self.hang_up();
        self.around.diary.end(&self.record, "completed");
        note("Session ended.");
    }

    fn on(&mut self, news: News) {
        match news {
            News::Bar(event) => self.on_bar(event),
            News::Escaped => self.stop_work(),
            News::Heard(Ear::Sound(sound, level)) => self.on_sound(sound, level),
            News::Heard(Ear::TurnedUp { was_off: true, .. }) => {
                self.around.notice("Your microphone was off in Windows. LightTravel has switched it on.");
            }
            News::Heard(Ear::TurnedUp { before, now, .. }) => self.around.notice(&format!(
                "Your microphone was at {before} % in Windows. LightTravel has turned it up to {now} %."
            )),
            News::Line(number, what) if number == self.lines => self.on_line(what),
            News::Line(..) => {} // one that was closed already
            News::Errand(number, what) => self.on_errand(number, what),
            News::Judged(Judged::Whom(request, whom)) => self.on_whom(&request, whom),
            News::Judged(Judged::Aside(request, words, aside)) => self.on_aside(&request, &words, aside),
            News::Says(words) => self.on_says(&words),
        }
    }

    /// When something happens that nobody tells: a time that is over.
    fn next_look(&self) -> Option<f64> {
        let opening = if let Phase::Opening(since, _) = &self.phase { Some(since + CONNECT_S) } else { None };
        let spoken = self.speaks.then(|| now() + SPOKEN_S);
        [opening, spoken, self.ended_at.map(|at| at + WORDS_S)].into_iter().flatten().reduce(f64::min)
    }

    fn look(&mut self) {
        let now = now();
        if self.speaks && self.sound.as_ref().is_none_or(|sound| !sound.is_playing()) {
            self.speaks = false;
            self.show_state();
        }
        if matches!(&self.phase, Phase::Opening(since, _) if now - since >= CONNECT_S) {
            self.on_gone("it took too long");
        }
        if self.ended_at.is_some_and(|at| now - at >= WORDS_S) {
            self.understood(); // there were none
            self.weigh();
            self.show_state();
        }
    }

    /// What it is doing right now, for the bar.
    fn show_state(&mut self) {
        self.aloud.store(self.talks_now(), SeqCst);
        self.hearing = self.their_words();
        let work = self.work.as_ref().filter(|work| work.heard.as_ref().is_none_or(Said::is_shown));
        let hearing = self.hearing.as_str();
        let (state, about) = match work {
            _ if self.speaks => ("SPEAKING", ""),
            Some(work) if hearing.is_empty() => ("ACTING", work.about()),
            Some(_) => ("ACTING", hearing),
            None if self.hears => ("LISTENING", hearing),
            None => ("READY", ""),
        };
        self.around.status(state, about);
    }

    /// What somebody says right now, as far as it is written down and nothing has come of it.
    fn their_words(&self) -> String {
        match self.settings.talks {
            _ if !self.hears || self.clock - self.turn.changed > FADES => String::new(),
            true => self.words.trim().to_owned(),
            false => self.turn.fresh(),
        }
    }

    /// The words stand in the bar while they are said. So everybody sees that they are heard, and how well.
    fn show_words(&mut self) {
        if self.hearing != self.their_words() {
            self.show_state();
        }
    }

    // --- what the person does ---------------------------------------------------------------

    fn on_bar(&mut self, event: Event) {
        match event {
            Event::Close => {
                self.stopped = true;
                self.stop_work();
            }
            Event::UserText { text } if self.passes_on(text.trim(), text.trim()) => self.show_state(),
            Event::UserText { text } if self.talks_now() && !text.trim().is_empty() => {
                self.words = text.trim().to_owned();
                self.say(live::text(text.trim()));
            }
            Event::UserText { text } => self.on_words(&text, false),
            Event::ToggleMic => self.toggle_voice(),
            Event::ToggleTalk => self.toggle_talk(),
            Event::StopAction | Event::DriveStop => self.stop_work(),
            Event::ApprovalResponse { id, approved: true } if id == MICROPHONE && !self.hears => {
                if let Err(why) = self.settings.allow_to_hear() {
                    note(&format!(
                        "LightTravel will ask for the microphone again, because this could not be saved: {why}"
                    ));
                }
                self.toggle_voice();
            }
            Event::Key { value } => {
                let is_claude = value.starts_with("sk-ant-");
                *(if is_claude { &mut self.settings.claude_key } else { &mut self.settings.gemini_key }) = value;
                self.errands.change((self.outside.minds)(&self.settings));
                self.hang_up(); // the next one has the new key
            }
            _ => {}
        }
    }

    /// Whether it answers aloud. Without the microphone there is no speaker either, and then it writes.
    fn talks_now(&self) -> bool {
        self.settings.talks && self.hears
    }

    fn toggle_talk(&mut self) {
        let talks = !self.settings.talks;
        if let Err(why) = self.settings.set_talks(talks) {
            note(&format!("Whether LightTravel talks could not be saved: {why}"));
        }
        self.hush();
        self.hang_up();
        self.handle = None;
        self.around.bar.send(Command::Talks { on: talks });
        if talks && !self.hears {
            self.toggle_voice(); // whoever wants to be talked to wants to talk
        } else if self.hears {
            self.dial();
        }
        self.show_state();
    }

    fn open_sound(&mut self) -> bool {
        let tell = self.tell.clone();
        let heard = Box::new(move |ear| drop(tell.send(News::Heard(ear))));
        match (self.outside.opens_sound)(self.settings.echo_suppression, heard) {
            Ok(sound) => self.sound = Some(sound),
            Err(why) => note(&format!("Mic/speaker unavailable ({why}).")),
        }
        self.sound.is_some()
    }

    /// Only once on this computer, before the first time.
    fn ask_to_hear(&self) {
        self.around.bar.send(Command::MicState { active: false });
        self.around.bar.send(Command::ApprovalRequest {
            id: MICROPHONE.into(),
            summary: "May LightTravel hear you?".into(),
            detail: "Only while the microphone in the bar is on. What you say goes to Google, which writes it down. If Windows \
                     has turned your microphone down too far or off, LightTravel turns it up."
                .into(),
        });
    }

    fn stays_deaf(&self, why: &str) {
        self.around.bar.send(Command::MicState { active: false });
        self.around.notice(why);
    }

    fn toggle_voice(&mut self) {
        if self.hears {
            self.hears = false;
            self.sound.iter().for_each(|sound| sound.mute(true));
            self.hush();
            self.hang_up();
            self.show_level(0.0);
            self.around.bar.send(Command::MicState { active: false });
            return self.show_state();
        }
        if self.settings.text_only {
            return self.stays_deaf("Voice is off for this session.");
        }
        if self.settings.gemini_key.is_empty() {
            return self.stays_deaf(
                "To hear you, LightTravel needs a key from Google, too. A free one is enough. Until then you can type.",
            );
        }
        if !self.settings.may_hear {
            return self.ask_to_hear();
        }
        if self.sound.is_none() && !self.open_sound() {
            return self.stays_deaf("I cannot reach your microphone. You can still type.");
        }
        self.sound.iter().for_each(|sound| sound.mute(false));
        self.hears = true;
        self.speech = Speech::new(if self.settings.talks { TALKS } else { LISTENS });
        self.silence.begins(now());
        self.around.bar.send(Command::MicState { active: true });
        self.show_state();
        self.dial(); // so that it is there when they begin
    }

    /// It falls silent, and forgets what was just said.
    fn hush(&mut self) {
        self.sound.iter().for_each(|sound| sound.clear());
        self.speaks = false;
        self.speech = Speech::new(if self.settings.talks { TALKS } else { LISTENS });
        self.forget();
        (self.turn, self.waiting) = Default::default();
        self.understood();
    }

    /// Everything that is under way ends here.
    fn stop_work(&mut self) {
        self.sound.iter().for_each(|sound| sound.clear());
        self.speaks = false;
        let mut call = self.passed_on.take();
        if let Some(work) = self.work.take() {
            work.request.stop();
            self.around.desk.halt();
            call = work.call.or(call);
        }
        if let Some(call) = call {
            self.say(live::result(&call, "The person has stopped it.", true));
        }
        self.around.bar.send(Command::ClearAnswer);
        self.around.bar.send(Command::ClearAnnotations);
        self.show_state();
    }

    // --- what they say ----------------------------------------------------------------------

    fn on_sound(&mut self, sound: Vec<u8>, level: f64) {
        if !self.hears {
            return;
        }
        let now = now();
        if self.silence.is_noticed(if self.speaks { 1.0 } else { level }, now) {
            self.around.notice(
                "Nothing at all comes from your microphone. Is it switched on, and is the right one chosen in the sound \
                 settings of Windows?",
            );
        }
        let heard = self.speech.hear(sound, level);
        // The light in the bar follows voices, theirs and LightTravel's own, and never a noise in the room.
        self.show_level(match &self.sound {
            Some(sound) if self.speaks => sound.loudness(),
            _ if self.speech.quiet().is_some_and(|quiet| quiet < LOOKS) => level,
            _ => 0.0,
        });
        self.clock += BLOCK_S;
        self.spoke = self.speech.quiet().map_or(self.spoke, |quiet| self.clock - quiet);
        match heard {
            Heard::Nothing => {}
            Heard::Begins(all) => {
                self.sound.iter().for_each(|sound| sound.clear()); // whoever is interrupted falls silent
                self.speaks = false;
                if !self.around.desk.has_partner() {
                    (self.outside.warms_up)();
                }
                if self.settings.talks {
                    self.understood();
                    self.words.clear();
                } else if self.ended_at.is_none() {
                    // What they said long ago is no part of this any more. The model still knows it.
                    let is_old = self.clock - self.turn.changed > LONG_AGO_S;
                    if is_old || self.turn.fresh().is_empty() {
                        self.turn = Turn::default();
                    }
                }
                self.turn.changed = self.clock;
                self.sentence_goes_on(live::BEGINS.into());
                all.iter().for_each(|sound| self.sentence_goes_on(live::audio(sound)));
                self.show_state();
            }
            Heard::Goes(sound) => self.sentence_goes_on(live::audio(&sound)),
            Heard::Ends => {
                self.sentence_goes_on(live::ENDS.into());
                self.ended_at = Some(now);
            }
        }
        if !self.settings.talks {
            self.weigh();
        }
        self.show_words();
    }

    fn show_level(&mut self, level: f64) {
        if std::mem::replace(&mut self.level, level) != level {
            self.around.bar.send(Command::AudioLevel { level });
        }
    }

    fn sentence_goes_on(&mut self, message: String) {
        // What begins before the last sentence is written down is lost, so it has to wait until then.
        if self.ended_at.is_some() && !self.settings.talks {
            return self.waiting.push(message);
        }
        self.sentence.push(message.clone());
        self.say(message);
    }

    /// There is nothing left in the last sentence that anybody waits for.
    fn understood(&mut self) {
        self.sentence.clear();
        (self.ended_at, self.tries) = (None, 0);
        for message in std::mem::take(&mut self.waiting) {
            let ends = message == live::ENDS;
            self.sentence_goes_on(message);
            if ends {
                self.ended_at = Some(now());
            }
        }
    }

    // --- whether they have finished ---------------------------------------------------------

    /// For how many seconds they have been quiet. Music that goes on is quiet as well.
    fn quiet(&self) -> f64 {
        let no_word = self.clock - self.turn.changed - NO_WORD;
        (self.clock - self.spoke).max(no_word)
    }

    /// Have they finished, or do they only take a breath? That is weighed anew with every block of sound, 25 times a second.
    fn weigh(&mut self) {
        // Asked only once, because it can begin at any moment on its own thread.
        let is_thought = self.work.as_ref().is_some_and(Work::is_only_a_thought);
        if !is_thought {
            self.is_seen();
        }
        let (fresh, quiet) = (self.turn.fresh(), self.quiet());
        let plain = norm(&fresh);
        self.looked &= quiet >= LOOKS;
        if is_thought && self.work.as_ref().is_some_and(|work| !is_the_same(work.request.words(), &fresh)) {
            self.forget(); // they have gone on, so it was not all
            if self.work.is_some() {
                return; // it has just begun
            }
        } else if is_thought {
            let is_simple = simple_request(&fresh, norm).is_some();
            return self.weigh_thought(quiet >= patience(&fresh, is_simple), quiet);
        }
        if plain.is_empty() || HUMS.contains(&plain.as_str()) {
            return;
        }
        let is_simple = simple_request(&fresh, norm);
        let is_over = quiet >= patience(&fresh, is_simple.is_some());
        let has_partner = self.around.desk.has_partner();
        let is_over = is_over && (self.work.is_some() || !has_partner || quiet >= PASSES_ON);
        let is_at_work = self.work.is_some() || has_partner;
        let ends_it = STOP_WORDS.contains(&plain.as_str());
        if is_at_work || ends_it || matches!(is_simple, Some(Simple::MinimizeAll | Simple::Clear)) {
            if is_over || is_at_work && ends_it {
                self.turn.is_given(self.turn.list());
                self.on_words(&fresh, true);
            }
            return;
        }
        if self.turn.nothing == plain {
            return; // it has thought about that already
        }
        if quiet >= LOOKS && !is_unfinished(&fresh) && !std::mem::replace(&mut self.looked, true) {
            self.errands.look();
        }
        if is_over || is_enough(&fresh, quiet) {
            let steps = if let Some(Simple::Open(name)) = is_simple { open(&name) } else { vec![] };
            // Nobody says “Open Paint” to somebody else, and what comes after a question is the answer.
            let is_for_it = !steps.is_empty() || self.clock - self.asked < ANSWERS;
            let whom = is_for_it.then_some(Whom::It);
            let (all, is_sure) = (self.turn.list(), is_over && whom.is_some());
            let heard = Said { plain, all, is_sure, is_slow: false, is_seen: false, whom };
            self.begin(&fresh, &fresh, steps, None, Some(heard));
            if let Some(work) = self.work.as_ref().filter(|_| whom.is_none()) {
                self.errands.ask_whom(work.request.clone());
            }
        }
    }

    /// It has thought ahead. Now that may happen, or they go on after all.
    fn weigh_thought(&mut self, is_over: bool, quiet: f64) {
        let Some(work) = &mut self.work else { return };
        let Some(heard) = &mut work.heard else { return };
        if is_over && heard.whom == Some(Whom::Others) {
            note("Somebody has said something that was not for LightTravel.");
            // What they say next is something new. The memory still has this.
            self.turn.is_given(std::mem::take(&mut heard.all));
            return self.forget();
        }
        let is_over = is_over && heard.is_for_it(quiet);
        if heard.is_sure != is_over {
            heard.is_sure = is_over;
            work.request.is_sure(is_over);
        }
        let is_slow = is_over && quiet >= SLOW;
        if std::mem::replace(&mut heard.is_slow, is_slow) != is_slow {
            self.show_state();
        }
        if is_over
            && quiet >= WRITES
            && let Some((end, used, took_time)) = self.work.as_mut().and_then(|work| work.over.take())
        {
            self.is_seen();
            self.on_end(&end, &used, took_time);
        }
    }

    /// Something of it can be seen, so these words are used up.
    fn is_seen(&mut self) {
        if let Some(heard) = self.work.as_mut().and_then(|work| work.heard.as_mut())
            && !std::mem::replace(&mut heard.is_seen, true)
        {
            self.turn.is_given(heard.all.clone());
            self.around.bar.send(Command::ClearAnswer);
            self.show_state();
        }
    }

    /// Nobody has seen what it thought, and nobody will.
    fn forget(&mut self) {
        if let Some(work) = self.work.take_if(|work| work.is_only_a_thought()) {
            work.request.forget();
            self.show_state();
        }
    }

    /// Something that they have written, or said, and that a model has written down.
    fn on_words(&mut self, words: &str, is_spoken: bool) {
        let (words, plain) = (words.trim(), norm(words));
        if plain.is_empty() || HUMS.contains(&plain.as_str()) {
            return self.show_state();
        }
        if self.passes_on(words, words) {
            return self.show_state();
        }
        if STOP_WORDS.contains(&plain.as_str()) {
            return self.stop_work();
        }
        if let Some(work) = &self.work {
            if is_spoken {
                // People talk while they watch. A remark must not stop its hand.
                return self.errands.overhear(work.request.clone(), words);
            }
            work.request.means(&*self.around.desk, words);
            return work.request.add(words);
        }
        let steps = match simple_request(words, norm) {
            Some(Simple::Open(name)) => open(&name),
            Some(Simple::MinimizeAll) => return self.around.desk.minimize_all(),
            Some(Simple::Clear) => {
                self.around.bar.send(Command::ClearAnswer);
                return self.around.bar.send(Command::ClearAnnotations);
            }
            None => vec![],
        };
        self.begin(words, words, steps, None, None);
    }

    /// Now it is known whom they have said that to.
    fn on_whom(&mut self, request: &Arc<Request>, whom: Whom) {
        // The one that writes it down hears how it ends, and puts a full stop there.
        let is_whole = is_whole(&self.turn.fresh());
        let work = self.work.as_mut().filter(|work| Arc::ptr_eq(&work.request, request));
        if let Some(heard) = work.and_then(|work| work.heard.as_mut()) {
            heard.whom = Some(if whom == Whom::Nobody && is_whole { Whom::It } else { whom });
            self.weigh();
        }
    }

    /// Now it is known whether that was meant for it.
    fn on_aside(&mut self, request: &Arc<Request>, words: &str, aside: Aside) {
        if aside == Aside::Nothing || request.is_stopped() {
            return;
        }
        if !self.work.as_ref().is_some_and(|work| Arc::ptr_eq(&work.request, request)) {
            return self.on_words(words, false); // what they wanted before is done already
        }
        request.means(&*self.around.desk, words);
        if aside == Aside::Now {
            request.add(words);
        } else {
            request.add_later(words);
        }
    }

    /// Whether the AI app that they work with gets it. What LightTravel itself is doing for them comes first.
    fn passes_on(&self, request: &str, said: &str) -> bool {
        self.work.is_none() && !request.is_empty() && self.around.desk.pass_on(request, said)
    }

    /// That AI app has done it, or has something to say.
    fn on_says(&mut self, words: &str) {
        match self.passed_on.take() {
            Some(call) if self.talks_now() => {
                self.say(live::result(&call, if words.is_empty() { SEEN } else { words }, false));
            }
            _ if words.is_empty() => {}
            _ => self.around.notice(words),
        }
    }

    // --- what is done for them --------------------------------------------------------------

    fn begin(&mut self, words: &str, wish: &str, steps: Vec<Value>, call: Option<String>, heard: Option<Said>) {
        self.numbers += 1;
        if heard.is_none() {
            self.around.bar.send(Command::ClearAnswer);
        }
        let is_sure = heard.as_ref().is_none_or(|heard| heard.is_sure);
        let request = Request::new(self.numbers, words, wish, steps, is_sure);
        self.errands.begin(request.clone());
        let ((said, title, ponders), since) = (Default::default(), Instant::now());
        self.work = Some(Work { request, call, said, title, ponders, since, first: None, heard, over: None });
        self.show_state();
    }

    fn on_errand(&mut self, number: u64, what: What) {
        let Some(work) = self.work.as_mut().filter(|work| work.request.number == number) else {
            return; // it was stopped
        };
        match what {
            What::News(Tells::Words(text)) => {
                work.first.get_or_insert(work.since.elapsed());
                work.said += &text;
                if work.call.is_none() && work.heard.is_none() {
                    self.around.bar.send(Command::AssistantChunk { text });
                }
            }
            What::News(Tells::Acts) => {
                work.first.get_or_insert(work.since.elapsed());
                work.ponders.clear();
                self.goes_on();
            }
            What::News(Tells::Title(title)) => {
                (work.title, work.ponders) = (title, String::new());
                self.goes_on();
            }
            What::News(Tells::Ponders(about)) => {
                work.ponders = about;
                self.goes_on();
            }
            What::News(Tells::Thinks) => self.goes_on(),
            What::News(Tells::Detail(_)) => {} // that goes into the record, or nowhere
            What::Ends(end, used, took_time) => {
                if work.request.has_begun() {
                    self.is_seen();
                } else if self.work.as_ref().is_some_and(Work::is_only_a_thought) {
                    return self.on_thought(end, used, took_time);
                }
                self.on_end(&end, &used, took_time);
            }
        }
    }

    /// The bar says how far it is, once they may see something of it.
    fn goes_on(&mut self) {
        if self.work.as_ref().is_some_and(|work| work.request.has_begun()) {
            self.is_seen();
        }
        self.show_state();
    }

    /// It is through before they have seen anything of it.
    fn on_thought(&mut self, end: End, used: Used, took_time: bool) {
        if end == End::Nothing {
            let Some(work) = self.work.take() else { return };
            note(&summary(&end, &used, work.since.elapsed(), work.first, took_time));
            // It stays with the turn: when they go on, all of it is thought about once more.
            self.turn.nothing = work.plain().to_owned();
            return self.show_state();
        }
        if let Some(work) = &mut self.work {
            work.over = Some((end, used, took_time));
        }
        self.weigh();
    }

    fn on_end(&mut self, end: &End, used: &Used, took_time: bool) {
        let Some(work) = self.work.take() else { return };
        note(&summary(end, used, work.since.elapsed(), work.first, took_time));
        let is_question = work.said.trim_end().ends_with('?');
        self.asked = if is_question { self.clock } else { f64::NEG_INFINITY };
        let (excuse, rest) = (excuse(end), work.request.rest().join("\n"));
        match work.call {
            Some(call) => {
                let (said, quiet) = match (&excuse, end) {
                    (Some(excuse), _) => (excuse.as_str(), false),
                    (None, End::Answered) => (work.said.as_str(), false),
                    (None, End::Done) => (SEEN, false),
                    (None, End::Stopped) => ("The person has stopped it.", true),
                    (None, _) => ("There was nothing to do.", true),
                };
                if self.talks_now() {
                    self.say(live::result(&call, said, quiet));
                } else if !work.said.is_empty() {
                    self.around.notice(&work.said); // they have switched the voice off meanwhile
                }
            }
            None => match excuse {
                Some(excuse) => self.around.notice(&excuse),
                None if work.heard.is_some() && !work.said.is_empty() => self.around.notice(&work.said),
                None => self.around.bar.send(Command::AssistantDone),
            },
        }
        if rest.is_empty() || *end == End::Stopped {
            self.show_state();
        } else {
            self.begin(&rest, &rest, vec![], None, None); // they said more in the very moment when it was done
        }
    }

    // --- the connection to Google -----------------------------------------------------------

    /// Opens a line, if there is none.
    fn dial(&mut self) {
        if !matches!(self.phase, Phase::Nothing) {
            return;
        }
        self.lines += 1;
        self.leaves = false;
        let (number, tell) = (self.lines, self.tell.clone());
        let setup = match self.settings.talks {
            true => live::talker(&self.settings, self.handle.as_deref()),
            false => live::ears(&self.settings),
        };
        let told = Box::new(move |what| _ = tell.send(News::Line(number, what)));
        self.phase = Phase::Opening(now(), (self.outside.dials)(&self.settings.gemini_key, setup, told));
    }

    /// It waits by itself until the line is there.
    fn say(&mut self, message: String) {
        self.dial();
        if let Phase::Opening(_, line) | Phase::Open(line) = &self.phase {
            line.send(message);
        }
    }

    fn hang_up(&mut self) {
        if let Phase::Opening(_, line) | Phase::Open(line) = std::mem::replace(&mut self.phase, Phase::Nothing) {
            std::thread::spawn(move || line.close()); // the goodbye may take a second
        }
        self.lines += 1; // nobody listens to the old one any more
    }

    fn on_line(&mut self, what: In) {
        match what {
            In::Ready => {
                if let Phase::Opening(since, line) = std::mem::replace(&mut self.phase, Phase::Nothing) {
                    note(&format!("Connected to Google after {:.0} ms.", (now() - since) * 1000.0));
                    self.phase = Phase::Open(line);
                }
            }
            In::Message(message) => match live::read(&message) {
                Ok(message) if self.settings.talks => self.on_talker(message),
                Ok(message) => self.on_ears(message),
                Err(words) => self.on_gone(&words),
            },
            In::Gone(words) => self.on_gone(&words),
        }
    }

    /// A line that nobody needs may go. One that somebody speaks on gets another one, and hears it all once more.
    fn on_gone(&mut self, words: &str) {
        self.hang_up();
        if let Some(why) = fatal(words) {
            note(&format!("Google says no: {}", words.split(' ').take(2).collect::<Vec<_>>().join(" ")));
            self.hush();
            return self.around.notice(why);
        }
        if self.sentence.is_empty() {
            return;
        }
        self.handle = None; // it may be the reason
        self.tries += 1;
        note(&format!("The line to Google broke in the middle of a sentence, for the {}. time.", self.tries));
        if self.tries >= TRIES {
            self.hush();
            self.show_state();
            return self
                .around
                .notice("There is no connection to Google right now, so I cannot hear you. You can still type.");
        }
        self.dial();
        if let Phase::Opening(_, line) = &self.phase {
            self.sentence.iter().for_each(|message| line.send(message.clone()));
        }
    }

    /// From the model that only writes down what it hears.
    fn on_ears(&mut self, message: live::Message) {
        self.leaves |= message.go_away.is_some();
        let heard = message.server_content;
        if !heard.interim_input_transcription.text.is_empty() {
            self.turn.drafts(&heard.interim_input_transcription.text, self.clock);
        }
        let is_settled = !heard.input_transcription.text.is_empty();
        if is_settled {
            self.turn.settles(&heard.input_transcription.text, self.clock);
        }
        // Now and then the last version never comes, and only the end does. Then the draft counts.
        if self.ended_at.is_some() && (is_settled || message.voice_activity.kind == live::OVER) {
            self.understood();
        }
        self.weigh();
        self.show_words();
        self.may_leave();
    }

    /// From the model that talks.
    fn on_talker(&mut self, message: live::Message) {
        self.leaves |= message.go_away.is_some();
        match message.session_resumption_update {
            live::Resumption { resumable: Some(true), new_handle } if !new_handle.is_empty() => {
                self.handle = Some(new_handle)
            }
            live::Resumption { resumable: Some(false), .. } => self.handle = None,
            _ => {}
        }
        let content = message.server_content;
        if content.interrupted {
            self.sound.iter().for_each(|sound| sound.clear());
            self.speaks = false;
        }
        let heard = content.input_transcription.text;
        if !heard.is_empty() {
            self.words += &heard;
            self.turn.changed = self.clock;
            self.show_words();
            self.speech.is_pending(is_unfinished(&self.words));
            if STOP_WORDS.contains(&norm(&self.words).as_str()) {
                self.understood();
                let words = std::mem::take(&mut self.words);
                self.passes_on(&words, &words); // an AI app has to stop, too
                return self.stop_work();
            }
            if let Some(work) = &self.work {
                work.request.means(&*self.around.desk, &heard);
            }
        }
        for call in message.tool_call.function_calls {
            self.on_call(&call);
        }
        for part in content.model_turn.parts {
            if let (false, Some(sound)) = (part.inline_data.data.is_empty() || !self.hears, &self.sound) {
                sound.play(from_base64(&part.inline_data.data));
                if !std::mem::replace(&mut self.speaks, true) {
                    self.show_state();
                }
            }
        }
        if content.turn_complete {
            if !self.speech.speaks() {
                self.understood();
            }
            self.may_leave();
        }
    }

    /// The model that talks wants something done.
    fn on_call(&mut self, call: &live::Call) {
        if !self.speech.speaks() {
            self.understood();
        }
        let request = call.args["request"].as_str().unwrap_or_default().trim().to_owned();
        if request.is_empty() {
            return self.say(live::result(&call.id, "Say what is to be done.", true));
        }
        if let Some(work) = &self.work {
            work.request.add(&request);
            return self.say(live::result(&call.id, "It is told, and goes on with that.", true));
        }
        // Only what they have said themselves is their yes.
        let wish = self.words.clone();
        if self.passes_on(&request, &wish) {
            if let Some(before) = self.passed_on.replace(call.id.clone()) {
                self.say(live::result(&before, "It is told, and goes on with that.", true));
            }
            return self.show_state();
        }
        self.begin(&request, &wish, vec![], Some(call.id.clone()), None);
    }

    /// Google closes every line after a while, and says so before. In a pause nobody notices.
    fn may_leave(&mut self) {
        if self.leaves && self.sentence.is_empty() && !self.speaks && self.work.is_none() {
            self.hang_up();
        }
    }
}
