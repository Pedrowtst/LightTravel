// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The real bar, desk, sound and models, for what the assistant asks of them. It only passes on.

use std::path::PathBuf;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use lighttravel_bar::talk::Command;
use lighttravel_brain::{Aside, CLAUDE_TITLES, CLAUDE_VERSION, Claude, Gemini, Mind, Reply, Whom, Wire, instructions};
use lighttravel_host::{self as host, Audit, Halt, Overlay, Session};
use lighttravel_settings::Settings;
use lighttravel_settings::log::record;
use lighttravel_web::{Client, Trouble};
use serde_json::Value;

use crate::agent::Outside;
use crate::around::{Around, Bar, Desk, Diary};
use crate::errands::{Ears, Minds, Wits, tools};
use crate::{device, line, live, lock};

const PATIENCE: Duration = Duration::from_secs(20); // with a model that says nothing,
const MORE_PATIENCE: Duration = Duration::from_secs(90); // and with one that thinks before it says something
const ASKS: Duration = Duration::from_millis(20); // between two looks whether its answer is still wanted
const WARM: Duration = Duration::from_secs(45); // so long a line surely stays open
/// Helps out when nobody has given a key for the other one, or when that has no more to give.
const CLAUDE: &str = "claude-haiku-5-5";
const GEMINI: &str = "gemini-3.5-flash-lite";

struct Real {
    overlay: Arc<Overlay>,
    desk: Arc<host::Desk>,
    session: Session,
    audit: Audit,
    /// Where a record goes, if the person wants one.
    record: Option<PathBuf>,
}

pub fn around(settings: &Settings, overlay: Arc<Overlay>, desk: Arc<host::Desk>) -> Around {
    let record = settings.record.then(|| settings.data.clone());
    let real =
        Arc::new(Real { overlay, desk, session: Session::of_the_person(), audit: Audit::open(settings), record });
    Around { bar: real.clone(), desk: real.clone(), diary: real }
}

impl Bar for Real {
    fn send(&self, command: Command) {
        self.overlay.send(command);
    }
}

impl Desk for Real {
    fn wants(&self, words: &str) {
        self.session.wants(words);
    }
    fn wants_more(&self, words: &str) {
        self.session.wants_more(words);
    }
    fn set_title(&self, title: &str) {
        self.session.set_title(title);
    }
    fn act(&self, steps: &mut dyn Iterator<Item = Value>) -> Result<(Vec<Value>, bool), Halt> {
        self.desk.act_along(&self.session, steps)
    }
    fn call(&self, tool: &str, args: &Value) -> Result<Vec<Value>, Halt> {
        self.desk.call(&self.session, tool, args)
    }
    fn is_stopped(&self) -> bool {
        self.desk.is_stopped()
    }
    fn halt(&self) {
        self.desk.halt(&self.session);
    }
    fn finish(&self, done: bool) {
        self.desk.finish_own(&self.session, done);
    }
    fn minimize_all(&self) {
        lighttravel_windows::window_control("minimize_all", None);
    }
    fn pass_on(&self, request: &str, said: &str) -> bool {
        self.desk.pass_on(request, said)
    }
    fn has_partner(&self) -> bool {
        self.desk.has_partner()
    }
    fn on_say(&self, says: Box<dyn Fn(&str) -> bool + Send + Sync>) {
        self.desk.on_say(says);
    }
}

impl Diary for Real {
    fn begin(&self, brain: &str, ears: &str) -> String {
        self.audit.session(brain, ears)
    }
    fn end(&self, session: &str, status: &str) {
        self.audit.end(session, status);
    }
    fn record(&self, what: &str) {
        self.record.iter().for_each(|data| record(data, what));
    }
}

/// A line to a model that thinks. It stays open between two requests.
struct Phone {
    client: Arc<Client>,
    /// Something small to ask for.
    hello: String,
    used: Mutex<Option<Instant>>,
}

impl Phone {
    fn new(base: &str, headers: &[(&str, &str)], hello: String, patience: Duration) -> Arc<Phone> {
        let client = Arc::new(Client::new(base, headers, patience));
        Arc::new(Phone { client, hello, used: Mutex::default() })
    }

    /// Opening a line takes a while, so that happens while the person still speaks.
    fn warm_up(self: &Arc<Self>) {
        if lock(&self.used).replace(Instant::now()).is_none_or(|used| used.elapsed() > WARM) {
            let phone = self.clone();
            thread::spawn(move || drop(phone.client.get(&phone.hello)));
        }
    }
}

/// What comes of a question to a model.
enum Came {
    Piece(Vec<u8>),
    End(Result<lighttravel_web::Reply, Trouble>),
}

impl Wire for Phone {
    /// On a thread of its own, because a model says nothing for most of a second, and whoever goes on speaking meanwhile must
    /// not wait for an answer that nobody wants any more.
    fn ask(&self, path: &str, body: &str, piece: &mut dyn FnMut(&[u8]) -> bool) -> Result<Reply, String> {
        let (client, path, body, (give, get)) = (self.client.clone(), path.to_owned(), body.to_owned(), channel());
        thread::spawn(move || {
            let said = client.stream(&path, &body, &mut |part| give.send(Came::Piece(part.to_vec())).is_ok());
            let _ = give.send(Came::End(said));
        });
        *lock(&self.used) = Some(Instant::now());
        let unwanted = Ok(Reply { status: 200, no: vec![] });
        loop {
            match get.recv_timeout(ASKS) {
                Ok(Came::Piece(part)) if !piece(&part) => return unwanted,
                Err(RecvTimeoutError::Timeout) if !piece(&[]) => return unwanted,
                Ok(Came::Piece(_)) | Err(RecvTimeoutError::Timeout) => {}
                Ok(Came::End(Ok(reply))) => return Ok(Reply { status: reply.status, no: reply.body }),
                Ok(Came::End(Err(Trouble::TookTooLong))) => return Err("it took too long".into()),
                Ok(Came::End(Err(Trouble::Broken(words)))) => return Err(words),
                Err(RecvTimeoutError::Disconnected) => return Err("the line broke".into()),
            }
        }
    }
}

/// The models for which there is a key, the chosen one first.
fn minds(settings: &Settings) -> (Minds, Vec<Arc<Phone>>) {
    let (chosen, level) = (settings.brain_model.as_str(), settings.deep_thinking.as_str());
    let thinking = if settings.thinking == "minimal" { "quick" } else { &settings.thinking };
    let takes_time = ["low", "medium", "high"].contains(&level);
    let (words, tools) = (instructions(false), tools(takes_time));
    let (more_words, all_tools) = (instructions(true), self::tools(false));
    // Who takes their time for what is hard: the one that somebody has chosen, or else the same.
    let deep_of = |maker: &str, model: &str| match settings.deep_model.as_str() {
        deep if deep.starts_with(maker) => deep.to_owned(),
        _ => model.to_owned(),
    };
    let (mut minds, mut phones): (Minds, _) = (vec![], vec![]);
    if !settings.claude_key.is_empty() {
        let model = if chosen.starts_with("claude") { chosen } else { CLAUDE };
        let headers = [("x-api-key", settings.claude_key.as_str()), ("anthropic-version", CLAUDE_VERSION)];
        let with_titles = [headers[0], headers[1], ("anthropic-beta", CLAUDE_TITLES)];
        let dial = |headers: &[(&str, &str)], patience| {
            Phone::new("https://api.anthropic.com", headers, format!("/v1/models/{model}"), patience)
        };
        let phone = dial(&headers, PATIENCE);
        let deep = takes_time.then(|| {
            let (plain, titles) = (dial(&headers, MORE_PATIENCE), dial(&with_titles, MORE_PATIENCE));
            let deep = Claude::new(plain, &deep_of("claude", model), level, &more_words, &all_tools);
            Box::new(deep.with_titles(titles)) as Box<dyn Mind>
        });
        let quick = |words: &str, tools: &Value| Box::new(Claude::new(phone.clone(), model, "quick", words, tools));
        let ears = Ears {
            whom: quick(&Whom::instructions(), &Whom::tools()),
            aside: quick(&Aside::instructions(), &Aside::tools()),
        };
        let quick = Box::new(Claude::new(phone.clone(), model, thinking, &words, &tools));
        minds.push(Wits { quick, deep, ears });
        phones.push(phone);
    }
    if !settings.gemini_key.is_empty() {
        let model = if chosen.starts_with("gemini") { chosen } else { GEMINI };
        let headers = [("x-goog-api-key", settings.gemini_key.as_str())];
        let google = "https://generativelanguage.googleapis.com";
        let dial = |patience| Phone::new(google, &headers, format!("/v1beta/models/{model}"), patience);
        let phone = dial(PATIENCE);
        let deep = takes_time.then(|| {
            let deep = deep_of("gemini", model);
            Box::new(Gemini::new(dial(MORE_PATIENCE), &deep, level, &more_words, &all_tools)) as Box<dyn Mind>
        });
        let quick = |words: &str, tools: &Value| Box::new(Gemini::new(phone.clone(), model, "quick", words, tools));
        let ears = Ears {
            whom: quick(&Whom::instructions(), &Whom::tools()),
            aside: quick(&Aside::instructions(), &Aside::tools()),
        };
        let quick = Box::new(Gemini::new(phone.clone(), model, thinking, &words, &tools));
        minds.push(Wits { quick, deep, ears });
        phones.push(phone);
    }
    if chosen.starts_with("gemini") {
        minds.reverse();
        phones.reverse();
    }
    (minds, phones)
}

pub fn outside() -> Outside {
    let first = Arc::new(Mutex::new(None::<Arc<Phone>>));
    let theirs = first.clone();
    Outside {
        dials: Box::new(|key, setup, tell| line::dial(live::GOOGLE, key, setup, tell)),
        opens_sound: Box::new(device::open),
        minds: Box::new(move |settings| {
            let (minds, phones) = minds(settings);
            *lock(&theirs) = phones.into_iter().next();
            minds
        }),
        warms_up: Box::new(move || lock(&first).iter().for_each(Phone::warm_up)),
    }
}
