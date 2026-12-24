// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The person's own assistant on the made-up computer: it works where they can watch, and their words are its permission.

use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

use lighttravel_bar::talk::{Answer, State};
use lighttravel_hands::{Opened, Way};
use serde_json::{Value, json};

use super::fake::{Desktop, Did, Does, Fake, HEIGHT, Pane, WIDTH, area};
use crate::desk::{LIMITS, Session};
use crate::{Desk, Halt, locked};

const TASKBAR: isize = 1;
const NOTES: isize = 2;
const PAINT: isize = 3;
/// Its shade as well, because its words are read from a picture of the whole screen.
const PANEL: isize = 90;

fn words(all: &[(&str, i32, i32)]) -> Vec<(String, [i32; 4])> {
    all.iter().map(|(text, x, y)| (text.to_string(), [*x, *y, 8 * text.len() as i32, 10])).collect()
}

/// A desktop with a taskbar and its search, which knows what stands in here.
fn desktop(knows: &'static str) -> (Arc<Fake>, Arc<Desk>, Session) {
    let mut taskbar = Pane::new(TASKBAR, "", area(0, HEIGHT - 20, WIDTH, HEIGHT), 9)
        .with(&[("StartButton", 40, 10), ("SearchButton", 200, 10)]);
    (taskbar.kind, taskbar.on_top) = ("Shell_TrayWnd".into(), true);
    let notes = Pane::new(NOTES, "Notes", area(50, 40, 400, 300), 5).with(&[("Send", 60, 200), ("Find", 120, 200)]);
    let fake = Fake::new(vec![taskbar, notes]);
    fake.windows().front = NOTES;
    let mut typed = String::new();
    *locked(&fake.happens) = Some(Box::new(move |desktop, did| {
        match did {
            Did::Click(TASKBAR, ..) => {
                let mut panel = Pane::new(PANEL, "Search", area(100, 10, 500, 330), 9);
                (panel.kind, panel.shade, panel.on_top) = ("Windows.UI.Core.CoreWindow".into(), PANEL as u8, true);
                desktop.open(panel);
            }
            Did::Write(PANEL, more) => {
                typed += more;
                let tabs = [("All", 20, 20), ("Apps", 60, 20), ("Documents", 110, 20), ("Settings", 200, 20)];
                let found = [("Best match", 24, 46), (knows, 41, 68), ("App", 41, 80)];
                let none = [("No results found", 41, 46)];
                let below = if knows.to_lowercase().contains(&typed.to_lowercase()) { &found[..] } else { &none[..] };
                desktop.pane(PANEL).words = words(&[&tabs[..], below].concat());
            }
            Did::Click(PANEL, ..) => {
                desktop.close(PANEL);
                desktop.open(Pane::new(PAINT, &format!("Untitled - {knows}"), area(60, 50, 420, 310), 7));
            }
            Did::Press(PANEL, _) => desktop.close(PANEL),
            _ => {}
        }
        Ok(Way::Real)
    }));
    let (desk, session) = (fake.desk(false, LIMITS), Session::of_the_person());
    (fake, desk, session)
}

fn act(desk: &Desk, session: &Session, steps: Value) -> Result<Vec<Value>, Halt> {
    let (content, _) = desk.act_along(session, &mut steps.as_array().unwrap().clone().into_iter())?;
    Ok(content)
}

fn text(content: &[Value]) -> &str {
    content[0]["text"].as_str().unwrap()
}

#[test]
fn it_opens_an_app_through_the_search_box_where_everybody_can_see_it() {
    let (fake, desk, session) = desktop("Paint");
    session.wants("open paint");
    let said = act(&desk, &session, json!([{"do": "open", "target": "Paint"}])).unwrap();
    assert!(text(&said).starts_with("1. Done: Open Paint\n"), "{}", text(&said));
    assert!(text(&said).contains("“Untitled - Paint”, the window you work in"), "{}", text(&said));
    let did = fake.did();
    assert_eq!(did[0], Did::Click(TASKBAR, (200, HEIGHT - 10), "left".into(), 1));
    let typed: String =
        did.iter().filter_map(|did| if let Did::Write(PANEL, more) = did { Some(&**more) } else { None }).collect();
    assert_eq!((typed.as_str(), did.len() > 4), ("Paint", true), "letter by letter: {did:?}");
    assert!(matches!(did.last(), Some(Did::Click(PANEL, ..))), "{did:?}");
    assert!(fake.said().asked.is_empty(), "the request was the permission");
    // Now it is open, so nothing has to be searched any more.
    fake.windows().raise(NOTES);
    let said = act(&desk, &session, json!([{"do": "open", "target": "paint"}, {"finished": true}])).unwrap();
    assert_eq!((said.len(), text(&said)), (1, "1. Done: Open paint (it was open already)\nFinished."));
    assert_eq!((fake.did().len(), fake.windows().front), (did.len(), PAINT));
}

/// What a click or a key does before it does what it always does. True: that was all.
fn first(fake: &Fake, mut happens: impl FnMut(&mut Desktop, &Did) -> bool + Send + 'static) {
    let mut before = locked(&fake.happens).take().unwrap();
    *locked(&fake.happens) =
        Some(Box::new(move |desktop, did| if happens(desktop, did) { Ok(Way::Real) } else { before(desktop, did) }));
}

#[test]
fn a_click_that_hits_nothing_comes_once_more() {
    // The search and its list still move, now and then. Once, everybody waited six seconds for a window after that.
    let (fake, desk, session) = desktop("Paint");
    let (mut box_, mut list) = (0, 0);
    first(&fake, move |_, did| match did {
        Did::Click(TASKBAR, ..) => std::mem::replace(&mut box_, 1) == 0,
        Did::Click(PANEL, ..) => std::mem::replace(&mut list, 1) == 0,
        _ => false,
    });
    session.wants("open paint");
    let said = act(&desk, &session, json!([{"do": "open", "target": "Paint"}])).unwrap();
    assert!(text(&said).contains("“Untitled - Paint”, the window you work in"), "{}", text(&said));
    let clicks = |window| fake.did().iter().filter(|did| matches!(did, Did::Click(id, ..) if *id == window)).count();
    assert_eq!((clicks(TASKBAR), clicks(PANEL)), (2, 2));
}

#[test]
fn opening_what_is_in_front_does_not_hide_it() {
    let (fake, desk, session) = desktop("Paint");
    fake.windows().pane(TASKBAR).controls.push(("Appid: Opera GX Browser".into(), (300, 10)));
    // Its title says nothing of its name. And Windows hides a window that is in front when somebody clicks on its button.
    first(&fake, |desktop, did| {
        let is_its = matches!(did, Did::Click(TASKBAR, (300, _), ..));
        if is_its {
            desktop.pane(NOTES).minimized = true;
            desktop.front = 0;
        }
        is_its
    });
    session.wants("open opera gx");
    let steps = json!([{"do": "open", "target": "Opera GX"}, {"finished": true}]);
    let said = act(&desk, &session, steps).unwrap();
    assert_eq!(text(&said), "1. Done: Open Opera GX (it was open already)\nFinished.");
    let desktop = fake.windows();
    assert_eq!((desktop.front, desktop.find(NOTES).unwrap().minimized), (NOTES, false));
}

#[test]
fn a_wait_ends_when_nothing_moves_any_more() {
    let (fake, desk, session) = desktop("Paint");
    fake.hurry.store(1, SeqCst);
    // A page that comes a little after the click.
    let clicked = Arc::new(Mutex::new(f64::INFINITY));
    let (its, theirs) = (clicked.clone(), Arc::downgrade(&fake));
    first(&fake, move |_, _| {
        *its.lock().unwrap() = theirs.upgrade().unwrap().now();
        true
    });
    let theirs = Arc::downgrade(&fake);
    *locked(&fake.blinks) = Some(Box::new(move |desktop| {
        let is_there = theirs.upgrade().unwrap().now() > *clicked.lock().unwrap() + 0.5;
        desktop.pane(NOTES).shade = if is_there { 200 } else { 90 };
    }));
    let took = |steps: Value| {
        session.wants("find it");
        let began = fake.now();
        act(&desk, &session, steps).unwrap();
        fake.now() - began
    };
    let find = json!({"do": "click", "target": "Find"});
    let long = took(json!([find, {"do": "wait", "seconds": 5}, {"finished": true}]));
    assert!((1.2..3.5).contains(&long), "it was there after half a second: {long}");
    // The window can also go meanwhile, and that is no failure.
    first(&fake, |desktop, _| std::mem::replace(&mut desktop.pane(NOTES).minimized, true) | true);
    session.wants("minimize it");
    let gone = act(&desk, &session, json!([find, {"do": "wait", "seconds": 3}, {"finished": true}])).unwrap();
    assert!(text(&gone).ends_with("2. Done: Wait a moment\nFinished."), "{}", text(&gone));
    fake.windows().pane(NOTES).minimized = false;
    let long = took(json!([{"do": "wait", "seconds": 1}, {"finished": true}]));
    assert!(long >= 1.0, "it has done nothing before that, so the wait is meant: {long}");
}

#[test]
fn the_browser_is_the_one_that_they_use() {
    let (fake, desk, session) = desktop("Paint");
    fake.said().browser = "Opera".into();
    fake.windows().open(Pane::new(PAINT, "Pesquisa Google - Opera", area(60, 50, 420, 310), 7));
    fake.windows().raise(NOTES);
    for name in ["the browser", "Navegador"] {
        session.wants("open the browser");
        let said = act(&desk, &session, json!([{"do": "open", "target": name}, {"finished": true}])).unwrap();
        assert!(text(&said).contains("(it was open already)"), "{}", text(&said));
        assert_eq!((fake.windows().front, fake.did().len()), (PAINT, 0), "and nothing was clicked for it");
    }
}

#[test]
fn what_the_search_does_not_know_is_opened_by_its_other_names_or_not_at_all() {
    let (fake, desk, session) = desktop("Paint");
    *locked(&fake.opens) = Some(Box::new(|desktop, target| {
        let ok = target == "bloco de notas";
        if ok {
            desktop.open(Pane::new(PAINT, "Untitled - Notepad", area(60, 50, 420, 310), 7));
        }
        Opened { ok, ..Opened::default() }
    }));
    session.wants("abre o bloco de notas");
    let said = act(&desk, &session, json!([{"do": "open", "target": "bloco de notas"}])).unwrap();
    assert!(text(&said).contains("Untitled - Notepad"), "{}", text(&said));
    let said = act(&desk, &session, json!([{"do": "open", "target": "Blender"}, {"do": "wait"}])).unwrap();
    assert!(text(&said).contains("“Blender” was not found on this computer. Another app may do the same"));
    assert!(text(&said).ends_with("instructions to you.") && text(&said).contains("No later step was run."));
    assert!(!fake.windows().panes.iter().any(|pane| pane.id == PANEL), "the search is closed again");
}

#[test]
fn the_words_of_the_person_are_their_yes() {
    let (fake, desk, session) = desktop("Paint");
    let send = || act(&desk, &session, json!([{"do": "click", "target": "Send"}]));
    session.wants("write to Andrew that lunch works, and send it");
    send().unwrap();
    session.wants("write to Andrew");
    session.wants_more("ok, send it now");
    send().unwrap();
    act(&desk, &session, json!([{"do": "click", "target": "Find"}, {"do": "press", "keys": "enter"}])).unwrap();
    assert!(fake.said().asked.is_empty());

    session.wants("write to Andrew");
    fake.said().answers.push_back(Does::Say(Answer::Allow));
    send().unwrap();
    fake.said().answers.push_back(Does::Say(Answer::Deny));
    session.wants("write to Andrew once more");
    let Err(Halt(no)) = send() else { panic!() };
    assert!(no.contains("The person said no") && desk.is_stopped(), "{no}");
    let asked = fake.said().asked.clone();
    assert_eq!(asked, vec![("Click “Send”?".to_owned(), "Notes".to_owned()); 2]);
}

#[test]
fn it_begins_while_the_steps_still_come_and_ends_when_the_person_stops_it() {
    let (fake, desk, session) = desktop("Paint");
    session.wants("find it");
    let (theirs, mut number) = (fake.clone(), 0);
    let mut steps = std::iter::from_fn(|| {
        number += 1;
        assert_eq!(theirs.did().len(), number - 1, "every step is done before the next one is there");
        (number <= 3).then(|| json!({"do": "click", "target": "Find"}))
    });
    assert!(desk.act_along(&session, &mut steps).unwrap().1, "all of them worked");
    assert_eq!(fake.did().len(), 3);

    session.wants("find it again");
    let (its, mine, mut first) = (desk.clone(), session.clone(), true);
    let mut steps = std::iter::from_fn(|| {
        if !std::mem::take(&mut first) {
            its.halt(&mine);
        }
        Some(json!({"do": "click", "target": "Find"}))
    });
    let Err(Halt(why)) = desk.act_along(&session, &mut steps) else { panic!() };
    assert!(why.contains("The person stopped you."), "{why}");
    session.wants("and once more");
    act(&desk, &session, json!([{"do": "click", "target": "Find"}])).unwrap();
}

#[test]
fn escape_ends_it_and_the_next_words_begin_anew() {
    let (fake, desk, session) = desktop("Paint");
    let (told, times) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0)));
    let theirs = told.clone();
    desk.on_escape(Box::new(move || _ = theirs.fetch_add(1, SeqCst)));
    session.wants("find it");
    let (its, count) = (desk.clone(), times.clone());
    let mut steps = std::iter::from_fn(|| {
        if count.fetch_add(1, SeqCst) == 1 {
            its.escaped();
        }
        Some(json!({"do": "click", "target": "Find"}))
    });
    let Err(Halt(why)) = desk.act_along(&session, &mut steps) else { panic!() };
    assert!(why.contains("The person stopped you."), "{why}");
    assert_eq!((told.load(SeqCst), fake.did().len()), (1, 1));
    assert!(fake.drives().iter().all(|drive| drive.state != State::Paused), "there is nothing to go on with");
    session.wants("find it again");
    act(&desk, &session, json!([{"do": "click", "target": "Find"}])).unwrap();
}

#[test]
fn its_title_stands_in_the_bar() {
    let (fake, desk, session) = desktop("Paint");
    session.wants("find it");
    session.set_title("Find the word");
    act(&desk, &session, json!([{"do": "click", "target": "Find"}])).unwrap();
    assert_eq!(fake.drives().last().unwrap().title, "Find the word");
    session.wants("something else");
    act(&desk, &session, json!([{"do": "click", "target": "Find"}])).unwrap();
    assert_eq!(fake.drives().last().unwrap().title, "");
}
