// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The real bar, desk, sound and models, for what the assistant asks of them. It only passes on.

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use lighttravel_bar::talk::Command;
use lighttravel_brain::{CLAUDE_VERSION, Claude, Gemini, Mind, Reply, Wire, instructions};
use lighttravel_host::{self as host, Audit, Halt, Overlay, Session};
use lighttravel_settings::Settings;
use lighttravel_web::{Client, Trouble};
use serde_json::Value;

use crate::agent::Outside;
use crate::around::{Around, Bar, Desk, Diary};
use crate::errands::{Minds, tools};
use crate::{device, line, live, lock};

const PATIENCE: Duration = Duration::from_secs(20); // with a model that says nothing
const WARM: Duration = Duration::from_secs(45); // so long a line surely stays open
/// Helps out when nobody has given a key for the other one, or when that has no more to give.
const CLAUDE: &str = "claude-haiku-5-5";
const GEMINI: &str = "gemini-3.5-flash-lite";

struct Real {
    overlay: Arc<Overlay>,
    desk: Arc<host::Desk>,
    session: Session,
    audit: Audit,
}

pub fn around(settings: &Settings, overlay: Arc<Overlay>, desk: Arc<host::Desk>) -> Around {
    let real = Arc::new(Real { overlay, desk, session: Session::of_the_person(), audit: Audit::open(settings) });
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
}

/// A line to a model that thinks. It stays open between two requests.
struct Phone {
    client: Client,
    /// Something small to ask for.
    hello: String,
    used: Mutex<Option<Instant>>,
}

impl Phone {
    fn new(base: &str, headers: &[(&str, &str)], hello: String) -> Arc<Phone> {
        Arc::new(Phone { client: Client::new(base, headers, PATIENCE), hello, used: Mutex::default() })
    }

    /// Opening a line takes a while, so that happens while the person still speaks.
    fn warm_up(self: &Arc<Self>) {
        if lock(&self.used).replace(Instant::now()).is_none_or(|used| used.elapsed() > WARM) {
            let phone = self.clone();
            thread::spawn(move || drop(phone.client.get(&phone.hello)));
        }
    }
}

impl Wire for Phone {
    fn ask(&self, path: &str, body: &str, piece: &mut dyn FnMut(&[u8]) -> bool) -> Result<Reply, String> {
        let said = self.client.stream(path, body, piece);
        *lock(&self.used) = Some(Instant::now());
        said.map(|reply| Reply { status: reply.status, no: reply.body }).map_err(|trouble| match trouble {
            Trouble::TookTooLong => "it took too long".into(),
            Trouble::Broken(words) => words,
        })
    }
}

/// The models for which there is a key, the chosen one first.
fn minds(settings: &Settings) -> (Minds, Vec<Arc<Phone>>) {
    let (tools, words, chosen) = (tools(), instructions(), settings.brain_model.as_str());
    let thinking = if settings.thinking == "minimal" { "quick" } else { &settings.thinking };
    let (mut minds, mut phones): (Minds, _) = (vec![], vec![]);
    if !settings.claude_key.is_empty() {
        let model = if chosen.starts_with("claude") { chosen } else { CLAUDE };
        let headers = [("x-api-key", settings.claude_key.as_str()), ("anthropic-version", CLAUDE_VERSION)];
        let phone = Phone::new("https://api.anthropic.com", &headers, format!("/v1/models/{model}"));
        minds.push(Box::new(Claude::new(phone.clone(), model, thinking, &words, &tools)) as Box<dyn Mind>);
        phones.push(phone);
    }
    if !settings.gemini_key.is_empty() {
        let model = if chosen.starts_with("gemini") { chosen } else { GEMINI };
        let headers = [("x-goog-api-key", settings.gemini_key.as_str())];
        let google = "https://generativelanguage.googleapis.com";
        let phone = Phone::new(google, &headers, format!("/v1beta/models/{model}"));
        minds.push(Box::new(Gemini::new(phone.clone(), model, thinking, &words, &tools)));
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
