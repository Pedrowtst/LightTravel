// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The real bar, desktop and rules, for what around.rs asks of them. It only passes on.

use std::any::Any;
use std::sync::Arc;
use std::time::Duration;

use lightsuit_bar::talk::{Command, Kind};
use lightsuit_eyes::{Control, Reader, Screen, Shot};
use lightsuit_hands::{No, Opened, Step};
use lightsuit_host::{Audit, Desk, Overlay};
use lightsuit_settings::Settings;
use lightsuit_sight::{Image, Picture};
use lightsuit_windows::{self as windows, Area, Listed, Window};
use serde_json::Value;

use crate::around::{Around, Bar, Body, Diary, Eyes, Rows, Rules};

const READING: Duration = Duration::from_millis(500); // the controls of a window that answers slowly are left out

struct Real {
    overlay: Arc<Overlay>,
    desk: Arc<Desk>,
    audit: Audit,
    screen: Screen,
    reader: Reader,
}

pub fn around(settings: &Settings, overlay: Arc<Overlay>, desk: Arc<Desk>) -> Around {
    let (audit, screen, reader) = (Audit::open(settings), Screen::new(), Reader::new());
    let real = Arc::new(Real { overlay, desk, audit, screen, reader });
    Around { bar: real.clone(), diary: real.clone(), rules: real.clone(), eyes: real.clone(), body: real }
}

impl Bar for Real {
    fn send(&self, command: Command) {
        self.overlay.send(command);
    }
    fn act(&self, at: (f64, f64), size: (f64, f64), press: bool, kind: Kind) -> f64 {
        self.overlay.act(Some(at), size, press, kind)
    }
}

impl Diary for Real {
    fn begin(&self, live_model: &str, grounding_model: &str) -> String {
        self.audit.session(live_model, grounding_model)
    }
    fn end(&self, session: &str, status: &str) {
        self.audit.end(session, status);
    }
    fn start(&self, session: &str, service: &str, tool: &str, args: &Value) -> i64 {
        self.audit.start(session, service, tool, args)
    }
    fn finish(&self, action: i64, milliseconds: f64, status: &str, approved: bool, error: Option<&str>) {
        self.audit.finish(action, milliseconds, status, approved, error);
    }
}

impl Rules for Real {
    fn blocked(&self, tool: &str, args: &Value) -> bool {
        lightsuit_policy::blocked(tool, args)
    }
    fn sensitive(&self, tool: &str, args: &Value) -> bool {
        lightsuit_policy::sensitive(tool, args)
    }
    fn review_text(&self, tool: &str, args: &Value) -> String {
        lightsuit_policy::review_text(tool, args)
    }
}

impl Eyes for Real {
    fn now(&self) -> f64 {
        lightsuit_eyes::now()
    }
    fn grab(&self) -> Result<Shot, String> {
        self.screen.grab().map_err(|unseen| unseen.text)
    }
    fn small(&self, shot: &Shot, most_wide: usize) -> Image {
        shot.small(most_wide)
    }
    fn jpeg(&self, picture: Picture, quality: u8) -> Vec<u8> {
        lightsuit_eyes::jpeg(picture, quality)
    }
    fn read(&self, shot: &Shot) -> Rows {
        lightsuit_eyes::read_labels(shot.view()).unwrap_or_default()
    }
}

impl Body for Real {
    fn turn(&self) -> Result<Box<dyn Any>, String> {
        self.desk.turn("Gemini").map(|turn| Box::new(turn) as Box<dyn Any>).map_err(|halt| halt.0)
    }
    fn front_window(&self) -> Window {
        windows::front_window()
    }
    fn front_app(&self) -> Window {
        windows::front_app()
    }
    fn is_ours(&self, window: Window) -> bool {
        windows::is_ours(window)
    }
    fn windows(&self) -> Vec<Listed> {
        windows::list_top_windows()
    }
    fn window_at(&self, x: i32, y: i32) -> Window {
        windows::window_at(x.into(), y.into())
    }
    fn frame_of(&self, window: Window) -> Area {
        windows::frame_of(window)
    }
    fn is_terminal(&self, window: Window) -> bool {
        windows::is_terminal(window, true)
    }
    fn main_screen(&self) -> Area {
        // Windows counts the pixels of the desktop from its upper left corner.
        let screens = windows::screens();
        let main = screens.iter().find(|(all, _)| (all.left, all.top) == (0, 0)).or(screens.first());
        main.map_or(Area::default(), |(all, _)| *all)
    }
    fn window_control(&self, action: &str, title: Option<&str>) -> Value {
        windows::window_control(action, title)
    }
    fn open(&self, target: &str) -> Opened {
        lightsuit_hands::open_app_or_url(target, false)
    }
    fn controls(&self, window: Window) -> Vec<Control> {
        self.reader.controls(window, READING)
    }
    fn wait_turn(&self, window: Window) -> Result<(), No> {
        self.desk.hands().wait_turn(window)
    }
    fn click(&self, window: Window, x: i32, y: i32, button: &str, count: u32) -> Result<(), No> {
        self.desk.hands().click(window, x, y, button, count).map(|_| ())
    }
    fn write(&self, window: Window, text: &str) -> Result<(), No> {
        self.desk.hands().write(window, text).map(|_| ())
    }
    fn press(&self, window: Window, keys: &[String]) -> Result<(), No> {
        self.desk.hands().press(window, keys).map(|_| ())
    }
    fn way_along(&self, points: &[(f64, f64)], curve: bool) -> Vec<Step> {
        lightsuit_hands::way_along(points, curve)
    }
    fn draw(&self, window: Window, way: &[Step]) -> Result<(), No> {
        self.desk.hands().draw(window, way, &mut |_, _| {}).map(|_| ())
    }
    fn scroll(&self, window: Window, x: i32, y: i32, direction: &str, amount: i32) -> Result<(), No> {
        self.desk.hands().scroll(window, x, y, direction, amount).map(|_| ())
    }
}
