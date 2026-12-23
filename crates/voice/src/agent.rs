// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The conversation with Gemini Live. Everything that happens comes through one door and is worked off one after the
//! other, so nothing in here has to be locked, and nothing waits where it could not be stopped.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, SystemTime};

use lightsuit_bar::talk::{Command, Event};
use lightsuit_eyes::{base64, norm, now};
use lightsuit_policy::{STOP_WORDS, is_something, local_request};
use lightsuit_settings::Settings;
use lightsuit_settings::log::note;
use serde_json::{Value, json};

use crate::around::Around;
use crate::asked::{named_marks, object_request};
use crate::dialogue::Turn;
use crate::grounder::Grounder;
use crate::leash::{Leash, Stop};
use crate::line::{In, Line, Out, SOUNDS, TOO_OLD_S};
use crate::live::{self, Call, Content, from_base64};
use crate::marks::{Frame, Labels};
use crate::objects::{self, locate};
use crate::screen::Streamer;
use crate::sound::{Ear, OpensSound, Silence, Sound};
use crate::tools::{Tools, items};

const JUST_NOW_S: f64 = 10.0; // holding Escape pauses it this long after it did something
const CONNECT_S: f64 = 20.0;
const LOOK_S: f64 = 0.25; // between two looks at what only time can change
const PICTURE_FIRST_S: f64 = 0.25; // how long a sentence waits for a new picture to go before it
const LEVEL_S: f64 = 0.05;
const MICROPHONE: &str = "microphone"; // the number of the question whether Lightsuit may hear the person

/// These happen once for each request, also when the model asks for them twice.
const ONCE: [&str; 6] = ["open_app", "window_control", "click_coordinates", "drag_along", "ui_action", "type_text"];

pub enum News {
    Bar(Event),
    /// Escape was held.
    Escaped,
    Picture(Frame),
    /// 40 ms from the microphone, and how loud they are.
    Heard(Ear),
    Line(u64, In),
    Done(u64, Value),
    Drawn(u64, Drawing),
}

/// What came of something that the person can have without the model.
pub enum Drawing {
    Marks(Vec<u8>, Vec<Value>),
    /// The model has to find it.
    Nothing(String),
    Action(&'static str, Value),
}

enum Phase {
    Nothing,
    Opening(f64, Arc<Line>),
    Open(f64, Arc<Line>),
    /// Before the next try.
    Pause(f64),
}

/// A tool that the model has asked for.
struct Job {
    number: u64,
    key: String,
    name: String,
    args: Value,
    turn: u64,
    leash: Arc<Leash>,
    runs: bool,
}

impl Job {
    /// Equal ones do the same. What it says about itself does not count.
    fn signature(&self) -> String {
        let mut args = self.args.clone();
        args.as_object_mut().map(|args| args.remove("review"));
        format!("{} {args}", self.name)
    }
}

pub struct Agent {
    around: Around,
    settings: Settings,
    address: String,
    tools: Arc<Tools>,
    screen: Arc<Streamer>,
    opens_sound: OpensSound,
    sound: Option<Box<dyn Sound>>,
    news: Receiver<News>,
    tell: Sender<News>,
    session: String,

    texts: VecDeque<String>,
    turn: Turn,
    turns: u64,
    voice_active: bool,
    voice_turn: bool,
    model_speaking: bool,
    model_busy: bool,
    jobs: VecDeque<Job>,
    numbers: u64,
    local: Option<(u64, Arc<Leash>)>,
    heard: VecDeque<Vec<u8>>,
    level_at: f64,
    silence: Silence,
    ink_until: f64,
    active_at: f64,

    phase: Phase,
    lines: u64,
    handle: Option<String>,
    in_standby: bool,
    rests: bool,
    go_away_at: Option<f64>,
    picture_sent: bool,
    waits: Option<(String, f64)>,
    look_at: f64,
    backoff_s: f64,
    failures: u32,
    failed: bool, // the bar says why, until the person goes on
    stopped: bool,
    ended: &'static str,
}

/// What the person is told when trying again is of no use.
fn fatal(words: &str) -> Option<&'static str> {
    let low = words.to_lowercase();
    let says = |tokens: &[&str]| tokens.iter().any(|token| low.contains(token));
    if words == live::STRANGE {
        Some("Lightsuit could not start the session. Check your configuration.")
    } else if says(&["api_key_invalid", "invalid api key", "api key not valid", "401", "unauthenticated"]) {
        Some("Invalid Gemini API key — update .env and relaunch.")
    } else if says(&["429", "quota", "resource_exhausted"]) {
        Some("Gemini usage limit reached. Local commands still work.")
    } else if says(&["403", "permission_denied"]) {
        Some("Gemini API permission denied (403).")
    } else if says(&["400"]) && says(&["invalid_argument"]) {
        Some("Gemini rejected the current session configuration.")
    } else {
        None
    }
}

/// Whether the session cannot be gone on with after this.
fn forgets(words: &str) -> bool {
    let low = words.to_lowercase();
    ["1007", "1008", "policy", "invalid_argument", "resumption", "409", "inactivity"].iter().any(|t| low.contains(t))
}

impl Agent {
    pub fn new(around: Around, settings: &Settings, live: &str, google: &str, opens_sound: OpensSound) -> Agent {
        let (tell, news) = channel();
        let voice_active = settings.voice_start && settings.may_hear && !settings.text_only;
        let screen = Streamer::new(around.eyes.clone(), settings, !voice_active);
        let grounder = Grounder::new(google, &settings.gemini_key, &settings.grounding_model);
        let session = around.diary.begin(&settings.live_model, &settings.grounding_model);
        let changed = screen.clone();
        let tools = Tools::new(around.clone(), grounder, &session, &settings.approval_mode, move || changed.look_now());
        let now = now();
        Agent {
            around,
            settings: settings.clone(),
            address: live.to_owned(),
            tools: Arc::new(tools),
            screen,
            opens_sound,
            sound: None,
            news,
            tell,
            session,
            texts: VecDeque::new(),
            turn: Turn::default(),
            turns: 0,
            voice_active,
            voice_turn: false,
            model_speaking: false,
            model_busy: false,
            jobs: VecDeque::new(),
            numbers: 0,
            local: None,
            heard: VecDeque::new(),
            level_at: 0.0,
            silence: Silence::default(),
            ink_until: 0.0,
            active_at: now,
            phase: Phase::Nothing,
            lines: 0,
            handle: None,
            in_standby: !voice_active,
            rests: false,
            go_away_at: None,
            picture_sent: false,
            waits: None,
            look_at: 0.0,
            backoff_s: 1.0,
            failures: 0,
            failed: false,
            stopped: false,
            ended: "completed",
        }
    }

    /// Where everything goes that the assistant has to know.
    pub fn door(&self) -> Sender<News> {
        self.tell.clone()
    }

    /// Until the person closes it.
    pub fn run(mut self, early: Vec<Event>) {
        self.around.status("READY", "");
        self.around.bar.send(Command::MicState { active: self.voice_active });
        if self.voice_active && !self.open_sound() {
            self.voice_active = false;
            self.around.bar.send(Command::MicState { active: false });
        }
        if self.settings.voice_start && !self.settings.may_hear && !self.settings.text_only {
            self.ask_to_hear();
        }
        early.into_iter().for_each(|event| self.on_bar(event));
        let tell = self.tell.clone();
        self.screen.start(move |frame| drop(tell.send(News::Picture(frame))));
        while !self.stopped {
            self.go_on();
            let news = match self.next_look() {
                None => self.news.recv().map_err(|_| RecvTimeoutError::Disconnected),
                Some(at) => self.news.recv_timeout(Duration::from_secs_f64((at - now()).max(0.0))),
            };
            if let Ok(news) = news {
                self.on(news);
            }
            self.look();
        }
        self.screen.end();
        self.jobs.iter().map(|job| &job.leash).chain(self.local.iter().map(|(_, leash)| leash)).for_each(|l| l.cut());
        if let Phase::Opening(_, line) | Phase::Open(_, line) = &self.phase {
            line.close();
        }
        self.around.diary.end(&self.session, self.ended);
        note("Session ended.");
    }

    fn send(&self, words: String) {
        if let Phase::Open(_, line) = &self.phase {
            line.send(Out::Words(words));
        }
    }

    fn share(&self, active: bool) {
        self.around.bar.send(Command::Sharing { active });
    }

    /// Tells the person something that does not come from the model.
    fn notice(&self, text: &str) {
        self.around.bar.send(Command::AssistantChunk { text: text.to_owned() });
        self.around.bar.send(Command::AssistantDone);
    }

    fn new_turn(&mut self, turn: Turn) {
        (self.turn, self.turns) = (turn, self.turns + 1);
    }

    fn on(&mut self, news: News) {
        match news {
            News::Bar(event) => self.on_bar(event),
            News::Escaped => {
                if !self.tools.is_paused() && self.tools.since_acted() < JUST_NOW_S {
                    self.on_bar(Event::TogglePause);
                }
            }
            News::Picture(frame) => self.on_picture(frame),
            News::Heard(Ear::Sound(sound, level)) => self.on_sound(sound, level),
            News::Heard(Ear::TurnedUp { was_off: true, .. }) => {
                self.notice("Your microphone was off in Windows. Lightsuit has switched it on.");
            }
            News::Heard(Ear::TurnedUp { before, now, .. }) => {
                self.notice(&format!(
                    "Your microphone was at {before} % in Windows. Lightsuit has turned it up to {now} %."
                ));
            }
            News::Line(number, what) if number == self.lines => self.on_line(what),
            News::Line(..) => {} // one that was closed already
            News::Done(number, result) => self.on_done(number, result),
            News::Drawn(number, drawing) => self.on_drawn(number, drawing),
        }
    }

    // --- what the person does ---------------------------------------------------------------

    fn on_bar(&mut self, event: Event) {
        match event {
            Event::Close => {
                self.stopped = true;
                self.stop_work();
            }
            Event::UserText { text } => self.on_text(text.trim()),
            Event::ToggleMic => self.toggle_voice(false),
            Event::StopAction => self.stop_work(),
            Event::TogglePause => {
                let paused = !self.tools.is_paused();
                self.tools.pause(paused);
                if paused {
                    self.stop_work();
                }
                self.around.bar.send(Command::PauseState { paused });
                self.around.status(if paused { "PAUSED" } else { "LISTENING" }, "");
            }
            Event::ApprovalResponse { id, approved } if id == MICROPHONE => {
                if approved && !self.voice_active {
                    if let Err(why) = self.settings.allow_to_hear() {
                        note(&format!(
                            "Lightsuit will ask for the microphone again, because this could not be saved: {why}"
                        ));
                    }
                    self.toggle_voice(false);
                }
            }
            Event::ApprovalResponse { id, approved } => self.tools.answer(&id, approved),
            _ => {}
        }
    }

    fn on_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if STOP_WORDS.contains(&norm(text).as_str()) {
            return self.stop_work();
        }
        if self.local.is_some() || !self.jobs.is_empty() || !self.turn.request.is_empty() || !self.texts.is_empty() {
            self.stop_work();
        }
        if let Some(sound) = &self.sound {
            sound.clear();
        }
        let restyles = |request: &Option<(&str, Value)>| matches!(request, Some(("set_caption_style", _)));
        let request =
            local_request(text, norm).filter(|(tool, _)| *tool != "set_caption_style" || self.ink_until >= now());
        if !restyles(&request) {
            self.around.bar.send(Command::ClearAnswer);
        }
        self.around.status("ACTING", "");
        let (marks, objects) = (named_marks(text), object_request(text));
        if !self.voice_active && (!marks.is_empty() || objects.is_some()) {
            return self.draw_by_itself(text.to_owned(), marks, objects);
        }
        if let Some((tool, args)) = request.filter(|_| !self.voice_active) {
            let (tools, around) = (self.tools.clone(), self.around.clone());
            return self
                .do_by_itself(move |leash| Ok(Drawing::Action(tool, use_tool(&tools, &around, tool, &args, leash)?)));
        }
        self.mark_activity();
        self.texts.push_back(text.to_owned());
    }

    fn mark_activity(&mut self) {
        self.active_at = now();
        if self.screen.is_asleep() {
            self.screen.sleep(false);
            self.screen.look_now();
        }
        self.in_standby = false;
    }

    fn open_sound(&mut self) -> bool {
        let tell = self.tell.clone();
        let heard = Box::new(move |ear| drop(tell.send(News::Heard(ear))));
        match (self.opens_sound)(self.settings.echo_suppression, heard) {
            Ok(sound) => {
                self.sound = Some(sound);
                self.silence.begins(now());
            }
            Err(why) => note(&format!("Mic/speaker unavailable ({why}).")),
        }
        self.sound.is_some()
    }

    /// Only once on this computer, before the first time.
    fn ask_to_hear(&self) {
        self.around.bar.send(Command::MicState { active: false });
        self.around.bar.send(Command::ApprovalRequest {
            id: MICROPHONE.into(),
            summary: "May Lightsuit hear you?".into(),
            detail:
                "Only while you see the five dots. What you say goes to Google, like what you write. If Windows has \
                     turned your microphone down too far or off, Lightsuit turns it up."
                    .into(),
        });
    }

    fn toggle_voice(&mut self, force_off: bool) {
        if self.settings.text_only {
            self.around.bar.send(Command::MicState { active: false });
            return self.notice("Voice is off for this session.");
        }
        self.heard.clear();
        if !self.voice_active && !force_off {
            if !self.settings.may_hear {
                return self.ask_to_hear();
            }
            if self.sound.is_none() && !self.open_sound() {
                self.notice("Microphone unavailable. You can still type.");
                return self.around.bar.send(Command::MicState { active: false });
            }
            self.sound.iter().for_each(|sound| sound.mute(false));
            self.voice_active = true;
            self.silence.begins(now());
            self.mark_activity();
            self.screen.look_now();
            self.around.bar.send(Command::MicState { active: true });
            return self.around.status("LISTENING", "Listening");
        }
        let was_on = std::mem::take(&mut self.voice_active);
        if let Some(sound) = &self.sound {
            sound.mute(true);
            sound.clear();
        }
        if self.turn.request.is_empty() && self.jobs.is_empty() {
            self.screen.sleep(true);
            self.share(false);
        }
        if was_on {
            self.send(live::audio_end());
        }
        self.model_speaking = false;
        self.around.bar.send(Command::AudioLevel { level: 0.0 });
        self.around.bar.send(Command::MicState { active: false });
        self.around.status("LISTENING", "Ready");
    }

    /// Everything that is under way ends here, also the connection, because the model would go on with it.
    fn stop_work(&mut self) {
        self.jobs.drain(..).for_each(|job| job.leash.cut());
        if let Some((_, leash)) = self.local.take() {
            leash.cut();
        }
        if let Some(sound) = &self.sound {
            sound.clear();
        }
        self.heard.clear();
        self.new_turn(Turn::default());
        self.ink_until = 0.0;
        (self.voice_turn, self.model_speaking) = (false, false);
        self.handle = None;
        if matches!(self.phase, Phase::Opening(..) | Phase::Open(..)) {
            self.hang_up();
        }
        self.texts.clear();
        self.in_standby = !self.voice_active;
        self.screen.sleep(self.in_standby);
        self.share(false);
        self.around.bar.send(Command::ClearAnnotations);
        self.around.status("LISTENING", "");
    }

    // --- without the model ------------------------------------------------------------------

    fn do_by_itself(&mut self, work: impl FnOnce(&Arc<Leash>) -> Result<Drawing, Stop> + Send + 'static) {
        self.numbers += 1;
        let (number, leash, tell) = (self.numbers, Arc::<Leash>::default(), self.tell.clone());
        self.local = Some((number, leash.clone()));
        thread::spawn(move || {
            if let Ok(drawing) = work(&leash) {
                let _ = tell.send(News::Drawn(number, drawing));
            }
        });
    }

    fn draw_by_itself(&mut self, text: String, marks: Vec<Value>, objects: Option<(&'static str, &'static str)>) {
        let (screen, around) = (self.screen.clone(), self.around.clone());
        self.do_by_itself(move |_| {
            let Ok(frame) = screen.single() else { return Ok(Drawing::Nothing(text)) };
            let frame = Arc::new(frame);
            let found = match objects {
                Some(objects) => things_in(&frame, objects),
                None => {
                    let labels = Labels::new(around.eyes.clone());
                    labels.update(Some(frame.clone()));
                    labels.snap(&json!(marks), true).unwrap_or_default()
                }
            };
            Ok(if found.is_empty() { Drawing::Nothing(text) } else { Drawing::Marks(frame.density.clone(), found) })
        });
    }

    fn on_drawn(&mut self, number: u64, drawing: Drawing) {
        if self.local.as_ref().is_none_or(|(local, _)| *local != number) {
            return; // it was stopped
        }
        self.local = None;
        match drawing {
            Drawing::Marks(density, marks) => {
                let Ok(items) = items(marks) else { return self.around.status("LISTENING", "") };
                self.show_density(&density);
                self.around.bar.send(Command::Draw { items, seconds: 14.0, replace: true });
                self.ink_until = now() + 14.0;
                self.around.status("LISTENING", "");
            }
            Drawing::Nothing(text) => {
                self.mark_activity();
                self.texts.push_back(text);
            }
            Drawing::Action(tool, result) => {
                let ok = is_something(&result["ok"]);
                match tool {
                    "clear_screen" if ok => self.ink_until = 0.0,
                    "set_caption_style" if ok => self.ink_until = now() + 16.0,
                    _ => {}
                }
                if !ok && !is_something(&result["denied"]) {
                    self.notice("I couldn’t find that app or window.");
                }
                if self.texts.is_empty() {
                    self.around.status("LISTENING", "");
                }
            }
        }
    }

    fn show_density(&self, density: &[u8]) {
        if !density.is_empty() {
            self.around.bar.send(Command::Density { map: base64(density) });
        }
    }

    // --- the connection ---------------------------------------------------------------------

    /// What comes next when there is no connection.
    fn go_on(&mut self) {
        if self.stopped || !matches!(self.phase, Phase::Nothing) {
            return;
        }
        let nothing_to_do = !self.voice_active && self.texts.is_empty();
        if self.rests && !self.in_standby && !nothing_to_do {
            self.rests = false;
            self.screen.sleep(false);
            self.screen.look_now();
            self.around.status(if self.texts.is_empty() { "CONNECTING" } else { "ACTING" }, "");
        } else if self.in_standby || self.rests {
            if !nothing_to_do {
                (self.in_standby, self.rests) = (false, false);
                self.screen.sleep(false);
            } else {
                let failed = std::mem::take(&mut self.failed);
                if !std::mem::replace(&mut self.rests, true) && self.local.is_none() && !failed {
                    self.around.status("LISTENING", "Ready");
                }
                self.in_standby = true;
                return;
            }
        }
        self.lines += 1;
        let (number, tell) = (self.lines, self.tell.clone());
        let setup = live::setup(&self.settings, self.handle.as_deref());
        let line = Line::open(&self.address, &self.settings.gemini_key, setup, move |what| {
            let _ = tell.send(News::Line(number, what));
        });
        self.phase = Phase::Opening(now(), line);
    }

    /// When something happens that nobody tells: a time that is over.
    fn next_look(&self) -> Option<f64> {
        match &self.phase {
            Phase::Nothing => None,
            Phase::Opening(since, _) => Some(since + CONNECT_S),
            Phase::Pause(until) => Some(*until),
            Phase::Open(..) => Some(self.waits.as_ref().map_or(self.look_at, |(_, until)| until.min(self.look_at))),
        }
    }

    fn look(&mut self) {
        let now = now();
        match &self.phase {
            Phase::Opening(since, _) if now - since >= CONNECT_S => self.on_lost(""),
            Phase::Pause(until) if now >= *until => self.phase = Phase::Nothing,
            Phase::Open(..) => {
                self.send_text();
                if now < self.look_at {
                    return;
                }
                self.look_at = now + LOOK_S;
                let is_silent = self.sound.as_ref().is_some_and(|sound| !sound.is_playing());
                if self.model_speaking && is_silent && !self.model_busy {
                    self.model_speaking = false;
                    self.around.status("LISTENING", "");
                }
                let is_idle = !self.voice_active && !self.model_busy && self.jobs.is_empty() && self.texts.is_empty();
                if self.go_away_at.is_some_and(|at| now >= at) {
                    self.on_end("go_away");
                } else if is_idle && !self.tools.is_active() && now - self.active_at >= self.settings.standby_s {
                    self.on_end("standby");
                }
            }
            _ => {}
        }
    }

    fn on_line(&mut self, what: In) {
        match what {
            In::Ready => {
                let phase = std::mem::replace(&mut self.phase, Phase::Nothing);
                let Phase::Opening(since, line) = phase else { return self.phase = phase };
                self.phase = Phase::Open(since, line);
                let now = now();
                (self.active_at, self.look_at, self.go_away_at) = (now, now + LOOK_S, None);
                (self.model_speaking, self.model_busy, self.picture_sent) = (false, false, false);
                self.screen.look_now();
                self.around.status(if self.texts.is_empty() { "LISTENING" } else { "ACTING" }, "");
                note("Connected.");
                self.send_sound();
                self.send_text();
            }
            In::Message(message) => match live::read(&message) {
                Ok(message) => self.on_message(message),
                Err(words) => self.on_lost(&words),
            },
            In::Gone(words) => self.on_lost(&words),
        }
    }

    /// Lets go of the connection. Whatever comes from it after this is not heard any more.
    fn hang_up(&mut self) {
        if let Phase::Opening(_, line) | Phase::Open(_, line) = std::mem::replace(&mut self.phase, Phase::Nothing) {
            thread::spawn(move || line.close());
        }
        self.lines += 1;
        self.jobs.drain(..).for_each(|job| job.leash.cut());
        if let Some((text, _)) = self.waits.take() {
            self.texts.push_front(text); // it was not sent yet
        }
        self.share(false);
        self.tools.labels.update(None);
    }

    fn uptime(&self) -> f64 {
        match &self.phase {
            Phase::Opening(since, _) | Phase::Open(since, _) => now() - since,
            _ => 0.0,
        }
    }

    /// The connection has come to an end that we have chosen.
    fn on_end(&mut self, why: &str) {
        let uptime = self.uptime();
        if uptime >= 12.0 {
            (self.backoff_s, self.failures) = (1.0, 0);
        }
        self.hang_up();
        if why == "standby" {
            self.in_standby = true;
            self.screen.sleep(true);
            note("Idle standby (session paused cleanly — will wake on input).");
        } else {
            note("Seamlessly refreshing Gemini 4 Live connection...");
        }
    }

    /// The connection is gone, or there never was one.
    fn on_lost(&mut self, words: &str) {
        let uptime = self.uptime();
        self.hang_up();
        if uptime >= 15.0 {
            (self.backoff_s, self.failures) = (1.0, 0);
        }
        self.new_turn(Turn::default());
        self.around.bar.send(Command::AssistantDone);
        if let Some(why) = fatal(words) {
            note(&format!("Fatal error: {why}"));
            self.around.status("ERROR", why);
            self.ended = "error";
            if self.voice_active {
                self.toggle_voice(true);
            }
            self.stop_work();
            self.failed = true;
            return self.around.status("ERROR", why);
        }
        if uptime < 5.0 || forgets(words) {
            self.handle = None;
        }
        self.failures += 1;
        let by_chance = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |now| now.subsec_micros());
        let delay = self.backoff_s.min(15.0) + f64::from(by_chance % 400) / 1000.0;
        self.backoff_s = (self.backoff_s * 1.8).min(15.0);
        // Only the number of what the other side has said, because its words can be about the person.
        let kind = words.split('.').next().filter(|kind| !kind.is_empty()).unwrap_or("it took too long");
        note(&format!(
            "Live connection dropped ({}). Reconnecting in {delay:.1}s (attempt {})...",
            kind.trim_end_matches(" None"),
            self.failures
        ));
        self.around.status("CONNECTING", &format!("Reconnecting ({delay:.0}s)..."));
        self.phase = Phase::Pause(now() + delay);
    }

    // --- what goes to the model -------------------------------------------------------------

    fn on_picture(&mut self, frame: Frame) {
        let Phase::Open(_, line) = &self.phase else { return };
        if self.screen.is_asleep() || now() - frame.shot.at > TOO_OLD_S {
            return;
        }
        let frame = Arc::new(frame);
        self.tools.labels.update(Some(frame.clone()));
        self.show_density(&frame.density);
        self.share(true);
        line.send(Out::Picture(frame));
        self.picture_sent = true;
        self.send_text();
    }

    fn on_sound(&mut self, sound: Vec<u8>, level: f64) {
        if !self.voice_active {
            return;
        }
        if self.silence.is_noticed(if self.model_speaking { 1.0 } else { level }, now()) {
            self.notice(
                "Nothing at all comes from your microphone. Is it switched on, and is the right one chosen in the sound \
                 settings of Windows?",
            );
        }
        if self.heard.len() >= SOUNDS {
            self.heard.pop_front();
        }
        self.heard.push_back(sound);
        if matches!(self.phase, Phase::Open(..)) && now() - self.level_at >= LEVEL_S {
            self.level_at = now();
            self.around.bar.send(Command::AudioLevel { level });
        }
        self.send_sound();
    }

    fn send_sound(&mut self) {
        if let Phase::Open(_, line) = &self.phase
            && !self.heard.is_empty()
        {
            self.active_at = now();
            self.heard.drain(..).for_each(|sound| line.send(Out::Sound(sound)));
        }
    }

    /// The next sentence. A new picture goes before it, so that the model knows what the person sees.
    fn send_text(&mut self) {
        if !matches!(self.phase, Phase::Open(..)) {
            return;
        }
        let now = now();
        if self.waits.is_none()
            && let Some(text) = self.texts.pop_front()
        {
            self.active_at = now;
            self.new_turn(Turn::new(&text));
            self.voice_turn = false;
            self.around.status("ACTING", "");
            if self.tools.labels.frame().is_none_or(|frame| now - frame.shot.at > PICTURE_FIRST_S) {
                self.picture_sent = false;
                self.screen.look_now();
            }
            self.waits = Some((text, now + PICTURE_FIRST_S));
        }
        if let Some((text, _)) = self.waits.take_if(|(_, until)| self.picture_sent || now >= *until) {
            self.send(live::text(&text));
        }
    }

    // --- what the model does ----------------------------------------------------------------

    fn on_message(&mut self, message: live::Message) {
        if let Some(update) = message.session_resumption_update {
            match (update.resumable, update.new_handle) {
                (Some(true), Some(handle)) if !handle.is_empty() => self.handle = Some(handle),
                (Some(false), _) => self.handle = None,
                _ => {}
            }
        }
        if let Some(go_away) = message.go_away {
            note("Server GoAway — finishing active turn before seamless resume...");
            // What the person has asked for already still gets its answer.
            if !self.model_busy && self.jobs.is_empty() && self.turn.request.is_empty() {
                return self.on_end("go_away");
            }
            self.go_away_at = Some(now() + (go_away.seconds() - 5.0).clamp(1.0, 8.0));
        }
        for id in message.tool_call_cancellation.and_then(|cancelled| cancelled.ids).unwrap_or_default() {
            if let Some(at) = self.jobs.iter().position(|job| job.key == id)
                && let Some(job) = self.jobs.remove(at)
            {
                job.leash.cut();
                self.after(&job);
            }
        }
        let content = message.server_content;
        if content.as_ref().is_some_and(|content| content.interrupted == Some(true)) {
            self.sound.iter().for_each(|sound| sound.clear());
            self.jobs.drain(..).for_each(|job| job.leash.cut());
            self.new_turn(Turn::default());
            (self.model_speaking, self.model_busy, self.voice_turn) = (false, false, false);
            self.around.bar.send(Command::ClearAnswer);
            self.around.status("LISTENING", "");
        }
        if let Some(heard) = content.as_ref().and_then(|content| content.input_transcription.as_ref())
            && let Some(text) = heard.text.as_ref().filter(|text| !text.is_empty())
        {
            if !self.voice_turn {
                self.new_turn(Turn { voice: true, ..Default::default() });
                self.voice_turn = true;
                self.around.bar.send(Command::ClearAnswer);
            }
            self.turn.request += text;
            self.active_at = now();
            if heard.finished == Some(true) && STOP_WORDS.contains(&norm(&self.turn.request).as_str()) {
                return self.stop_work();
            }
        }
        let calls = message.tool_call.and_then(|calls| calls.function_calls).unwrap_or_default();
        if !calls.is_empty() {
            self.model_busy = true;
            self.active_at = now();
            self.around.status("ACTING", "");
            self.turn.text.clear();
            self.turn.audio.clear();
            calls.into_iter().for_each(|call| self.on_call(call));
        }
        if let Some(content) = content {
            self.on_content(content);
        }
        self.next_job();
    }

    fn on_content(&mut self, content: Content) {
        let status = content.interaction_status.unwrap_or_default().to_uppercase();
        let goes_on = status.contains("IN_PROGRESS");
        if content.model_turn.is_some() || content.output_transcription.is_some() || goes_on {
            self.active_at = now();
            self.model_busy = true;
        }
        let written = content.output_transcription.is_some();
        let mut chunk = content.output_transcription.and_then(|spoken| spoken.text).unwrap_or_default();
        for part in content.model_turn.and_then(|turn| turn.parts).unwrap_or_default() {
            if part.thought == Some(true) {
                continue;
            }
            let sound = part.inline_data.and_then(|blob| blob.data).filter(|data| !data.is_empty());
            match (sound, part.text) {
                (Some(data), _) if self.turn.voice && self.voice_active => self.turn.audio.push(from_base64(&data)),
                (_, Some(text)) if !written => chunk += &text,
                _ => {}
            }
        }
        let is_direct = self.turn.direct_answer() && !self.works();
        if !chunk.is_empty() {
            self.turn.text += &chunk;
            if is_direct && !self.turn.voice && self.turn.should_publish() {
                self.around.bar.send(Command::AssistantChunk { text: chunk });
                self.turn.published = true;
            }
        }
        if is_direct && self.turn.voice && !self.turn.audio.is_empty() && self.turn.should_publish() {
            self.publish();
        }
        // A model that thinks can say that it is done with a turn, and go on in the background.
        let thinks = self.settings.thinking != "minimal";
        if status.contains("IDLE") || (content.turn_complete == Some(true) && !(thinks && goes_on)) {
            self.turn.finished = true;
            if !self.works() {
                self.finish_turn();
                if self.go_away_at.is_some() && self.jobs.is_empty() {
                    self.on_end("go_away");
                }
            }
        }
    }

    fn publish(&mut self) {
        if !self.turn.should_publish() {
            return;
        }
        match &self.sound {
            Some(sound) if self.turn.voice && self.voice_active && !self.turn.audio.is_empty() => {
                if !std::mem::replace(&mut self.model_speaking, true) {
                    self.around.status("SPEAKING", "");
                }
                self.turn.audio.drain(..).for_each(|data| sound.play(data));
            }
            _ if !self.turn.published => {
                self.around.bar.send(Command::AssistantChunk { text: self.turn.text.clone() });
            }
            _ => {}
        }
        self.turn.published = true;
    }

    fn finish_turn(&mut self) {
        self.publish();
        let turn = &self.turn;
        if turn.failed && !turn.published && !turn.denied && !turn.drew {
            self.notice("I couldn't complete that step. Which item should I use?");
        }
        if turn.published && !turn.voice {
            self.ink_until = now() + (turn.text.chars().count() as f64 * 0.07).max(12.0);
        }
        self.around.bar.send(Command::AssistantDone);
        self.new_turn(Turn::default());
        (self.voice_turn, self.model_busy) = (false, false);
        if !self.voice_active && self.texts.is_empty() {
            self.screen.sleep(true);
            self.share(false);
        }
        if !self.model_speaking {
            self.around.status(if self.tools.is_paused() { "PAUSED" } else { "LISTENING" }, "");
        }
    }

    fn on_call(&mut self, call: Call) {
        self.numbers += 1;
        let key = call.id.unwrap_or_else(|| format!("call-{}", self.numbers));
        if self.jobs.iter().all(|job| job.key != key) {
            let (name, args) = (call.name.unwrap_or_default(), call.args.filter(Value::is_object).unwrap_or(json!({})));
            let leash = Arc::default();
            self.jobs.push_back(Job { number: self.numbers, key, name, args, turn: self.turns, leash, runs: false });
        }
    }

    /// Begins the next one that the model has asked for. They come one after the other, because each depends on what
    /// came of those before it.
    fn next_job(&mut self) {
        while let Some(job) = self.jobs.front_mut().filter(|job| !job.runs) {
            if job.turn != self.turns {
                self.jobs.pop_front(); // the person wants something else by now
                continue;
            }
            job.runs = true;
            let number = job.number;
            if self.turn.denied || self.turn.request.trim().is_empty() {
                let no = json!({"ok": false, "denied": true, "error": "No authorized action. Stop."});
                self.finish_job(number, no);
            } else if ONCE.contains(&job.name.as_str()) && self.turn.seen.contains(&job.signature()) {
                let done = "Already dispatched once. Do not repeat.";
                self.finish_job(number, json!({"ok": true, "duplicate": true, "message": done}));
            } else {
                let (name, mut args, leash) = (job.name.clone(), job.args.clone(), job.leash.clone());
                let (tools, around, tell) = (self.tools.clone(), self.around.clone(), self.tell.clone());
                let request = self.turn.request.clone();
                thread::spawn(move || {
                    if name == "draw_on_screen"
                        && let Some(found) = found_for(&tools, &request)
                    {
                        args["items"] = json!(found);
                    }
                    if let Ok(result) = use_tool(&tools, &around, &name, &args, &leash) {
                        let _ = tell.send(News::Done(number, result));
                    }
                });
                return;
            }
        }
    }

    fn on_done(&mut self, number: u64, result: Value) {
        let Some(job) = self.jobs.front().filter(|job| job.number == number) else { return };
        if is_something(&result["ok"]) && job.turn == self.turns {
            self.turn.seen.insert(job.signature());
            match job.name.as_str() {
                "clear_screen" => self.ink_until = 0.0,
                "draw_on_screen" | "set_caption_style" => {
                    let seconds = job.args["duration_seconds"].as_f64().unwrap_or(16.0);
                    self.ink_until = now() + seconds.min(90.0);
                }
                _ => {}
            }
        }
        self.finish_job(number, result);
        self.next_job();
    }

    /// Tells the model what came of it.
    fn finish_job(&mut self, number: u64, result: Value) {
        let Some(job) = self.jobs.pop_front_if(|job| job.number == number) else { return };
        if job.turn != self.turns {
            return;
        }
        self.turn.result(&job.name, &result);
        self.send(live::result(&job.key, &job.name, &result));
        self.active_at = now();
        self.after(&job);
    }

    /// The model may have said all before its last tool was through.
    fn after(&mut self, job: &Job) {
        if job.turn == self.turns && self.turn.finished && !self.works() {
            self.finish_turn();
        }
    }

    /// Whether a tool of this turn still works. One of an older turn holds nothing up.
    fn works(&self) -> bool {
        self.jobs.iter().any(|job| job.turn == self.turns)
    }
}

/// One AI at a time, so that the person can follow what happens.
fn use_tool(tools: &Tools, around: &Around, name: &str, args: &Value, leash: &Arc<Leash>) -> Result<Value, Stop> {
    match around.body.turn() {
        Ok(_turn) => leash.check().and_then(|()| tools.execute(name, args, leash)),
        Err(who) => Ok(json!({"ok": false, "error": who})),
    }
}

/// The marks for a request that names them. Windows finds them better than the model does.
fn found_for(tools: &Tools, request: &str) -> Option<Vec<Value>> {
    let found = match (object_request(request), tools.labels.frame().filter(|_| tools.labels.is_fresh())) {
        (Some(objects), Some(frame)) => things_in(&frame, objects),
        _ => match named_marks(request) {
            marks if marks.is_empty() => marks,
            marks => tools.labels.snap(&json!(marks), true).unwrap_or_default(),
        },
    };
    Some(found).filter(|found| !found.is_empty())
}

fn things_in(frame: &Frame, objects: (&str, &str)) -> Vec<Value> {
    let (most_wide, most_high) = objects::SIZE;
    let (wide, high) = (frame.shot.width(), frame.shot.height());
    let fits = (most_high as f64 * wide as f64 / high as f64).round() as usize;
    locate(frame.shot.small(most_wide.min(fits)).view(), objects)
}
