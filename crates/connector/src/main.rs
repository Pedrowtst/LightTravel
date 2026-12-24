// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! LightTravel as a computer-use tool for any AI app that speaks MCP, over stdio.
//!
//! It only translates. The desktop belongs to the host, which starts at the first tool call, so an app with
//! LightTravel connected pays nothing until it uses it.
#![windows_subsystem = "windows"] // or a black window opens beside every AI app

mod json;
mod link;
mod place;
mod sys;
mod texts;

use std::collections::HashMap;
use std::io::{self, BufRead, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

use json::{Json, quoted};
use link::Problem;
use sys::Pipe;
use texts::{INSTRUCTIONS, NAMES, PROGRAM, PROMPT, TOOLS, VERSION, VERSIONS};

/// A connection to the host, for as long as it lasts.
struct Link {
    pipe: Pipe,
    over: AtomicBool,
}

struct Server {
    who: Mutex<String>,
    link: Mutex<Option<Arc<Link>>>,
    /// The calls without an answer, by their id, and the connection that each of them has gone through.
    waiting: Mutex<HashMap<String, Option<Arc<Link>>>>,
}

fn main() {
    let server: &'static Server = Box::leak(Box::new(Server {
        who: Mutex::new("An AI app".into()),
        link: Mutex::new(None),
        waiting: Mutex::new(HashMap::new()),
    }));
    let (calls, next) = mpsc::channel::<(String, String)>();
    thread::spawn(move || next.iter().for_each(|(key, request)| server.call(&key, &request)));
    let (mut input, mut line) = (io::stdin().lock(), Vec::new());
    while input.read_until(b'\n', &mut line).is_ok_and(|count| count > 0) {
        server.hear(&line, &calls);
        line.clear();
    }
    std::process::exit(0); // the app has gone, so nobody waits for an answer any more
}

impl Server {
    fn hear(&'static self, line: &[u8], calls: &mpsc::Sender<(String, String)>) {
        if line.trim_ascii().is_empty() {
            return;
        }
        match Json::read(line) {
            None => send("null", r#""error": {"code": -32700, "message": "Not JSON"}"#),
            Some(batch) if batch.is_list() => batch.items().for_each(|one| self.handle(one, calls)),
            Some(message) => self.handle(message, calls),
        }
    }

    fn handle(&'static self, message: Json, calls: &mpsc::Sender<(String, String)>) {
        if !message.is_object() {
            return;
        }
        let nothing = Json::read(b"{}").unwrap();
        let params = message.get("params").filter(|value| value.is_object()).unwrap_or(nothing);
        let kind = message.get("method").map_or("None".into(), Json::text);
        let Some(key) = message.get("id").filter(|key| !key.is_null()).map(Json::written) else {
            if let ("notifications/cancelled", Some(key)) = (kind.as_str(), params.get("requestId")) {
                self.cancel(&key.written());
            }
            return;
        };
        match kind.as_str() {
            "initialize" => {
                *self.who.lock().unwrap() = app_name(params.get("clientInfo").unwrap_or(nothing));
                let asked = params.get("protocolVersion").map(Json::text);
                let version = VERSIONS.iter().find(|known| asked.as_deref() == Some(known)).unwrap_or(&VERSIONS[0]);
                let instructions = quoted(INSTRUCTIONS);
                send(
                    &key,
                    &format!(
                        r#""result": {{"protocolVersion": "{version}", "capabilities": {{"tools": {{}}, "prompts": {{}}}}, "serverInfo": {{"name": "lighttravel", "title": "LightTravel", "version": "{VERSION}"}}, "instructions": {instructions}}}"#
                    ),
                );
            }
            "ping" => send(&key, r#""result": {}"#),
            "tools/list" => send(&key, &format!(r#""result": {{"tools": {}}}"#, tools())),
            "prompts/list" => {
                let [name, title, about, _] = prompt();
                let only = format!(r#"{{"name": {name}, "title": {title}, "description": {about}}}"#);
                send(&key, &format!(r#""result": {{"prompts": [{only}]}}"#));
            }
            "prompts/get" => {
                let [name, _, about, text] = prompt();
                let message = format!(r#"{{"role": "user", "content": {{"type": "text", "text": {text}}}}}"#);
                match params.get("name").map(Json::written) == Some(name) {
                    true => send(&key, &format!(r#""result": {{"description": {about}, "messages": [{message}]}}"#)),
                    false => send(&key, r#""error": {"code": -32602, "message": "Unknown prompt"}"#),
                }
            }
            "tools/call" => {
                let tool = params.get("name").map_or("null".into(), Json::written);
                let args =
                    params.get("arguments").filter(|value| !value.is_nothing()).map_or("{}".into(), Json::written);
                self.waiting.lock().unwrap().insert(key.clone(), None);
                let request = format!(r#"{{"id": {key}, "tool": {tool}, "args": {args}}}"#);
                let _ = calls.send((key, request));
            }
            other => {
                let said = quoted(&format!("Unknown method: {other}"));
                send(&key, &format!(r#""error": {{"code": -32601, "message": {said}}}"#));
            }
        }
    }

    /// The connection to the host, a new one if there is none.
    fn link(&'static self) -> Result<Arc<Link>, Problem> {
        if let Some(link) = self.link.lock().unwrap().clone() {
            return Ok(link);
        }
        let who = self.who.lock().unwrap().clone();
        let link = Arc::new(Link { pipe: link::connect(&who)?, over: AtomicBool::new(false) });
        *self.link.lock().unwrap() = Some(link.clone());
        let replies = link.clone();
        thread::spawn(move || self.replies(&replies));
        Ok(link)
    }

    fn call(&'static self, key: &str, request: &str) {
        for last in [false, true] {
            let done = self.link().and_then(|link| {
                link.pipe.send(request.as_bytes()).map_err(Problem::Windows)?;
                Ok(link)
            });
            let problem = match done {
                Ok(link) => return self.sent(key, link),
                Err(problem) => problem,
            };
            *self.link.lock().unwrap() = None;
            if matches!(problem, Problem::Windows(_)) && !last {
                continue; // the host has just left, and it never got this
            }
            if self.waiting.lock().unwrap().remove(key).is_some() {
                fail(key, &format!("LightTravel is not available: {problem}"));
            }
            return;
        }
    }

    /// From now on the end of this connection is the end of this call, too. It may have come already.
    fn sent(&self, key: &str, link: Arc<Link>) {
        let mut waiting = self.waiting.lock().unwrap();
        let over = link.over.load(Ordering::SeqCst);
        if let Some(through) = waiting.get_mut(key) {
            *through = Some(link);
            if over {
                waiting.remove(key);
                fail(key, LEFT);
            }
        }
    }

    fn replies(&self, link: &Arc<Link>) {
        let mut message = Vec::new();
        while link.pipe.receive(&mut message).is_ok() {
            let Some(reply) = Json::read(&message) else { continue };
            let Some(key) = reply.get("id").map(Json::written) else { continue };
            if self.waiting.lock().unwrap().remove(&key).is_some() {
                let mut result = String::with_capacity(message.len() + 64);
                for (name, value) in reply.fields().filter(|(name, _)| name.text() != "id") {
                    result.push_str(if result.is_empty() { r#""result": {"# } else { ", " });
                    name.write(&mut result);
                    result.push_str(": ");
                    value.write(&mut result);
                }
                result.push_str(if result.is_empty() { r#""result": {}"# } else { "}" });
                send(&key, &result);
            }
        }
        let mut waiting = self.waiting.lock().unwrap();
        link.over.store(true, Ordering::SeqCst);
        self.link.lock().unwrap().take_if(|now| Arc::ptr_eq(now, link));
        for (key, _) in waiting.extract_if(|_, through| through.as_ref().is_some_and(|t| Arc::ptr_eq(t, link))) {
            fail(&key, LEFT);
        }
    }

    fn cancel(&self, key: &str) {
        let known = self.waiting.lock().unwrap().remove(key).is_some();
        let link = self.link.lock().unwrap().clone();
        if let (true, Some(link)) = (known, link) {
            let _ = link.pipe.send(format!(r#"{{"cancel": {key}}}"#).as_bytes());
        }
    }
}

const LEFT: &str = "LightTravel closed. Try again to start it.";

/// One line for the app. If it does not listen any more, there is nobody to tell.
fn send(key: &str, rest: &str) {
    let mut out = io::stdout().lock();
    let _ = out.write_all(format!("{{\"jsonrpc\": \"2.0\", \"id\": {key}, {rest}}}\n").as_bytes());
    let _ = out.flush();
}

fn fail(key: &str, text: &str) {
    send(key, &format!(r#""result": {{"content": [{{"type": "text", "text": {}}}], "isError": true}}"#, quoted(text)));
}

/// All of them in one line, because a line is a message.
fn tools() -> String {
    let all = TOOLS.replace("\"PROGRAM\"", &quoted(PROGRAM));
    Json::read(all.as_bytes()).map(Json::written).expect("texts.rs has JSON")
}

fn prompt() -> [String; 4] {
    let (name, title, about, text) = PROMPT;
    [name, title, about, text].map(quoted)
}

/// How the person knows the app, from what it calls itself.
fn app_name(info: Json) -> String {
    let said = |name| info.get(name).filter(|value| !value.is_nothing()).map(Json::text);
    let name = said("name").unwrap_or_default();
    if let Some((_, known)) = NAMES.iter().find(|(id, _)| *id == name.to_lowercase()) {
        return known.to_string();
    }
    let shown = said("title").unwrap_or(if name.is_empty() { "An AI app".into() } else { name });
    shown.chars().take(28).collect()
}
