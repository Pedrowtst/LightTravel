// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! examples/goals.rs with a model that is played: it asks and says the same as in Python, and it can reach goals. Nobody is
//! asked there, so this also looks whether anything else is in its reach.
//!
//! It opens windows and browsers, so it only runs on GitHub's machine, where nobody works.
#![cfg(windows)]

#[path = "../../windows/tests/app/mod.rs"]
mod app;
#[path = "../../connector/src/json.rs"]
#[allow(dead_code)]
#[rustfmt::skip] // it is not ours
mod json;
#[path = "trial_server.rs"]
mod server;

use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use std::{env, fs, thread};

use app::{App, a_desktop_for_us};
use json::{Json, quoted};
use serde_json::{Value, json};
use server::{Server, say};
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

#[test]
fn an_app() {
    app::run_if_it_is_the_app();
}

/// Cargo builds it together with the tests.
fn example() -> Command {
    let here = env::current_exe().unwrap();
    let mut places = here.ancestors().map(|folder| folder.join("examples").join("goals.exe"));
    Command::new(places.find(|place| place.is_file()).expect("the example has not been built"))
}

/// The same in Python, for as long as there is one.
fn python() -> Option<Command> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2)?;
    let tool = root.join("tests").join("bench_goals.py");
    let mut python = Command::new(root.join(".venv").join("Scripts").join("python.exe"));
    // Without the -u it ends before its last line has left it.
    python.env("PYTHONPATH", root.join("src")).args(["-u", "-X", "utf8"]).arg(&tool);
    tool.exists().then_some(python)
}

/// All that it says until it ends. If it hangs, it gets ended: else everything after it would wait for it as well.
fn output(program: &mut Command) -> Output {
    let child = program.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let (id, (_ended, has_ended)) = (child.id().to_string(), channel::<()>());
    thread::spawn(move || {
        if has_ended.recv_timeout(Duration::from_secs(120)) == Err(RecvTimeoutError::Timeout) {
            let _ = Command::new("taskkill").args(["/F", "/T", "/PID", &id]).output();
        }
    });
    child.wait_with_output().unwrap()
}

/// What a model says: a text, or the calls that it wants. As Google writes it, or as OpenAI does.
fn answer(next: &Value, google: bool) -> String {
    let calls = next.as_array().into_iter().flatten().enumerate().map(|(i, call)| match (&call[0], &call[1]) {
        // In the order in which Google's library for Python sends it back.
        (tool, args) if google => format!(r#"{{"functionCall": {{"id": "c{i}", "args": {args}, "name": {tool}}}}}"#),
        (tool, args) => {
            let what = format!(r#"{{"name": {tool}, "arguments": {}}}"#, quoted(&args.to_string()));
            format!(r#"{{"id": "c{i}", "type": "function", "function": {what}}}"#)
        }
    });
    let (calls, words) = (calls.collect::<Vec<_>>().join(", "), next.as_str().map(quoted));
    if google {
        let parts = words.map_or(calls, |words| format!(r#"{{"text": {words}}}"#));
        let content = format!(r#"{{"parts": [{parts}], "role": "model"}}"#);
        let usage = r#"{"promptTokenCount": 100, "candidatesTokenCount": 7}"#;
        format!(r#"{{"candidates": [{{"content": {content}}}], "usageMetadata": {usage}}}"#)
    } else {
        let more = if calls.is_empty() { String::new() } else { format!(r#", "tool_calls": [{calls}]"#) };
        let message = format!(r#"{{"content": {}{more}}}"#, words.unwrap_or("null".into()));
        let usage = r#"{"prompt_tokens": 100, "completion_tokens": 7}"#;
        format!(r#"{{"choices": [{{"message": {message}}}], "usage": {usage}}}"#)
    }
}

/// Lets a program work with a model that has its answers ready. What it asked comes back, and what it wrote. An answer with
/// "until" comes again and again until the model has read that, because no computer is too slow.
fn play(mut program: Command, google: bool, goals: &[&str], plan: &Value) -> (Vec<String>, Vec<String>) {
    let (asked, mut next) = (Arc::new(Mutex::new(vec![])), plan.as_array().unwrap().clone().into_iter());
    let (its, mut now) = (asked.clone(), Value::Null);
    let think = Mutex::new(move |question: &str| {
        let waits = now["until"].as_str().is_some_and(|words| !told(question).contains(words));
        if waits {
            thread::sleep(Duration::from_millis(300));
        } else {
            now = next.next().unwrap_or("That was all.".into());
        }
        answer(now.get("calls").unwrap_or(&now), google)
    });
    let server = Server::new(move |request, line| {
        let question = Json::read(&request.body).unwrap().written();
        let said = (think.lock().unwrap())(&question);
        its.lock().unwrap().push(question);
        say(line, 200, "Content-Type: application/json\r\n", said.as_bytes())
    });
    let model = if google { "gemini-made-up@low".into() } else { server.at("made-up@low@http") + "/v1" };
    program.arg(model).args(goals).env("GOOGLE_GEMINI_BASE_URL", server.at("http")).env("GEMINI_API_KEY", "made-up");
    let done = output(&mut program);
    let said = String::from_utf8_lossy(&done.stdout).replace(&server.port.to_string(), "PORT");
    TOLD.lock().unwrap().push(format!(
        "{:?} {} ## {}",
        done.status.code(),
        said.lines().last().unwrap_or_default(),
        String::from_utf8_lossy(&done.stderr).replace("\r\n", " ").replace('\n', " ")
    ));
    (std::mem::take(&mut asked.lock().unwrap()), said.lines().map(without_time).collect())
}

/// What the model was told last, without the picture.
fn told(question: &str) -> String {
    let talk = question.split(r#"], "tools": ["#).next().unwrap_or_default();
    let last = talk.rsplit(r#"{"role": "tool", "#).next().unwrap_or_default();
    last.split("data:image").next().unwrap_or_default().replace("\\n", "\n")
}

/// How long something took is not the same twice.
fn without_time(line: &str) -> String {
    match line.split_once("\"seconds\": ") {
        Some((before, after)) => format!("{before}{}", after.trim_start_matches(|c: char| c.is_ascii_digit())),
        None => line.into(),
    }
}

static TOLD: Mutex<Vec<String>> = Mutex::new(vec![]);

#[test]
fn a_trial() {
    let Some(_desktop) = a_desktop_for_us() else { return };
    let press = |keys: &str, times: i32| json!({"do": "press", "keys": keys, "times": times});
    let click = |target: &str| json!({"do": "click", "target": target});
    let mut house = vec![click("Pencil")];
    house.extend((0..6).map(|i| json!({"do": "drag", "path": [[150 + 60 * i, 400], [190 + 60 * i, 600]]})));
    house.extend([press("ctrl+s", 1), press("ctrl+p", 1), click("Finish")]);
    let mut fox = vec![json!({"do": "click", "x": 300, "y": 450})];
    fox.extend([press("right", 1), press("down", 4), press("left", 7), press("down", 2), press("right", 1)]);
    fox.extend([press("up", 2), press("right", 1), press("up", 3), press("right", 2), press("left", 2)]);
    fox.extend([press("up", 1), press("left", 2), press("down", 3), press("right", 4)]);
    let search = json!({"do": "type", "target": "Search", "text": "4155"});
    let plan = json!([
        [["act", {"steps": [{"do": "open", "target": "jspaint.app"}]}]],
        {"calls": [["look", {}]], "until": "“Pencil”"},
        [["act", {"steps": house}]],
        "There is your house.",
        {"calls": [["act", {"steps": [{"do": "focus", "target": "Fox"}]}]], "until": "of “Fox"},
        [["act", {"steps": fox}]],
        "I have won.",
        {"calls": [["look", {"window": "Office"}]], "until": "of “Office"},
        [["act", {"steps": [search, {"do": "wait", "seconds": 1}]}]],
        [["act", {"steps": [click("Remind"), click("Send")]}]],
        "Bright Dental has a reminder now. All of them together still have to pay €8,882.50."
    ]);
    let mut lines = vec![];
    for end in [false, true] {
        for i in 0..30 {
            let server = Server::new(|_, line| say(line, 404, "", b"no such model"));
            let began = std::time::Instant::now();
            let mut program = example();
            program.args([server.at("made-up@http") + "/v1", "paint".into()]);
            if end {
                program.env("TRIAL_END", "1");
            }
            let done = output(&mut program);
            let why = String::from_utf8_lossy(&done.stderr).replace("\r\n", " ").replace('\n', " ");
            lines.push(format!(
                "REFUSED {end} {i} {:.2} {:?} {why}",
                began.elapsed().as_secs_f64(),
                done.status.code()
            ));
        }
    }
    for i in 0..3 {
        for browser in ["chrome.exe", "msedge.exe"] {
            let began = std::time::Instant::now();
            let mut program = example();
            program.env("TRIAL_BROWSER", browser);
            play(program, false, &["paint:1", "fox:1", "office:1"], &plan);
            let told = TOLD.lock().unwrap().pop().unwrap();
            lines.push(format!("GOALS {browser} {i} {:.2} {told}", began.elapsed().as_secs_f64()));
        }
    }
    panic!("only a trial\n{}\nEND", lines.join("\n"));
}
