// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Asks Windows some questions that no documentation answers. It only writes down the answers.
#![cfg(windows)]

#[path = "../../windows/tests/app/mod.rs"]
mod app;

use std::io::Write;
use std::thread::sleep;
use std::time::Duration;

use app::{App, a_desktop_for_us, until};
use lightsuit_windows::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::SetCursorPos;

#[test]
fn an_app() {
    app::run_if_it_is_the_app();
}

fn say(what: &str) {
    std::io::stdout().write_all(format!("PROBE {what}\n").as_bytes()).unwrap();
}

fn ms(n: u64) {
    sleep(Duration::from_millis(n));
}

struct NoControls;

impl lightsuit_hands::Controls for NoControls {
    fn press(&self, _: Window, _: i32, _: i32, _double: bool, _heard: bool) -> Result<String, String> {
        Ok(String::new())
    }
    fn write(&self, _: Window, _: i32, _: i32, _text: &str) -> Result<bool, String> {
        Ok(false)
    }
}

#[test]
fn where_the_wheel_goes() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let app = App::start("LightsuitDraws", "Beside", &[]);
    place_window(app.window, Some((620, 80)), Window::NONE);
    let theirs = App::start("LightsuitTheirs", "Their letter", &[]);
    raise_window(theirs.window);
    until("theirs is in front", || front_window() == theirs.window);
    let watch = lightsuit_hands::HumanWatch::new(Box::new(|| ()));
    let hands = lightsuit_hands::Hands::new(watch, std::sync::Arc::new(NoControls), Box::new(|| false));
    let heard = |name: &str| {
        ms(200);
        say(&format!("wheel, {name}: under it {:?}, theirs {:?}", app.said(), theirs.said()));
    };
    let button = |down: bool| {
        let flags = if down { MOUSEEVENTF_LEFTDOWN } else { MOUSEEVENTF_LEFTUP };
        let mi = MOUSEINPUT { dwFlags: flags, ..Default::default() };
        unsafe { SendInput(&[INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } }], size_of::<INPUT>() as i32) };
    };
    for (name, clicks, wait, points) in [
        ("they only pointed", false, 0, true),
        ("right after they clicked", true, 0, false),
        ("after they clicked and pointed", true, 0, true),
        ("300 ms after they clicked and pointed", true, 300, true),
        ("1200 ms after they clicked and pointed", true, 1200, true),
    ] {
        for turn in 0..2 {
            unsafe { SetCursorPos(320, 230) }.unwrap();
            if clicks {
                button(true);
                button(false);
                theirs.says("up");
            }
            if points {
                unsafe { SetCursorPos(300, 200) }.unwrap();
            }
            ms(wait);
            heard(&format!("{name} ({turn}), before"));
            let way = hands.scroll(app.window, 820, 230, "down", 2);
            heard(&format!("{name} ({turn}), {way:?}"));
        }
    }
}

/// A menu of Qt, such as in VLC or OBS. Whether a click could find it.
#[test]
fn what_the_menus_of_qt_are_called() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let script = "
import sys
from PySide6.QtCore import QPoint
from PySide6.QtWidgets import QApplication, QMainWindow, QMenu
app = QApplication([])
main = QMainWindow()
main.setWindowTitle('Some app with Qt')
main.setGeometry(100, 100, 500, 400)
main.show()
menu = QMenu(main)
menu.addAction('The first line')
menu.popup(QPoint(200, 200))
print(int(main.winId()), int(menu.winId()), flush=True)
app.exec()
";
    let python = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.venv/Scripts/python.exe");
    let start = std::process::Command::new(python).args(["-c", script]).stdout(std::process::Stdio::piped()).spawn();
    let Ok(mut it) = start else { return say("there is no Python here") };
    let mut line = String::new();
    let _ = std::io::BufRead::read_line(&mut std::io::BufReader::new(it.stdout.take().unwrap()), &mut line);
    ms(1500);
    let windows: Vec<Window> = line.split_whitespace().map(|n| Window(n.parse().unwrap())).collect();
    if let [main, menu] = windows[..] {
        let place = outline_of(menu);
        let (x, y) = ((place.left + place.right) as f64 / 2.0, (place.top + place.bottom) as f64 / 2.0);
        say(&format!("Qt: {:?} {:?}, its menu {:?} {:?} at {place:?}", main, class_of(main), menu, class_of(menu)));
        say(&format!(
            "Qt: part_at {:?}, menus_of {:?}, window_at {:?}",
            part_at(main, x, y),
            menus_of(main),
            window_at(x, y)
        ));
    } else {
        say(&format!("Qt did not start: {line:?}"));
    }
    let _ = it.kill();
}
