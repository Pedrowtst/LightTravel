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

/// A window has just come forward and shows. How long until the real mouse reaches it?
#[test]
fn how_long_until_the_mouse_reaches_a_window() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let app = App::start("LightsuitDraws", "Beside", &[]);
    let theirs = App::start("LightsuitTheirs", "Their letter", &[]);
    let watch = lightsuit_hands::HumanWatch::new(Box::new(|| ()));
    let hands = lightsuit_hands::Hands::new(watch, std::sync::Arc::new(NoControls), Box::new(|| false));
    unsafe { SetCursorPos(180, 330) }.unwrap();
    let began = std::time::Instant::now();
    // Below 0: so many times DwmFlush instead of milliseconds.
    for wait in [0, 5, 10, 15, 20, 30, 40, 60, 90, -1, -2, -3] {
        for what in ["wheel", "down"] {
            let (mut it, mut they, mut slow) = (0, 0, 0.0_f64);
            for _ in 0..5 {
                raise_window(theirs.window);
                until("theirs is in front", || front_window() == theirs.window);
                app.said();
                theirs.said();
                raise_window(app.window);
                while window_at(320.0, 230.0) != app.window || front_window() != app.window {
                    std::thread::yield_now();
                }
                let since = std::time::Instant::now();
                match wait {
                    0 => {}
                    1.. => ms(wait as u64),
                    _ => (0..-wait).for_each(|_| _ = unsafe { windows::Win32::Graphics::Dwm::DwmFlush() }),
                }
                slow = slow.max(since.elapsed().as_secs_f64() * 1e3);
                match what {
                    "wheel" => hands.scroll(app.window, 320, 230, "down", 1),
                    _ => hands.click(app.window, 320, 230, "left", 1),
                }
                .unwrap();
                it += app.said().iter().any(|line| line.starts_with(what)) as i32;
                they += theirs.said().iter().any(|line| line.starts_with(what)) as i32;
            }
            say(&format!("after {wait:>3} (at most {slow:.1} ms): {what} arrived {it} of 5, in theirs {they}"));
        }
    }
    say(&format!("it took {:.0} s", began.elapsed().as_secs_f64()));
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
