// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! For tests: a desktop, a bar and rules that only write down what they are asked for.

use std::any::Any;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

use lightsuit_bar::talk::{Command, Kind};
use lightsuit_eyes::{Control, Label, Shot};
use lightsuit_hands::{No, Opened, Step};
use lightsuit_sight::{Image, Picture};
use lightsuit_windows::{Area, Listed, Window};
use serde_json::{Value, json};

use crate::around::{Around, Bar, Body, Diary, Eyes, Rows, Rules};
use crate::leash::lock;

/// A window that a test can change while something works in it.
pub struct Desk {
    pub started: Instant,
    pub shots: Mutex<Vec<Shot>>, // the last one stays
    pub blind: bool,             // there never is a picture
    pub rows: Mutex<Rows>,
    pub front: Mutex<Vec<Window>>, // the last one stays
    pub ours: Mutex<Vec<Window>>,
    pub terminals: Mutex<Vec<Window>>,
    pub windows: Mutex<Vec<Listed>>,
    pub controls: Mutex<Vec<Control>>,
    pub frame: Mutex<Area>,
    pub refuses: Mutex<Option<No>>,
    /// What changes on the desktop while the hands wait for the person.
    pub meanwhile: Mutex<Option<fn(&Desk)>>,
    pub busy: Mutex<Option<String>>, // who uses the computer
    /// Everything that the hands did, one line for each.
    pub done: Mutex<Vec<String>>,
    pub seen: Mutex<Vec<Command>>,
    /// Service, tool, the names of what it got, how it ended, whether it was allowed, and the error.
    pub noted: Mutex<Vec<Vec<Value>>>,
    pub news: Condvar,
}

impl Default for Desk {
    fn default() -> Desk {
        Desk {
            started: Instant::now(),
            shots: Mutex::new(vec![shot(64, 36, 1, 40)]),
            blind: false,
            rows: Mutex::default(),
            front: Mutex::new(vec![Window(1)]),
            ours: Mutex::default(),
            terminals: Mutex::default(),
            windows: Mutex::default(),
            controls: Mutex::default(),
            frame: Mutex::new(Area { left: 0, top: 0, right: 1920, bottom: 1080 }),
            refuses: Mutex::default(),
            meanwhile: Mutex::default(),
            busy: Mutex::default(),
            done: Mutex::default(),
            seen: Mutex::default(),
            noted: Mutex::default(),
            news: Condvar::new(),
        }
    }
}

/// A dark desktop with a bright window this many pixels wide.
pub fn window(wide: usize, number: u64) -> Shot {
    shaded(wide, number, 255)
}

pub fn shaded(wide: usize, number: u64, shade: u8) -> Shot {
    let is_window = |i: usize| (10..10 + wide).contains(&(i % 192)) && (20..90).contains(&(i / 192));
    let pixels = (0..192 * 108).flat_map(|i| [if is_window(i) { shade } else { 0 }; 4]).collect();
    Shot { image: Arc::new(Image::new(pixels, 192, 108)), left: 0, top: 0, number, at: 0.0 }
}

/// A picture of one colour.
pub fn shot(width: usize, height: usize, number: u64, shade: u8) -> Shot {
    let image = Arc::new(Image::new(vec![shade; width * height * 4], width, height));
    Shot { image, left: 0, top: 0, number, at: 0.0 }
}

pub fn label(text: &str, x: f64, y: f64, w: f64, h: f64) -> Label {
    Label { text: text.to_owned(), x, y, w, h }
}

fn first<T: Clone>(all: &Mutex<Vec<T>>) -> T {
    let mut all = lock(all);
    if all.len() > 1 { all.remove(0) } else { all[0].clone() }
}

impl Desk {
    pub fn around(self: &Arc<Desk>) -> Around {
        Around { bar: self.clone(), diary: self.clone(), rules: self.clone(), eyes: self.clone(), body: self.clone() }
    }

    fn does(&self, what: String) -> Result<(), No> {
        if let Some(no) = lock(&self.refuses).clone() {
            return Err(no);
        }
        lock(&self.done).push(what);
        Ok(())
    }

    pub fn done(&self) -> Vec<String> {
        std::mem::take(&mut lock(&self.done))
    }

    pub fn seen(&self) -> Vec<Command> {
        std::mem::take(&mut lock(&self.seen))
    }

    pub fn add(&self, command: Command) {
        lock(&self.seen).push(command);
        self.news.notify_all();
    }
}

impl Bar for Desk {
    fn send(&self, command: Command) {
        self.add(command);
    }
    fn act(&self, (x, y): (f64, f64), (w, h): (f64, f64), press: bool, kind: Kind) -> f64 {
        self.add(Command::Act { kind, x: Some(x), y: Some(y), w, h, press, glide: 0.0 });
        0.0
    }
}

impl Diary for Desk {
    fn begin(&self, _: &str, _: &str) -> String {
        "test".to_owned()
    }
    fn end(&self, _: &str, _: &str) {}
    fn start(&self, _: &str, service: &str, tool: &str, args: &Value) -> i64 {
        let fields: Vec<&String> = args.as_object().into_iter().flat_map(|args| args.keys()).collect();
        let mut noted = lock(&self.noted);
        noted.push(vec![json!(service), json!(tool), json!(fields)]);
        noted.len() as i64 - 1
    }
    fn finish(&self, action: i64, _: f64, status: &str, approved: bool, error: Option<&str>) {
        lock(&self.noted)[action as usize].extend([json!(status), json!(approved), json!(error)]);
    }
}

/// Only a few words of the real rules, which are in a crate of their own.
impl Rules for Desk {
    fn blocked(&self, _: &str, args: &Value) -> bool {
        args.to_string().contains("PowerShell")
    }
    fn sensitive(&self, tool: &str, args: &Value) -> bool {
        let words = ["label", "target_description", "element_query"].map(|name| args[name].to_string());
        args.get("review").is_some()
            || (tool == "window_control" && args["action"] == "close")
            || (tool == "type_text" && (args["press_enter"] == true || args["text"].to_string().contains("\\n")))
            || words.iter().any(|words| words.contains("Send") || words.contains("Delete"))
    }
    fn review_text(&self, _: &str, args: &Value) -> String {
        match (args["review"].as_str(), args["target"].as_str()) {
            (Some(effect), _) => effect.to_owned(),
            (_, Some(target)) => format!("Continue with “{target}”?"),
            _ => "Continue?".to_owned(),
        }
    }
}

impl Eyes for Desk {
    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }
    fn grab(&self) -> Result<Shot, String> {
        if self.blind {
            return Err("it is dark".to_owned());
        }
        Ok(Shot { at: self.now(), ..first(&self.shots) })
    }
    fn small(&self, shot: &Shot, _: usize) -> Image {
        Image::of(shot.view())
    }
    fn jpeg(&self, _: Picture, _: u8) -> Vec<u8> {
        b"picture".to_vec()
    }
    fn read(&self, _: &Shot) -> Rows {
        lock(&self.rows).clone()
    }
}

impl Body for Desk {
    fn turn(&self) -> Result<Box<dyn Any>, String> {
        lock(&self.busy).clone().map_or(Ok(Box::new(())), Err)
    }
    fn front_window(&self) -> Window {
        lock(&self.front)[0]
    }
    fn front_app(&self) -> Window {
        first(&self.front)
    }
    fn is_ours(&self, window: Window) -> bool {
        lock(&self.ours).contains(&window)
    }
    fn windows(&self) -> Vec<Listed> {
        lock(&self.windows).clone()
    }
    fn window_at(&self, _: i32, _: i32) -> Window {
        Window(1)
    }
    fn frame_of(&self, _: Window) -> Area {
        *lock(&self.frame)
    }
    fn is_terminal(&self, window: Window) -> bool {
        lock(&self.terminals).contains(&window)
    }
    fn main_screen(&self) -> Area {
        Area { left: 0, top: 0, right: 192, bottom: 108 }
    }
    fn window_control(&self, action: &str, _: Option<&str>) -> Value {
        json!({"ok": true, "action": action})
    }
    fn open(&self, target: &str) -> Opened {
        let error = || "There is no such app.".to_owned();
        match target.to_lowercase().as_str() {
            target @ ("slow" | "documents" | "short") => {
                lock(&self.done).push("slow".to_owned());
                std::thread::sleep(std::time::Duration::from_millis(if target == "short" { 500 } else { 3000 }));
                Opened { ok: true, opened: target.to_owned(), method: "exe".to_owned(), ..Default::default() }
            }
            "blocked" => Opened { denied: true, ..Default::default() },
            "" | "missing" | "settings" => Opened { error: error(), ..Default::default() },
            target => Opened { ok: true, opened: target.to_owned(), method: "exe".to_owned(), ..Default::default() },
        }
    }
    fn controls(&self, _: Window) -> Vec<Control> {
        lock(&self.controls).clone()
    }
    fn wait_turn(&self, _: Window) -> Result<(), No> {
        if let Some(change) = lock(&self.meanwhile).take() {
            change(self);
        }
        lock(&self.refuses).clone().map_or(Ok(()), Err)
    }
    fn click(&self, window: Window, x: i32, y: i32, button: &str, count: u32) -> Result<(), No> {
        self.does(format!("click {} {x} {y} {button} {count}", window.0))
    }
    fn write(&self, window: Window, text: &str) -> Result<(), No> {
        self.does(format!("write {} {text:?}", window.0))
    }
    fn press(&self, window: Window, keys: &[String]) -> Result<(), No> {
        self.does(format!("press {} {}", window.0, keys.join("+")))
    }
    fn way_along(&self, points: &[(f64, f64)], _: bool) -> Vec<Step> {
        points.iter().map(|(x, y)| (x.round_ties_even() as i32, y.round_ties_even() as i32, 0.0)).collect()
    }
    fn draw(&self, window: Window, way: &[Step]) -> Result<(), No> {
        self.does(format!("draw {} {:?}", window.0, way.iter().map(|(x, y, _)| (*x, *y)).collect::<Vec<_>>()))
    }
    fn scroll(&self, window: Window, x: i32, y: i32, direction: &str, amount: i32) -> Result<(), No> {
        self.does(format!("scroll {} {x} {y} {direction} {amount}", window.0))
    }
}
