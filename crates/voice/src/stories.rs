// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Plays recorded stories over a real web socket, with a server that behaves like Gemini Live, and compares what the server
//! hears and what the person sees.

use std::fmt::Display;
use std::io::Result;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use lightsuit_bar::talk::{Answer, Command, Event};
use lightsuit_settings::Settings;
use serde_json::{Value, json};

use crate::agent::{Agent, News};
use crate::leash::lock;
use crate::live::from_base64;
use crate::server::{BINARY, CLOSE, Peer, Server, say};
use crate::sound::{Ear, Sound};
use crate::stand_ins::Desk;

const PATIENCE: Duration = Duration::from_secs(20); // with a computer that is busy

pub fn settings() -> Settings {
    Settings {
        gemini_key: "a-key".into(),
        live_model: "gemini-4-live".into(),
        grounding_model: "gemini-3.5-flash-lite".into(),
        voice: "Aoede".into(),
        active_fps: 1.0,
        idle_fps: 0.25,
        frame_diff: 0.015,
        stream_width: 1280,
        jpeg_quality: 76,
        media_resolution: "MEDIUM".into(),
        thinking: "minimal".into(),
        echo_suppression: true,
        standby_s: 30.0,
        approval_mode: "smart".into(),
        ..Default::default()
    }
}

/// What the server has heard, and how far somebody has waited for it.
#[derive(Default)]
struct Heard {
    all: Mutex<(Vec<Value>, usize)>,
    news: Condvar,
}

impl Heard {
    fn until(&self, kind: &str) -> std::result::Result<(), String> {
        let (end, mut all) = (Instant::now() + PATIENCE, lock(&self.all));
        loop {
            if let Some(more) = all.0[all.1..].iter().position(|what| what.get(kind).is_some()) {
                all.1 += more + 1;
                return Ok(());
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(format!("the server never heard {kind}, only {:?}", all.0));
            }
            all = self.news.wait_timeout(all, left).unwrap().0;
        }
    }
}

/// What counts of a message. How many pictures there are depends on how fast the computer is.
fn normal(message: &Value, pictures: &mut usize) -> Option<Value> {
    if let Some(setup) = message.get("setup") {
        return Some(json!({"setup": setup["sessionResumption"]["handle"]}));
    }
    if let Some(result) = message.get("tool_response") {
        return Some(json!({"result": result["functionResponses"]}));
    }
    let (kind, what) = message["realtime_input"].as_object()?.iter().next()?;
    match kind.as_str() {
        "video" => {
            *pictures += 1;
            None
        }
        "audio" => {
            let sound = from_base64(what["data"].as_str()?);
            Some(json!({"sound": sound[0], "size": sound.len(), "kind": what["mime_type"]}))
        }
        "text" => Some(json!({"text": what, "picture": std::mem::take(pictures) > 0})),
        _ => Some(json!({"end": message})),
    }
}

/// The bar has no word for a sound, so it is written down as one that it never gets from the assistant.
fn plays(first: impl Display, size: impl Display) -> Command {
    Command::Apps { apps: vec![], note: format!("a sound of {size} bytes that begins with {first}") }
}

struct Speaker(Arc<Desk>);

impl Sound for Speaker {
    fn mute(&self, _: bool) {}
    fn play(&self, sound: Vec<u8>) {
        self.0.add(plays(sound[0], sound.len()));
    }
    fn clear(&self) {}
    fn is_playing(&self) -> bool {
        false
    }
}

fn listen(mut peer: Peer, heard: &Heard) {
    let mut pictures = 0;
    while let Ok((kind, what)) = peer.receive() {
        if kind == CLOSE {
            let _ = peer.send(CLOSE, true, &what);
            break;
        }
        if let Some(what) = serde_json::from_slice(&what).ok().and_then(|what| normal(&what, &mut pictures)) {
            lock(&heard.all).0.push(what);
            heard.news.notify_all();
        }
    }
}

fn event(what: &Value, desk: &Desk) -> Event {
    let text = |name: &str| what[name].as_str().unwrap_or_default().to_owned();
    match text("event").as_str() {
        "close" => Event::Close,
        "user_text" => Event::UserText { text: text("text") },
        "toggle_mic" => Event::ToggleMic,
        "toggle_pause" => Event::TogglePause,
        "stop_action" => Event::StopAction,
        "approval_response" => {
            let id = lock(&desk.seen).iter().rev().find_map(|command| match command {
                Command::ApprovalRequest { id, .. } => Some(id.clone()),
                _ => None,
            });
            Event::ApprovalResponse { id: id.unwrap(), approved: what["approved"] == true }
        }
        _ => Event::DriveAnswer { id: String::new(), answer: Answer::Deny },
    }
}

/// What the bar is told in a story. The number of an approval is another one each time.
fn command(what: &Value) -> Command {
    if what["cmd"] == "plays" {
        return plays(&what["sound"], &what["size"]);
    }
    let mut what = what.clone();
    if ["approval_request", "approval_clear"].iter().any(|name| what["cmd"] == *name) {
        what["id"] = json!("");
    }
    serde_json::from_value(what).unwrap()
}

fn without_number(command: Command) -> Command {
    match command {
        Command::ApprovalRequest { summary, detail, .. } => {
            Command::ApprovalRequest { id: String::new(), summary, detail }
        }
        Command::ApprovalClear { .. } => Command::ApprovalClear { id: String::new() },
        other => other,
    }
}

struct Stage {
    desk: Arc<Desk>,
    heard: Arc<Heard>,
    lines: Receiver<(Peer, Receiver<()>)>,
    refused: Receiver<u16>,
    door: Sender<News>,
    mic: Arc<Mutex<Option<crate::sound::Hears>>>,
    seen: usize,
}

impl Stage {
    fn until_seen(&mut self, name: &str, state: &Value) -> std::result::Result<(), String> {
        let wanted = |command: &Command| match command {
            Command::Status { state: other, .. } => name == "status" && (state.is_null() || state == other),
            Command::AssistantDone => name == "assistant_done",
            Command::ApprovalRequest { .. } => name == "approval_request",
            Command::Draw { .. } => name == "draw",
            Command::Style { .. } => name == "style",
            _ => false,
        };
        let (end, mut seen) = (Instant::now() + PATIENCE, lock(&self.desk.seen));
        loop {
            if let Some(more) = seen[self.seen..].iter().position(wanted) {
                self.seen += more + 1;
                return Ok(());
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(format!("the person never saw {name} {state}, only {seen:?}"));
            }
            seen = self.desk.news.wait_timeout(seen, left).unwrap().0;
        }
    }

    fn until_shared(&self) -> std::result::Result<(), String> {
        let (end, mut seen) = (Instant::now() + PATIENCE, lock(&self.desk.seen));
        let shares = |seen: &[Command]| {
            let last = seen.iter().rev().find(|command| matches!(command, Command::Sharing { .. }));
            last == Some(&Command::Sharing { active: true })
        };
        while !shares(&seen) {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err("the screen was never shared".to_owned());
            }
            seen = self.desk.news.wait_timeout(seen, left).unwrap().0;
        }
        Ok(())
    }

    fn play(&mut self, steps: &[Value]) -> std::result::Result<(), String> {
        let (mut line, mut over): (Option<Peer>, Option<Receiver<()>>) = (None, None);
        let welcome = br#"{"setupComplete": {}}"#;
        let failed = |no: std::io::Error| no.to_string();
        for step in steps {
            let text = |at: usize| step[at].as_str().unwrap_or_default();
            match text(0) {
                "person" => self.door.send(News::Bar(event(&step[1], &self.desk))).map_err(|no| no.to_string())?,
                "mic" => {
                    for number in step[1].as_array().unwrap() {
                        let sound = vec![number.as_u64().unwrap() as u8; 1280];
                        lock(&self.mic).as_ref().unwrap()(Ear::Sound(sound, 0.2));
                    }
                }
                "connect" | "knock" => {
                    let (peer, its_end) = self.lines.recv_timeout(PATIENCE).map_err(|_| "nobody came".to_owned())?;
                    self.heard.until("setup")?;
                    (line, over) = (Some(peer), Some(its_end));
                    if text(0) == "connect" {
                        line.as_mut().unwrap().send(BINARY, true, welcome).map_err(failed)?;
                    }
                }
                "answer" => line.as_mut().unwrap().send(BINARY, true, welcome).map_err(failed)?,
                "refuse" => drop(self.refused.recv_timeout(PATIENCE).map_err(|_| "nobody came".to_owned())?),
                "say" => line.as_mut().unwrap().send(BINARY, true, step[1].to_string().as_bytes()).map_err(failed)?,
                "raw" => line.as_mut().unwrap().send(BINARY, true, text(1).as_bytes()).map_err(failed)?,
                "hear" => self.heard.until(text(1))?,
                "see" => self.until_seen(text(1), &step[2])?,
                "close" => line.as_mut().unwrap().goodbye(step[1].as_u64().unwrap() as u16, text(2)).map_err(failed)?,
                "drop" => line.take().unwrap().hang_up(),
                "closed" => {
                    let closed = over.as_ref().unwrap().recv_timeout(PATIENCE);
                    closed.map_err(|_| "the line stays open".to_owned())?;
                }
                "busy" => {
                    while !lock(&self.desk.done).contains(&"slow".to_owned()) {
                        thread::sleep(Duration::from_millis(5));
                    }
                }
                "look" => self.until_shared()?,
                "still" => {
                    thread::sleep(Duration::from_millis(300));
                    let seen = lock(&self.desk.seen);
                    let now = seen.iter().rev().find_map(|command| match command {
                        Command::Status { state, .. } => Some(state.as_str()),
                        _ => None,
                    });
                    if now != Some(text(1)) {
                        return Err(format!("the bar says {now:?} and not {}: {seen:?}", text(1)));
                    }
                    self.seen = seen.len();
                }
                "wait" => thread::sleep(Duration::from_secs_f64(step[1].as_f64().unwrap())),
                other => panic!("{other}"),
            }
        }
        Ok(())
    }
}

/// What is different from what was recorded, or nothing.
fn play(story: &Value) -> std::result::Result<(), String> {
    let steps = story["steps"].as_array().unwrap();
    let kinds = steps.iter().filter(|step| ["connect", "knock", "refuse"].iter().any(|kind| step[0] == *kind));
    let refusals = Mutex::new(kinds.map(|step| step[1].as_u64().map(|status| status as u16)).collect::<Vec<_>>());
    let desk = Desk { blind: story["settings"]["blind"] == true, ..Default::default() };
    let (desk, heard) = (Arc::new(desk), Arc::new(Heard::default()));
    let ((new_line, lines), (refuses, refused)) = (channel(), channel());
    let doors = Mutex::new((new_line, refuses));
    let ears = heard.clone();
    let server = Server::new(move |request, to| -> Result<bool> {
        let status = if lock(&refusals).is_empty() { None } else { lock(&refusals).remove(0) };
        if let Some(status) = status {
            let _ = lock(&doors).1.send(status);
            return say(to, status, "", b"no").map(|_| false);
        }
        let (peer, (over, its_end)) = (Peer::welcome(request, to)?, channel());
        let _ = lock(&doors).0.send((peer.other(), its_end));
        listen(peer, &ears);
        let _ = over.send(());
        Ok(false)
    });
    let mut settings = settings();
    settings.standby_s = story["settings"]["standby"].as_f64().unwrap_or(settings.standby_s);
    settings.text_only = story["settings"]["text_only"] == true;
    settings.voice_start = story["settings"]["voice"] == true;
    settings.may_hear = true;
    settings.approval_mode = story["settings"]["approval"].as_str().unwrap_or("smart").to_owned();
    settings.thinking = story["settings"]["thinking"].as_str().unwrap_or("minimal").to_owned();
    let mic = Arc::<Mutex<Option<crate::sound::Hears>>>::default();
    let (theirs, speaker, deaf) = (mic.clone(), desk.clone(), story["settings"]["deaf"] == true);
    let opens = Box::new(move |_, hears| {
        if deaf {
            return Err("there is no microphone".to_owned());
        }
        *lock(&theirs) = Some(hears);
        Ok(Box::new(Speaker(speaker.clone())) as Box<dyn Sound>)
    });
    let agent = Agent::new(desk.around(), &settings, &server.at("ws"), &server.at("http"), opens);
    let door = agent.door();
    let runs = thread::spawn(move || agent.run(vec![]));
    let mut stage =
        Stage { desk: desk.clone(), heard: heard.clone(), lines, refused, door: door.clone(), mic, seen: 0 };
    let played = stage.play(steps);
    let _ = door.send(News::Bar(Event::Close));
    runs.join().map_err(|_| "it panicked".to_owned())?;
    played?;

    let heard = lock(&heard.all).0.clone();
    if json!(heard) != story["heard"] {
        return Err(format!("the server heard\n  {}\n  and not\n  {}", json!(heard), story["heard"]));
    }
    let (mut shares, mut seen) = (vec![], vec![]);
    for command in desk.seen() {
        match command {
            Command::Sharing { active } if shares.last() == Some(&active) => {}
            Command::Sharing { active } => shares.push(active),
            Command::Density { .. } | Command::AudioLevel { .. } => {}
            command => seen.push(without_number(command)),
        }
    }
    let mut wanted: Vec<Command> = story["seen"].as_array().unwrap().iter().map(command).collect();
    // A question that is no longer asked goes away as soon as it can, so when exactly depends on the computer.
    let gone = |all: &mut Vec<Command>| all.extract_if(.., |one| matches!(one, Command::ApprovalClear { .. })).count();
    if gone(&mut seen) != gone(&mut wanted) {
        return Err("a question stays on the bar".to_owned());
    }
    if json!(shares) != story["shares"] {
        return Err(format!("the picture was shared at other times: {shares:?}, and not {}", story["shares"]));
    }
    // The same words once more change nothing on the bar.
    let said_again = |one: &mut Command, before: &mut Command| one == before && matches!(one, Command::Status { .. });
    seen.dedup_by(said_again);
    wanted.dedup_by(said_again);
    if seen != wanted {
        let list = |all: &[Command]| all.iter().map(|one| format!("    {one:?}")).collect::<Vec<_>>().join("\n");
        return Err(format!("the person saw\n{}\n  and not\n{}", list(&seen), list(&wanted)));
    }
    Ok(())
}

/// Before the first time, the person is asked. After a no they are asked again when they want to talk again, and after a yes
/// never more on this computer.
#[test]
fn it_hears_nobody_before_they_have_allowed_it() {
    let data = std::env::temp_dir().join(format!("lightsuit-hears-{}", std::process::id()));
    std::fs::create_dir_all(&data).unwrap();
    let told = |settings: &Settings, does: Vec<Event>| {
        let (desk, opened) = (Arc::new(Desk::default()), Arc::new(Mutex::new(0)));
        let (speaker, count) = (desk.clone(), opened.clone());
        let opens = Box::new(move |_, _| {
            *lock(&count) += 1;
            Ok::<_, String>(Box::new(Speaker(speaker.clone())) as Box<dyn Sound>)
        });
        Agent::new(desk.around(), settings, "ws://127.0.0.1:9", "http://127.0.0.1:9", opens).run(does);
        let seen = desk.seen();
        let many = |is_it: fn(&&Command) -> bool| seen.iter().filter(is_it).count();
        let asked = many(|one| matches!(one, Command::ApprovalRequest { id, .. } if id == "microphone"));
        (asked, many(|one| matches!(one, Command::MicState { active: true })), *lock(&opened))
    };
    let answer = |approved| Event::ApprovalResponse { id: "microphone".into(), approved };
    let mut settings = Settings { data: data.clone(), ..settings() };
    assert_eq!(told(&settings, vec![Event::ToggleMic, answer(false), Event::Close]), (1, 0, 0));
    settings.voice_start = true;
    assert_eq!(
        told(&settings, vec![answer(false), Event::Close]),
        (1, 0, 0),
        "also when it shall listen from the start"
    );
    settings.voice_start = false;
    let twice = vec![Event::ToggleMic, answer(false), Event::ToggleMic, answer(true), Event::Close];
    assert_eq!(told(&settings, twice), (2, 1, 1), "and it goes on at once");
    settings.may_hear = data.join("microphone-allowed").is_file();
    assert_eq!(told(&settings, vec![Event::ToggleMic, Event::Close]), (0, 1, 1), "it is remembered");
    std::fs::remove_dir_all(data).unwrap();
}

#[test]
fn it_talks_with_gemini_as_recorded() {
    let stories: Value = serde_json::from_str(include_str!("../tests/expected/stories.json")).unwrap();
    let stories = stories.as_array().unwrap();
    // Most of the time they wait, so all of them at once take no longer than the longest one.
    let wrong: Vec<String> = thread::scope(|scope| {
        let play = |story| move || play(story).map_err(|why| format!("--- {}: {why}", story["name"].as_str().unwrap()));
        let all: Vec<_> = stories.iter().map(|story| scope.spawn(play(story))).collect();
        all.into_iter().filter_map(|one| one.join().unwrap().err()).collect()
    });
    assert!(wrong.is_empty(), "{} of {} went another way\n{}", wrong.len(), stories.len(), wrong.join("\n"));
}
