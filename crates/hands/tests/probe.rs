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

/// Right after a window has come out from under another one.
#[test]
fn where_the_wheel_goes() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let app = App::start("LightsuitDraws", "Beside", &[]);
    let theirs = App::start("LightsuitTheirs", "Their letter", &[]);
    raise_window(theirs.window);
    until("theirs is in front", || front_window() == theirs.window);
    let watch = lightsuit_hands::HumanWatch::new(Box::new(|| ()));
    let hands = lightsuit_hands::Hands::new(watch.clone(), std::sync::Arc::new(NoControls), Box::new(|| false));
    let button = |down: bool| {
        let flags = if down { MOUSEEVENTF_LEFTDOWN } else { MOUSEEVENTF_LEFTUP };
        let mi = MOUSEINPUT { dwFlags: flags, ..Default::default() };
        unsafe { SendInput(&[INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } }], size_of::<INPUT>() as i32) };
    };
    let only = |of: &App, what: &str| {
        let lines = of.said().into_iter().filter(|line| line.starts_with(what));
        lines.map(|line| line.split(' ').take(3).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>()
    };
    let middle = |window: Window| {
        let area = outline_of(window);
        ((area.left + area.right) / 2, (area.top + area.bottom) / 2)
    };
    // How it comes out from under theirs.
    for how in ["moved", "moved and theirs raised", "on top", "on top there", "raised", "by the hands"] {
        for (clicked, wait) in [(false, 0), (false, 50), (false, 500), (true, 0)] {
            if clicked && how == "by the hands" {
                continue; // the person would be busy then, and it stays where it is
            }
            for turn in 0..2 {
                place_window(app.window, Some((100, 100)), Window::NONE);
                for window in [app.window, theirs.window] {
                    raise_window(window);
                    until("it is in front", || front_window() == window);
                }
                until("it is covered", || !is_visible_at(app.window, 300.0, 230.0));
                unsafe { SetCursorPos(320, 230) }.unwrap();
                if clicked {
                    button(true);
                    button(false);
                    theirs.says("up");
                    until("it is known", || watch.last_used().0 == theirs.window);
                } else if how == "by the hands" {
                    until("nobody is busy", || watch.last_used().1 > 10.5);
                }
                ms(100);
                match how {
                    "moved" => place_window(app.window, Some((620, 80)), Window::NONE),
                    "moved and theirs raised" => {
                        place_window(app.window, Some((620, 80)), Window::NONE);
                        raise_window(theirs.window);
                    }
                    "on top" => {
                        place_window(app.window, Some((620, 80)), ON_TOP);
                        place_window(app.window, None, NOT_ON_TOP);
                    }
                    "on top there" => {
                        place_window(app.window, None, ON_TOP);
                        place_window(app.window, None, NOT_ON_TOP);
                    }
                    "raised" => raise_window(app.window),
                    _ => {}
                }
                let (x, y) = middle(app.window);
                unsafe { SetCursorPos(180, 330) }.unwrap();
                ms(wait);
                app.said();
                theirs.said();
                let mut line = format!("wheel, {how}, clicked {clicked}, {wait} ms, turn {turn}:");
                for one in ["first", "second", "click"] {
                    let there = window_at(x as f64, y as f64) == app.window;
                    let (way, what) = match one {
                        "click" => (hands.click(app.window, x, y, "left", 1), "down"),
                        _ => (hands.scroll(app.window, x, y, "down", 2), "wheel"),
                    };
                    ms(120);
                    let way = way.map_or_else(|no| no.to_string().chars().take(25).collect(), |way| format!("{way:?}"));
                    line +=
                        &format!(" {one} {way} {there} it {:?} theirs {:?};", only(&app, what), only(&theirs, what));
                }
                say(&line);
            }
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
            "Qt: root {:?}, main {:?}, stands alone {}, open {}, of the same program {}",
            root_window(menu),
            main_window(menu),
            stands_alone(menu),
            is_open(menu),
            program_of(menu) == program_of(main)
        ));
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
