// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The assistant itself: it hears or reads what the person wants, has it done, and answers.
//!
//! It answers in one of two ways, and the person chooses which. Either it writes: then a model only writes down what they say,
//! and the one that works answers on the screen, where it is quiet. Or it talks: then a model that speaks has the
//! conversation, and passes on what has to be done.
//!
//! When the person works with an AI app through the bar, that app gets what they say, and this only hears and speaks for it.
//!
//! Everything that happens comes through one door and is worked off one after the other. So nothing in here has to be locked,
//! and nothing waits where it could not be stopped.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use lighttravel_bar::talk::{Command, Event};
use lighttravel_brain::{End, News as Tells, Used};
use lighttravel_eyes::{norm, now};
use lighttravel_policy::{STOP_WORDS, Simple, simple_request};
use lighttravel_settings::Settings;
use lighttravel_settings::log::note;
use serde_json::json;

use crate::around::Around;
use crate::errands::{Errands, Minds, Request, What, excuse, summary};
use crate::line::{In, Line};
use crate::live::{self, from_base64};
use crate::sound::{Ear, OpensSound, Silence, Sound};
use crate::speech::{Heard, Speech, is_unfinished};

const CONNECT_S: f64 = 12.0;
const WORDS_S: f64 = 3.0; // after a sentence, until its words have to be there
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
    since: Instant,
    /// How long it took until something happened.
    first: Option<Duration>,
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
    silence: Silence,
    /// How loud the bar thinks that somebody speaks.
    level: f64,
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

impl Agent {
    pub fn new(around: Around, settings: &Settings, outside: Outside) -> Agent {
        let (tell, news) = channel();
        let door = tell.clone();
        let told = move |number, what| _ = door.send(News::Errand(number, what));
        let errands = Errands::new((outside.minds)(settings), around.desk.clone(), told);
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
            speech: Speech::default(),
            silence: Silence::default(),
            level: 0.0,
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
            self.show_state();
        }
    }

    /// What it is doing right now, for the bar.
    fn show_state(&self) {
        self.aloud.store(self.talks_now(), SeqCst);
        let state = match () {
            _ if self.speaks => "SPEAKING",
            _ if self.work.is_some() => "ACTING",
            _ if self.hears => "LISTENING",
            _ => "READY",
        };
        self.around.status(state, "");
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
            Event::UserText { text } => self.on_words(&text),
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
        (self.hears, self.speech) = (true, Speech::default());
        self.silence.begins(now());
        self.around.bar.send(Command::MicState { active: true });
        self.show_state();
        self.dial(); // so that it is there when they begin
    }

    /// It falls silent, and forgets what was just said.
    fn hush(&mut self) {
        self.sound.iter().for_each(|sound| sound.clear());
        self.speaks = false;
        self.speech.ends();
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
            _ if self.speech.speaks() => level,
            _ => 0.0,
        });
        match heard {
            Heard::Nothing => {}
            Heard::Begins(all) => {
                self.sound.iter().for_each(|sound| sound.clear()); // whoever is interrupted falls silent
                self.speaks = false;
                if !self.around.desk.has_partner() {
                    (self.outside.warms_up)();
                }
                self.understood();
                self.words.clear();
                self.sentence_goes_on(live::BEGINS.into());
                all.iter().for_each(|sound| self.sentence_goes_on(live::audio(sound)));
                self.show_state();
            }
            Heard::Goes(sound) => self.sentence_goes_on(live::audio(&sound)),
            Heard::Ends => {
                self.sentence_goes_on(live::ENDS.into());
                self.ended_at = Some(now);
                if self.work.is_none() && !self.settings.talks && !self.around.desk.has_partner() {
                    self.errands.look();
                }
            }
        }
    }

    fn show_level(&mut self, level: f64) {
        if std::mem::replace(&mut self.level, level) != level {
            self.around.bar.send(Command::AudioLevel { level });
        }
    }

    fn sentence_goes_on(&mut self, message: String) {
        self.sentence.push(message.clone());
        self.say(message);
    }

    /// There is nothing left in the last sentence that anybody waits for.
    fn understood(&mut self) {
        self.sentence.clear();
        (self.ended_at, self.tries) = (None, 0);
    }

    /// Something that they have written, or said, and that a model has written down.
    fn on_words(&mut self, words: &str) {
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
            work.request.means(&*self.around.desk, words);
            return work.request.add(words);
        }
        let steps = match simple_request(words, norm) {
            Some(Simple::Open(name)) => vec![json!({"do": "open", "target": name})],
            Some(Simple::MinimizeAll) => return self.around.desk.minimize_all(),
            Some(Simple::Clear) => {
                self.around.bar.send(Command::ClearAnswer);
                return self.around.bar.send(Command::ClearAnnotations);
            }
            None => vec![],
        };
        self.begin(words, words, steps, None);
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

    fn begin(&mut self, words: &str, wish: &str, steps: Vec<serde_json::Value>, call: Option<String>) {
        self.numbers += 1;
        self.around.bar.send(Command::ClearAnswer);
        let request = Request::new(self.numbers, words, wish, steps);
        self.errands.begin(request.clone());
        self.work = Some(Work { request, call, said: String::new(), since: Instant::now(), first: None });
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
                if work.call.is_none() {
                    self.around.bar.send(Command::AssistantChunk { text });
                }
            }
            What::News(Tells::Acts) => _ = work.first.get_or_insert(work.since.elapsed()),
            What::News(Tells::Title(_) | Tells::Thinks) => {}
            What::Ends(end, used) => self.on_end(&end, &used),
        }
    }

    fn on_end(&mut self, end: &End, used: &Used) {
        let Some(work) = self.work.take() else { return };
        note(&summary(end, used, work.since.elapsed(), work.first));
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
                None => self.around.bar.send(Command::AssistantDone),
            },
        }
        if rest.is_empty() || *end == End::Stopped {
            self.show_state();
        } else {
            self.begin(&rest, &rest, vec![], None); // they said more in the very moment when it was done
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
            self.words = heard.interim_input_transcription.text;
            self.speech.is_pending(is_unfinished(&self.words));
        }
        let is_whole = !heard.input_transcription.text.is_empty();
        if is_whole {
            self.words = heard.input_transcription.text;
        }
        // Now and then the whole sentence never comes, and only the end does. Then its last draft counts.
        if is_whole || (message.voice_activity.kind == live::OVER && self.ended_at.is_some()) {
            let words = std::mem::take(&mut self.words);
            if !self.speech.speaks() {
                self.understood();
            }
            self.on_words(&words);
        }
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
        self.begin(&request, &wish, vec![], Some(call.id.clone()));
    }

    /// Google closes every line after a while, and says so before. In a pause nobody notices.
    fn may_leave(&mut self) {
        if self.leaves && self.sentence.is_empty() && !self.speaks && self.work.is_none() {
            self.hang_up();
        }
    }
}
