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

#[test]
fn what_an_app_believes_while_the_person_holds_shift() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let app = App::start("Chrome_LightsuitTest", "Page", &[]);
    let theirs = App::start("LightsuitTheirs", "Their letter", &[]);
    raise_window(theirs.window);
    until("theirs is in front", || front_window() == theirs.window);
    let window = app.window;
    let thread = unsafe { GetWindowThreadProcessId(hwnd(window), None) };
    let click = || {
        post(window, WM_LBUTTONDOWN, 1);
        post(window, WM_LBUTTONUP, 0);
    };
    app.said();
    key(VK_SHIFT, true);
    ms(100);
    click();
    say(&format!("not joined: {:?}", app.said()));
    for (name, before, after) in [
        ("joined, believed, clicked", 0, 0),
        ("joined, asked once, believed, clicked", 1, 0),
        ("joined, asked 5 times, believed, clicked", 5, 0),
        ("joined, 50 ms, believed, clicked", 50, 0),
        ("joined, believed, asked 5 times, clicked", 0, 5),
        ("joined, asked 5 times, believed, asked 5 times, clicked", 5, 5),
    ] {
        for turn in 0..2 {
            share_keys(thread, true);
            if before == 50 {
                ms(50)
            } else {
                asked(window, before)
            }
            believe(&[]);
            asked(window, after);
            click();
            asked(window, 6);
            ms(30);
            believe(&[VK_SHIFT, VK_LSHIFT]);
            share_keys(thread, false);
            say(&format!("{name} ({turn}): {:?}", app.said()));
        }
    }
    // The same with a key that was pressed only now, and with one that is let go of meanwhile.
    for turn in 0..2 {
        key(VK_CONTROL, true);
        share_keys(thread, true);
        believe(&[]);
        click();
        asked(window, 6);
        ms(30);
        share_keys(thread, false);
        say(&format!("ctrl went down just before ({turn}): {:?}", app.said()));
        share_keys(thread, true);
        believe(&[]);
        key(VK_CONTROL, false);
        click();
        asked(window, 6);
        ms(30);
        share_keys(thread, false);
        say(&format!("ctrl came up meanwhile ({turn}): {:?}", app.said()));
    }
    key(VK_SHIFT, false);
    say(&format!("theirs heard: {:?}", theirs.said()));
}

#[test]
fn where_the_wheel_goes() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let mut routing = 99u32;
    let how = SYSTEM_PARAMETERS_INFO_ACTION(0x201C); // SPI_GETMOUSEWHEELROUTING
    let known = unsafe { SystemParametersInfoW(how, 0, Some((&raw mut routing).cast()), Default::default()) };
    say(&format!("wheel routing: {routing} {known:?}"));
    let app = App::start("LightsuitDraws", "Beside", &[]);
    let theirs = App::start("LightsuitTheirs", "Their letter", &[]);
    place_window(app.window, Some((620, 80)), Window::NONE);
    raise_window(theirs.window);
    until("theirs is in front", || front_window() == theirs.window);
    this_desktop();
    let size = |which| i64::from(unsafe { GetSystemMetrics(which) });
    let to = |x: i64, y: i64| MOUSEINPUT {
        dx: ((x * 65536 + size(SM_CXVIRTUALSCREEN) - 1) / size(SM_CXVIRTUALSCREEN)) as i32,
        dy: ((y * 65536 + size(SM_CYVIRTUALSCREEN) - 1) / size(SM_CYVIRTUALSCREEN)) as i32,
        dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
        ..Default::default()
    };
    let wheel = MOUSEINPUT { mouseData: -120i32 as u32, dwFlags: MOUSEEVENTF_WHEEL, ..Default::default() };
    let send = |all: &[MOUSEINPUT]| {
        let all: Vec<INPUT> =
            all.iter().map(|mi| INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: *mi } }).collect();
        unsafe { SendInput(&all, size_of::<INPUT>() as i32) }
    };
    send(&[to(300, 200)]);
    let heard = |name: &str| {
        ms(150);
        let only = |app: &App| {
            app.said().into_iter().filter(|line| line.contains("wheel") || line.contains("move")).collect::<Vec<_>>()
        };
        say(&format!("{name}: the window under it {:?}, theirs {:?}", only(&app), only(&theirs)));
    };
    heard("before");
    send(&[to(820, 230), wheel, to(300, 200)]);
    heard("there, wheel and back in one go");
    send(&[to(820, 230)]);
    send(&[wheel]);
    send(&[to(300, 200)]);
    heard("one after the other");
    send(&[to(820, 230), wheel]);
    ms(50);
    send(&[to(300, 200)]);
    heard("back after 50 ms");
    send(&[to(820, 230)]);
    ms(50);
    send(&[wheel]);
    ms(50);
    send(&[to(300, 200)]);
    heard("there for 50 ms before and after");
    raise_window(app.window);
    until("it is in front", || front_window() == app.window);
    send(&[to(820, 230), wheel, to(300, 200)]);
    heard("in front, in one go");
}

#[test]
fn how_long_a_menu_stays_open() {
    let Some(_turn) = a_desktop_for_us() else { return };
    for wait in [0, 0, 300] {
        let app = App::start("LightsuitTest", "Page", &[]);
        raise_window(app.window);
        until("it is in front", || front_window() == app.window);
        ms(wait);
        let menu = app.open_menu();
        let mut seen = vec![];
        for _ in 0..8 {
            seen.push((is_open(menu), outline_of(menu).corner(), title_of(front_window())));
            ms(30);
        }
        say(&format!("after {wait} ms: {seen:?} {:?}", app.said()));
        let own = unsafe { GetWindow(hwnd(menu), GW_OWNER) }.map(|owner| owner.0 as isize);
        say(&format!("its owner {own:?}, its root {:?}, the window {:?}", root_window(menu), app.window));
    }
}

#[test]
fn what_an_app_that_hangs_holds_up() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let timed = |name: &str, does: &dyn Fn()| {
        let app = App::start("Chrome_LightsuitTest", "Hangs", &[]);
        raise_window(app.window);
        until("it is in front", || front_window() == app.window);
        app.hang(2500);
        let began = std::time::Instant::now();
        HANGING.set(app.window.0);
        does();
        say(&format!("{name}: {} ms while an app hangs for 2500", began.elapsed().as_millis()));
    };
    let it = || HWND(HANGING.get() as _);
    let thread = || unsafe { GetWindowThreadProcessId(it(), None) };
    let look = || _ = unsafe { WindowFromPoint(POINT { x: 320, y: 230 }) };
    timed("WindowFromPoint", &look);
    timed("WindowFromPoint, joined", &|| {
        share_keys(thread(), true);
        look();
        share_keys(thread(), false);
    });
    timed("GetForegroundWindow, joined", &|| {
        share_keys(thread(), true);
        _ = unsafe { GetForegroundWindow() };
        share_keys(thread(), false);
    });
    timed("ShowWindow", &|| _ = unsafe { ShowWindow(it(), SW_MINIMIZE) });
    timed("ShowWindowAsync", &|| _ = unsafe { ShowWindowAsync(it(), SW_MINIMIZE) });
    timed("SetWindowPos", &|| {
        _ = unsafe { SetWindowPos(it(), None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) }
    });
    timed("GetWindowText", &|| _ = unsafe { GetWindowTextW(it(), &mut [0; 99]) });
    timed("SetForegroundWindow", &|| _ = unsafe { SetForegroundWindow(it()) });
}

thread_local!(static HANGING: std::cell::Cell<isize> = const { std::cell::Cell::new(0) });
