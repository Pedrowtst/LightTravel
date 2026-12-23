// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What Lightsuit goes on doing by itself until time is up: a rule for the quick model, a colour to click, or a small
//! program that the AI has written. And the notes that an AI puts on the person's screen.

use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process;
use std::sync::Arc;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::Duration;

use lightsuit_bar::talk::{self, Command, Kind, State};
use lightsuit_eyes::{Item, Part, Unseen};
use lightsuit_hands as hands;
use lightsuit_policy::{blocked, sensitive};
use lightsuit_reflex::{Limits, Refused, Run, Theirs};
use lightsuit_script::{Map, Script};
use lightsuit_sight::{ColorFinder, Image, ImageFinder, Picture, Rgb, Thing, edge_density, same_spot};
use lightsuit_windows::Window;
use serde_json::{Value, json};

use crate::asked::{Done, No, any_text, first, float, halt, in_one_line, is, is_there, number, strip, text, whole};
use crate::desk::{Desk, Job};
use crate::parts::{Played, Rule, Sight, Start};
use crate::seeing::{FILM_BYTES, View, colors, say, spot};

const FILM_WIDTH: usize = 312; // of one moment from while a program ran
const PLAY_LIMIT: f64 = 50.0; // for a program of the AI, so that it hears about it before its app gives up
const EXPLORE: f64 = 25.0; // enough to try all keys, some of them twice
const AFTER: f64 = 2.0; // for its last words, once its time is up
const STILL: u32 = 40; // seconds. Nothing useful takes that much longer, also not on a slow computer
/// Words that the language has as well, so an own function of that name replaces nothing of Lightsuit.
const USUAL: &[&str] = &["distance", "numbers", "time"];

/// Where the programs of one AI run, one after the other. What they keep for the next time belongs to that thread.
pub struct Programs(Sender<Program>);

/// It says whether what is kept there can still be trusted.
type Program = Box<dyn FnOnce(&mut Map) -> bool + Send>;

impl Programs {
    fn new() -> Done<Programs> {
        let (jobs, next) = channel::<Program>();
        let work = move || {
            let mut memory = Map::default();
            // A program that has broken something in here ends this thread, and what it had kept goes with it.
            while next.recv().is_ok_and(|program| program(&mut memory)) {}
        };
        let thread = thread::Builder::new().name("lightsuit-program".into()).stack_size(8 << 20).spawn(work);
        thread.map(|_| Programs(jobs)).map_err(|_| No::Broken("OSError"))
    }
}

/// What the desk has to know of a program after it has been read. The program itself stays on its thread.
struct Known {
    title: String,
    begun: String,
    unused: Vec<String>,
    own: Vec<String>,
    thinks: bool,
    explores: bool,
    reads: bool,
}

/// The one in the middle.
fn middle(numbers: &[f64]) -> f64 {
    let mut sorted = numbers.to_vec();
    sorted.sort_by(f64::total_cmp);
    sorted.get(sorted.len() / 2).copied().unwrap_or_default()
}

fn short(text: &str, most: usize) -> String {
    if text.chars().count() <= most { text.into() } else { format!("{}…", strip(&first(text, most - 1))) }
}

fn parse_color(text: &str) -> Done<Rgb> {
    let text = strip(text);
    let value = match text.to_lowercase().as_str() {
        "red" => "#ff3b30",
        "green" => "#34c759",
        "blue" => "#007aff",
        "yellow" => "#ffcc00",
        "orange" => "#ff9500",
        "white" => "#ffffff",
        "black" => "#000000",
        "pink" => "#ff2d55",
        "purple" => "#af52de",
        _ => text,
    }
    .trim_start_matches('#')
    .to_owned();
    let part = |i: usize| {
        let two: String = value.chars().skip(i).take(2).collect();
        let (sign, digits) = (two.starts_with('+'), strip(two.strip_prefix('+').unwrap_or(&two)));
        // As in Python, where one digit is enough, but none is not.
        let fine = !digits.is_empty() && digits.bytes().all(|c| c.is_ascii_hexdigit()) && (!sign || digits.len() == 1);
        fine.then(|| u8::from_str_radix(digits, 16).ok()).flatten()
    };
    match (part(0), part(2), part(4)) {
        (Some(r), Some(g), Some(b)) => Ok((r, g, b)),
        _ => halt("Give the colour as #rrggbb."),
    }
}

/// Looks for the next thing in a picture.
type Finder = Box<dyn FnMut(Picture, &mut Vec<Thing>, f64) -> Option<Thing>>;

impl Desk {
    /// Tells a reflex whether the person is busy in its window, and keeps that window awake.
    fn turns<'a>(self: &Arc<Self>, window: Window, real: impl Fn() -> bool + 'a) -> Theirs<'a> {
        let (desk, mut checked) = (self.clone(), f64::NEG_INFINITY);
        Box::new(move || {
            let (body, now) = (&desk.parts.body, desk.parts.eyes.now());
            if now - checked > 0.1 {
                checked = now;
                body.keep(window)?;
            }
            Ok(body.is_their_turn(window) || real() && body.must_wait())
        })
    }

    /// The light goes where a reflex is at work, as often as an eye can follow.
    pub fn light(&self, window: Window) -> impl FnMut(i32, i32, (f64, f64)) + use<> {
        let (desk, mut shown) = (self.me(), f64::NEG_INFINITY);
        move |x, y, size| {
            let (now, x, y) = (desk.parts.eyes.now(), x.into(), y.into());
            if now - shown > 0.05 && desk.parts.windows.is_visible_at(window, x, y) {
                desk.parts.bar.act(Some((x, y)), size, true, Kind::Point);
                shown = now;
            }
        }
    }
}

impl Job<'_> {
    pub fn react(&mut self, args: &Value) -> Done<Vec<Value>> {
        let rule = first(&in_one_line(&text(args, "rule")), 500);
        let given = [!rule.is_empty(), is_there(args, "when"), is_there(args, "program")];
        if given.iter().filter(|given| **given).count() != 1 {
            return halt(
                "Give one of these: a rule for clicks that need a thought, when for a plain sight, or a program for \
                 anything else.",
            );
        }
        if given[2] {
            return self.play(args);
        }
        let by_rule = given[0];
        let times = whole(args, "times", 100)?.clamp(1, 2000) as u32;
        let seconds = number(args, "seconds", 15.0)?.min(if by_rule { 60.0 } else { 40.0 }).max(1.0);
        let (pairs, see) = (is_there(args, "pairs"), is_there(args, "see"));
        if pairs && see {
            return halt("Matching pairs works with words only, so leave out see.");
        }
        let keys = any_text(args, "press");
        let keys: Vec<_> = keys.split('+').map(|key| strip(key).to_owned()).filter(|key| !key.is_empty()).collect();
        if !keys.is_empty() && blocked("press_hotkey", &json!({"keys": keys})) {
            return halt("Lightsuit does not use that shortcut.");
        }
        let view = match self.own.view.clone() {
            Some(view) => view,
            None => self.see(true, None)?,
        };
        let (window, area, _) = self.one_window(&view, args)?;
        let (desk, parts) = (self.desk.me(), &self.desk.parts);
        let name = short(&parts.windows.title_of(window), 41);
        let place = if is_there(args, "area") { format!("that part of “{name}”") } else { format!("“{name}”") };
        let mut finder = None;
        let (plan, kind, detail) = if by_rule {
            let Some(judge) = &parts.judge else {
                return halt(
                    "Lightsuit has no quick model for this yet. The person can add a Gemini key or any other model to \
                     Lightsuit's .env file. Until then, use act.",
                );
            };
            let gets = if see { format!("gets pictures of {place}") } else { format!("reads the words in {place}") };
            let detail = format!("“{rule}” {} {gets} and decides.", judge.name());
            judge.warm();
            (rule.clone(), "rule", detail)
        } else {
            let (find, what) = self.finder(&view, &args["when"])?;
            finder = Some(find);
            let does = if keys.is_empty() { "clicks".into() } else { format!("presses {}", keys.join(" + ")) };
            let detail = format!("It {does} the moment {what} appears in {place}.");
            (format!("React to {what}"), "react", detail)
        };
        desk.set_plan(vec![plan.clone()], 0);
        self.review(kind, &format!("Let {} click on its own for {seconds:.0} seconds?", self.session.who), &detail)?;
        desk.tell(State::Working);

        let (real, mut light) = (Cell::new(false), desk.light(window));
        let mut act = |x: i32, y: i32, item: Option<&Item>| {
            let target = json!({"target_description": item.map_or("", |item| &item.text)});
            if blocked("click_visual_target", &target) {
                return Err(Refused("Lightsuit does not click there.".into()));
            }
            if sensitive("click_visual_target", &target) {
                let text = item.map_or("", |item| &item.text);
                return Err(Refused(format!("“{text}” needs the person's OK. Click it with act.")));
            }
            let done = match keys.is_empty() {
                true => parts.body.click(window, (x, y), "left", 1),
                false => parts.body.tap(window, &keys),
            };
            match done {
                Ok(way) => real.set(way == hands::Way::Real),
                Err(hands::No::Late(_)) => {
                    real.set(true);
                    return Ok(false);
                }
                Err(hands::No::Unreachable(why)) => return Err(Refused(why)),
            }
            light(x, y, item.map_or((0.0, 0.0), |item| (item.width, item.height)));
            Ok(true)
        };
        let record = self.write_down(&plan)?;
        let eye = self.session.eye(|| parts.eyes.look_at(window))?;
        let sight = Sight { eye: &*eye, part: area, theirs: desk.turns(window, || real.get()) };
        let limits = Limits { stop: &desk.stop, times, seconds };
        let run = match (&mut finder, &parts.judge) {
            (Some(find), _) => parts.reflexes.on_sight(sight, find, &mut act, limits),
            (None, Some(judge)) => {
                let guess = is(args, "unsure", "guess");
                let rule = Rule { judge: &**judge, text: &rule, see, pairs, guess };
                parts.reflexes.by_rule(sight, &rule, &mut act, limits)
            }
            (None, None) => return Err(No::Broken("AttributeError")),
        };
        let run = run?;
        desk.audit.finish(record, run.seconds * 1000.0, "succeeded", true, None);
        let who = match &parts.judge {
            Some(judge) if by_rule => format!("{} decided", judge.name()),
            _ => "Lightsuit made".into(),
        };
        let mut note = format!("{who} {} clicks in {:.1} seconds.", run.clicks, run.seconds);
        if !run.delays.is_empty() {
            let typical = middle(&run.delays);
            note += &format!(" Typically {typical:.0} ms from a change on the display to the click.");
        }
        self.afterwards(&run, note, String::new(), &[], None)
    }

    fn write_down(&self, plan: &str) -> Done<i64> {
        let record = self.desk.audit.start(&self.desk.record, &self.session.who, "react", &json!({"plan": plan}));
        if record == 0 { Err(No::Broken("OperationalError")) } else { Ok(record) }
    }

    /// A reflex that the AI has written itself, for what no ready-made one can do.
    fn play(&mut self, args: &Value) -> Done<Vec<Value>> {
        let (desk, parts) = (self.desk.me(), &self.desk.parts);
        let source = any_text(args, "program");
        let source = match &self.own.script {
            Some(last) if strip(&source).to_lowercase() == "again" => last.clone(),
            None if strip(&source).to_lowercase() == "again" => {
                return halt("There is no program yet that could run again. Send one.");
            }
            _ => source,
        };
        let known_words = parts.reflexes.known();
        let script = Script::new(&source).and_then(|script| script.check(&known_words).map(|()| script));
        let script = script.or_else(|no| halt(format!("That program cannot run. {no}")))?;
        let uses = |some: &[&str]| script.names.iter().any(|name| some.contains(&&**name));
        let replaces = |name: &&&str| script.functions.iter().any(|own| own.as_ref() == **name);
        let mut own: Vec<String> =
            known_words.iter().filter(|name| !USUAL.contains(name)).filter(replaces).map(|n| n.to_string()).collect();
        own.sort();
        let known = Known {
            title: script.title.clone(),
            begun: script.begun.clone(),
            unused: script.unused.clone(),
            own,
            thinks: uses(&["find", "ask"]) && parts.judge.is_some(),
            explores: uses(&["explore"]),
            reads: uses(&parts.reflexes.reading()),
        };
        let least = if known.explores { EXPLORE } else { 1.0 }; // an AI cannot know how long that takes
        let seconds = number(args, "seconds", 15.0)?.min(PLAY_LIMIT).max(least);
        let view = match self.own.view.clone() {
            Some(view) => view,
            None => self.see(true, None)?,
        };
        let (window, area, origin) = self.one_window(&view, args)?;
        let (name, keys) = (short(&parts.windows.title_of(window), 41), parts.reflexes.keys_in(&script));
        let title =
            if known.title.is_empty() { format!("React on its own in “{name}”") } else { known.title.clone() };
        let plan = short(&title, 70);
        let powers = parts.reflexes.powers(&script);
        let mut detail = format!("It follows a small program that it wrote itself, only in “{name}”. {powers}");
        if !known.title.is_empty() {
            detail = format!("“{plan}” {detail}");
        }
        if let (true, Some(judge)) = (known.thinks, &parts.judge) {
            detail += &format!(" {} gets pictures of it and helps to decide.", judge.name());
        }
        let risky: Vec<_> = keys.iter().filter(|key| sensitive("press_hotkey", &json!({"keys": [key]}))).collect();
        let kind = match risky.is_empty() {
            true => "program".into(),
            false => format!("program {risky:?} {name}"), // it can send or delete something there
        };
        drop(script);
        desk.set_plan(vec![plan.clone()], 0);
        let question = format!("Let {} act on its own for {seconds:.0} seconds?", self.session.who);
        self.review(&kind, &question, &detail)?;
        desk.tell(State::Working);
        self.own.script = Some(source.clone());
        if let (true, Some(judge)) = (known.thinks, &parts.judge) {
            judge.warm();
        }
        let record = self.write_down(&plan)?;
        let shot = self.picture(None)?;
        let whole = (0, 0, shot.width(), shot.height()); // all of it, to tell what lies beside the area
        let (last, scale, shown) = (view.shot.image.clone(), view.scale(), view.size());
        let (eye, body, there) = (self.session.eye(|| parts.eyes.look_at(window))?, parts.body.clone(), desk.clone());
        let played = self.on_its_thread(seconds, move |memory| {
            let Ok(script) = Script::new(&source) else { return Err(No::Broken("SyntaxError")) };
            let mut light = there.light(window);
            let start = Start {
                sight: Sight { eye: &*eye, part: whole, theirs: there.turns(window, || false) },
                window,
                last,
                scale,
                origin,
                keys,
                seconds,
                stop: &there.stop,
                judge: there.parts.judge.clone(),
                touch: &mut light,
                part: Some(area),
                shown,
            };
            Ok(there.parts.reflexes.play(&script, memory, start)?)
        });
        if played.is_err() {
            body.let_go(window); // whatever went wrong, no key stays down after it
        }
        let Played { of: mut played, broke } = played?;
        let run = std::mem::take(&mut played.run);
        desk.audit.finish(record, run.seconds * 1000.0, "succeeded", true, None);
        self.tell_of(known, played, run, broke, seconds)
    }

    /// Runs a program where all of this AI's programs run. Whatever breaks there ends only that program.
    fn on_its_thread(
        &mut self,
        seconds: f64,
        play: impl FnOnce(&mut Map) -> Done<Played> + Send + 'static,
    ) -> Done<Played> {
        let programs = match self.own.programs.take() {
            Some(programs) => programs,
            None => Programs::new()?,
        };
        let (tell, told) = channel();
        let program = move |memory: &mut Map| {
            let played = catch_unwind(AssertUnwindSafe(|| play(memory)));
            let fine = played.is_ok();
            let _ = tell.send(played.unwrap_or(Err(No::Broken("Panic"))));
            fine
        };
        programs.0.send(Box::new(program)).map_err(|_| No::Broken("Panic"))?;
        let (end, mut still) = (self.desk.parts.eyes.now() + seconds + AFTER, 0);
        loop {
            match told.recv_timeout(Duration::from_secs(1)) {
                Ok(Err(No::Broken("Panic"))) | Err(RecvTimeoutError::Disconnected) => {
                    return Err(No::Broken("Panic")); // and the next one gets a new thread
                }
                Ok(played) => {
                    self.own.programs = Some(programs);
                    return played;
                }
                Err(RecvTimeoutError::Timeout) => {
                    let over = self.desk.is_stopped() || self.desk.parts.eyes.now() > end;
                    still += u32::from(over);
                    if still > STILL {
                        // It hears nothing any more, not even Stop, and it still has hands. So it has to end with all else.
                        lightsuit_settings::log::note("A program of an AI does not end, so Lightsuit does.");
                        process::exit(1);
                    }
                }
            }
        }
    }

    /// What a program did, so that the AI can make it better.
    fn tell_of(
        &mut self,
        known: Known,
        played: lightsuit_reflex::program::Played,
        mut run: Run,
        broke: u32,
        seconds: f64,
    ) -> Done<Vec<Value>> {
        let looks = played.looks + played.settled;
        let pace = looks as f64 / run.seconds.max(0.1);
        let ended = if !played.why.is_empty() {
            run.trouble.clear();
            format!(" and stopped itself: {}", played.why.trim_end_matches('.'))
        } else if !run.trouble.is_empty() {
            String::new()
        } else if run.seconds > seconds - 0.1 {
            ", until its time was up".into()
        } else if broke > 0 {
            format!(" and ended by itself, with the break in line {broke}")
        } else {
            " and ended by itself".into()
        };
        let often = if run.seconds > 1.0 { format!(", about {pace:.0} a second") } else { String::new() };
        let mut note = format!(
            "The program ran for {:.1} seconds{ended}. It looked {looks} times{often}, pressed {} keys{} clicked {} \
             times{}.",
            run.seconds,
            run.keys,
            if played.moves > 0 { "," } else { " and" },
            run.clicks,
            if played.moves > 0 { format!(" and moved its mouse {} times", played.moves) } else { String::new() },
        );
        let calls = |names: &[String], and: &str| names.iter().map(|n| format!("{n}()")).collect::<Vec<_>>().join(and);
        if !known.begun.is_empty() {
            note += &format!(" Nothing in it called {}(), so Lightsuit did.", known.begun);
        } else if !known.unused.is_empty() {
            note += &format!(" Nothing in it calls {}.", calls(&known.unused, " or "));
        }
        if !known.own.is_empty() {
            note += &format!(" It has its own {}, so Lightsuit's was not used.", calls(&known.own, " and "));
        }
        if !run.delays.is_empty() {
            let typical = middle(&run.delays);
            note += &format!(" Typically {typical:.0} ms from a change on the display to what it did about it.");
        }
        let (steps, did) = (played.steps, run.keys + run.clicks);
        if did as usize > crate::acting::ROW && !known.reads {
            note += match steps.is_empty() {
                false => {
                    " It never read where anything is. Work out the rules from what each of them did, then let it find \
                     where everything is and search for the way itself."
                }
                true => {
                    " It never looked. Use settle() after each of up to 40 keys or clicks, and you are told what each \
                     did."
                }
            };
        }
        let mut more = played.afterwards + "\n";
        self.own.square |= played.thousandths;
        if !played.notes.is_empty() {
            let notes = played.notes.join("\n");
            more += &format!("Its notes, with the seconds since it began:\n{notes}\n");
        }
        more += &steps;
        let acted = did + played.moves > 3 && steps.is_empty() && !known.explores;
        self.afterwards(&run, note, more, &played.moments, Some((&played.film, acted)))
    }

    /// What a reflex did, why it ended, and what the window looks like now.
    fn afterwards(
        &mut self,
        run: &Run,
        mut note: String,
        more: String,
        moments: &[(f64, Arc<Image>)],
        film: Option<(&[Arc<Image>], bool)>,
    ) -> Done<Vec<Value>> {
        let desk = self.desk;
        if let (true, Some(judge)) = (run.paused > 0.0, &desk.parts.judge) {
            note += &format!(" {}'s usage limit cost {:.1} seconds of waiting.", judge.name(), run.paused);
        }
        if !run.trouble.is_empty() {
            note = format!("{note} {}", run.trouble);
        }
        note += &more;
        if desk.is_stopped() {
            return halt(format!("{note} {}", desk.why()));
        }
        let mut row = vec![];
        if !moments.is_empty() {
            // An AI would see nothing of what happened while its program ran.
            let pictures: Vec<_> = moments.iter().map(|(_, picture)| picture.view()).collect();
            let (picture, size) = self.jpeg(&desk.parts.eyes.side_by_side(&pictures, FILM_WIDTH), FILM_BYTES);
            let times = moments.iter().map(|(at, _)| format!("{at:.1}")).collect::<Vec<_>>().join(", ");
            row = vec![
                say(format!("A second picture ({size}): how it looked after {times} seconds, from left to right.")),
                picture,
            ];
        }
        let view = match self.see(true, None) {
            Ok(view) => view,
            Err(no) => return Err(No::Unseen(Unseen { text: format!("{note} {}", no.text), hint: no.hint })),
        };
        if let Some((film, acted)) = film {
            let film: Vec<_> = film.iter().map(|picture| picture.view()).collect();
            let facts = colors(view.shot.view(), view.scale(), (0, 0), &film, acted);
            note = format!("{}\n{facts}\n", note.trim_end_matches(lightsuit_policy::is_space));
        }
        Ok(self.report(view, note, row))
    }

    /// A reflex sees and acts in one window: which one, and which part of its picture.
    ///
    /// The last two numbers say where that picture begins in the one that the AI has.
    fn one_window(&mut self, view: &View, args: &Value) -> Done<(Window, Part, (i32, i32))> {
        let area = args.get("area").filter(|_| is_there(args, "area"));
        let (left, top, right, bottom) = self.area(view, area)?;
        let [mut left, mut top, mut right, mut bottom] = [left, top, right, bottom].map(|side| side as i32);
        let (mut x, mut y) = (0, 0);
        if !view.window.is_some() {
            // The area is a part of the whole screen.
            let windows = self.desk.parts.windows.clone();
            let middle = (f64::from((left + right) / 2), f64::from((top + bottom) / 2));
            let window = if area.is_some() { view.window_at(middle.0, middle.1) } else { view.front };
            let window = windows.own_window(window);
            if !window.is_some() || windows.is_shell(window) {
                return halt("There is no window in that area.");
            }
            let place = view.area_of(window).unwrap_or_else(|| windows.frame_of(window));
            (x, y) = (place.left - view.shot.left, place.top - view.shot.top);
            (left, top, right, bottom) = (left - x, top - y, right - x, bottom - y);
            self.work_in(window);
        }
        self.allow(self.session.window(), false)?;
        let shot = self.picture(None)?;
        if view.window.is_some() && self.session.window() != view.window {
            return halt("Another window has opened since your last picture. Look at it first.");
        }
        let (left, top) = (left.max(0), top.max(0));
        let (right, bottom) = (right.min(shot.width() as i32), bottom.min(shot.height() as i32));
        if right - left < 8 || bottom - top < 8 {
            return halt("There is no window in that area.");
        }
        let part = [left, top, right, bottom].map(|side| side as usize);
        Ok((self.session.window(), part.into(), (x, y)))
    }

    /// Turns "when" into a function from pixels to a spot, and words for the person.
    fn finder(&mut self, view: &View, when: &Value) -> Done<(Finder, String)> {
        if !when.is_object() {
            return Err(No::Broken("AttributeError"));
        }
        if is_there(when, "color") {
            let color = text(when, "color");
            let mut finder = ColorFinder::new(parse_color(&color)?, 26);
            let find = move |picture: Picture, done: &mut Vec<Thing>, now| finder.find(picture, done, now);
            return Ok((Box::new(find), format!("something {}", color.to_lowercase())));
        }
        if is_there(when, "looks_like") {
            let (left, top, right, bottom) = self.area(view, when.get("looks_like"))?;
            if bottom - top > 200 || right - left > 200 {
                return halt("Point at something smaller to react to.");
            }
            let Some(mut finder) = ImageFinder::new(view.shot.view().part(left, top, right, bottom), 0.90) else {
                return halt("That area is one flat colour. React to the colour instead.");
            };
            let find = move |picture: Picture, done: &mut Vec<Thing>, _| finder.find(picture, done);
            return Ok((Box::new(find), "the thing it pointed at".into()));
        }
        halt("Say what to react to: {\"color\": \"#3399ff\"} or {\"looks_like\": [x0, y0, x1, y1]}.")
    }

    pub fn show(&mut self, args: &Value) -> Done<Vec<Value>> {
        let (desk, parts) = (self.desk, &self.desk.parts);
        if !is_there(args, "notes") {
            parts.bar.send(Command::ClearAnnotations);
            return Ok(vec![say("Cleared.")]);
        }
        let view = self.see(true, None)?;
        let everything = parts.eyes.screen().grab()?;
        let (wide, high) = (everything.width() as f64, everything.height() as f64);
        let notes = args["notes"].as_array().ok_or(No::Broken("TypeError"))?;
        let mut marks = vec![];
        for note in notes.iter().take(8) {
            if !note.is_object() {
                return Err(No::Broken("AttributeError"));
            }
            let words = first(strip(&any_text(note, "say")), 240);
            let ((x, y), size) = if note.get("target").is_some() {
                let name = any_text(note, "target");
                let known = self.numbered(&name).zip(self.own.view.clone());
                let still = known
                    .as_ref()
                    .filter(|(item, last)| same_spot(last.shot.view(), spot(item), view.shot.view(), spot(item)));
                let item = match (still, &known) {
                    (Some((item, _)), _) => Some(item.clone()),
                    (None, Some((item, _))) => self.pick(&view, &item.text)?,
                    (None, None) => self.pick(&view, &name)?,
                };
                let item = item.ok_or(No::Broken("LookupError"))?;
                (spot(&item), (item.width, item.height))
            } else {
                let seen = self.own.view.clone().filter(|seen| seen.window == view.window).unwrap_or(view.clone());
                let side = |name: &str| note.get(name).ok_or(No::Broken("KeyError")).and_then(float);
                let (x, y) = (side("x")?, side("y")?);
                if !seen.holds(x, y) {
                    return self.beyond(&seen, &[(x, y)]);
                }
                ((x * seen.scale(), y * seen.scale()), (40.0, 40.0))
            };
            let (x, y) = (x + view.shot.left as f64, y + view.shot.top as f64);
            if view.window.is_some() && !parts.windows.is_visible_at(view.window, x, y) {
                return halt(format!("“{}” is behind another window there. Use focus first.", view.title));
            }
            marks.push(talk::Item {
                shape: Some(text(note, "shape")).filter(|shape| !shape.is_empty()).unwrap_or("circle".into()),
                text: words,
                x: 1000.0 * ((x - everything.left as f64) / wide),
                y: 1000.0 * ((y - everything.top as f64) / high),
                w: (1000.0 * (size.0 + 22.0) / wide).min(1000.0),
                h: (1000.0 * (size.1 + 16.0) / high).min(1000.0),
                ..talk::Item::default()
            });
        }
        let seconds = number(args, "seconds", 14.0)?.min(60.0).max(3.0);
        // The notes look for a place that has no words yet.
        let map = parts.eyes.base64(&edge_density(everything.view(), 1280));
        desk.parts.bar.send(Command::Density { map });
        desk.parts.bar.send(Command::Draw { items: marks, seconds, replace: true });
        Ok(vec![say("The person can see your notes now.")])
    }
}
