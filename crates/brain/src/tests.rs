// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! A made-up server and made-up hands, so that every way a request can go is gone once.

use std::collections::VecDeque;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::Duration;

use serde_json::{Value, json};

use crate::steps::Steps;
use crate::*;

/// Says one thing after the other, cut into pieces of a few letters.
#[derive(Default)]
struct Server {
    says: Mutex<VecDeque<(u16, String)>>,
    heard: Mutex<Vec<Value>>,
    /// Between two pieces.
    pause: Duration,
}

impl Wire for Server {
    fn ask(&self, _: &str, body: &str, piece: &mut dyn FnMut(&[u8]) -> bool) -> Result<Reply, String> {
        let asked: Value = serde_json::from_str(body).unwrap();
        let signature = if asked["messages"].is_array() {
            as_claude_wants_it(&asked["messages"]);
            signed(asked["messages"].as_array().unwrap())
        } else {
            String::new()
        };
        self.heard.lock().unwrap().push(asked);
        let (status, says) = self.says.lock().unwrap().pop_front().ok_or("nobody is there")?;
        let says = says.replace("SIGNATURE", &signature);
        if status != 200 {
            return Ok(Reply { status, no: says.into_bytes() });
        }
        for part in says.as_bytes().chunks(37) {
            sleep(self.pause);
            if !piece(&[]) || !piece(part) {
                break;
            }
        }
        Ok(Reply { status, no: vec![] })
    }
}

/// A thought belongs to all that stood before it.
fn signed(before: &[Value]) -> String {
    let mut before = before.to_vec();
    for block in before.iter_mut().flat_map(|message| message["content"].as_array_mut().unwrap()) {
        block.as_object_mut().unwrap().remove("cache_control");
    }
    let mut hash = DefaultHasher::new();
    json!(before).to_string().hash(&mut hash);
    format!("{:x}", hash.finish())
}

/// The real one answers 400 to everything else. Each of these rules was tried there, on 23 December 2026.
fn as_claude_wants_it(talk: &Value) {
    let (mut side, mut open, mut marks) = ("assistant", vec![], 0);
    for (number, message) in talk.as_array().unwrap().iter().enumerate() {
        let role = message["role"].as_str().unwrap();
        assert_ne!(role, side, "they take turns, and the person begins: {talk}");
        side = if role == "user" { "user" } else { "assistant" };
        let blocks = message["content"].as_array().unwrap();
        assert!(!blocks.is_empty(), "nobody says nothing: {talk}");
        let is_result = |block: &&Value| block["type"] == "tool_result";
        let results: Vec<_> = blocks.iter().take_while(is_result).map(|block| block["tool_use_id"].clone()).collect();
        assert_eq!(results, std::mem::take(&mut open), "each call has its answer, before anything else: {talk}");
        for block in blocks {
            let kind = block["type"].as_str().unwrap();
            let fields: &[&str] = match kind {
                "text" => &["text"],
                "image" => &["source"],
                "tool_use" => &["id", "name", "input"],
                "tool_result" => &["tool_use_id", "content", "is_error"],
                "thinking" => &["thinking", "signature"],
                _ => panic!("what is {kind}?"),
            };
            for field in
                block.as_object().unwrap().keys().filter(|field| !["type", "cache_control"].contains(&&***field))
            {
                assert!(fields.contains(&field.as_str()), "a block of {kind} has no {field}: {block}");
            }
            marks += usize::from(!block["cache_control"].is_null());
            let is_said = |block: &Value| block["type"] != "text" || !block["text"].as_str().unwrap().trim().is_empty();
            assert!(is_said(block), "an empty text: {talk}");
            match kind {
                "thinking" => {
                    let before = signed(&talk.as_array().unwrap()[..number]);
                    assert_eq!(block["signature"], before, "that thought is bound to a different conversation: {talk}");
                }
                "tool_use" => {
                    assert!(block["input"].is_object(), "{block}");
                    open.push(block["id"].clone());
                }
                "tool_result" => {
                    let parts = block["content"].as_array().unwrap();
                    assert!(!parts.is_empty() && parts.iter().all(is_said), "{block}");
                    let only_words = parts.iter().all(|part| part["type"] == "text");
                    assert!(block["is_error"] != true || only_words, "an error has no picture: {block}");
                }
                _ => {}
            }
        }
    }
    assert!(side == "user" && open.is_empty(), "the person speaks last: {talk}");
    assert!(marks <= 3, "one more stands before the conversation, and four are the most");
}

enum Block<'a> {
    /// What it says that it thinks about.
    Thinks(&'a [&'a str]),
    Text(&'a str),
    Tool(&'a str, &'a str, &'a str),
}
use Block::*;

fn event(kind: &str, mut what: Value) -> String {
    what["type"] = kind.into();
    format!("event: {kind}\ndata: {what}\n\n")
}

/// As Claude sends it.
fn claude(blocks: &[Block], ends: &str) -> String {
    let usage = json!({"input_tokens": 100, "cache_creation_input_tokens": 20, "cache_read_input_tokens": 3000});
    let mut all = event("message_start", json!({"message": {"usage": usage}}));
    for (i, block) in blocks.iter().enumerate() {
        let (start, deltas): (Value, Vec<Value>) = match block {
            Thinks(titles) => {
                let titles = titles.iter().map(|title| json!({"type": "thinking_delta", "thinking": title}));
                let signature = json!({"type": "signature_delta", "signature": "SIGNATURE"});
                (json!({"type": "thinking", "thinking": "", "signature": ""}), titles.chain([signature]).collect())
            }
            Text(text) => {
                let cut = text.len() / 2;
                let cut = (0..=cut).rev().find(|at| text.is_char_boundary(*at)).unwrap();
                let parts = [&text[..cut], &text[cut..]].map(|part| json!({"type": "text_delta", "text": part}));
                (json!({"type": "text", "text": ""}), parts.into())
            }
            Tool(id, name, args) => {
                let letters: Vec<_> = args.chars().collect();
                let parts = letters.chunks(9).map(|part| part.iter().collect::<String>());
                let parts = parts.map(|part| json!({"type": "input_json_delta", "partial_json": part}));
                (json!({"type": "tool_use", "id": id, "name": name, "input": {}}), parts.collect())
            }
        };
        all += &event("content_block_start", json!({"index": i, "content_block": start}));
        all += &event("ping", json!({}));
        for delta in deltas {
            all += &event("content_block_delta", json!({"index": i, "delta": delta}));
        }
        all += &event("content_block_stop", json!({"index": i}));
    }
    all += &event("message_delta", json!({"delta": {"stop_reason": ends}, "usage": {"output_tokens": 40}}));
    all + &event("message_stop", json!({}))
}

/// Hands that write down what they do.
#[derive(Default)]
struct Notes {
    did: Mutex<Vec<String>>,
    fails: Option<&'static str>,
    halts: bool,
    slow: Duration,
}

impl Hands for Notes {
    fn look(&self) -> Vec<Part> {
        self.did.lock().unwrap().push("look".into());
        vec![Part::Words("Screenshot of now".into()), Part::Picture("AAAA".into())]
    }
    fn act(&self, steps: &mut dyn Iterator<Item = Value>) -> Done {
        let mut failed = false;
        for step in steps {
            if step["finished"] == json!(true) {
                return Done { parts: vec![Part::Words("Finished.".into())], failed: false, halted: self.halts };
            }
            let step = format!("{} {}", step["do"].as_str().unwrap(), step["target"].as_str().unwrap_or_default());
            failed = self.fails.is_some_and(|fails| step.contains(fails));
            self.did.lock().unwrap().push(step);
            sleep(self.slow);
            if failed {
                break;
            }
        }
        Done { parts: self.look(), failed, halted: self.halts }
    }
    fn call(&self, tool: &str, args: &Value) -> Done {
        if tool == "act" {
            return self.act(&mut args["steps"].as_array().unwrap().iter().cloned());
        }
        self.did.lock().unwrap().push(tool.into());
        Done { parts: vec![Part::Words("so be it".into())], failed: false, halted: self.halts }
    }
}

struct Scene {
    server: Arc<Server>,
    mind: Claude,
    memory: Memory,
    has_better: bool,
    hands: Notes,
    news: Mutex<Vec<News>>,
    stopped: AtomicBool,
    more: Mutex<Vec<String>>,
}

impl Scene {
    fn new(says: &[(u16, String)]) -> Scene {
        Scene::with("quick", says)
    }

    fn with(thinking: &str, says: &[(u16, String)]) -> Scene {
        let server = Arc::new(Server { says: Mutex::new(says.to_vec().into()), ..Default::default() });
        let tools = json!([{"name": "act", "title": "x", "description": "Does it", "inputSchema": {"type": "object"}}]);
        let mind = Claude::new(server.clone(), "claude-haiku-5-5", thinking, "Be good.", &tools);
        let (memory, hands, news, more) = Default::default();
        Scene { server, mind, memory, has_better: false, hands, news, stopped: AtomicBool::new(false), more }
    }

    fn run(&mut self, words: &str) -> End {
        let (news, stopped, more) = (&self.news, &self.stopped, &self.more);
        let mut errand = Errand {
            mind: &mut self.mind,
            memory: &mut self.memory,
            has_better: self.has_better,
            hands: &self.hands,
            tell: &|what| news.lock().unwrap().push(what),
            stopped: &|| stopped.load(SeqCst),
            has_more: &|| !more.lock().unwrap().is_empty(),
            more: &|| std::mem::take(&mut more.lock().unwrap()),
            used: Used::default(),
        };
        errand.run(words, vec![Part::Words("Screenshot 1280x720 of the whole screen.".into())])
    }

    fn did(&self) -> Vec<String> {
        self.hands.did.lock().unwrap().clone()
    }

    /// What was told, without when it thinks and when it acts.
    fn told(&self) -> Vec<News> {
        let news = self.news.lock().unwrap();
        news.iter().filter(|news| !matches!(news, News::Thinks | News::Acts | News::Detail(_))).cloned().collect()
    }

    fn heard(&self) -> Vec<Value> {
        self.server.heard.lock().unwrap().clone()
    }
}

const OPEN: &str = r#"{"about": "Paint", "steps": [{"do": "open", "target": "Paint"}, {"do": "click", "target": "a \"}] trap"}], "finished": true}"#;

#[test]
fn steps_are_found_while_they_are_written() {
    let mut steps = Steps::default();
    let mut found = vec![];
    for letter in OPEN.chars() {
        found.extend(steps.add(&letter.to_string()));
    }
    let targets: Vec<_> = found.iter().map(|(i, step)| (*i, step["target"].as_str().unwrap())).collect();
    assert_eq!(targets, [(0, "Paint"), (1, "a \"}] trap")]);
    assert_eq!(steps.whole().unwrap()["finished"], true);
    let mut other = Steps::default();
    assert_eq!(other.add(r#"{"notes": [{"say": "steps"}], "path": [[1, 2]]}"#), []);
    assert!(other.whole().is_some());
    let mut cut = Steps::default();
    assert_eq!(cut.add(r#"{"steps": [{"do": "wait"}, {"do": "cl"#).len(), 1);
    assert_eq!((cut.whole(), Steps::default().whole()), (None, Some(json!({}))));
}

#[test]
fn a_request_is_done_in_one_go() {
    let says = [Text("I am opening Paint for you now."), Tool("t1", "act", OPEN)];
    let mut scene = Scene::new(&[(200, claude(&says, "tool_use"))]);
    assert_eq!(scene.run("abre o paint"), End::Done);
    assert_eq!(scene.did(), ["open Paint", "click a \"}] trap"], "and nobody has to look at it afterwards");
    assert_eq!(scene.told(), [News::Title("Paint".into())], "a title, and not a word of what they see anyway");
    let asked = &scene.heard()[0];
    assert_eq!((&asked["thinking"]["type"], &asked["output_config"]["effort"]), (&json!("disabled"), &json!("low")));
    assert_eq!(asked["tool_choice"], json!({"type": "any", "disable_parallel_tool_use": true}));
    assert_eq!(asked["tools"][0]["input_schema"], json!({"type": "object"}));
    assert_eq!(asked["system"][0]["cache_control"]["type"], "ephemeral");
    let hears = asked["messages"][0]["content"].as_array().unwrap();
    assert!(hears[0].get("cache_control").is_none() && hears[1]["cache_control"]["type"] == "ephemeral");
    assert_eq!(hears[1]["text"], "abre o paint");
}

#[test]
fn it_goes_on_until_it_is_reached() {
    let look = r#"{"steps": [{"do": "open", "target": "Paint"}]}"#;
    let mut scene = Scene::new(&[
        (529, r#"{"type": "error", "error": {"type": "overloaded_error", "message": "Later"}}"#.into()),
        (200, claude(&[Text("Draw a circle"), Tool("t1", "act", look)], "tool_use")),
        (200, claude(&[Tool("t2", "act", OPEN)], "tool_use")),
        (200, claude(&[Text("Tidy")], "end_turn")),
    ]);
    assert_eq!(scene.run("draw a circle in paint"), End::Done);
    let heard = scene.heard();
    let talk = heard[2]["messages"].as_array().unwrap();
    assert_eq!((talk.len(), &talk[1]["role"]), (3, &json!("assistant")));
    assert_eq!(talk[1]["content"][1]["input"]["steps"][0]["target"], "Paint");
    let result = &talk[2]["content"][0];
    assert_eq!((&result["type"], &result["tool_use_id"]), (&json!("tool_result"), &json!("t1")));
    assert_eq!(result["content"][1]["source"]["data"], "AAAA");
    // The next request goes behind it, and both sides still take turns.
    assert_eq!(scene.run("thanks, tidy"), End::Answered);
    let talk = scene.heard()[3]["messages"].as_array().unwrap().clone();
    let sides: Vec<_> = talk.iter().map(|message| message["role"].as_str().unwrap()).collect();
    assert_eq!(sides, ["user", "assistant", "user", "assistant", "user"]);
}

#[test]
fn an_answer_is_written_and_not_taken_for_a_title() {
    let long = "The capital of Australia is Canberra. It lies between Sydney and Melbourne, which both wanted to be it, and it \
                has been the seat of the government since 1927. Sydney is the largest city.";
    let mut scene = Scene::new(&[
        (200, claude(&[Text(&format!("{long}\n\n—"))], "end_turn")),
        (200, claude(&[Text("Canberra.\n\n-")], "end_turn")),
        (200, claude(&[Text(" -\n")], "end_turn")),
    ]);
    assert_eq!(scene.run("what is the capital of australia"), End::Answered);
    let said: String =
        scene.told().iter().map(|news| if let News::Words(more) = news { more.as_str() } else { "?" }).collect();
    assert_eq!(said, long);
    scene.news.lock().unwrap().clear();
    assert_eq!(scene.run("again, short"), End::Answered);
    assert_eq!(scene.told(), [News::Words("Canberra.".into())]);
    scene.news.lock().unwrap().clear();
    assert_eq!(scene.run("no mum, I am eating later"), End::Nothing);
    assert_eq!((scene.told(), scene.did()), (vec![], vec![]));
}

#[test]
fn a_step_that_fails_ends_the_others_and_it_hears_about_that() {
    let two = r#"{"steps": [{"do": "click", "target": "Gone"}, {"do": "click", "target": "Never"}], "finished": true}"#;
    let mut scene = Scene::new(&[
        (200, claude(&[Text("Click it"), Tool("t1", "act", two), Tool("t2", "show", "{}")], "tool_use")),
        (200, claude(&[Text("Which one do you mean?")], "end_turn")),
    ]);
    scene.hands.fails = Some("Gone");
    assert_eq!(scene.run("click gone"), End::Answered);
    assert_eq!(scene.did(), ["click Gone", "look"]);
    let results = scene.heard()[1]["messages"][2]["content"].clone();
    assert_eq!(results[0]["content"][1]["type"], "image", "it sees what went wrong");
    assert_eq!(results[0]["is_error"], Value::Null);
    // Most of the time, it has not even said the second one by then.
    for other in &results.as_array().unwrap()[1..] {
        assert!(other["is_error"] == true && other["content"][0]["text"].as_str().unwrap().starts_with("Not done"));
    }
}

#[test]
fn the_person_stops_it_or_says_more() {
    let mut scene = Scene::new(&[(200, claude(&[Text("Paint"), Tool("t1", "act", OPEN)], "tool_use"))]);
    scene.hands.halts = true;
    assert_eq!(scene.run("open paint"), End::Stopped);

    let mut scene = Scene::new(&[
        (200, claude(&[Text("Paint"), Tool("t1", "act", OPEN)], "tool_use")),
        (
            200,
            claude(
                &[
                    Text("Word"),
                    Tool("t2", "act", r#"{"steps": [{"do": "open", "target": "Word"}], "finished": true}"#),
                ],
                "tool_use",
            ),
        ),
    ]);
    scene.more.lock().unwrap().push("no, Word".into());
    assert_eq!(scene.run("open paint"), End::Done);
    assert_eq!(scene.did(), ["open Word"], "what they said last counts");
    let talk = scene.heard()[1]["messages"].clone();
    assert_eq!((talk.as_array().unwrap().len(), &talk[0]["content"][2]["text"]), (1, &json!("no, Word")));

    let mut scene = Scene::new(&[(200, claude(&[Text("Paint")], "end_turn"))]);
    scene.stopped.store(true, SeqCst);
    assert_eq!((scene.run("open paint"), scene.did().len()), (End::Stopped, 0));
}

#[test]
fn every_no_of_the_server_has_a_name() {
    let no = |kind: &str, words: &str| json!({"type": "error", "error": {"type": kind, "message": words}}).to_string();
    let ends = |status: u16, no: String| Scene::new(&[(status, no)]).run("hello");
    assert!(matches!(ends(401, no("authentication_error", "invalid x-api-key")), End::Trouble(Trouble::Key(_))));
    let whole =
        "This API key is not scoped to a workspace, so this request must include the anthropic-workspace-id header";
    let End::Trouble(Trouble::Key(why)) = ends(400, no("invalid_request_error", whole)) else { panic!() };
    assert!(why.contains("one workspace"));
    let empty = "Your credit balance is too low to access the Claude API.";
    assert!(matches!(ends(400, no("invalid_request_error", empty)), End::Trouble(Trouble::Limit(_))));
    assert_eq!(ends(200, claude(&[], "refusal")), End::Trouble(Trouble::Refused));
    // What it does not understand, it does not understand the next time either.
    let mut scene =
        Scene::new(&[(400, no("invalid_request_error", "messages.2: \n no")), (200, claude(&[], "end_turn"))]);
    let why = "400 invalid_request_error: messages.2: no".to_owned();
    assert_eq!(scene.run("hello"), End::Trouble(Trouble::Senseless(why)));
    assert_eq!(scene.heard().len(), 1);
}

#[test]
fn a_line_that_breaks_in_the_middle_forgets_nothing() {
    let whole = claude(&[Text("Paint"), Tool("t1", "act", OPEN)], "tool_use");
    let cut = whole[..whole.rfind("input_json_delta").unwrap()].to_owned();
    let mut scene = Scene::new(&[(200, cut), (200, claude(&[Text("It is open.")], "end_turn"))]);
    assert_eq!(scene.run("open paint"), End::Answered);
    assert_eq!((scene.did().first().unwrap().as_str(), scene.did().last().unwrap().as_str()), ("open Paint", "look"));
    let hears = scene.heard()[1]["messages"][0]["content"].as_array().unwrap().clone();
    let words: Vec<_> = hears.iter().filter_map(|block| block["text"].as_str()).collect();
    assert_eq!(words[1..3], ["open paint", "Screenshot of now"]);
    assert!(words[3].starts_with("(The line broke"));
}

#[test]
fn old_pictures_go_in_one_sweep() {
    let mut scene = Scene::new(&[]);
    for i in 0..12 {
        let look = format!("Screenshot {i} {}", "long ".repeat(100));
        scene.mind.hear(vec![Part::Words(look), Part::Picture(format!("P{i}")), Part::Words(format!("request {i}"))]);
    }
    // Pictures that came as the answer to a call go, too, and leave nothing behind that the server would refuse.
    for i in 12..24 {
        let act = claude(&[Tool("t", "act", r#"{"steps": []}"#)], "tool_use");
        scene.server.says.lock().unwrap().push_back((200, act));
        scene.mind.think(&mut |_| true).unwrap();
        let parts = vec![Part::Words(format!("Screenshot {i}")), Part::Picture(format!("P{i}"))];
        scene.mind.learn(vec![Outcome { id: "t".into(), tool: "act".into(), parts, failed: i % 2 == 0 }], vec![]);
    }
    let _ = scene.mind.think(&mut |_| true);
    let sent = scene.heard().pop().unwrap()["messages"].to_string();
    let left: Vec<_> = (0..24).filter(|i| sent.contains(&format!("\"P{i}\""))).collect();
    assert!(left.len() <= 8 && left.ends_with(&[22, 23]), "{left:?}");
    let mut scene = Scene::new(&[]);
    for i in 0..12 {
        let look = format!("Screenshot {i} {}", "long ".repeat(100));
        scene.mind.hear(vec![Part::Words(look), Part::Picture(format!("P{i}")), Part::Words(format!("request {i}"))]);
    }
    let _ = scene.mind.think(&mut |_| true);
    let sent = scene.heard()[0]["messages"].to_string();
    let left: Vec<_> = (0..12).filter(|i| sent.contains(&format!("\"P{i}\""))).collect();
    assert!(left.len() <= 8 && left.ends_with(&[10, 11]), "{left:?}");
    assert!((0..12).all(|i| sent.contains(&format!("request {i}"))), "but not a word of the person");
    scene.mind.tidy();
    assert!(!scene.mind.remembers());
}

const DRAW: &str = r#"{"about": "Draw a cow", "steps": [{"do": "draw", "target": "cow"}]}"#;

#[test]
fn what_is_too_hard_is_handed_over() {
    let hard = Tool("t1", "take_time", r#"{"about": "Draw a cow."}"#);
    let mut scene = Scene::new(&[(200, claude(&[hard], "tool_use"))]);
    scene.has_better = true;
    assert_eq!(scene.run("draw a cow"), End::TooHard);
    assert_eq!(
        (scene.told(), scene.did()),
        (vec![News::Title("Draw a cow".into())], vec![]),
        "they see what it is about"
    );
    // Whoever has nobody has to do it alone.
    let hard = Tool("t1", "take_time", "{}");
    let says = [claude(&[hard], "tool_use"), claude(&[Tool("t2", "act", OPEN)], "tool_use")];
    let mut scene = Scene::new(&says.map(|says| (200, says)));
    assert_eq!(scene.run("draw a cow"), End::Done);
    let told = scene.heard()[1]["messages"][2]["content"][0]["content"][0]["text"].clone();
    assert!(told.as_str().unwrap().starts_with("Nobody else is there."));
}

#[test]
fn it_looks_again_after_more_than_a_few_steps() {
    let steps = |targets: &[&str]| {
        let steps: Vec<_> = targets.iter().map(|target| json!({"do": "click", "target": target})).collect();
        json!({"about": "Dark mode", "steps": steps, "finished": true}).to_string()
    };
    let (many, one) = (steps(&["Settings", "Colors", "Dark"]), steps(&["Apply"]));
    let act = |id, args| (200, claude(&[Tool(id, "act", args)], "tool_use"));
    let silent = (200, claude(&[Tool("t9", "seen", "{}")], "tool_use"));
    let mut scene = Scene::new(&[act("t1", &many), act("t2", &one), silent.clone()]);
    scene.has_better = true;
    assert_eq!(scene.run("dark mode"), End::Done);
    assert_eq!(scene.did(), ["click Settings", "click Colors", "click Dark", "look", "click Apply"], "one was missing");
    let result = scene.heard()[1]["messages"][2]["content"][0]["content"].clone();
    assert_eq!(result[1]["type"], "image", "it sees what came of them");
    assert!(result[2]["text"].as_str().unwrap().starts_with("(LightTravel: Did it work?"));
    // It looks only once. And one that thinks decides by itself when to look.
    let mut scene = Scene::new(&[act("t1", &many), act("t2", &many)]);
    scene.has_better = true;
    assert_eq!((scene.run("dark mode"), scene.heard().len()), (End::Done, 2));
    let mut scene = Scene::with("high", &[act("t1", &many)]);
    assert_eq!((scene.run("dark mode"), scene.heard().len()), (End::Done, 1));
}

#[test]
fn nobody_waits_for_the_rest_of_a_plan_that_has_failed() {
    let step = |target: &str| json!({"do": "click", "target": target});
    let steps: Vec<_> = ["Brush", "Gone"].into_iter().map(step).chain((0..400).map(|i| step(&i.to_string()))).collect();
    let plan = json!({"about": "Draw a cow", "steps": steps, "finished": true}).to_string();
    let mut scene = Scene::with("high", &[]);
    let server = Arc::new(Server {
        says: Mutex::new(
            [
                (200, claude(&[Thinks(&["Hm\n"]), Tool("t1", "act", &plan)], "tool_use")),
                (200, claude(&[Tool("t2", "act", OPEN)], "tool_use")),
            ]
            .into(),
        ),
        pause: Duration::from_millis(1),
        ..Default::default()
    });
    scene.mind = Claude::new(server.clone(), "claude-sonnet-5-6", "low", "Be good.", &json!([]));
    scene.hands.fails = Some("Gone");
    assert_eq!(scene.run("draw a cow"), End::Done);
    let heard = server.heard.lock().unwrap();
    let talk = heard[1]["messages"].as_array().unwrap();
    let (said, did) = (&talk[1]["content"], &talk[2]["content"][0]);
    assert_eq!((&said[0]["type"], &said[1]["input"]["about"]), (&json!("thinking"), &json!("Draw a cow")));
    let known = said[1]["input"]["steps"].as_array().unwrap().len();
    assert!((2..200).contains(&known), "it was still writing when it heard of that, after {known} steps");
    assert_eq!(did["tool_use_id"], "t1");
}

#[test]
fn who_fails_again_and_again_lets_somebody_else_try() {
    let click = r#"{"steps": [{"do": "click", "target": "Gone"}]}"#;
    let says = [
        (200, claude(&[Tool("t1", "act", click)], "tool_use")),
        (200, claude(&[Tool("t2", "act", click)], "tool_use")),
    ];
    let mut scene = Scene::new(&says);
    (scene.has_better, scene.hands.fails) = (true, Some("Gone"));
    assert_eq!((scene.run("click it"), scene.heard().len()), (End::TooHard, 2));
    // Six looks are enough for what a few clicks settle.
    let many: Vec<_> = (0..9).map(|_| (200, claude(&[Tool("t", "act", click)], "tool_use"))).collect();
    let mut scene = Scene::new(&many);
    scene.has_better = true;
    assert_eq!((scene.run("click it"), scene.heard().len()), (End::TooHard, 6));
}

#[test]
fn one_that_thinks_says_so_and_goes_on_with_its_conversation() {
    let titles = ["Planning the outline of the cow and its four legs\n", "", "Choosing colours\n"];
    let mut scene = Scene::with(
        "high",
        &[
            (200, claude(&[Thinks(&titles), Tool("t1", "act", DRAW)], "tool_use")),
            (200, claude(&[Thinks(&[]), Tool("t2", "seen", "{}")], "tool_use")),
            (200, claude(&[Text("The legs are longer now.")], "end_turn")),
            (200, claude(&[Thinks(&["Hm\n"]), Tool("t4", "act", OPEN)], "tool_use")),
        ],
    );
    assert_eq!(scene.run("draw a cow"), End::Done);
    let ponders = |words: &str| News::Ponders(words.into());
    let told = [
        ponders("Planning the outline of the cow and its…"),
        ponders("Choosing colours"),
        News::Title("Draw a cow".into()),
    ];
    assert_eq!(scene.told(), told);
    let asked = &scene.heard()[0];
    assert_eq!((&asked["thinking"], &asked["output_config"]["effort"]), (&json!({"type": "adaptive"}), &json!("high")));
    assert_eq!(asked["tool_choice"]["type"], "auto", "whoever has to choose does not think before");
    // The next request goes on from there, and it knows its own strokes.
    scene.mind.tidy();
    assert!(scene.mind.remembers());
    assert_eq!(scene.run("make the legs longer"), End::Answered);
    let talk = scene.heard()[2]["messages"].clone();
    assert_eq!(talk[1]["content"][1]["input"]["steps"][0]["target"], "cow");
    assert_eq!(talk[4]["content"][0]["content"][0]["text"], "So be it.");
    assert_eq!(scene.run("open paint"), End::Done);
    scene.mind.forget();
    assert!(!scene.mind.remembers());
}

#[test]
fn thoughts_go_with_what_they_were_about() {
    let mut scene = Scene::with("high", &[]);
    for i in 0..40 {
        let act = claude(&[Thinks(&["Hm\n"]), Tool("t", "act", r#"{"steps": []}"#)], "tool_use");
        scene.server.says.lock().unwrap().push_back((200, act));
        if i == 0 {
            scene.mind.hear(vec![Part::Picture("first".into()), Part::Words("draw".into())]);
        }
        scene.mind.think(&mut |_| true).unwrap(); // the made-up Claude looks closely at every thought that comes back
        let parts = vec![Part::Words(format!("Screenshot {i}")), Part::Picture(format!("P{i}"))];
        scene.mind.learn(vec![Outcome { id: "t".into(), tool: "act".into(), parts, failed: false }], vec![]);
    }
    let thoughts = |body: &Value| body["messages"].to_string().matches("\"thinking\"").count() / 2;
    let heard = scene.heard();
    assert_eq!((thoughts(&heard[23]), thoughts(&heard[24])), (23, 0), "they stay as long as the pictures do");
    assert!(thoughts(&heard[39]) > 10, "and then it begins to collect them once more");
}

#[test]
fn one_that_does_everything_takes_back_what_nobody_has_seen() {
    let answer = |id, text: &str| {
        (200, claude(&[Thinks(&[]), Tool(id, "answer", &json!({"text": text}).to_string())], "tool_use"))
    };
    let says = [
        answer("t1", "Hello."),
        answer("t2", "Congratulations!"),
        answer("t3", "It is written."),
        answer("t4", "Yes."),
    ];
    let mut scene = Scene::new(&says);
    scene.mind = Claude::new(scene.server.clone(), "claude-sonnet-5-6", "quick", "Be good.", &json!([]));
    assert_eq!(scene.run("hello"), End::Answered);
    scene.mind.tidy();
    let before = scene.memory.count();
    // They were only taking a breath, so nobody has seen that answer.
    assert_eq!(scene.run("My mother turns seventy on Friday,"), End::Answered);
    scene.mind.undo();
    scene.memory.forgets(before);
    assert_eq!(scene.run("so write her a card"), End::Answered);
    scene.mind.tidy();
    assert_eq!(scene.run("is it sent"), End::Answered);
    let heard = scene.heard();
    let asked = &heard[0];
    let how = (&asked["thinking"]["type"], &asked["tool_choice"]["type"], &asked["output_config"]["effort"]);
    assert_eq!(how, (&json!("adaptive"), &json!("auto"), &json!("low")), "this one cannot do without thinking");
    let talk = heard[2]["messages"].as_array().unwrap();
    assert_eq!(talk.len(), 3, "hello, its answer, and the card");
    let words = talk[2].to_string();
    assert!(words.contains("They have read it.") && !words.contains("Congratulations"), "{words}");
    assert!(words.contains("Meanwhile:\\nThe person: My mother turns seventy on Friday,"), "{words}");
    assert_eq!(heard[3]["messages"].as_array().unwrap().len(), 5);
}

#[test]
fn who_may_not_see_its_titles_does_without() {
    let no = r#"{"error": {"type": "invalid_request_error", "message": "thinking.display: titles needs a beta"}}"#;
    let mut scene =
        Scene::with("high", &[(200, claude(&[Text("Yes.")], "end_turn")), (200, claude(&[Text("No.")], "end_turn"))]);
    let titles = Arc::new(Server { says: Mutex::new([(400, no.into())].into()), ..Default::default() });
    let mind = Claude::new(scene.server.clone(), "claude-haiku-5-5", "high", "Be good.", &json!([]));
    scene.mind = mind.with_titles(titles.clone());
    assert_eq!((scene.run("is it so"), scene.run("really")), (End::Answered, End::Answered));
    let asked = titles.heard.lock().unwrap().clone();
    assert_eq!((asked.len(), &asked[0]["thinking"]["display"]), (1, &json!("titles")), "it is asked only once");
    assert!(
        scene.heard().iter().all(|body| body["thinking"] == json!({"type": "adaptive"})) && scene.heard().len() == 2
    );
}

#[test]
fn a_thought_without_an_end_is_no_answer() {
    let mut scene = Scene::with("high", &[(200, claude(&[Thinks(&["Hm\n"])], "max_tokens"))]);
    assert_eq!(scene.run("draw a cow"), End::Lost);
}

#[test]
fn whoever_speaks_to_it_gets_an_answer() {
    let answer = |id, text: &str| (200, claude(&[Tool(id, "answer", &json!({"text": text}).to_string())], "tool_use"));
    let silent = |id| (200, claude(&[Tool(id, "seen", "{}")], "tool_use"));
    let says = [answer("t1", " Canberra. "), silent("t2"), answer("t3", "Good night!"), silent("t4"), silent("t5")];
    let mut scene = Scene::new(&says);
    assert_eq!(scene.run("what is the capital of australia"), End::Answered);
    assert_eq!(scene.told(), [News::Words("Canberra.".into())]);
    scene.news.lock().unwrap().clear();
    scene.mind.tidy();
    // One that has nothing to say is asked once more, because somebody waits for it.
    assert_eq!(scene.run("good night"), End::Answered);
    assert_eq!((scene.told(), scene.did()), (vec![News::Words("Good night!".into())], vec![]));
    let told = scene.heard()[2]["messages"][2]["content"][0]["content"][0]["text"].clone();
    assert!(told.as_str().unwrap().starts_with("You have done nothing yet, and they wait for you."));
    scene.mind.tidy();
    assert_eq!((scene.run("well"), scene.heard().len()), (End::Nothing, 5), "but only once");
    let before = scene.heard()[1]["messages"][0]["content"][0]["text"].clone();
    assert_eq!(before, "What was before:\nThe person: what is the capital of australia\nYou: Canberra.");

    // Once it has done something, silence means that this was all.
    let look = r#"{"about": "Paint", "steps": [{"do": "open", "target": "Paint"}]}"#;
    let mut scene = Scene::new(&[(200, claude(&[Tool("t1", "act", look)], "tool_use")), silent("t2")]);
    assert_eq!(scene.run("open paint"), End::Done);

    // What they say before they could see the answer comes first.
    let mut scene = Scene::new(&[
        (200, claude(&[Tool("t1", "answer", r#"{"text": "Of what?"}"#)], "tool_use")),
        (200, claude(&[Tool("t2", "answer", r#"{"text": "Canberra."}"#)], "tool_use")),
    ]);
    scene.more.lock().unwrap().push("of australia".into());
    assert_eq!(scene.run("what is the capital"), End::Answered);
    assert_eq!(scene.told(), [News::Words("Canberra.".into())]);
}

#[test]
fn it_knows_whom_somebody_talks_to() {
    let mut scene = Scene::new(&[]);
    let mut whom = |kind: &str| {
        scene.server.says.lock().unwrap().push_back((200, claude(&[Tool("t", kind, "{}")], "tool_use")));
        Whom::of(&mut scene.mind, "Good night.", &|| false).unwrap()
    };
    let kinds = ["for_it", "only_a_remark", "for_somebody_else", "for_themselves", "breaks_off", "something else"];
    let whoms = [Whom::It, Whom::Remark, Whom::Others, Whom::Others, Whom::Nobody, Whom::It];
    assert_eq!(kinds.map(&mut whom), whoms);
    let heard = scene.heard();
    assert_eq!(heard[0]["messages"].as_array().unwrap().len(), 1, "it hears each sentence with an empty head");
    assert_eq!(heard[4]["messages"].as_array().unwrap().len(), 1);
    assert_eq!(Whom::tools().as_array().unwrap().len(), 5);
    let no = r#"{"error": {"type": "authentication_error", "message": "invalid x-api-key"}}"#;
    scene.server.says.lock().unwrap().push_back((401, no.into()));
    let said = Whom::of(&mut scene.mind, "Hello?", &|| false);
    assert!(matches!(said, Err(Trouble::Key(_))), "then somebody else has to be asked: {said:?}");
}

#[test]
fn nobody_waits_for_a_thought_that_is_not_wanted_any_more() {
    let mut scene = Scene::new(&[]);
    let server = Arc::new(Server {
        says: Mutex::new([(200, claude(&[Tool("t1", "act", OPEN)], "tool_use"))].into()),
        pause: Duration::from_millis(20),
        ..Default::default()
    });
    scene.mind = Claude::new(server, "claude-haiku-5-5", "quick", "Be good.", &json!([]));
    scene.mind.hear(vec![Part::Words("open".into())]);
    let mut asked = 0;
    let thought = scene.mind.think(&mut |said| {
        asked += 1;
        assert_eq!(said, Said::Nothing, "nothing has come yet");
        asked < 2
    });
    assert_eq!((thought, asked), (Err(Trouble::Stopped), 2));
}

#[test]
fn gemini_does_the_same() {
    let says = |parts: Value| {
        let usage = json!({"promptTokenCount": 50, "candidatesTokenCount": 7});
        let data = json!({"candidates": [{"content": {"role": "model", "parts": parts}}], "usageMetadata": usage});
        (200, format!("data: {data}\r\n\r\n"))
    };
    let act: Value = serde_json::from_str(OPEN).unwrap();
    let first = json!([{"text": "Paint"}, {"functionCall": {"name": "show", "args": {}}, "thoughtSignature": "s"}]);
    let server = Arc::new(Server::default());
    server
        .says
        .lock()
        .unwrap()
        .extend([says(first), says(json!([{"functionCall": {"name": "act", "args": act, "id": "g7"}}]))]);
    let tools = json!([{"name": "act", "description": "Does it", "inputSchema": {"type": "object"}}]);
    let mut mind = Gemini::new(server.clone(), "gemini-3.5-flash-lite", "quick", "Be good.", &tools);
    let (hands, news, mut memory) = (Notes::default(), Mutex::new(vec![]), Memory::default());
    let mut errand = Errand {
        mind: &mut mind,
        memory: &mut memory,
        has_better: false,
        hands: &hands,
        tell: &|what| news.lock().unwrap().push(what),
        stopped: &|| false,
        has_more: &|| false,
        more: &Vec::new,
        used: Used::default(),
    };
    assert_eq!(errand.run("open paint", hands.look()), End::Done);
    assert_eq!(errand.used, Used { read: 100, again: 0, written: 14 });
    assert_eq!(*hands.did.lock().unwrap(), ["look", "show", "open Paint", "click a \"}] trap"]);
    assert!(news.lock().unwrap().contains(&News::Title("Paint".into())));
    assert!(!news.lock().unwrap().iter().any(|news| matches!(news, News::Words(_))));
    let heard = server.heard.lock().unwrap();
    assert_eq!(heard[1]["contents"][1]["parts"][1]["thoughtSignature"], "s", "as Google wants it back");
    assert_eq!(heard[0]["toolConfig"]["functionCallingConfig"]["mode"], "ANY");
    let reply = &heard[1]["contents"][2]["parts"][0]["functionResponse"];
    assert_eq!((&reply["name"], reply.get("id")), (&json!("show"), None));
}

#[test]
fn the_first_step_begins_before_the_last_one_is_written() {
    let many: Vec<_> = (0..12).map(|i| json!({"do": "click", "target": format!("Button number {i}")})).collect();
    let call = json!({"steps": many, "finished": true}).to_string();
    let mut scene = Scene::new(&[]);
    let server = Arc::new(Server {
        says: Mutex::new([(200, claude(&[Text("Many"), Tool("t1", "act", &call)], "tool_use"))].into()),
        pause: Duration::from_millis(2),
        ..Default::default()
    });
    scene.mind = Claude::new(server, "claude-haiku-5-5", "quick", "Be good.", &json!([]));
    let news = Mutex::new(vec![]);
    let (hands, written) = (Notes::default(), Mutex::new(None));
    let mut mind = Watched(&mut scene.mind, &hands, &written);
    let mut errand = Errand {
        mind: &mut mind,
        memory: &mut scene.memory,
        has_better: false,
        hands: &hands,
        tell: &|what| news.lock().unwrap().push(what),
        stopped: &|| false,
        has_more: &|| false,
        more: &Vec::new,
        used: Used::default(),
    };
    assert_eq!(errand.run("many", vec![]), End::Done);
    let done_by_then = written.lock().unwrap().unwrap();
    assert!(done_by_then >= 3, "only {done_by_then} steps were done when the model was through");
    assert_eq!(hands.did.lock().unwrap().len(), 12);
}

/// Notes how much was done when the model was through with its answer.
struct Watched<'a>(&'a mut Claude, &'a Notes, &'a Mutex<Option<usize>>);

impl Mind for Watched<'_> {
    fn hear(&mut self, parts: Vec<Part>) {
        self.0.hear(parts);
    }
    fn learn(&mut self, outcomes: Vec<Outcome>, more: Vec<Part>) {
        self.0.learn(outcomes, more);
    }
    fn think(&mut self, tell: &mut dyn FnMut(Said) -> bool) -> Result<Thought, Trouble> {
        let thought = self.0.think(tell);
        *self.2.lock().unwrap() = Some(self.1.did.lock().unwrap().len());
        thought
    }
    fn begins(&mut self) {}
    fn undo(&mut self) {}
    fn cut_short(&mut self) -> Option<Thought> {
        self.0.cut_short()
    }
    fn tidy(&mut self) {}
    fn forget(&mut self) {}
    fn remembers(&self) -> bool {
        false
    }
    fn name(&self) -> &str {
        "watched"
    }
}
