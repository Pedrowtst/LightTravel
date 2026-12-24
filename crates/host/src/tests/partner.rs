// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The person works with an AI app through the bar: it waits for them, does what they say, and never loses a word.

use std::sync::atomic::Ordering::SeqCst;
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::{Duration, Instant};

use lighttravel_bar::talk::{Answer, Command, Event, State};
use serde_json::{Value, json};

use super::fake::{Did, Stage};
use crate::Halt;
use crate::desk::Limits;

type Said = Result<Vec<Value>, Halt>;

fn stage(change: impl FnOnce(&mut Limits)) -> Stage {
    let stage = Stage::with(false, change);
    stage.fake.hurry.store(1, SeqCst);
    stage
}

fn soon(what: &str, is: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !is() {
        assert!(Instant::now() < end, "that never happened: {what}");
        thread::sleep(Duration::from_millis(1));
    }
}

/// A call as from the app, on a thread of its own.
fn begin(stage: &Stage, tool: &'static str, args: Value) -> Receiver<Said> {
    let (desk, session, (tell, told)) = (stage.desk.clone(), stage.session.clone(), channel());
    thread::spawn(move || tell.send(desk.call(&session, tool, &args)));
    told
}

/// The app listens, and the bar shows that.
fn listens(stage: &Stage, say: &str) -> Receiver<Said> {
    let before = names(stage).len();
    let call = begin(stage, "listen", json!({"say": say}));
    soon("it listens", || names(stage)[before..].contains(&"Claude".to_owned()));
    call
}

/// Whose name the bar has shown as the one that waits for them.
fn names(stage: &Stage) -> Vec<String> {
    let name = |command: &Command| if let Command::Listens { who } = command { Some(who.clone()) } else { None };
    stage.fake.said().commands.iter().filter_map(name).collect()
}

fn wrote(stage: &Stage) -> Vec<String> {
    let words =
        |command: &Command| if let Command::AssistantChunk { text } = command { Some(text.clone()) } else { None };
    stage.fake.said().commands.iter().filter_map(words).collect()
}

fn types(stage: &Stage, text: &str) {
    stage.desk.on_event(&Event::UserText { text: text.into() });
}

/// All the texts of an answer.
fn texts(call: &Receiver<Said>) -> Vec<String> {
    match call.recv_timeout(Duration::from_secs(10)).expect("it did not end") {
        Ok(content) => content.iter().filter_map(|part| Some(part["text"].as_str()?.to_owned())).collect(),
        Err(Halt(text)) => vec![text],
    }
}

#[test]
fn it_waits_for_them_and_does_what_they_say() {
    let stage = stage(|_| ());
    let call = listens(&stage, "Hello. What shall we do?");
    soon("it is written", || wrote(&stage) == ["Hello. What shall we do?"]);
    let told = stage.fake.said().commands.clone();
    let at = |is: fn(&Command) -> bool| told.iter().position(is).unwrap();
    let knows_the_room = at(|command| matches!(command, Command::Density { .. }));
    assert!(knows_the_room < at(|command| matches!(command, Command::AssistantChunk { .. })), "so it covers nothing");
    assert!(call.recv_timeout(Duration::from_millis(50)).is_err(), "it waits");
    types(&stage, "send it to Andrew");
    let said = texts(&call);
    assert_eq!(said[0], "The person says: send it to Andrew");
    assert!(said[1].starts_with("Screenshot"), "with how it looks now: {said:?}");
    assert_eq!(stage.fake.drives().last().unwrap().state, State::Working, "they see that it has begun");
    assert_eq!(names(&stage), ["Claude", ""]);

    // What they have said is their yes, until it listens again.
    let send = json!([{"do": "focus", "target": "Form"}, {"do": "click", "target": "Send"}]);
    stage.act(send.clone());
    assert!(stage.fake.did().iter().any(|did| matches!(did, Did::Click(1, ..))), "{:?}", stage.fake.did());
    assert!(stage.fake.said().asked.is_empty());
    let call = listens(&stage, "It is sent.");
    types(&stage, "thanks");
    texts(&call);
    stage.answer(&[Answer::Deny]);
    assert!(stage.act(send).contains("The person said no. Call listen to hear what they want instead."));
    assert_eq!(stage.fake.said().asked.len(), 1);
}

#[test]
fn it_asks_once_whether_it_may_use_the_computer() {
    let stage = stage(|_| ());
    let new = crate::Session::new("Claude", Default::default());
    let stage = Stage { session: new, ..stage };
    stage.answer(&[Answer::Allow]);
    let call = listens(&stage, "");
    soon("the keyboard is in the field", || stage.fake.said().commands.contains(&Command::Focus));
    types(&stage, "look around");
    assert_eq!(texts(&call)[0], "The person says: look around");
    let call = listens(&stage, "I have looked.");
    types(&stage, "and now?");
    texts(&call);
    assert_eq!(stage.fake.said().asked.len(), 1);
    let taken = stage.fake.said().commands.iter().filter(|command| **command == Command::Focus).count();
    assert_eq!(taken, 1, "they may write somewhere else by now");
}

const LONG: &str = r#"{"steps": [{"do": "wait", "seconds": 5}, {"do": "click", "target": "Save"}]}"#;

#[test]
fn no_word_gets_lost_while_it_works() {
    let stage = stage(|_| ());
    let call = listens(&stage, "");
    types(&stage, "find the invoice");
    texts(&call);
    let call = begin(&stage, "act", json!({"steps": [{"do": "wait", "seconds": 0.4}]}));
    soon("it works", || stage.desk.is_at_work());
    types(&stage, "the one from May");
    types(&stage, "please");
    let said = texts(&call);
    assert_eq!(said.last().unwrap(), "Meanwhile the person says: the one from May\nplease");
    assert_eq!(stage.session.wish().unwrap(), "find the invoice\nthe one from May\nplease");
    // Also when it thinks just then, and when a call fails.
    types(&stage, "or June");
    assert!(stage.say("dance", json!({})).ends_with("dance.\nMeanwhile the person says: or June"));
    types(&stage, "hello?");
    assert_eq!(texts(&begin(&stage, "listen", json!({})))[0], "The person says: hello?");
    assert!(wrote(&stage).is_empty());
}

#[test]
fn stop_ends_what_it_does_and_it_listens_again() {
    let ends: [fn(&Stage); 3] =
        [|stage| stage.desk.on_event(&Event::DriveStop), |stage| stage.desk.escaped(), |stage| types(stage, "Stop!")];
    for end in ends {
        let stage = stage(|_| ());
        let call = listens(&stage, "");
        types(&stage, "write a book");
        texts(&call);
        let call = begin(&stage, "act", serde_json::from_str(LONG).unwrap());
        soon("it works", || stage.fake.drives().iter().filter(|drive| !drive.steps.is_empty()).count() > 0);
        end(&stage);
        assert!(texts(&call)[0].contains("The person stopped you. Call listen to hear what they want instead."));
        assert!(stage.act(json!([{"do": "wait"}])).starts_with("The person stopped you. Call listen"));
        let call = listens(&stage, "What shall I do instead?");
        types(&stage, "a short one");
        assert_eq!(texts(&call)[0], "The person says: a short one");
        assert!(stage.act(json!([{"do": "wait", "seconds": 0.01}])).contains("Done"));
        assert!(stage.fake.said().asked.is_empty(), "they need not allow it once more");
    }
}

#[test]
fn nobody_waits_for_ever() {
    let stage = stage(|limits| (limits.listens, limits.silence, limits.thinks) = (0.05, 0.15, 0.5));
    let ask = |say: &str| texts(&begin(&stage, "listen", json!({"say": say}))).remove(0);
    assert!(ask("Hello.").starts_with("The person has said nothing yet. Call listen again"));
    assert_eq!(names(&stage), ["Claude"], "the bar stays, because it is back in a moment");
    let mut last = String::new();
    soon("it is told to end", || ask("").starts_with("The person has said nothing for a while. End your turn"));
    assert_eq!(names(&stage).pop().unwrap(), "");
    types(&stage, "are you there?");
    last += &wrote(&stage).pop().unwrap();
    assert_eq!(last, "Nobody listens here any more. Write to your AI app in its own window.");

    // One that never comes back, although they have said something.
    assert!(ask("Hello.").starts_with("The person has said nothing yet."));
    types(&stage, "draw a house");
    let lost = "Claude has not come back for that. Write to it in its own window.";
    soon("they learn it", || wrote(&stage).last().is_some_and(|last| last == lost));
    assert!(!stage.desk.has_partner() && names(&stage).pop().unwrap().is_empty());
}

#[test]
fn it_ends_when_they_close_the_bar_or_the_app_or_take_another_one() {
    let stage = stage(|_| ());
    let call = listens(&stage, "");
    stage.desk.on_event(&Event::Away);
    assert!(texts(&call)[0].starts_with("The person has closed LightTravel's bar. End your turn now"));
    assert!(!stage.desk.has_partner());

    let call = listens(&stage, "");
    let other = crate::Session::new("ChatGPT", Default::default());
    other.allow();
    let (desk, session) = (stage.desk.clone(), other.clone());
    let theirs = thread::spawn(move || desk.call(&session, "listen", &json!({})));
    assert!(texts(&call)[0].starts_with("The person works with another AI app now."));
    soon("the other name", || names(&stage).last().is_some_and(|name| name == "ChatGPT"));
    stage.desk.leave(&other);
    let _ = theirs.join().unwrap();
    assert!(!stage.desk.has_partner() && names(&stage).pop().unwrap().is_empty());

    // An app that is closed while it works on something, and they have said more.
    let call = listens(&stage, "");
    types(&stage, "find it");
    texts(&call);
    types(&stage, "in the mails");
    let session = crate::Session::new("Claude", Default::default());
    session.allow();
    stage.desk.leave(&stage.session);
    assert_eq!(wrote(&stage).pop().unwrap(), "Claude has not come back for that. Write to it in its own window.");

    let stage = Stage { session, ..stage };
    let call = listens(&stage, "");
    stage.fake.lose_the_bar();
    assert!(texts(&call)[0].contains("The person closed LightTravel."));
}

#[test]
fn their_own_assistant_hears_for_it_when_it_is_there() {
    let stage = stage(|_| ());
    stage.fake.assistant.store(true, SeqCst);
    let heard = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
    let its = heard.clone();
    stage.desk.on_say(Box::new(move |words| {
        its.lock().unwrap().push(words.to_owned());
        words != "Look."
    }));
    assert!(!stage.desk.pass_on("draw", "draw"), "nobody works with them yet");
    let call = listens(&stage, "Look.");
    types(&stage, "this comes to the assistant, and it passes that on");
    assert!(call.recv_timeout(Duration::from_millis(50)).is_err());
    assert!(stage.desk.pass_on("Draw a house", "uh, a house"));
    assert_eq!(texts(&call)[0], "The person says: Draw a house");
    assert_eq!(stage.session.wish().unwrap(), "uh, a house", "only their own words are their yes");
    drop(listens(&stage, ""));
    assert_eq!(*heard.lock().unwrap(), ["Look.", ""]);
    assert_eq!(wrote(&stage), ["Look."], "what it does not say aloud is written");
    stage.desk.on_event(&Event::Away);
}
