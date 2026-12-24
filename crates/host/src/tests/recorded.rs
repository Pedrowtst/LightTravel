// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Stories with a made-up desktop, and what the desk said and did in each.
//! Version 0.5 (commit c815b32) wrote it down.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, LazyLock, Mutex, Weak};
use std::{mem, thread};

use lighttravel_bar::talk::{Answer, Command, Event};
use lighttravel_eyes::Item;
use lighttravel_hands::{No, Opened, Way};
use lighttravel_reflex::Run;
use lighttravel_reflex::program::Played;
use lighttravel_sight::Image;
use serde_json::{Value, json};

use super::fake::{Desktop, Did, Does, Fake, Pane, Stage, area};
use crate::desk::{LIMITS, Limits, Session, Ticket};
use crate::{Desk, Halt, locked};

static STORIES: LazyLock<Vec<Value>> =
    LazyLock::new(|| serde_json::from_str(include_str!("../../tests/expected/desk.json")).unwrap());

fn list(value: &Value) -> &[Value] {
    value.as_array().unwrap()
}

fn text(value: &Value) -> String {
    value.as_str().unwrap().into()
}

fn whole(value: &Value) -> i32 {
    value.as_i64().unwrap() as i32
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap()
}

fn yes(value: &Value) -> bool {
    value.as_bool().unwrap()
}

fn sides(value: &Value) -> lighttravel_windows::Area {
    let sides: Vec<_> = list(value).iter().map(whole).collect();
    area(sides[0], sides[1], sides[2], sides[3])
}

/// With what is the same nearly always, and so stands in the file only once.
fn whole_one(kind: &str, one: &Value) -> Value {
    let mut all = STORIES[0][kind].clone();
    one.as_object().unwrap().iter().for_each(|(name, value)| all[name] = value.clone());
    all
}

fn pane(w: &Value) -> Pane {
    let w = &whole_one("window", w);
    let place = |place: &Value| (text(&place[0]), (whole(&place[1]), whole(&place[2])));
    // Of two with the same name the last one counts, in the place of the first one.
    let mut controls: Vec<(String, (i32, i32))> = vec![];
    for (name, at) in list(&w["controls"]).iter().map(place) {
        match controls.iter_mut().find(|(other, _)| *other == name) {
            Some(known) => known.1 = at,
            None => controls.push((name, at)),
        }
    }
    let word = |word: &Value| (text(&word[0]), [1, 2, 3, 4].map(|side| whole(&word[side])));
    Pane {
        id: whole(&w["id"]) as isize,
        title: text(&w["title"]),
        area: sides(&w["area"]),
        program: whole(&w["program"]) as u32,
        owner: whole(&w["owner"]) as isize,
        look: text(&w["look"]),
        kind: text(&w["kind"]),
        app: text(&w["app"]),
        shade: whole(&w["shade"]) as u8,
        enabled: yes(&w["enabled"]),
        minimized: yes(&w["minimized"]),
        on_top: false,
        silent: false,
        controls,
        words: list(&w["words"]).iter().map(word).collect(),
    }
}

fn happen(desktop: &mut Desktop, events: &[Value]) {
    for event in events {
        let (what, id, how) = (event[0].as_str().unwrap(), whole(&event[1]) as isize, &event[2]);
        match (what, desktop.find(id).is_some()) {
            ("person", _) => {} // see meddle()
            ("open" | "raise", true) => desktop.raise(id),
            ("open", false) => desktop.open(pane(how)),
            (_, false) => {}
            ("close", _) => desktop.close(id),
            ("place", _) => desktop.pane(id).area = sides(how),
            ("minimized", _) => desktop.pane(id).minimized = yes(how),
            ("enabled", _) => desktop.pane(id).enabled = yes(how),
            ("shade", _) => desktop.pane(id).shade = whole(how) as u8,
            ("title", _) => desktop.pane(id).title = text(how),
            ("kind", _) => desktop.pane(id).kind = text(how),
            other => panic!("{other:?}"),
        }
    }
}

/// What the person does on the bar or with Escape, or the app that has sent the call.
fn meddle(desk: &Weak<Desk>, session: &Session, events: &[Value]) {
    let desk = desk.upgrade().unwrap();
    for event in events.iter().filter(|event| event[0] == "person") {
        match event[2].as_str().unwrap() {
            "pause" => desk.escaped(),
            "resume" => desk.on_event(&Event::DriveResume),
            "stop" => desk.on_event(&Event::DriveStop),
            "cancel" => desk.cancel(session, &Ticket::default()),
            other => panic!("{other}"),
        }
    }
}

fn did(did: &Did) -> Value {
    match did {
        Did::Click(w, (x, y), button, count) => json!(["click", w, x, y, button, count]),
        Did::HoldButton(w, (x, y), seconds) => json!(["hold_button", w, x, y, seconds]),
        Did::Write(w, text) => json!(["type", w, text]),
        Did::Press(w, keys) => json!(["press", w, keys]),
        Did::Tap(w, keys) => json!(["tap", w, keys]),
        Did::HoldFor(w, keys, seconds) => json!(["hold_for", w, keys, seconds]),
        Did::Scroll(w, (x, y), direction, amount) => json!(["scroll", w, x, y, direction, amount]),
        Did::Drag(w, (x, y), onto, (a, b)) => json!(["drag", w, x, y, onto, a, b]),
        Did::Draw(w, way) => json!(["draw", w, way]),
        Did::Choose(w, tab) => json!(["choose", w, tab]),
    }
}

fn run(left: &Value) -> Run {
    Run {
        clicks: whole(&left["clicks"]) as u32,
        keys: whole(&left["keys"]) as u32,
        seconds: number(&left["seconds"]),
        delays: list(&left["delays"]).iter().map(number).collect(),
        paused: number(&left["paused"]),
        trouble: text(&left["trouble"]),
    }
}

/// Lets the next call find everything as the story wants it.
fn prepare(stage: &Stage, call: &Value, known: &Value) {
    let fake: &Fake = &stage.fake;
    let (desk, session) = (Arc::downgrade(&stage.desk), stage.session.clone());
    happen(&mut fake.windows(), list(&call["before"]));
    meddle(&desk, &session, list(&call["before"]));
    if let Some(known) = known.as_array() {
        *locked(&fake.known) = Some((list(&known[0]).iter().map(text).collect(), text(&known[1])));
    }
    {
        fake.windows().notices = whole(&call["notices"]);
        let mut said = fake.said();
        (said.did, said.commands, said.asked, said.given) = Default::default();
        said.last_used = (whole(&call["last_used"][0]) as isize, number(&call["last_used"][1]));
        said.since_used = number(&call["since_used"]);
        (said.busy_elsewhere, said.is_busy) = (yes(&call["busy_elsewhere"]), yes(&call["is_busy"]));
        let answer = |answer: &Value| match answer.as_str().unwrap() {
            "allow" => Does::Say(Answer::Allow),
            "always" => Does::Say(Answer::Always),
            "deny" => Does::Say(Answer::Deny),
            "pause" => Does::Pause,
            _ => Does::Stop,
        };
        said.answers = list(&call["answers"]).iter().map(answer).collect();
    }
    let mut hands: Vec<_> = list(&call["hands"]).iter().rev().cloned().collect();
    let (its, me, weak) = (desk.clone(), session.clone(), Arc::downgrade(&stage.fake));
    *locked(&fake.happens) = Some(Box::new(move |desktop, _| {
        let Some(now) = hands.pop() else { return Ok(Way::Message) };
        happen(desktop, &list(&now)[1..]);
        let (its, me, events) = (its.clone(), me.clone(), list(&now)[1..].to_vec());
        locked(&weak.upgrade().unwrap().then).push(Box::new(move || meddle(&its, &me, &events)));
        match now[0].as_str().unwrap() {
            "message" => Ok(Way::Message),
            "real" => Ok(Way::Real),
            "changed" => Ok(Way::Changed),
            "crossed" => Ok(Way::Crossed),
            "late" => Err(No::Late("busy".into())),
            why => Err(No::Unreachable(why[4..].into())),
        }
    }));
    let tab = call["tab"].clone(); // like some others, only there when it was needed
    *locked(&fake.chooses) = Some(Box::new(move |desktop, _| {
        happen(desktop, &list(&tab)[1..]);
        ["turned", "there"].into_iter().find(|way| tab[0] == *way).unwrap_or_default()
    }));
    let (its, me, now) = (desk.clone(), session.clone(), call.clone());
    *locked(&fake.reacts) = Some(Box::new(move |act| {
        meddle(&its, &me, list(&now["during"]));
        let mut run = run(&now["run"]);
        for one in list(&now["acts"]) {
            let words = one[2].as_str();
            let (width, height) = (number(&one[3]), number(&one[4]));
            let item = words.map(|text| Item { text: text.into(), width, height, ..Item::default() });
            match act(whole(&one[0]), whole(&one[1]), item.as_ref()) {
                Ok(done) => run.clicks += u32::from(done),
                Err(no) => {
                    run.trouble = no.0;
                    break;
                }
            }
        }
        run
    }));
    let (call, weak) = (call.clone(), Arc::downgrade(&stage.fake));
    *locked(&fake.plays) = Some(Box::new(move |_, _, _| {
        let now = weak.upgrade().unwrap().windows().window(session.window().0);
        meddle(&desk, &session, list(&call["during"]));
        let left = &call["left"];
        let nothing = || Arc::new(Image::new(vec![0; 300 * 200 * 4], 300, 200));
        Played {
            run: run(&left["run"]),
            why: text(&left["why"]),
            looks: whole(&left["looks"]) as u32,
            settled: whole(&left["settled"]) as u32,
            moves: whole(&left["moves"]) as u32,
            notes: list(&left["notes"]).iter().map(text).collect(),
            steps: text(&left["steps"]),
            afterwards: text(&left["afterwards"]),
            moments: list(&left["moments"]).iter().map(|at| (number(at), nothing())).collect(),
            film: now.map_or(vec![], |now| list(&left["film"]).iter().map(|part| painted(&now.image, part)).collect()),
            thousandths: yes(&left["thousandths"]),
            broke: whole(&left["broke"]) as u32,
        }
    }));
}

/// The same picture with one box more in it.
fn painted(now: &Image, part: &Value) -> Arc<Image> {
    let [left, top, right, bottom, shade] = [0, 1, 2, 3, 4].map(|n| whole(&part[n]) as usize);
    let mut pixels: Vec<u8> = now.view().all().flatten().copied().collect();
    for y in top..bottom.min(now.height) {
        for x in left..right.min(now.width) {
            pixels[(y * now.width + x) * 4..][..3].fill(shade as u8);
        }
    }
    Arc::new(Image::new(pixels, now.width, now.height))
}

/// What came of a call, in the words of the record.
fn told(stage: &Stage, call: &Value) -> Value {
    let done = stage.desk.call(&stage.session, call["tool"].as_str().unwrap(), &call["args"]);
    let threads = mem::take(&mut *locked(&stage.fake.threads));
    threads.into_iter().for_each(|thread| thread.join().unwrap());
    let (content, said) = match done {
        Ok(content) => (content.clone(), text(&content[0]["text"])),
        Err(Halt(said)) => (vec![], said),
    };
    let kinds: Vec<_> = content.iter().map(|part| part["type"].clone()).collect();
    let drives = stage.fake.drives();
    let shown: Vec<_> = drives
        .iter()
        .map(|drive| {
            let state = format!("{:?}", drive.state).to_lowercase().replace("nobody", "");
            json!([state, drive.at, drive.steps, drive.hidden, drive.programs])
        })
        .collect();
    let order: Vec<_> = {
        let desktop = stage.fake.windows();
        [desktop.front].into_iter().chain(desktop.panes.iter().map(|pane| pane.id)).collect()
    };
    let fake = stage.fake.said();
    let (mut drawn, mut stay, mut light) = (vec![], 0.0, vec![]);
    for command in &fake.commands {
        match command {
            Command::Draw { items, seconds, .. } => {
                (drawn, stay) = (items.clone(), *seconds);
            }
            Command::Act { kind, x, y, w, h, press, .. } => {
                light.push(json!([x, y, w, h, press, format!("{kind:?}").to_lowercase()]));
            }
            Command::Rest => light.push(json!(["rest"])),
            _ => {}
        }
    }
    json!({
        "said": said, "kinds": kinds, "film": content.get(2).map_or(json!(""), |part| part["text"].clone()),
        "did": fake.did.iter().map(did).collect::<Vec<_>>(), "window": stage.session.window().0, "asked": fake.asked, "shown": shown,
        "stay": stay, "light": light, "given": fake.given, "order": order,
        "drawn": drawn.iter().map(|i| json!({"shape": i.shape, "text": i.text, "x": i.x, "y": i.y, "w": i.w, "h": i.h})).collect::<Vec<_>>(),
    })
}

fn stage(story: &Value) -> Stage {
    let fake = Fake::new(list(&story["windows"]).iter().map(pane).collect());
    fake.hurry.store(5, SeqCst); // so that it changes nothing when a slow computer stops for a moment
    let limits = Limits { soon: 1e9, plan: number(&story["plan"]), answer: 2.0, tab: 0.2, ..LIMITS };
    let (desk, session) = (fake.desk(yes(&story["judge"]), limits), Session::new("Claude", HashSet::new()));
    if yes(&story["allowed"]) {
        session.allow();
    }
    let tabs = story["tabs"].as_object().unwrap().iter();
    fake.said().tabs = tabs.map(|(id, names)| (id.parse().unwrap(), list(names).iter().map(text).collect())).collect();
    let opens: HashMap<String, Value> = serde_json::from_value(story["opens"].clone()).unwrap();
    *locked(&fake.opens) = Some(Box::new(move |desktop, target| {
        let Some(found) = opens.get(target) else { return Opened::default() };
        happen(desktop, &list(found)[1..]);
        let result = &found[0];
        let is = |name: &str| result.get(name).is_some_and(yes);
        let error = result.get("error").map_or(String::new(), text);
        Opened { ok: is("ok"), denied: is("denied"), error, ..Opened::default() }
    }));
    Stage { fake, desk, session }
}

/// Numbers are the same when nobody could tell them apart.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < 1e-6,
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)),
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(name, a)| b.get(name).is_some_and(|b| same(a, b)))
        }
        _ => a == b,
    }
}

#[test]
fn every_story_goes_as_recorded() {
    let (stories, next, wrong) = (&STORIES[1..], AtomicUsize::new(0), Mutex::new(vec![]));
    // Some of them wait for something, so many can be told at once.
    thread::scope(|scope| {
        for _ in 0..16 {
            scope.spawn(|| {
                while let Some(one) = stories.get(next.fetch_add(1, SeqCst)) {
                    let stage = stage(&one["story"]);
                    for (n, (call, recorded)) in list(&one["story"]["calls"]).iter().zip(list(&one["told"])).enumerate()
                    {
                        let (call, recorded) = (&whole_one("call", call), &whole_one("told", recorded));
                        prepare(&stage, call, &recorded["known"]);
                        let now = told(&stage, call);
                        let names = recorded
                            .as_object()
                            .unwrap()
                            .keys()
                            .filter(|name| *name != "known" && (*name != "light" || !recorded["light"].is_null()));
                        let differ: Vec<_> = names.filter(|name| !same(&now[*name], &recorded[*name])).collect();
                        if !differ.is_empty() {
                            let parts = differ
                                .iter()
                                .map(|name| format!("{name}\n  is {}\n not {}", now[*name], recorded[*name]));
                            let parts = parts.collect::<Vec<_>>().join("\n");
                            let (tool, args) = (&call["tool"], &call["args"]);
                            locked(&wrong)
                                .push(format!("call {n}: {tool} {args}\n{parts}\nin {}\n", one["story"]["windows"]));
                            break;
                        }
                    }
                }
            });
        }
    });
    let wrong = wrong.into_inner().unwrap();
    assert!(
        wrong.is_empty(),
        "{} of {} stories differ, such as\n{}",
        wrong.len(),
        stories.len(),
        wrong[..wrong.len().min(4)].concat()
    );
}
