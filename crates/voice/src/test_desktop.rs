// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The tests of tests/test_desktop.py that belong to the voice assistant, and those for what is new here. No real desktop,
//! no microphone and nobody on the internet.

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use lightsuit_bar::talk::{Command, Event};
use lightsuit_eyes::Control;
use lightsuit_hands::No;
use lightsuit_windows::{Area, Listed, Window};
use serde_json::{Value, json};

use crate::agent::{Agent, News};
use crate::asked::{local_request, named_marks, object_request};
use crate::dialogue::Turn;
use crate::grounder::Grounder;
use crate::leash::{Leash, Stop, lock};
use crate::marks::{Frame, Labels, find};
use crate::offers::offers;
use crate::server::{Server, say};
use crate::stand_ins::{Desk, label, shot, window};
use crate::stories::settings;
use crate::tools::Tools;

// --- what a sentence asks for, and when to speak -------------------------------------------------

#[test]
fn local_en_pt() {
    assert_eq!(local_request("Open CS2."), Some(("open_app", json!({"target": "cs2"}))));
    assert_eq!(local_request("Abra a calculadora por favor"), Some(("open_app", json!({"target": "calculadora"}))));
    assert_eq!(local_request("Minimize todas as janelas").unwrap().1["action"], "minimize_all");
    for request in
        ["Open what?", "abre a calculadora e envie o resultado", "I opened CS2", "launch a", "open powershell"]
    {
        assert_eq!(local_request(request), None, "{request}");
    }
}

fn turn(request: &str, text: &str) -> Turn {
    Turn { text: text.to_owned(), ..Turn::new(request) }
}

#[test]
fn silent_actions() {
    for request in ["Open CS2", "Minimize minhas janelas", "Mute this tab"] {
        let mut turn = turn(request, "Done!");
        turn.result("open_app", &json!({"ok": true}));
        assert!(!turn.should_publish());
    }
    let mut show = turn("Show Export", "Here's where it is.");
    show.result("draw_on_screen", &json!({"ok": true}));
    assert!(!show.should_publish());
    assert!(!turn("", "Hi!").should_publish());
    assert!(!turn("Open the game", "I'll open it now").should_publish());
}

#[test]
fn needed_answer() {
    assert!(turn("Quanto é oito vezes sete?", "Cinquenta e seis.").should_publish());
    assert!(turn("Open the game", "Which game?").should_publish());
    assert!(turn("Abra o jogo", "Qual jogo?").should_publish());
    assert!(!turn("Open it", "Run powershell.exe?").should_publish());
    assert!(!Turn { denied: true, ..turn("Send it", "Why not?") }.should_publish());
}

#[test]
fn no_shell_routes() {
    let offered = offers("minimal");
    let names: Vec<&str> = offered.iter().map(|tool| tool["name"].as_str().unwrap()).collect();
    assert!(!names.iter().any(|name| *name == "run_powershell" || name.starts_with("browser_")), "{names:?}");
    assert!(["list_open_windows", "inspect_ui_elements", "ui_action"].iter().all(|name| names.contains(name)));
    assert!(offered.iter().all(|tool| tool["behavior"] == "BLOCKING"));
    assert!(offers("low").iter().all(|tool| tool["behavior"] == "NON_BLOCKING"));
    let has_review = |tool: &Value| tool["parameters"]["properties"].get("review").is_some();
    assert!(offered.iter().filter(|tool| tool["name"] == "ui_action").all(has_review));
}

// --- marks ---------------------------------------------------------------------------------------

#[test]
fn explicit_labels() {
    for text in [
        "Circle both Save and Export in red.",
        "Circule Save e Export em vermelho.",
        "Where are Save and Export?",
        "Onde estão Save e Export?",
    ] {
        let targets: Vec<Value> = named_marks(text).iter().map(|mark| mark["target"].clone()).collect();
        assert_eq!(targets, ["Save", "Export"], "{text}");
    }
    assert_eq!(named_marks("Sublinhe Salvar")[0]["shape"], "underline");
    assert!(named_marks("do not click anything").is_empty());
    let rows = vec![vec![label("Opções", 80.0, 32.0, 40.0, 10.0), label("avançadas", 140.0, 32.0, 50.0, 10.0)]];
    assert_eq!(find(&rows, "opcoes avancadas").len(), 1);
}

fn frame(at: f64) -> Arc<Frame> {
    Arc::new(Frame { jpeg: vec![], width: 1280, height: 720, at, density: vec![], shot: shot(1, 1, 0, 0) })
}

#[test]
fn duplicates_and_staleness() {
    let desk = Arc::new(Desk::default());
    let labels = Labels::new(desk.clone());
    *lock(&desk.rows) = vec![vec![label("Save", 80.0, 50.0, 40.0, 20.0); 2]];
    labels.update(Some(frame(0.0)));
    let save = json!([{"shape": "circle", "target": "Save", "x": 250, "y": 500}]);
    assert_eq!(labels.snap(&save, false), Ok(vec![]), "there are two of them");
    assert_eq!(labels.snap(&json!(named_marks("circle missing")), true), Ok(vec![]));
    lock(&desk.rows).clear();
    assert_eq!(labels.rows().len(), 1, "the words of a picture are read once");
    labels.update(Some(frame(-6.0)));
    assert!(labels.rows().is_empty(), "an old picture says nothing about the screen of now");
}

#[test]
fn color_and_explicit_text() {
    for text in ["circle all the blue buttons", "circule todos os botões azuis"] {
        assert_eq!(object_request(text), Some(("blue", "button")));
    }
    assert_eq!(object_request("click a blue button"), None);
    let marks = json!(named_marks("Write \"Try this\" on screen"));
    let drawn = Labels::new(Arc::new(Desk::default())).snap(&marks, true).unwrap();
    assert_eq!(drawn[0]["text"], "Try this");
}

// --- the tools -----------------------------------------------------------------------------------

struct Try {
    desk: Arc<Desk>,
    tools: Arc<Tools>,
    leash: Arc<Leash>,
}

impl Try {
    fn new(desk: Desk) -> Try {
        let desk = Arc::new(desk);
        let tools = Tools::new(desk.around(), Grounder::new("http://127.0.0.1:9", "", ""), "test", "smart", || {});
        Try { desk, tools: Arc::new(tools), leash: Arc::default() }
    }

    fn ask(&self, tool: &str, args: Value) -> Value {
        self.tools.execute(tool, &args, &self.leash).unwrap()
    }

    /// The person has said yes or no to whatever is asked.
    fn answers(self, yes: bool) -> Try {
        self.leash.answer(yes);
        self
    }
}

fn error(result: &Value) -> &str {
    result["error"].as_str().unwrap_or_default()
}

#[test]
fn cancel_during_review() {
    let it = Try::new(Desk::default());
    let (tools, leash, desk) = (it.tools.clone(), it.leash.clone(), it.desk.clone());
    let works = thread::spawn(move || tools.execute("click_coordinates", &json!({"label": "Send"}), &leash));
    let asked = |seen: &[Command]| seen.iter().any(|one| matches!(one, Command::ApprovalRequest { .. }));
    while !asked(&lock(&desk.seen)) {
        thread::sleep(Duration::from_millis(5));
    }
    assert!(it.tools.is_active());
    it.leash.cut();
    assert_eq!(works.join().unwrap(), Err(Stop::Cut));
    assert!(it.desk.done().is_empty());
    assert_eq!(lock(&it.desk.noted)[0][3], "cancelled");
    assert!(matches!(it.desk.seen()[..], [.., Command::ApprovalClear { .. }]), "the question goes away");
    assert!(!it.tools.is_active());
}

#[test]
fn review_and_privacy() {
    let send = json!({"label": "Send", "x_norm": 500, "y_norm": 500, "review": "Send confidential draft?"});
    for yes in [false, true] {
        let it = Try::new(Desk::default()).answers(yes);
        assert_eq!(it.ask("click_coordinates", send.clone())["ok"], yes);
        assert_eq!(it.desk.done().len(), usize::from(yes));
        let noted = json!(*lock(&it.desk.noted)).to_string();
        assert!(!noted.contains("confidential") && !noted.contains("Send"), "{noted}");
        let question = it.desk.seen().into_iter().find_map(|one| match one {
            Command::ApprovalRequest { summary, .. } => Some(summary),
            _ => None,
        });
        assert_eq!(question.as_deref(), Some("Send confidential draft?"));
    }
}

#[test]
fn only_the_answer_to_this_question_counts() {
    let it = Try::new(Desk::default());
    let (tools, leash) = (it.tools.clone(), it.leash.clone());
    let close = json!({"action": "close"});
    let works = thread::spawn(move || tools.execute("window_control", &close, &leash));
    let id = loop {
        let seen = lock(&it.desk.seen);
        if let Some(Command::ApprovalRequest { id, .. }) = seen.last() {
            break id.clone();
        }
        drop(seen);
        thread::sleep(Duration::from_millis(5));
    };
    it.tools.answer("another", true);
    thread::sleep(Duration::from_millis(50));
    assert!(!works.is_finished());
    it.tools.answer(&id, false);
    assert_eq!(works.join().unwrap().unwrap()["denied"], true);
}

#[test]
fn it_waits_for_the_person_and_then_looks_again() {
    // They were busy in that window, and when they are done it looks different.
    let shots = Mutex::new(vec![window(100, 1), window(160, 3)]);
    let it = Try::new(Desk { shots, ..Default::default() });
    let result = it.ask("click_coordinates", json!({"label": "Next", "x_norm": 720, "y_norm": 500}));
    assert!(error(&result).contains("moved"), "{result}");
    assert!(it.desk.done().is_empty());
    assert_eq!(it.desk.seen().last(), Some(&Command::Rest));
}

#[test]
fn everything_goes_through_the_hands() {
    let it = Try::new(Desk { shots: Mutex::new(vec![window(100, 1)]), ..Default::default() }).answers(true);
    let place = json!({"label": "Next", "x_norm": 500, "y_norm": 500});
    for (tool, args) in [
        ("click_coordinates", place.clone()),
        ("type_text", json!({"text": "hi", "press_enter": true})),
        ("press_hotkey", json!({"keys": ["ctrl", "s"]})),
        ("scroll_screen", json!({"direction": "down", "amount": 3})),
    ] {
        assert_eq!(it.ask(tool, args)["ok"], true, "{tool}");
    }
    assert_eq!(
        it.desk.done(),
        ["click 1 96 54 left 1", "write 1 \"hi\\n\"", "press 1 ctrl+s", "scroll 1 96 54 down 3"]
    );
    *lock(&it.desk.refuses) = Some(No::Late("It is behind another window.".into()));
    assert_eq!(it.ask("click_coordinates", place), json!({"ok": false, "error": "It is behind another window."}));
}

#[test]
fn visual_target_uses_local_match() {
    let rows = Mutex::new(vec![vec![label("Export", 844.0, 472.0, 60.0, 30.0)]]);
    let it = Try::new(Desk { rows, shots: Mutex::new(vec![window(100, 1)]), ..Default::default() });
    let result = it.ask("click_visual_target", json!({"target_description": "Export"}));
    assert_eq!((&result["ok"], &result["label"]), (&json!(true), &json!("Export")));
    assert_eq!(it.desk.done(), ["click 1 161 51 left 1"]);
}

/// It was asked for as something harmless, but the model that looks for it reads what it really is.
#[test]
fn a_thing_with_a_dangerous_name_needs_a_review() {
    let google = Server::new(|_, to| {
        let found = r#"{"found": true, "x_norm": 500, "y_norm": 500, "confidence": 0.9, "label": "Send"}"#;
        let content = json!([{"type": "text", "text": found}]);
        say(to, 200, "", json!({"steps": [{"type": "model_output", "content": content}]}).to_string().as_bytes())
    });
    let (desk, plane) = (Arc::new(Desk::default()), json!({"target_description": "the paper plane"}));
    let grounder = Grounder::new(&google.at("http"), "", "");
    let tools = Tools::new(desk.around(), grounder, "test", "smart", || {});
    let result = tools.execute("click_visual_target", &plane, &Arc::default()).unwrap();
    assert_eq!(error(&result), "Use the exact visible label with a review before continuing.");
    assert!(desk.done().is_empty());
    let (leash, mut plane) = (Arc::<Leash>::default(), plane);
    leash.answer(true);
    plane["review"] = json!("Send the mail to Marina?");
    let result = tools.execute("click_visual_target", &plane, &leash).unwrap();
    assert_eq!((&result["ok"], &result["confidence"]), (&json!(true), &json!(0.9)), "{result}");
    assert_eq!(desk.done().len(), 1);
}

// --- windows and controls, with our own eyes and hands -------------------------------------------

fn control(kind: &'static str, name: &str, left: i32) -> Control {
    Control { kind, name: name.to_owned(), area: Area { left, top: 10, right: left + 40, bottom: 30 } }
}

fn listed(window: isize, title: &str, app: &str) -> Listed {
    let area = Area::default();
    let (title, app) = (title.to_owned(), app.to_owned());
    Listed { window: Window(window), title, app, focused: window == 1, minimized: false, maximized: false, area }
}

fn with_controls(controls: Vec<Control>) -> Try {
    let windows = vec![listed(1, "Draft - Mail", "mail"), listed(2, "Notes", "notepad")];
    Try::new(Desk { controls: Mutex::new(controls), windows: Mutex::new(windows), ..Default::default() })
}

#[test]
fn the_open_windows() {
    let it = with_controls(vec![]);
    let all = it.ask("list_open_windows", json!({}));
    assert_eq!((&all["ok"], &all["count"]), (&json!(true), &json!(2)));
    assert_eq!(all["windows"][0], json!({"title": "Draft - Mail", "app": "mail", "focused": true}));
    let titles = |args: Value| it.ask("list_open_windows", args)["windows"].clone();
    assert_eq!(titles(json!({"query": "NOTES"}))[0]["app"], "notepad");
    assert_eq!(titles(json!({"app": "Mail", "query": ""}))[0]["title"], "Draft - Mail");
    assert_eq!(titles(json!({"query": "nothing"})), json!([]));
}

#[test]
fn what_is_in_a_window() {
    let controls = vec![
        control("button", "Save as copy", 0),
        control("button", "Save", 100),
        control("field", "Password", 200),
        control("link", "Help", 300),
    ];
    let it = with_controls(controls);
    let found = |query: &str| it.ask("inspect_ui_elements", json!({"query": query}))["matches"].clone();
    let save = json!({"name": "Save", "role": "button", "actions": ["press", "invoke", "click"]});
    assert_eq!((&found("save")[0], found("save").as_array().unwrap().len()), (&save, 2), "the whole name comes first");
    assert_eq!(found("the save button"), json!([]), "words that are not there");
    assert_eq!(found("button save")[1]["name"], "Save");
    assert_eq!(found("password")[0]["actions"], json!([]), "nobody but the person types there");
    assert_eq!(it.ask("inspect_ui_elements", json!({"query": "Help"}))["match_count"], 1);
}

#[test]
fn a_control_by_its_name() {
    let it = with_controls(vec![control("button", "Save", 100), control("field", "Subject", 200)]);
    let press = it.ask("ui_action", json!({"element_query": "save", "action": "Press"}));
    assert_eq!((&press["ok"], &press["action"]), (&json!(true), &json!("press")));
    assert_eq!(it.desk.done(), ["click 1 120 20 left 1"]);
    let args = json!({"element_query": "Subject", "action": "set_text", "text": "Olá", "window_title": "notes"});
    assert_eq!(it.ask("ui_action", args)["ok"], true);
    assert_eq!(it.desk.done(), ["click 2 220 20 left 1", "write 2 \"Olá\""]);
    let lights = it.desk.seen().iter().filter(|one| matches!(one, Command::Act { press: true, .. })).count();
    assert_eq!(lights, 1, "typing does not press anything");
    for (args, says) in [
        (json!({"element_query": "Open", "action": "press"}), "No UI Automation element matched 'Open'."),
        (json!({"element_query": "Save", "action": "set_text"}), "No unprotected control supports that action."),
        (json!({"element_query": "Save", "action": "press", "window_title": "Paint"}), "Window not found."),
        (json!({"element_query": "Save"}), "KeyError."),
    ] {
        let result = it.ask("ui_action", args);
        assert!(result["ok"] == false && error(&result).starts_with(says), "{result}");
    }
    assert!(it.desk.done().is_empty());
}

/// In many apps that sends what was written.
#[test]
fn a_line_break_needs_an_ok_from_every_tool() {
    let write = |text: &str| json!({"element_query": "Message", "action": "set_text", "text": text});
    let message = || with_controls(vec![control("field", "Message", 100)]);
    let it = message();
    let result = it.ask("ui_action", write("Hi"));
    assert_eq!(result["note"].as_str().map(|note| note.starts_with("Added to")), Some(true), "{result}");
    assert_eq!(it.desk.done().len(), 2, "without one nobody is asked");
    let it = it.answers(false);
    assert_eq!(it.ask("ui_action", write("Hi\n"))["denied"], true);
    assert_eq!(it.ask("type_text", json!({"text": "Hi\nthere"}))["denied"], true);
    assert!(it.desk.done().is_empty());
    let it = message().answers(true);
    assert_eq!(it.ask("ui_action", write("Hi\n"))["ok"], true);
    assert_eq!(it.desk.done(), ["click 1 120 20 left 1", "write 1 \"Hi\\n\""]);
}

#[test]
fn a_control_with_a_dangerous_name() {
    let press = |query: &str| json!({"element_query": query, "action": "press"});
    let it = with_controls(vec![control("button", "Send", 100), control("tab", "PowerShell", 200)]);
    // The model names something harmless, but the control that is found is not.
    let result = it.ask("ui_action", press("sen"));
    assert_eq!(error(&result), "Use the exact visible label with a review before continuing.");
    assert_eq!(it.ask("ui_action", press("powershel")), json!({"ok": false, "denied": true}));
    assert!(it.desk.done().is_empty());
    let it = it.answers(true);
    assert_eq!(it.ask("ui_action", press("Send"))["ok"], true, "with its name, the person was asked");
    assert_eq!(it.desk.done().len(), 1);
}

#[test]
fn fields_for_secrets_and_terminals_are_left_alone() {
    let write = json!({"element_query": "senha", "action": "set_text", "text": "1234"});
    let it = with_controls(vec![control("field", "Digite sua senha", 100)]);
    assert_eq!(error(&it.ask("ui_action", write)), "No unprotected control supports that action.");
    let it = with_controls(vec![control("field", "Input", 100)]);
    lock(&it.desk.terminals).push(Window(1));
    let result = it.ask("ui_action", json!({"element_query": "Input", "action": "set_text", "text": "dir"}));
    assert_eq!(result, json!({"ok": false, "denied": true, "error": "Switch to a regular app first."}));
    assert!(it.desk.done().is_empty());
}

#[test]
fn a_control_that_moves_is_not_pressed() {
    let it = with_controls(vec![control("button", "Save", 100)]);
    *lock(&it.desk.meanwhile) = Some(|desk| lock(&desk.controls)[0].area.left += 1);
    let press = json!({"element_query": "Save", "action": "press"});
    assert_eq!(error(&it.ask("ui_action", press.clone())), "That control moved. Check the current screen.");
    assert!(it.desk.done().is_empty());
    assert_eq!(it.ask("ui_action", press)["ok"], true);
}

/// NVIDIA's controllers could press any control by its name, and ours can as well. Allow must never be one of them.
#[test]
fn lightsuits_own_buttons_are_out_of_reach() {
    let press = json!({"element_query": "Allow", "action": "invoke"});
    let named = json!({"element_query": "Allow", "action": "invoke", "window_title": "Lightsuit"});
    let allow = || {
        let it = with_controls(vec![control("button", "Allow", 100)]);
        lock(&it.desk.windows).insert(0, listed(9, "Lightsuit", "lightsuit"));
        lock(&it.desk.ours).push(Window(9));
        it
    };
    let it = allow();
    *lock(&it.desk.front) = vec![Window(9)]; // the person is using the bar
    for (tool, args) in [("ui_action", press.clone()), ("inspect_ui_elements", json!({"query": "Allow"}))] {
        let result = it.ask(tool, args);
        assert_eq!(error(&result), "The person is using Lightsuit itself. Name the window you mean.");
    }
    assert_eq!(error(&it.ask("ui_action", named.clone())), "Window not found.");
    let look = json!({"query": "Allow", "window_title": "lightsuit"});
    assert_eq!(it.ask("inspect_ui_elements", look)["ok"], false);
    assert!(it.desk.done().is_empty());
    // A page about Lightsuit is a page like any other.
    let it = allow();
    lock(&it.desk.windows).push(listed(3, "Lightsuit - GitHub", "chrome"));
    assert_eq!(it.ask("ui_action", named)["ok"], true);
    assert_eq!(it.desk.done(), ["click 3 120 20 left 1"]);
}

// --- a drawing without the model -----------------------------------------------------------------

#[test]
fn local_ink_end_to_end() {
    let words = vec![label("Save", 156.0, 472.0, 60.0, 30.0), label("Export", 844.0, 472.0, 80.0, 30.0)];
    let desk = Arc::new(Desk { rows: Mutex::new(vec![words]), ..Default::default() });
    let nobody = Box::new(|_, _| Err("no sound here".to_owned()));
    let agent = Agent::new(desk.around(), &settings(), "ws://127.0.0.1:9", "http://127.0.0.1:9", nobody);
    let door = agent.door();
    let runs = thread::spawn(move || agent.run(vec![]));
    door.send(News::Bar(Event::UserText { text: "Circle Save and Export".into() })).unwrap();
    let drawn = loop {
        let drawn = lock(&desk.seen).iter().find_map(|one| match one {
            Command::Draw { items, .. } => Some(items.clone()),
            _ => None,
        });
        match drawn {
            Some(items) => break items,
            None => thread::sleep(Duration::from_millis(5)),
        }
    };
    door.send(News::Bar(Event::Close)).unwrap();
    runs.join().unwrap();
    assert_eq!(drawn.iter().map(|item| item.x).collect::<Vec<_>>(), [156.0, 844.0]);
    let seen = desk.seen();
    assert!(!seen.iter().any(|one| matches!(one, Command::AssistantChunk { .. })), "{seen:?}");
    assert!(!seen.contains(&Command::Sharing { active: true }), "nothing of it goes to anybody");
}
