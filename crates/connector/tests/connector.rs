// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The connector as AI apps have it: a program of its own that speaks over its input and its output, and starts a host
//! once one is needed. The host here is made up. It answers with what it has got, where a real one uses the computer.
#![cfg(windows)]

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{self, Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, sleep};
use std::time::{Duration, Instant};
use std::{env, fs};

use serde_json::{Value, json};
use sys::{Door, Pipe};
use windows::Win32::Foundation::ERROR_ACCESS_DENIED;

// The made-up host lets apps in as the real one does.
#[allow(dead_code)]
#[path = "../../host/src/line.rs"]
mod line;
#[allow(dead_code)]
#[path = "../../host/src/sys.rs"]
mod sys;
#[allow(dead_code)]
#[path = "../src/texts.rs"]
mod texts;

fn locked<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|broken| broken.into_inner())
}

const PROGRAM: &str = env!("CARGO_BIN_EXE_lighttravel-mcp");
const PATIENCE: Duration = Duration::from_secs(30); // with a computer that is busy
const DATA: &str = "LIGHTTRAVEL_TEST_DATA"; // where the made-up host writes down that it has started
const HOW: &str = "LIGHTTRAVEL_TEST_HOST"; // what is wrong with it

// --- the host -------------------------------------------------------------------------------------------------------

/// In a process of its own, because LIGHTTRAVEL_HOST names this one in the other tests.
#[test]
fn made_up_host() {
    let Some(data) = env::var_os(DATA).map(PathBuf::from) else { return };
    let started = data.join("started.txt");
    let before = fs::read_to_string(&started).unwrap_or_default();
    fs::write(&started, format!("{before}{}\n", process::id())).unwrap();
    match env::var(HOW).as_deref() {
        Ok("fails") => process::exit(1),
        Ok("met another one") if before.is_empty() => process::exit(0),
        Ok("is slow") => sleep(Duration::from_secs(3)),
        _ => {}
    }
    let key = line::host_key(&data).unwrap();
    let door = match Door::open(&line::name()) {
        Err(no) if sys::is(&no, ERROR_ACCESS_DENIED) => process::exit(0), // another one was quicker
        door => door.unwrap(),
    };
    thread::spawn(move || {
        while fs::remove_file(data.join("end")).is_err() {
            sleep(Duration::from_millis(10));
        }
        process::exit(1); // as suddenly as if somebody had killed it
    });
    let cancelled = Arc::new(AtomicUsize::new(0));
    loop {
        let (pipe, key, cancelled) = (door.accept().unwrap(), key.clone(), cancelled.clone());
        thread::spawn(move || talk(&pipe, &key, &cancelled));
    }
}

/// Says who has asked what, and how many calls were taken back before.
fn talk(pipe: &Arc<Pipe>, key: &[u8], cancelled: &Arc<AtomicUsize>) -> windows::core::Result<()> {
    if !line::let_in(pipe, key)? {
        return Ok(());
    }
    let read = || pipe.receive(4_000_000).map(|message| serde_json::from_slice::<Value>(&message).unwrap());
    let hello = read()?;
    if hello["leave"] == true {
        process::exit(0);
    }
    loop {
        let call = read()?;
        if !call["cancel"].is_null() {
            cancelled.fetch_add(1, SeqCst);
            continue;
        }
        let (pipe, who, cancelled) = (pipe.clone(), hello["who"].clone(), cancelled.clone());
        thread::spawn(move || {
            sleep(Duration::from_secs_f64(call["args"]["seconds"].as_f64().unwrap_or(0.0)));
            let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
            let said = match text(&call["tool"]).as_str() {
                "which" => process::id().to_string(),
                tool => format!("{}|{tool}|{}|{}", text(&who), text(&call["args"]["say"]), cancelled.load(SeqCst)),
            };
            let reply = json!({"id": call["id"], "content": [{"type": "text", "text": said}], "isError": false});
            let _ = pipe.send(reply.to_string().as_bytes()); // the app may have gone meanwhile
        });
    }
}

// --- the apps -------------------------------------------------------------------------------------------------------

/// Like an installed LightTravel, where "current" leads to the folder of a version.
struct Home {
    folder: PathBuf,
    program: PathBuf,
    pipe: String,
}

impl Home {
    fn new() -> Home {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let number = format!("{}-{}", process::id(), COUNT.fetch_add(1, SeqCst));
        let folder = env::temp_dir().join(format!("lighttravel connector {number}"));
        let version = folder.join(r"versions\0.6.0");
        let itself = version.join("lighttravel-mcp.exe");
        fs::create_dir_all(version).unwrap();
        fs::create_dir_all(folder.join("data")).unwrap();
        fs::copy(PROGRAM, &itself).unwrap();
        let mut link = Command::new("cmd");
        link.args(["/c", "mklink", "/J", "current", r"versions\0.6.0"]).current_dir(&folder).output().unwrap();
        let through = folder.join(r"current\lighttravel-mcp.exe");
        assert!(through.exists() || env::var_os("CI").is_none(), "only something like Windows has no such links");
        let program = if through.exists() { through } else { itself };
        Home { folder, program, pipe: format!(r"\\.\pipe\lighttravel-connector-{number}") }
    }

    /// An AI app that has started the connector, which finds a host like this.
    fn app(&self, how: &str) -> App {
        let host = format!("\"{}\" --exact made_up_host", env::current_exe().unwrap().display());
        self.app_with(&host, how)
    }

    fn app_with(&self, host: &str, how: &str) -> App {
        let mut program = Command::new(&self.program);
        program.env("LIGHTTRAVEL_PIPE", &self.pipe).env("LIGHTTRAVEL_HOST", host);
        program.env(DATA, self.folder.join("data")).env(HOW, how);
        let mut process = program.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let (said, (tell, lines)) = (BufReader::new(process.stdout.take().unwrap()), channel());
        thread::spawn(move || {
            said.lines().map_while(Result::ok).try_for_each(|line| tell.send(serde_json::from_str(&line).unwrap()))
        });
        App { process, lines, kept: HashMap::new(), count: 0 }
    }

    /// How many hosts there have been.
    fn started(&self) -> usize {
        fs::read_to_string(self.folder.join("data").join("started.txt")).unwrap_or_default().lines().count()
    }

    /// Whether there was a host. It has gone when this returns.
    fn end_host(&self) -> bool {
        let told = self.folder.join("data").join("end");
        fs::write(&told, "").unwrap();
        let end = Instant::now() + Duration::from_secs(2);
        while told.exists() && Instant::now() < end {
            sleep(Duration::from_millis(5));
        }
        fs::remove_file(told).is_err()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        while self.started() > 0 && self.end_host() {}
        let _ = fs::remove_dir(self.folder.join("current")); // the link, and not what it leads to
        let _ = fs::remove_dir_all(&self.folder);
    }
}

struct App {
    process: Child,
    lines: Receiver<Value>,
    kept: HashMap<u64, String>,
    count: u64,
}

impl App {
    fn say(&mut self, message: &Value) {
        writeln!(self.process.stdin.as_mut().unwrap(), "{message}").unwrap();
    }

    fn call(&mut self, tool: &str, args: Value) -> (u64, Value) {
        self.count += 1;
        let params = json!({"name": tool, "arguments": args});
        (self.count, json!({"jsonrpc": "2.0", "id": self.count, "method": "tools/call", "params": params}))
    }

    fn send(&mut self, tool: &str, args: Value) -> u64 {
        let (id, call) = self.call(tool, args);
        self.say(&call);
        id
    }

    /// What the AI reads. Other answers may come first.
    fn answer_within(&mut self, id: u64, patience: Duration) -> Option<String> {
        let end = Instant::now() + patience;
        while !self.kept.contains_key(&id) {
            let reply = self.lines.recv_timeout(end.saturating_duration_since(Instant::now())).ok()?;
            let said = reply["result"]["content"][0]["text"].as_str().unwrap_or_else(|| panic!("{reply}")).to_owned();
            self.kept.insert(reply["id"].as_u64().unwrap(), said);
        }
        self.kept.remove(&id)
    }

    fn answer(&mut self, id: u64) -> String {
        self.answer_within(id, PATIENCE).expect("no answer")
    }

    fn ask(&mut self, args: Value) -> String {
        let id = self.send("look", args);
        self.answer(id)
    }

    /// The app closes. Its connector has to go, too, and then nobody else may hold the end of its output.
    fn end(mut self) {
        drop(self.process.stdin.take());
        assert!(self.process.wait().unwrap().success());
        let rest = self.lines.recv_timeout(PATIENCE);
        assert_eq!(rest, Err(RecvTimeoutError::Disconnected), "somebody still holds the output of the connector");
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

// --- what it says by itself ----------------------------------------------------------------------------------------

/// What the connector says to these lines, without a host.
fn said(lines: &[u8]) -> String {
    let mut process = Command::new(PROGRAM).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    process.stdin.take().unwrap().write_all(lines).unwrap();
    let done = process.wait_with_output().unwrap();
    assert!(done.status.success());
    String::from_utf8(done.stdout).unwrap()
}

#[test]
fn every_line_gets_its_answer() {
    let answer = |id: &str, says: &str| format!(r#"{{"jsonrpc": "2.0", "id": {id}, {says}}}"#);
    let hello = |id: &str, version: &str| {
        let about = format!(r#"{{"name": "lighttravel", "title": "LightTravel", "version": "{}"}}"#, texts::VERSION);
        let can = r#""capabilities": {"tools": {}, "prompts": {}}"#;
        let says = format!(
            r#""protocolVersion": "{version}", {can}, "serverInfo": {about}, "instructions": {}"#,
            json!(texts::INSTRUCTIONS)
        );
        answer(id, &format!(r#""result": {{{says}}}"#))
    };
    let tools = |id: &str| answer(id, r#""result": {"tools": TOOLS}"#);
    let fine = |id: &str| answer(id, r#""result": {}"#);
    let wrong =
        |id: &str, code: i32, why: &str| answer(id, &format!(r#""error": {{"code": {code}, "message": "{why}"}}"#));
    let unknown = |id: &str, what: &str| wrong(id, -32601, &format!("Unknown method: {what}"));
    let no_json = || wrong("null", -32700, "Not JSON");
    let (name, title, about, text) = texts::PROMPT;
    let only = format!(r#"{{"name": "{name}", "title": "{title}", "description": "{about}"}}"#);
    let words = format!(r#"{{"role": "user", "content": {{"type": "text", "text": "{text}"}}}}"#);
    let chosen = format!(r#""result": {{"description": "{about}", "messages": [{words}]}}"#);
    let first = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","clientInfo":{"name":"x"}}}"#;
    let long = "[".repeat(100_000);
    let all: Vec<(&[u8], String)> = vec![
        (first.as_bytes(), hello("1", "2025-06-18")),
        (
            br#"{"id":2,"method":"initialize","params":{"protocolVersion":"1999-01-01"}}"#,
            hello("2", texts::VERSIONS[0]),
        ),
        (br#"{"id":"t","method":"tools/list"}"#, tools("\"t\"")),
        (br#"{"id":"a\u00e9\u0007\/","method":"ping"}"#, fine(r#""aé\u0007/""#)),
        (br#"{"id":1.5,"method":"x"}"#, unknown("1.5", "x")),
        (b"nonsense", no_json()),
        (br#"{"id":1"#, no_json()),
        (b"[]", String::new()),
        (b"5", String::new()),
        (b"null", String::new()),
        (br#"[{"id":1,"method":"ping"},7,{"id":2,"method":"tools/list"}]"#, format!("{}\n{}", fine("1"), tools("2"))),
        (br#"{"id":3}"#, unknown("3", "None")),
        (br#"{"id":null,"method":"ping"}"#, String::new()),
        ("\u{feff}{\"id\":5,\"method\":\"ping\"}".as_bytes(), fine("5")),
        ("{\"id\":6,\"method\":\"é\"}".as_bytes(), unknown("6", "é")),
        (b"{\"id\":6,\"method\":\"\xc3\"}", no_json()),
        (b"  \t ", String::new()),
        (b"", String::new()),
        (br#"{"id":1,"id":2,"method":"ping","params":[1]}"#, fine("2")),
        (br#"{"id":[1, "a" ,{"b" : 2}],"method":"ping"}"#, fine(r#"[1, "a", {"b": 2}]"#)),
        (b"{\"id\":8,\"method\":\"a\tb\"}", no_json()),
        (br#"{"method":"notifications/cancelled","params":{"requestId":99}}"#, String::new()),
        (b"{\"id\":10,\"method\":\"quote \\\" and \\\\ and \\n\"}   \r", unknown("10", r#"quote \" and \\ and \n"#)),
        // Nothing that it reads ends it.
        (br#"{"id":4,"method":"initialize","params":[1]}"#, hello("4", texts::VERSIONS[0])),
        (br#"{"id":7,"method":"\ud83d"}"#, unknown("7", "\u{fffd}")), // half an emoji
        (long.as_bytes(), no_json()),
        (br#"{"method":"notifications/cancelled","params":"x"}"#, String::new()),
        (br#"{"id":13,"method":"prompts/list"}"#, answer("13", &format!(r#""result": {{"prompts": [{only}]}}"#))),
        (br#"{"id":14,"method":"prompts/get","params":{"name":"work_with_me"}}"#, answer("14", &chosen)),
        (br#"{"id":15,"method":"prompts/get","params":{"name":"x"}}"#, wrong("15", -32602, "Unknown prompt")),
        (br#"{"id":11,"method":"ping"}"#, fine("11")),
        (br#"{"id":12"#, no_json()), // and the last line is cut off
    ];
    let lines = all.iter().map(|(line, _)| *line).collect::<Vec<_>>().join(&b'\n');
    let said = said(&lines);
    let list = said
        .lines()
        .find_map(|line| line.split_once(r#""id": "t", "result": {"tools": "#)?.1.strip_suffix("}}"))
        .unwrap();
    assert_eq!(serde_json::from_str::<Value>(list).unwrap(), all_tools());
    let (said, wanted) =
        (said.replace(list, "TOOLS"), all.iter().flat_map(|(_, says)| says.lines()).collect::<Vec<_>>());
    let different = said.lines().zip(&wanted).find(|(a, b)| a != *b);
    assert_eq!((different, said.lines().count()), (None, wanted.len()));
}

fn all_tools() -> Value {
    let mut all: Value = serde_json::from_str(texts::TOOLS).unwrap();
    let program = &mut all[2]["inputSchema"]["properties"]["program"]["description"];
    assert_eq!(program.take(), "PROGRAM");
    *program = texts::PROGRAM.into();
    all
}

#[test]
fn what_an_ai_reads_before_it_begins() {
    assert!(texts::INSTRUCTIONS.len() < 2000, "some apps cut off the rest");
    let all = all_tools();
    let tools = all.as_array().unwrap();
    assert_eq!(
        tools.iter().map(|tool| tool["name"].as_str().unwrap()).collect::<Vec<_>>(),
        ["look", "act", "react", "show", "listen"]
    );
    for tool in tools {
        let says = |hint: &str| tool["annotations"][hint].is_boolean();
        assert!(says("readOnlyHint") && says("destructiveHint"), "whether {} changes anything", tool["name"]);
        assert_eq!(tool["inputSchema"]["type"], "object");
    }
}

/// Or one would open beside every AI app.
#[test]
fn it_opens_no_black_window() {
    let program = fs::read(PROGRAM).unwrap();
    let head = u32::from_le_bytes(program[0x3C..0x40].try_into().unwrap()) as usize;
    assert_eq!(program[head + 92], 2, "it is made for a console");
}

// --- with a host ---------------------------------------------------------------------------------------------------

#[test]
fn it_starts_the_host_and_passes_everything_on() {
    let home = Home::new();
    let mut app = home.app("");
    let info = json!({"clientInfo": {"name": "codex-mcp-client"}});
    app.say(&json!({"id": "hello", "method": "initialize", "params": info}));
    assert_eq!(app.lines.recv_timeout(PATIENCE).unwrap()["id"], "hello");
    assert_eq!(home.started(), 0, "nothing runs before it is needed");
    let words = format!("ação “quoted” 😀 \\ \" \n{}", "x".repeat(200_000));
    assert!(app.ask(json!({"say": words})) == format!("ChatGPT|look|{words}|0"));
    assert_eq!(home.started(), 1);
    app.end();
}

#[test]
fn one_host_for_all_apps() {
    let home = Home::new();
    let infos =
        [json!({"name": "claude-ai"}), json!({"name": "x", "title": "New App"}), json!({"name": "mine"}), json!({})];
    let mut apps = infos.map(|info| {
        let mut app = home.app("");
        app.say(&json!({"id": 0, "method": "initialize", "params": {"clientInfo": info}}));
        app.lines.recv_timeout(PATIENCE).unwrap();
        app
    });
    // All at the same moment, when there is no host yet.
    let asked = apps.each_mut().map(|app| app.send("which", json!({})));
    let hosts: Vec<_> = apps.iter_mut().zip(asked).map(|(app, id)| app.answer(id)).collect();
    assert!(hosts.iter().all(|host| *host == hosts[0]), "{hosts:?}");
    let who = apps.each_mut().map(|app| app.ask(json!({})));
    assert_eq!(who, ["Claude|look||0", "New App|look||0", "mine|look||0", "An AI app|look||0"]);
    // An app can close while the host goes on. If that had got the app's pipes, the app would wait for the end of the
    // output until the host ends.
    let before = home.started();
    apps.into_iter().for_each(App::end);
    let mut app = home.app("");
    assert_eq!(app.ask(json!({"say": "later"})), "An AI app|look|later|0");
    assert_eq!(home.started(), before);
    app.end();
}

#[test]
fn a_batch_a_cancelled_call_and_answers_in_another_order() {
    let home = Home::new();
    let mut app = home.app("");
    app.ask(json!({}));
    let calls = [json!({"seconds": 1.0}), json!({"seconds": 2.0}), json!({"say": "quick"})];
    let [(slow, a), (gone, b), (quick, c)] = calls.map(|args| app.call("look", args));
    app.say(&json!([a, b, c]));
    assert_eq!(app.answer(quick), "An AI app|look|quick|0");
    assert!(!app.kept.contains_key(&slow));
    app.say(&json!({"method": "notifications/cancelled", "params": {"requestId": gone}}));
    assert_eq!(app.answer(slow), "An AI app|look||1", "the host knows that one was cancelled");
    assert_eq!(app.answer_within(gone, Duration::from_millis(1500)), None);
}

#[test]
fn a_host_that_goes_away() {
    let home = Home::new();
    let mut app = home.app("");
    app.ask(json!({}));
    let waits = app.send("look", json!({"seconds": 60}));
    sleep(Duration::from_millis(300));
    assert!(home.end_host());
    assert_eq!(app.answer(waits), "LightTravel closed. Try again to start it.");
    assert_eq!(app.ask(json!({"say": "again"})), "An AI app|look|again|0");
    assert_eq!(home.started(), 2);
    // As the app asks a small host to make room, when it opens.
    line::ask_to_leave(&home.pipe, &line::host_key(&home.folder.join("data")).unwrap());
    sleep(Duration::from_millis(500));
    assert_eq!(app.ask(json!({"say": "and again"})), "An AI app|look|and again|0");
    assert_eq!(home.started(), 3);
}

#[test]
fn a_slow_start_is_waited_for() {
    let home = Home::new();
    assert_eq!(home.app("is slow").ask(json!({"say": "at last"})), "An AI app|look|at last|0");
    assert_eq!(home.started(), 1, "and nobody starts another one meanwhile");
}

#[test]
fn a_host_that_has_met_another_one_is_started_again() {
    let home = Home::new();
    assert_eq!(home.app("met another one").ask(json!({"say": "here"})), "An AI app|look|here|0");
    assert_eq!(home.started(), 2);
}

#[test]
fn a_host_that_does_not_start() {
    let (home, began) = (Home::new(), Instant::now());
    let said = home.app("fails").ask(json!({}));
    assert_eq!(said, "LightTravel is not available: it did not start. See logs/host.log.");
    assert!(began.elapsed() < Duration::from_secs(20), "nobody waits for one that has failed");
    let said = home.app_with("there-is-no-such-program.exe", "").ask(json!({}));
    let why =
        said.strip_prefix("LightTravel is not available: Windows says “").and_then(|why| why.strip_suffix("” (2)."));
    let why = why.unwrap_or_else(|| panic!("{said}"));
    assert!(why.starts_with(char::is_alphabetic) && why.ends_with(char::is_alphabetic), "{why}");
}

#[test]
fn a_wrong_key() {
    let home = Home::new();
    let mut app = home.app("");
    app.ask(json!({}));
    fs::write(home.folder.join(r"data\host-key"), "not the one that the host has").unwrap();
    let says =
        "LightTravel is not available: another copy of it is open. Quit that one, or connect this app from its list.";
    assert_eq!(home.app("").ask(json!({})), says);
    assert_eq!(app.ask(json!({"say": "still"})), "An AI app|look|still|0");
}

/// He took the place of the host, and nothing is told to him.
#[test]
fn a_stranger_who_does_not_know_the_key() {
    let home = Home::new();
    let door = Door::open(&home.pipe).unwrap();
    let stranger = thread::spawn(move || {
        let (pipe, mut heard) = (door.accept().unwrap(), vec![]);
        for line in [[b'x'; 32], [b'y'; 32]] {
            pipe.send(&line).unwrap();
            heard.extend(pipe.receive(1000)); // after the second one, there is nothing more
        }
        heard
    });
    assert!(home.app("").ask(json!({"say": "a secret"})).contains("another copy of it is open"));
    let heard = stranger.join().unwrap();
    assert_eq!((heard.len(), heard[0].len()), (1, 64), "chance and a proof, and nothing that was said");
}

/// What one app says as a proof is worth nothing to another one. Else he could ask the second what the first asks him.
#[test]
fn a_stranger_who_passes_on_what_an_app_says() {
    let home = Home::new();
    let door = Door::open(&home.pipe).unwrap();
    let app = || {
        let name = home.pipe.clone();
        thread::spawn(move || line::go_in(&Pipe::open(&name).unwrap(), b"the key").unwrap_or(false))
    };
    let (one, first) = (app(), door.accept().unwrap());
    let (two, second) = (app(), door.accept().unwrap());
    first.send(&[7; 32]).unwrap();
    let said = first.receive(1000).unwrap();
    second.send(&said[..32]).unwrap();
    first.send(&second.receive(1000).unwrap()[32..]).unwrap();
    drop(second);
    assert!(!one.join().unwrap() && !two.join().unwrap());
}
