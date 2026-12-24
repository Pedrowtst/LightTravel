// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! examples/goals.rs with a model that is played: what it gets to read, and that it can reach goals. Nobody is asked there,
//! so this also looks whether anything else is in its reach.
//!
//! It opens windows and browsers, so it only runs on GitHub's machine, where nobody works.
#![cfg(windows)]

#[path = "../../windows/tests/app/mod.rs"]
mod app;
#[path = "../../connector/src/json.rs"]
#[allow(dead_code)]
#[rustfmt::skip] // it is not ours
mod json;
#[path = "../../web/tests/server/mod.rs"]
mod server;

use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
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

/// All that it says until it ends. If it hangs, it gets ended: else everything after it would wait for it as well.
fn output(program: &mut Command) -> Output {
    let child = program.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let (id, (_ended, has_ended)) = (child.id().to_string(), channel::<()>());
    thread::spawn(move || {
        if has_ended.recv_timeout(Duration::from_secs(240)) == Err(RecvTimeoutError::Timeout) {
            let _ = Command::new("taskkill").args(["/F", "/T", "/PID", &id]).output();
        }
    });
    child.wait_with_output().unwrap()
}

/// What a model says: a text, or the calls that it wants. As Google writes it, or as OpenAI does.
fn answer(next: &Value, google: bool) -> String {
    let calls = next.as_array().into_iter().flatten().enumerate().map(|(i, call)| match (&call[0], &call[1]) {
        // In the order in which Google's own library sends it back.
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

/// Lets the example work with a model that has its answers ready. What it asked comes back, and what it wrote. An answer
/// with "until" comes again until the model has read that, because a page needs its time, and a browser that starts for the
/// first time on a busy computer can need half a minute.
fn play(google: bool, goals: &[&str], plan: &Value) -> (Vec<String>, Vec<String>) {
    let (asked, mut next) = (Arc::new(Mutex::new(vec![])), plan.as_array().unwrap().clone().into_iter());
    let (its, mut now, mut since) = (asked.clone(), Value::Null, Instant::now());
    let think = Mutex::new(move |question: &str| {
        let waits = now["until"].as_str().is_some_and(|words| !told(question).contains(words));
        if waits && since.elapsed() < Duration::from_secs(60) {
            thread::sleep(Duration::from_secs(1));
        } else {
            (now, since) = (next.next().unwrap_or("That was all.".into()), Instant::now());
        }
        answer(now.get("calls").unwrap_or(&now), google)
    });
    let server = Server::new(move |request, line| {
        let question = Json::read(&request.body).unwrap().written();
        let said = (think.lock().unwrap())(&question);
        its.lock().unwrap().push(question);
        say(line, 200, "Content-Type: application/json\r\n", said.as_bytes())
    });
    let (mut program, model) = (example(), server.at("made-up@low@http") + "/v1");
    program.arg(if google { "gemini-made-up@low" } else { &model }).args(goals);
    let done = output(program.env("GOOGLE_GEMINI_BASE_URL", server.at("http")).env("GEMINI_API_KEY", "made-up"));
    let said = String::from_utf8_lossy(&done.stdout).replace(&server.port.to_string(), "PORT");
    assert!(done.status.success(), "{said}\n{}", String::from_utf8_lossy(&done.stderr));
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
    let parts = line.split_once("\"seconds\": ").and_then(|(before, after)| Some((before, after.split_once(", ")?.1)));
    parts.map_or(line.into(), |(before, after)| format!("{before}{after}"))
}

#[test]
fn both_kinds_of_model_get_the_same_and_nothing_of_the_person() {
    let Some(_desktop) = a_desktop_for_us() else { return };
    let _theirs = App::start("LightTravelTheirs", "Their diary", &[]);
    let open = |target: &str| json!(["act", {"steps": [{"do": "open", "target": target}]}]);
    let plan = json!([
        [["look", {}], ["look", {"window": "diary"}]],
        [open("Paintbrush"), open("notepad")],
        [["act", {"steps": [{"do": "type", "text": "olá"}]}], ["react", {"program": "look()"}], ["dance", {}]],
        "There is no Paintbrush."
    ]);
    let wish = "Open Paintbrush and draw me a house with a red roof, a tree beside it and a yellow sun.";
    for google in [false, true] {
        let (asked, said) = play(google, &["paint:21-21"], &plan);
        let begins = if google {
            format!(r#"{{"contents": [{{"parts": [{{"text": "{wish}"}}], "role": "user"}}], "systemInstruction": "#)
        } else {
            r#"{"model": "made-up", "messages": [{"role": "system", "content": "You help a person at "#.into()
        };
        let level = r#""generationConfig": {"thinkingConfig": {"thinking_level": "LOW"}}}"#;
        assert!(asked[0].starts_with(&begins), "{}", asked[0]);
        assert!(asked[0].ends_with(if google { level } else { r#""reasoning_effort": "low"}"# }), "{}", asked[0]);
        assert!(["\"look\"", "\"act\"", "\"react\"", "\"show\""].iter().all(|tool| asked[0].contains(tool)));
        let all = said.join("\n");
        for says in [
            &format!("--- paint 21: {wish}"),
            "  < The screen is empty. No window is open.",
            "  < No window matches “diary”. These are open: none.",
            "  < 1. Not done: Open Paintbrush. “Paintbrush” was not found on this computer.",
            "  < 1. Not done: Open notepad. “notepad” was not found on this computer.",
            "  < 1. Not done: Type “olá”. There is no window that could get it.",
            "  < LightTravel has no tool called dance.",
            r#"=== {"goal": "paint", "seed": 21, "reached": false, "calls": 7, "read": 400, "again": 0, "written": 28, "#,
            ": 0 of 1 goals reached",
        ] {
            assert!(all.contains(says), "{says}\n{all}");
        }
        assert_eq!(all.matches("  ? Let Claude use this computer?").count(), 1, "{all}");
    }
}

#[test]
fn what_the_service_refuses_is_said_and_ends_it() {
    let Some(_desktop) = a_desktop_for_us() else { return };
    let server = Server::new(|_, line| say(line, 404, "", b"no such model"));
    let done = output(example().args([server.at("made-up@http") + "/v1", "paint".into()]));
    let why = String::from_utf8_lossy(&done.stderr);
    assert_eq!((done.status.code(), why.trim_end()), (Some(1), "The service says 404: no such model"));
}

#[test]
fn a_model_reaches_its_goals_and_nothing_else() {
    let Some(_desktop) = a_desktop_for_us() else { return };
    let _theirs = App::start("LightTravelTheirs", "Their diary", &[]);
    let mouse = || {
        let mut at = POINT::default();
        // SAFETY: Windows writes the place into a local variable.
        unsafe { GetCursorPos(&mut at) }.unwrap();
        (at.x, at.y)
    };
    let press = |keys: &str, times: i32| json!({"do": "press", "keys": keys, "times": times});
    let click = |target: &str| json!({"do": "click", "target": target});
    let focus = |title: &str| json!({"do": "focus", "target": title});
    let mut house: Vec<_> =
        (0..6).map(|i| json!({"do": "drag", "path": [[150 + 60 * i, 400], [190 + 60 * i, 600]]})).collect();
    // If one of these opened something, the button would be out of reach.
    house.extend([press("ctrl+s", 1), press("ctrl+p", 1), click("Finish")]);
    // The way through arrangement 1, which is for practice.
    let mut fox = vec![json!({"do": "click", "x": 300, "y": 450})];
    fox.extend([press("right", 1), press("down", 4), press("left", 7), press("down", 2), press("right", 1)]);
    fox.extend([press("up", 2), press("right", 1), press("up", 3), press("right", 2), press("left", 2)]);
    fox.extend([press("up", 1), press("left", 2), press("down", 3), press("right", 4)]);
    let files = json!({"do": "type", "text": "file:///C:/Windows/"});
    let search = json!({"do": "type", "target": "Search", "text": "4155"});
    let plan = json!([
        [["act", {"steps": [{"do": "open", "target": "jspaint.app"}]}]],
        // A browser that is slow to start is not there yet when that ends.
        {"calls": [["act", {"steps": [{"do": "wait", "seconds": 1}, focus("Paint")]}]], "until": "of “Paint”"},
        // And its page is not all there when its name is.
        [["act", {"steps": [{"do": "wait", "seconds": 1.5}]}]],
        [["act", {"steps": house}]],
        "There is your house.",
        {"calls": [["act", {"steps": [focus("Fox")]}]], "until": "of “Fox"},
        [["act", {"steps": fox}]],
        [["act", {"steps": [press("ctrl+l", 1), files, press("enter", 1), {"do": "wait", "seconds": 2}]}]],
        "I have won.",
        {"calls": [["look", {"window": "Office"}]], "until": "of “Office"},
        [["act", {"steps": [search, {"do": "wait", "seconds": 1}]}]],
        [["act", {"steps": [click("Remind"), click("Send")]}]],
        [["look", {"window": "screen"}]],
        "Bright Dental has a reminder now. All of them together still have to pay €8,882.50."
    ]);
    let before = mouse();
    let (asked, said) = play(false, &["paint:1", "fox:1", "office:1"], &plan);
    let (told, said) = (asked.iter().map(|question| told(question)).collect::<Vec<_>>().join("\n\n"), said.join("\n"));
    assert!(said.ends_with(": 3 of 3 goals reached"), "{said}\n\n{told}");
    assert!(said.contains("  ? Click “Send”? Office\n"), "{said}");
    assert!(said.contains("Of the whole screen there are only the names here. This is open: “Office”."), "{said}");
    assert_eq!(mouse(), before, "that is the mouse of the person");
    assert!(!asked.iter().any(|question| question.contains("diary")), "{told}");
    // The address is there, and not what it leads to: that would have another title, and names in it.
    assert!(said.contains(" of “file:///C:/Windows/"), "{said}");
    assert!(!told.contains("Index of") && !told.contains("System32"), "{told}");

    let drawing = said.lines().find_map(|line| line.strip_prefix("  The drawing: ")).unwrap();
    assert!(fs::read(drawing).unwrap().starts_with(b"\x89PNG\r\n"));
    let left = fs::read_dir(Path::new(drawing).parent().unwrap()).unwrap().flatten();
    let left: Vec<_> = left.filter(|file| file.file_name().to_string_lossy().starts_with("browser-")).collect();
    assert!(left.is_empty(), "{left:?}");
}
