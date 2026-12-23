// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! One bar and one owner of the desktop: the small host makes room for the app. From tests/test_host.py. The pipes are real.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{self, Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use lightsuit_bar::talk::{Answer, Event, State};
use lightsuit_settings::Settings;
use serde_json::{Value, json};
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;

use super::fake::{Did, Stage};
use crate::host::{Host, More};
use crate::sys::{Door, Pipe, is};
use crate::{line, locked};

const KEY: &[u8] = b"made up for this test";

fn name() -> String {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    format!(r"\\.\pipe\lightsuit-rust-{}-{}", std::process::id(), COUNT.fetch_add(1, SeqCst))
}

fn soon(is: impl Fn() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(5);
    while !is() && Instant::now() < end {
        thread::sleep(Duration::from_millis(1));
    }
    is()
}

/// A host behind a made-up computer.
struct Small {
    stage: Stage,
    host: Arc<Host>,
}

impl Small {
    fn open(name: &str, stay: bool, idle: Duration) -> Small {
        let stage = Stage::with(false, |limits| (limits.turn, limits.answer) = (0.5, 0.05));
        let host = Host::with(stage.desk.clone(), &Settings::default(), name.into(), KEY.into(), stay, idle);
        host.begin().unwrap();
        Small { stage, host: Arc::new(host) }
    }

    /// Says when it has ended.
    fn end(&self) -> Receiver<()> {
        let ((tell, told), host) = (channel(), self.host.clone());
        thread::spawn(move || {
            host.wait();
            let _ = tell.send(());
        });
        told
    }
}

/// An AI app's connector, without the app.
struct App(Arc<Pipe>);

/// As a connector does it, which waits until the host is there.
fn connect(name: &str) -> Pipe {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        match Pipe::open(name) {
            Err(no) if is(&no, ERROR_FILE_NOT_FOUND) && Instant::now() < end => thread::sleep(Duration::from_millis(5)),
            other => return other.unwrap(),
        }
    }
}

impl App {
    fn open(name: &str) -> App {
        let pipe = connect(name);
        assert!(line::answer(&pipe, KEY).unwrap() && line::ask(&pipe, KEY).unwrap());
        pipe.send(br#"{"who": "Claude"}"#).unwrap();
        App(Arc::new(pipe))
    }

    fn send(&self, message: Value) {
        self.0.send(message.to_string().as_bytes()).unwrap();
    }

    fn call(&self, id: Value, tool: &str, args: Value) {
        self.send(json!({"id": id, "tool": tool, "args": args}));
    }

    fn next(&self) -> Value {
        serde_json::from_slice(&self.0.receive(1 << 20).unwrap()).unwrap()
    }

    /// Waits only so long, because sometimes there should be nothing.
    fn next_within(&self, time: Duration) -> Option<Value> {
        let ((tell, told), pipe) = (channel(), self.0.clone());
        thread::spawn(move || tell.send(pipe.receive(1 << 20)));
        told.recv_timeout(time).ok()?.ok().map(|message| serde_json::from_slice(&message).unwrap())
    }
}

fn text(reply: &Value) -> &str {
    reply["content"][0]["text"].as_str().unwrap()
}

/// What an AI app starts, with the app at its other end.
struct Connector {
    process: Child,
    lines: Receiver<Value>,
    count: u32,
}

impl Connector {
    fn open(mut program: Command, pipe: &str) -> Connector {
        // Should it not find this host, no other one starts.
        let program = program.env("LIGHTSUIT_PIPE", pipe).env("LIGHTSUIT_HOST", "cmd /c exit 1");
        let mut process = program.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let (said, (tell, lines)) = (BufReader::new(process.stdout.take().unwrap()), channel());
        thread::spawn(move || {
            said.lines().map_while(Result::ok).try_for_each(|line| tell.send(serde_json::from_str(&line).unwrap()))
        });
        Connector { process, lines, count: 0 }
    }

    fn say(&mut self, message: Value) {
        writeln!(self.process.stdin.as_mut().unwrap(), "{message}").unwrap();
    }

    fn next(&self) -> Value {
        self.lines.recv_timeout(Duration::from_secs(60)).expect("the connector says nothing")
    }

    fn begin(&mut self, tool: &str, args: Value) -> u32 {
        self.count += 1;
        let params = json!({"name": tool, "arguments": args});
        self.say(json!({"jsonrpc": "2.0", "id": self.count, "method": "tools/call", "params": params}));
        self.count
    }

    fn call(&mut self, tool: &str, args: Value) -> Value {
        let (id, mut reply) = (self.begin(tool, args), self.next());
        assert_eq!(reply["id"], id, "{reply}");
        reply["result"].take()
    }
}

/// As cargo test alone does not build it.
fn connector_in_rust(root: &Path) -> PathBuf {
    let mut cargo = Command::new(env!("CARGO"));
    cargo.args(["build", "--locked", "--package", "lightsuit-connector", "--message-format", "json"]).current_dir(root);
    let said = String::from_utf8(cargo.output().unwrap().stdout).unwrap();
    let parts = said.lines().map(|line| serde_json::from_str::<Value>(line).unwrap());
    let programs: Vec<_> = parts.filter_map(|part| part["executable"].as_str().map(PathBuf::from)).collect();
    programs.into_iter().next().unwrap_or_else(|| panic!("{said}"))
}

const FOREVER: Duration = Duration::from_secs(600);

#[test]
fn the_small_host_finishes_and_the_app_takes_over() {
    let name = name();
    let small = Small::open(&name, false, FOREVER);
    let ended = small.end();
    let app = App::open(&name);
    app.call(json!(1), "look", json!({}));
    let reply = app.next();
    assert_eq!((&reply["id"], &reply["isError"]), (&json!(1), &json!(true)), "nobody has allowed it");
    assert!(text(&reply).contains("has not answered") || text(&reply).contains("closed"), "{reply}");
    let turn = small.stage.desk.turn("Claude").unwrap(); // some work in progress
    let big = Small::open(&name, true, FOREVER);
    thread::sleep(Duration::from_millis(100));
    assert!(ended.try_recv().is_err(), "work in progress is finished");
    drop(turn);
    ended.recv_timeout(Duration::from_secs(5)).unwrap();
    drop(small);
    assert!(app.0.receive(100).is_err(), "its apps learn of it");
    let app = App::open(&name);
    app.call(json!("a"), "dance", json!({}));
    assert_eq!(text(&app.next()), "Lightsuit has no tool called dance.");
    line::ask_to_leave(&name, KEY);
    let ended = big.end();
    assert!(ended.recv_timeout(Duration::from_millis(100)).is_err(), "the app itself stays");
}

#[test]
fn only_one_can_have_the_name() {
    let name = name();
    let small = Small::open(&name, false, FOREVER);
    let other = Host::with(small.stage.desk.clone(), &Settings::default(), name.clone(), KEY.into(), false, FOREVER);
    assert_eq!(other.begin().unwrap_err(), "Another Lightsuit host is already running.");
    drop((other, small));
    assert!(soon(|| Door::open(&name).is_ok()), "and when it has gone, the name is free");
}

/// Apps go on running for days with the connector that they have started, so an update meets those in Python, too.
#[test]
fn both_connectors_get_along_with_it() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap();
    let home = env::temp_dir().join(format!("lightsuit-connectors-{}", process::id()));
    // It looks for the key three folders above itself.
    let own = home.join("target").join("release").join("lightsuit-mcp.exe");
    fs::create_dir_all(own.parent().unwrap()).unwrap();
    fs::copy(connector_in_rust(root), &own).unwrap();
    let mut python = Command::new(root.join(".venv").join("Scripts").join("python.exe"));
    let main = "import sys, pathlib; from lightsuit import link; link.DATA = pathlib.Path(sys.argv[1]); \
                from lightsuit.mcp_server import main; main()";
    python.env("PYTHONPATH", root.join("src")).args(["-X", "utf8", "-c", main]).arg(&home);
    let mut programs = vec![Command::new(&own)];
    // Only somebody's own copy may be without Python, and not the machine that has to find out.
    if Path::new(python.get_program()).exists() || env::var_os("CI").is_some() {
        programs.push(python);
    }

    let (name, key) = (name(), line::host_key(&home).unwrap());
    let stage = Stage::with(false, |limits| limits.turn = 60.0);
    let host = Host::with(stage.desk.clone(), &Settings::default(), name.clone(), key, true, FOREVER);
    host.begin().unwrap();
    for program in programs {
        let is_rust = program.get_program() == own.as_os_str();
        let mut app = Connector::open(program, &name);
        app.say(json!({"id": "hello", "method": "initialize", "params": {"clientInfo": {"name": "claude-ai"}}}));
        assert_eq!(app.next()["id"], "hello");
        stage.answer(&[Answer::Deny, Answer::Allow]);
        let reply = app.call("look", json!({"window": "form"}));
        assert_eq!((text(&reply), &reply["isError"]), ("The person said no. Do not try it another way.", &json!(true)));
        let reply = app.call("look", json!({"window": "form"}));
        assert!(text(&reply).starts_with("Screenshot 300x200 of “Form”, the window you work in."), "{reply}");
        assert_eq!((&reply["content"][1]["type"], &reply["isError"]), (&json!("image"), &json!(false)));
        let asked = std::mem::take(&mut stage.fake.said().asked);
        assert!(asked.len() == 2 && asked[0].0 == "Let Claude use this computer?", "{asked:?}");

        let reply =
            app.call("act", json!({"steps": [{"do": "click", "target": "Save"}, {"do": "type", "text": "ação 😀"}]}));
        assert!(text(&reply).starts_with("1. Done: Click “Save”\n2. Done: Type “ação 😀”\n"), "{reply}");
        let did = std::mem::take(&mut stage.fake.said().did);
        assert_eq!(did, [Did::Click(1, (130, 78), "left".into(), 1), Did::Write(1, "ação 😀".into())]);
        let reply = app.call("look", json!({"window": "\\ \" ação “x” 😀\n"}));
        assert!(text(&reply).starts_with("No window matches “\\ \" ação “x” 😀”."), "{reply}");

        // Two at the same time, of which one is taken back before it has the turn.
        let turn = stage.desk.turn("Gemini").unwrap();
        let (gone, last) = (app.begin("look", json!({})), app.begin("dance", json!({})));
        assert_eq!(app.next()["id"], last);
        app.say(json!({"method": "notifications/cancelled", "params": {"requestId": gone}}));
        drop(turn);
        assert_eq!(text(&app.call("dance", json!({}))), "Lightsuit has no tool called dance.");

        drop(app.process.stdin.take()); // the app closes
        // The one in Python can stumble over its own last answer then, which nobody reads any more.
        assert!(app.process.wait().unwrap().success() || !is_rust);
    }
    host.hear(&Event::Close);
    host.wait();
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn whoever_does_not_know_the_key_is_told_nothing() {
    let name = name();
    let small = Small::open(&name, false, FOREVER);
    let stranger = Pipe::open(&name).unwrap();
    assert!(!line::answer(&stranger, b"another key").unwrap());
    assert!(stranger.receive(100).is_err(), "and hung up on");
    let silent = Pipe::open(&name).unwrap(); // says nothing at all
    let app = App::open(&name);
    app.call(json!(1), "dance", json!({}));
    assert_eq!(text(&app.next()), "Lightsuit has no tool called dance.", "nobody else has to wait for that one");
    line::ask_to_leave(&name, b"another key"); // without an error
    assert!(small.end().recv_timeout(Duration::from_millis(50)).is_err());
    drop(silent);
}

#[test]
fn it_leaves_when_nobody_needs_it() {
    let name = name();
    let small = Small::open(&name, false, Duration::from_secs(1));
    let ended = small.end();
    let app = App::open(&name);
    app.call(json!(1), "dance", json!({}));
    app.next();
    assert!(ended.recv_timeout(Duration::from_millis(1500)).is_err(), "not while there is an app");
    drop(app);
    ended.recv_timeout(Duration::from_secs(10)).unwrap();
}

#[derive(Default)]
struct Update {
    busy: AtomicU32,
    heard: std::sync::Mutex<Vec<Event>>,
    closed: AtomicU32,
}

impl More for Update {
    fn on_event(&self, event: &Event) {
        locked(&self.heard).push(event.clone());
    }
    fn is_busy(&self) -> bool {
        self.busy.load(SeqCst) > 0
    }
    fn connected(&self) -> Vec<String> {
        vec!["Claude".into()]
    }
    fn close(&self) {
        self.closed.fetch_add(1, SeqCst);
    }
}

#[test]
fn the_bar_opens_pages() {
    let small = Small::open(&name(), true, FOREVER);
    for (event, page) in [
        (Event::KeyPage, "https://aistudio.google.com/apikey"),
        (Event::UpdatePage, "https://github.com/Pedrowtst/lightsuit/releases/latest"),
        (Event::FeedbackPage, "https://github.com/Pedrowtst/lightsuit/issues/new?"),
    ] {
        small.host.hear(&event);
        assert!(soon(|| !small.stage.fake.said().pages.is_empty()));
        let opened = small.stage.fake.said().pages.remove(0);
        assert!(opened.starts_with(page), "{opened}");
    }
}

#[test]
fn nobody_is_left_alone_with_half_an_update() {
    let small = Small::open(&name(), false, Duration::from_secs(1));
    let update = Arc::new(Update { busy: AtomicU32::new(1), ..Default::default() });
    small.host.add(update.clone());
    small.host.hear(&Event::UpdateLook);
    assert_eq!(*locked(&update.heard), [Event::UpdateLook]);
    let ended = small.end();
    assert!(ended.recv_timeout(Duration::from_millis(1500)).is_err());
    update.busy.store(0, SeqCst);
    ended.recv_timeout(Duration::from_secs(10)).unwrap();
    drop(small);
    assert!(soon(|| update.closed.load(SeqCst) == 1), "it learns of the end, once");
}

#[test]
fn closing_the_bar_ends_everything() {
    let name = name();
    let small = Small::open(&name, true, FOREVER);
    let ended = small.end();
    small.stage.fake.hurry.store(1, SeqCst);
    let (desk, session, (tell, told)) = (small.stage.desk.clone(), small.stage.session.clone(), channel());
    let steps = json!({"steps": [{"do": "wait", "seconds": 5}, {"do": "click", "target": "Save"}]});
    thread::spawn(move || tell.send(desk.call(&session, "act", &steps)));
    assert!(soon(|| small.stage.fake.drives().last().is_some_and(|drive| drive.state == State::Working)));
    small.host.hear(&Event::Close);
    let said = told.recv_timeout(Duration::from_secs(2)).unwrap().unwrap_err().0;
    assert!(said.contains("The person closed Lightsuit. Stop, and ask them before you do anything else."), "{said}");
    ended.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(small.stage.fake.did(), Vec::<Did>::new());
}

#[test]
fn calls_overlap_and_can_be_taken_back() {
    let name = name();
    let small = Small::open(&name, true, FOREVER);
    let app = App::open(&name);
    let turn = small.stage.desk.turn("Gemini").unwrap();
    app.call(json!("slow"), "look", json!({}));
    app.call(json!([1, "odd"]), "dance", json!({}));
    let reply = app.next();
    assert_eq!(reply["id"], json!([1, "odd"]), "that one does not have to wait");
    app.send(json!({"cancel": "slow"}));
    app.send(json!({"cancel": "never heard of"}));
    assert_eq!(app.next_within(Duration::from_millis(900)), None, "nobody wants its answer any more");
    drop(turn);
}

#[test]
fn an_app_that_makes_no_sense_is_hung_up_on() {
    let name = name();
    let _small = Small::open(&name, true, FOREVER);
    for message in ["nonsense", "[]", "{\"tool\": \"look\"}", "{\"id\": 1"] {
        let app = App::open(&name);
        app.0.send(message.as_bytes()).unwrap();
        assert!(app.0.receive(100).is_err(), "{message}");
    }
    let app = App::open(&name);
    let _ = app.0.send(&vec![b' '; 4_000_001]);
    assert!(app.0.receive(100).is_err(), "that is far too long");
    // An AI may send half a letter, and arguments of any kind.
    let app = App::open(&name);
    for (args, says) in [(r#"{"window": "\ud83d"}"#, ""), ("null", ""), ("[1]", ""), ("\"x\"", "")] {
        app.0.send(format!(r#"{{"id": 1, "tool": "dance", "args": {args}}}"#).as_bytes()).unwrap();
        assert!(text(&app.next()).contains(says));
    }
}

#[test]
fn a_long_message_arrives_whole() {
    let name = name();
    let door = Arc::new(Door::open(&name).unwrap());
    let its = door.clone();
    let echo = thread::spawn(move || {
        let pipe = its.accept().unwrap();
        pipe.send(&pipe.receive(4_000_000).unwrap()).unwrap();
        pipe.program()
    });
    let pipe = Pipe::open(&name).unwrap();
    let message: Vec<u8> = (0..3_000_000u32).map(|n| (n % 251) as u8).collect();
    pipe.send(&message).unwrap();
    assert!(pipe.receive(4_000_000).unwrap() == message);
    assert_eq!(echo.join().unwrap(), std::process::id(), "Windows says who is at the other end");
    let its = door.clone();
    let waits = thread::spawn(move || its.accept().is_err());
    thread::sleep(Duration::from_millis(30));
    door.close();
    assert!(waits.join().unwrap(), "and nobody waits there for ever");
}
