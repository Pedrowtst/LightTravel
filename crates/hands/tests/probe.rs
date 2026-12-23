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
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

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

fn key(key: VIRTUAL_KEY, down: bool) {
    let flags = if down { Default::default() } else { KEYEVENTF_KEYUP };
    let ki = KEYBDINPUT { wVk: key, dwFlags: flags, ..Default::default() };
    unsafe { SendInput(&[INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }], size_of::<INPUT>() as i32) };
}

fn hwnd(window: Window) -> HWND {
    HWND(window.0 as _)
}

fn post(window: Window, message: u32, what: usize) {
    unsafe { PostMessageW(Some(hwnd(window)), message, WPARAM(what), LPARAM(30 << 16 | 40)) }.unwrap();
}

fn believe(held: &[VIRTUAL_KEY]) {
    let mut table = [0u8; 256];
    unsafe { GetKeyboardState(&mut table) }.unwrap();
    for one in [VK_SHIFT, VK_LSHIFT, VK_RSHIFT, VK_CONTROL, VK_MENU, VK_LBUTTON] {
        table[one.0 as usize] = if held.contains(&one) { 0x80 } else { 0 };
    }
    unsafe { SetKeyboardState(&table) }.unwrap();
}

/// The app answers between two messages.
fn asked(window: Window, times: usize) {
    for _ in 0..times {
        unsafe { SendMessageTimeoutW(hwnd(window), WM_NULL, WPARAM(0), LPARAM(0), SMTO_NORMAL, 500, None) };
    }
}

fn share_keys(thread: u32, share: bool) -> bool {
    unsafe { AttachThreadInput(GetCurrentThreadId(), thread, share) }.as_bool()
}

/// The person has let go of ctrl right before a click, and no thread is joined.
#[test]
fn what_an_app_believes_right_after_a_key_came_up() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let app = App::start("Chrome_LightsuitTest", "Page", &[]);
    let theirs = App::start("LightsuitTheirs", "Their letter", &[]);
    raise_window(theirs.window);
    until("theirs is in front", || front_window() == theirs.window);
    let (mut plain, mut held) = (0, 0);
    for _ in 0..25 {
        key(VK_CONTROL, true);
        ms(5);
        post(app.window, WM_LBUTTONDOWN, 1); // so that it knows of the key
        app.says("down");
        key(VK_CONTROL, false);
        post(app.window, WM_LBUTTONDOWN, 1);
        if app.says("down").ends_with("[]") { plain += 1 } else { held += 1 }
    }
    say(&format!("right after a key came up, not joined: plain {plain}, with ctrl {held}"));
}

/// The person presses ctrl right before each of these clicks, which have to be plain ones.
#[test]
fn how_often_an_app_has_to_be_asked() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let app = App::start("Chrome_LightsuitTest", "Page", &[]);
    let theirs = App::start("LightsuitTheirs", "Their letter", &[]);
    raise_window(theirs.window);
    until("theirs is in front", || front_window() == theirs.window);
    let window = app.window;
    let thread = unsafe { GetWindowThreadProcessId(hwnd(window), None) };
    app.said();
    // 101 and more: our own thread asks Windows for a key instead, and the app is not asked at all.
    for (times, pause) in [(0, 0), (1, 0), (2, 0), (3, 0), (4, 4), (101, 0), (102, 0), (103, 0), (104, 0)] {
        let (mut plain, mut held) = (0, 0);
        for turn in 0..25 {
            let shortcut = turn % 5 == 4; // then only ctrl is to be believed, and the person has just let go of it
            key(VK_CONTROL, true);
            if shortcut {
                key(VK_CONTROL, false);
            }
            share_keys(thread, true);
            match times {
                101 => _ = unsafe { GetKeyState(0xE8) },
                102 => _ = unsafe { GetKeyState(VK_CONTROL.0 as i32) },
                103 => _ = unsafe { GetKeyboardState(&mut [0; 256]) },
                104 => _ = unsafe { PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE) },
                _ => {
                    for _ in 0..times {
                        asked(window, 1);
                        ms(pause);
                    }
                }
            }
            believe(if shortcut { &[VK_CONTROL] } else { &[] });
            post(window, WM_LBUTTONDOWN, 1);
            post(window, WM_LBUTTONUP, 0);
            asked(window, 6);
            ms(5);
            share_keys(thread, false);
            key(VK_CONTROL, false);
            let wanted = if shortcut { "[ctrl]" } else { "[]" };
            let line = app.says("down");
            if line.ends_with(wanted) { plain += 1 } else { held += 1 }
        }
        say(&format!("asked {times} times with {pause} ms between: right {plain}, wrong {held}"));
    }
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
