// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The hands with real windows, a real mouse and a real keyboard, on GitHub's machine. Nobody works there, so the person
//! is played: their clicks and keys are those without LightTravel's mark.
#![cfg(windows)]

#[path = "../../windows/tests/app/mod.rs"]
mod app;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::thread::sleep;
use std::time::{Duration, Instant};

use app::{App, a_desktop_for_us, until};
use lighttravel_hands::*;
use lighttravel_windows::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[test]
fn an_app() {
    app::run_if_it_is_the_app();
}

/// A LightTravel that falls over while it holds a real key.
#[test]
fn it_falls_over() {
    let Ok(window) = std::env::var("LIGHTTRAVEL_FALLS_OVER") else { return };
    let work = Work::new();
    work.hands.hold(Window(window.parse().unwrap()), &keys("right")).unwrap();
    until("the key is down", || is_down(VK_RIGHT));
    std::mem::forget(work); // so that nobody lets go of it in an orderly way
    panic!("as it is meant to be");
}

// --- the person --------------------------------------------------------------------------------

fn person(events: &[INPUT]) {
    assert_eq!(unsafe { SendInput(events, size_of::<INPUT>() as i32) } as usize, events.len());
}

fn their_key(key: VIRTUAL_KEY, down: bool) {
    let flags = if down { Default::default() } else { KEYEVENTF_KEYUP };
    let ki = KEYBDINPUT { wVk: key, dwFlags: flags, ..Default::default() };
    person(&[INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }]);
}

fn their_button(down: bool) {
    let flags = if down { MOUSEEVENTF_LEFTDOWN } else { MOUSEEVENTF_LEFTUP };
    let mi = MOUSEINPUT { dwFlags: flags, ..Default::default() };
    person(&[INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } }]);
}

fn they_point_at((x, y): (i32, i32)) {
    unsafe { SetCursorPos(x, y) }.unwrap();
}

fn pointer() -> (i32, i32) {
    let mut at = POINT::default();
    unsafe { GetCursorPos(&mut at) }.unwrap();
    (at.x, at.y)
}

fn is_down(key: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(key.0 as i32) < 0 }
}

// --- the hands ---------------------------------------------------------------------------------

/// These tests are about the mouse and the keyboard. Controls are the business of the eyes.
struct NoControls;

impl Controls for NoControls {
    fn press(&self, _: Window, _: i32, _: i32, _double: bool, _heard: bool) -> Result<String, String> {
        Ok(String::new())
    }
    fn write(&self, _: Window, _: i32, _: i32, _text: &str) -> Result<bool, String> {
        Ok(false)
    }
}

struct Work {
    hands: Hands,
    watch: Arc<HumanWatch>,
    stop: Arc<AtomicBool>,
    escapes: Arc<AtomicUsize>,
}

impl Work {
    fn new() -> Work {
        front_window(); // from here on, this thread counts in pixels
        let (stop, escapes) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
        let (is_stopped, count) = (stop.clone(), escapes.clone());
        let watch = HumanWatch::new(Box::new(move || _ = count.fetch_add(1, SeqCst)));
        let hands = Hands::new(watch.clone(), Arc::new(NoControls), Box::new(move || is_stopped.load(SeqCst)));
        Work { hands, watch, stop, escapes }
    }
}

fn middle(window: Window) -> (i32, i32) {
    let area = outline_of(window);
    ((area.left + area.right) / 2, (area.top + area.bottom) / 2)
}

/// The person works in this one, which covers everything of the other apps.
fn their_window() -> App {
    let app = App::start("LightTravelTheirs", "Their letter", &[]);
    raise_window(app.window);
    until("their window is in front", || front_window() == app.window);
    app
}

fn keys(names: &str) -> Vec<String> {
    names.split('+').map(str::to_owned).collect()
}

/// What a control has in it, also in another program.
fn text_in(window: Window) -> String {
    let (mut text, mut length) = ([0u16; 4096], 0);
    let place = LPARAM(text.as_mut_ptr() as isize);
    unsafe {
        SendMessageTimeoutW(HWND(window.0 as _), WM_GETTEXT, WPARAM(4096), place, SMTO_NORMAL, 5000, Some(&mut length))
    };
    String::from_utf16_lossy(&text[..length])
}

#[test]
fn a_click_in_a_covered_window_takes_nothing_from_the_person() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let app = App::start("Chrome_LightTravelTest", "Page", &[]);
    let (theirs, work) = (their_window(), Work::new());
    they_point_at((700, 500));
    let (x, y) = middle(app.window);
    assert_eq!(visible_share(app.window), 0.0);
    assert_eq!(work.hands.click(app.window, x, y, "left", 2), Ok(Way::Message));
    let place = app.says("down").split(' ').nth(2).unwrap().to_owned();
    assert_eq!(app.says("up"), format!("up 0x0 {place} []"));
    assert_eq!(app.says("again"), format!("again 0x1 {place} []"));
    assert_eq!(work.hands.click(app.window, x, y, "right", 1), Ok(Way::Message));
    app.says("right up");
    assert_eq!((front_window(), pointer()), (theirs.window, (700, 500)));
    assert!(!theirs.said().iter().any(|line| line.starts_with("down") || line.starts_with("up")));
    assert_eq!(work.watch.last_used().0, Window::NONE, "and none of it was the person");
}

#[test]
fn it_writes_into_a_classic_field_behind_their_window() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let app = App::start("LightTravelTest", "Form", &["Edit:128", "Button"]);
    let (theirs, work) = (their_window(), Work::new());
    let (window, field) = (app.window, app.parts[0]);
    let (x, y) = middle(field);
    assert_eq!(work.hands.click(window, x, y, "left", 1), Ok(Way::Message));
    until("the caret is in the field", || caret_of(window).is_some());
    assert_eq!(work.hands.write(window, "Olá Peter Müller 🙂"), Ok(Way::Message));
    assert_eq!(text_in(field), "Olá Peter Müller 🙂");
    // With shift, as only this app believes it: everything up to the beginning is marked, and then replaced.
    assert_eq!(work.hands.press(window, &keys("shift+home")), Ok(Way::Message));
    assert_eq!(work.hands.write(window, "Lisbon"), Ok(Way::Message));
    assert_eq!(text_in(field), "Lisbon");
    assert_eq!(work.hands.press(window, &keys("backspace")), Ok(Way::Message));
    assert_eq!(text_in(field), "Lisbo");
    let long = "All of it arrives. ".repeat(100);
    work.hands.press(window, &keys("shift+home")).unwrap();
    work.hands.write(window, &long).unwrap();
    assert_eq!(text_in(field), long);
    let (x, y) = middle(app.parts[1]);
    assert_eq!(work.hands.click(window, x, y, "left", 1), Ok(Way::Message));
    app.says("command");
    assert_eq!(front_window(), theirs.window);
    assert!(!is_down(VK_SHIFT) && !is_down(VK_HOME));
}

#[test]
fn what_the_person_holds_changes_nothing_there() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let app = App::start("Chrome_LightTravelTest", "Page", &[]);
    let (_theirs, work) = (their_window(), Work::new());
    let (x, y) = middle(app.window);
    their_key(VK_SHIFT, true);
    until("shift is down", || is_down(VK_SHIFT));
    let clicked = work.hands.click(app.window, x, y, "left", 1);
    let pressed = work.hands.press(app.window, &keys("w"));
    let still = is_down(VK_SHIFT);
    their_key(VK_SHIFT, false);
    assert_eq!((clicked, pressed, still), (Ok(Way::Message), Ok(Way::Message), true));
    let said = app.said();
    let is_plain = |beginning: &str| said.iter().any(|line| line.starts_with(beginning) && line.ends_with("[]"));
    assert!(is_plain("down"), "it is a plain click: {said:?}");
    assert!(is_plain("key 0x57"), "and a small letter: {said:?}");
    for _ in 0..5 {
        their_key(VK_CONTROL, true); // right before
        assert_eq!(work.hands.click(app.window, x, y, "left", 1), Ok(Way::Message));
        their_key(VK_CONTROL, false);
        assert!(app.says("down").ends_with("[]"));
        assert_eq!(work.hands.press(app.window, &keys("ctrl+s")), Ok(Way::Message));
        assert!(app.says("key 0x53").ends_with("[ctrl]"), "they have let go of it, and the AI has not");
        assert_eq!(work.hands.click(app.window, x, y, "left", 1), Ok(Way::Message));
        assert!(app.says("down").ends_with("[]"));
    }
}

#[test]
fn a_key_lasts_for_some_pictures_and_repeats_while_it_is_held() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let app = App::start("Chrome_LightTravelTest", "Game", &[]);
    let (_theirs, work) = (their_window(), Work::new());
    let began = Instant::now();
    assert_eq!(work.hands.press(app.window, &keys("left")), Ok(Way::Message));
    assert!(began.elapsed() >= Duration::from_millis(39), "{:?}", began.elapsed());
    app.says("key 0x25");
    app.says("key up 0x25");
    work.hands.hold_for(app.window, &keys("right"), 1.0).unwrap();
    let said = app.said();
    let downs = said.iter().filter(|line| line.starts_with("key 0x27")).count();
    assert!((8..=16).contains(&downs), "{said:?}");
    assert!(said.last().unwrap().starts_with("key up 0x27"), "{said:?}");
}

#[test]
fn a_line_with_the_button_down_all_along() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let app = App::start("Chrome_LightTravelTest", "Paper", &[]);
    let (theirs, work) = (their_window(), Work::new());
    they_point_at((900, 600));
    let (x, y) = middle(app.window);
    let (x, y) = (x as f64, y as f64);
    let way = way_along(&[(x - 60.0, y - 40.0), (x + 60.0, y - 40.0), (x, y + 40.0)], false);
    let mut seen = 0;
    assert_eq!(work.hands.draw(app.window, &way, &mut |_, _| seen += 1), Ok(Way::Message));
    assert_eq!(seen, way.len() - 1);
    let said = app.said();
    let down = said.iter().position(|line| line.starts_with("down")).expect("it never heard of it");
    let up = said.iter().position(|line| line.starts_with("up")).expect("the button stays down");
    let moves: Vec<_> = said[down + 1..up].iter().filter(|line| line.starts_with("move 0x1")).collect();
    assert_eq!(moves.len(), way.len() - 1, "{said:?}");
    assert!(moves.iter().all(|line| line.ends_with("[left]")), "an app that asks Windows hears the same: {moves:?}");
    assert!(said[up].ends_with("[]"), "{}", said[up]);
    assert_eq!((front_window(), pointer()), (theirs.window, (900, 600)));
}

#[test]
fn the_real_mouse_is_only_borrowed() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let app = App::start("LightTravelDraws", "It draws everything itself", &[]);
    let (theirs, work) = (their_window(), Work::new());
    let (x, y) = middle(app.window);
    // The person is at work in a window that covers it.
    they_point_at(middle(theirs.window));
    their_button(true);
    their_button(false);
    theirs.says("up");
    until("LightTravel has noticed the person", || work.watch.last_used().0 == theirs.window);
    let no = work.hands.click(app.window, x, y, "left", 1).unwrap_err().to_string();
    assert!(no.starts_with("“It draws everything itself” is behind “Their letter” there"), "{no}");
    // Now beside it.
    place_window(app.window, Some((620, 80)), Window::NONE);
    raise_window(theirs.window);
    let (x, y) = middle(app.window);
    they_point_at((300, 200));
    assert_eq!(work.hands.click(app.window, x, y, "left", 1), Ok(Way::Real));
    app.says("down 0x1");
    app.says("up 0x0");
    assert_eq!(pointer(), (300, 200));
    until("their window is in front again", || front_window() == theirs.window);
    assert_eq!(work.hands.drag(app.window, (x - 50, y), app.window, (x + 50, y)), Ok(Way::Real));
    app.says("down 0x1");
    app.says("up 0x0");
    assert_eq!(pointer(), (300, 200));
    until("their window is in front again", || front_window() == theirs.window);
    assert!(!is_down(VK_LBUTTON));
    assert_eq!(work.watch.last_used().0, theirs.window, "and none of it was the person");
}

#[test]
fn the_real_wheel_turns_what_is_under_it() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let app = App::start("LightTravelDraws", "It draws everything itself", &[]);
    place_window(app.window, Some((620, 80)), Window::NONE);
    let (theirs, work) = (their_window(), Work::new());
    let (x, y) = middle(app.window);
    they_point_at((300, 200));
    assert_eq!(work.hands.scroll(app.window, x, y, "down", 2), Ok(Way::Real));
    assert_eq!(app.says("wheel").split(' ').nth(1), Some("0xff100000"));
    assert_eq!(pointer(), (300, 200));
    assert!(!theirs.said().iter().any(|line| line.starts_with("wheel")));
    // Under theirs it has to come forward first. In the first moment after that, Windows gives the wheel to nobody, but a
    // click arrives. Each one has a place of its own, or Windows would make a double click of two.
    place_window(app.window, Some((100, 100)), Window::NONE);
    let (x, y) = middle(app.window);
    for i in 0..3 {
        for what in ["wheel", "down"] {
            raise_window(theirs.window);
            until("theirs is in front", || front_window() == theirs.window);
            app.said();
            let done = match what {
                "wheel" => work.hands.scroll(app.window, x, y, "down", 1),
                _ => work.hands.click(app.window, x + 20 * i, y, "left", 1),
            };
            assert_eq!(done, Ok(Way::Real));
            app.says(what);
        }
    }
    assert!(!theirs.said().iter().any(|line| line.starts_with("wheel") || line.starts_with("down")));
}

#[test]
fn real_keys_go_only_to_the_window_in_front() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let app = App::start("LightTravelDraws", "Game", &[]);
    let (theirs, work) = (their_window(), Work::new());
    let no = work.hands.hold(app.window, &keys("left")).unwrap_err().to_string();
    assert_eq!(no, "“Game” only takes real keys, so its window has to be in front. Use focus first.");
    assert_eq!(work.hands.write(app.window, "Hi 🙂"), Ok(Way::Real));
    for unit in "Hi 🙂".encode_utf16() {
        app.says(&format!("char {unit:#x}"));
    }
    raise_window(app.window);
    until("the game is in front", || front_window() == app.window);
    assert_eq!(work.hands.tap(app.window, &keys("left")), Ok(Way::Real));
    app.says("key 0x25");
    app.says("key up 0x25");
    work.hands.hold(app.window, &keys("right")).unwrap();
    until("the key is down", || is_down(VK_RIGHT));
    raise_window(theirs.window);
    until("theirs is in front", || front_window() == theirs.window);
    let no = work.hands.keep().unwrap_err().to_string();
    assert_eq!(no, "“Game” only takes real keys, and it is no longer in front.");
    until("the key is up", || !is_down(VK_RIGHT));
}

#[test]
fn a_real_key_comes_up_even_when_lighttravel_falls_over() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let app = App::start("LightTravelDraws", "Game", &[]);
    raise_window(app.window);
    until("the game is in front", || front_window() == app.window);
    let it = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "it_falls_over"])
        .env("LIGHTTRAVEL_FALLS_OVER", app.window.0.to_string())
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&it.stdout);
    assert!(!it.status.success() && said.contains("as it is meant to be"), "{said}");
    app.says("key 0x27");
    app.says("key up 0x27");
    assert!(!is_down(VK_RIGHT));
}

#[test]
fn the_person_is_noticed_and_escape_stops_the_ai() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let (theirs, work) = (their_window(), Work::new());
    assert_eq!(work.watch.last_used().0, Window::NONE);
    assert!(work.watch.since_typed() > 60.0);
    their_key(VK_A, true);
    their_key(VK_A, false);
    until("the key was noticed", || work.watch.last_used().0 == theirs.window);
    assert!(work.watch.since_typed() < 1.0 && work.watch.since_used(theirs.window) < 1.0);
    assert!(work.hands.is_their_turn(theirs.window));
    let began = Instant::now();
    work.hands.wait_turn(theirs.window).unwrap();
    assert!(began.elapsed() > Duration::from_millis(500), "it waits until they pause");
    their_key(VK_ESCAPE, true);
    their_key(VK_ESCAPE, false);
    sleep(Duration::from_millis(900));
    assert_eq!(work.escapes.load(SeqCst), 0, "a short press is for their own app");
    their_key(VK_ESCAPE, true);
    sleep(Duration::from_millis(900));
    their_key(VK_ESCAPE, false);
    assert_eq!(work.escapes.load(SeqCst), 1);
}

/// Chrome drops every key when another window comes to the front, held or typed.
#[test]
fn a_browser_goes_on_after_the_person_has_turned_away() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let app = App::start("Chrome_LightTravelTest", "Page", &[]);
    let (theirs, work) = (their_window(), Work::new());
    assert_eq!(work.hands.write(app.window, "Bread"), Ok(Way::Message));
    for letter in "Bread".chars() {
        app.says(&format!("char {:#x}", letter as u32));
    }
    raise_window(app.window);
    until("the page is in front", || front_window() == app.window);
    app.said();
    work.hands.hold(app.window, &keys("right")).unwrap();
    app.says("key 0x27");
    raise_window(theirs.window);
    app.says("forgets its keys");
    for _ in 0..60 {
        work.hands.keep().unwrap();
        sleep(Duration::from_millis(5));
    }
    work.hands.hold(app.window, &[]).unwrap();
    app.says("is active");
    let after: Vec<String> = app.said().into_iter().filter(|line| line.contains("key")).collect();
    let about: u32 = after[0].split([',', ' ']).nth(3).unwrap().parse().unwrap();
    assert!(after[0].starts_with("key 0x27") && about & 0x4000 == 0, "games ignore a repeated key: {after:?}");
    assert!(after.last().unwrap().starts_with("key up 0x27"), "{after:?}");
    assert_eq!(front_window(), theirs.window);
}

/// Messages come before real keys, however late they are sent. So the hands wait until the app has read those.
#[test]
fn no_message_overtakes_what_was_typed() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let app = App::start("MozillaLightTravelTest", "Form", &[]);
    let work = Work::new();
    for busy in [0, 400, 0] {
        if busy > 0 {
            app.hang(busy);
        }
        assert_eq!(work.hands.write(app.window, "Peter 🙂"), Ok(Way::Real), "it puts halves together only in front");
        assert_eq!(work.hands.press(app.window, &keys("tab")), Ok(Way::Message));
        let said = app.said();
        let place = |what: &str| said.iter().rposition(|line| line.starts_with(what));
        assert!(place("char 0xde42").is_some() && place("char 0xde42") < place("key 0x9"), "{said:?}");
    }
}

#[test]
fn nothing_is_typed_after_a_stop() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let app = App::start("Chrome_LightTravelTest", "Page", &[]);
    let work = Work::new();
    let stop = work.stop.clone();
    std::thread::spawn(move || {
        sleep(Duration::from_millis(30));
        stop.store(true, SeqCst);
    });
    let no = work.hands.write(app.window, &"line\n".repeat(20_000)).unwrap_err().to_string();
    assert_eq!(no, "The person stopped this.");
    let said = app.said();
    sleep(Duration::from_millis(300));
    assert!(app.said().len() < 600, "only what was on its way already");
    assert!(said.iter().filter(|line| line.starts_with("key 0xd")).count() < 20_000);
}

#[test]
fn a_program_that_is_busy_and_one_that_hangs() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let app = App::start("Chrome_LightTravelTest", "Busy", &[]);
    let work = Work::new();
    let window = app.window;
    assert!(answers(window, 5.0));
    app.hang(700);
    assert!(!answers(window, 0.1));
    assert!(answers(window, 5.0));
    let (x, y) = middle(window);
    app.hang(1500);
    let began = Instant::now();
    assert_eq!(work.hands.click(window, x, y, "left", 1), Ok(Way::Message));
    assert!(began.elapsed() < Duration::from_millis(500), "a click waits for nobody: {:?}", began.elapsed());
    assert_eq!(work.hands.press(window, &keys("ctrl+s")), Ok(Way::Message), "and a shortcut until it is taken");
    assert!(began.elapsed() > Duration::from_millis(1200), "{:?}", began.elapsed());
    app.hang(60_000);
    let (began, stop) = (Instant::now(), work.stop.clone());
    std::thread::spawn(move || {
        sleep(Duration::from_millis(500));
        stop.store(true, SeqCst);
    });
    assert_eq!(work.hands.press(window, &keys("ctrl+s")).unwrap_err().to_string(), "The person stopped this.");
    assert!(began.elapsed() < Duration::from_secs(3), "{:?}", began.elapsed());
    drop(app);
    until("it has gone", || !is_open(window));
    assert!(answers(window, 0.1), "nobody has to wait for a window that is gone");
}

#[test]
fn a_page_steps_aside_and_comes_back() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let app = App::start("Chrome_LightTravelTest", "Page", &[]);
    let theirs = their_window();
    let (window, home) = (app.window, outline_of(app.window));
    let moved = Arc::new(AtomicUsize::new(0));
    let count = moved.clone();
    let awake = Awake::new(Box::new(move || _ = count.fetch_add(1, SeqCst)));
    assert_eq!(awake.keep(window), Ok(true));
    let share = visible_share(window);
    assert!(share > 0.0 && share < 0.01, "{share} of it shows at {:?}", outline_of(window));
    assert_eq!(awake.keep(window), Ok(false));
    raise_window(window); // the person wants to see it
    until("it is back", || outline_of(window) == home);
    until("somebody has heard of it", || moved.load(SeqCst) == 2);
    raise_window(theirs.window);
    place_window(theirs.window, None, Window::NONE); // not every version of Windows lifts it at once
    until("it is covered again", || visible_share(window) == 0.0);
    assert_eq!(awake.keep(window), Ok(true));
    std::mem::forget(awake); // LightTravel ends without a goodbye
    sleep(Duration::from_millis(50));
}

#[test]
fn whoever_holds_the_mouse_in_the_left_hand_gets_the_same_clicks() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let app = App::start("LightTravelDraws", "Game", &[]);
    let work = Work::new();
    raise_window(app.window);
    until("the game is in front", || front_window() == app.window);
    let (x, y) = middle(app.window);
    let _ = unsafe { SwapMouseButton(true) };
    let clicked = work.hands.click(app.window, x, y, "left", 1);
    sleep(Duration::from_millis(200));
    let _ = unsafe { SwapMouseButton(false) };
    assert_eq!(clicked, Ok(Way::Real));
    let said = app.said();
    assert!(said.iter().any(|line| line.starts_with("down 0x1")), "{said:?}");
    assert!(!said.iter().any(|line| line.starts_with("right")), "{said:?}");
}

/// Opens a program of Windows itself, and works in it while the person has another window in front.
#[test]
fn notepad() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let (theirs, work) = (their_window(), Work::new());
    let before = top_windows();
    let opened = open_app_or_url("Notepad", true);
    // Through its shortcut in the Start menu, if there is one.
    assert!(opened.ok && opened.opened.eq_ignore_ascii_case("notepad"), "{opened:?}");
    let mut window = Window::NONE;
    until("it is open", || {
        let is_it = |w: &Window| !before.contains(w) && class_of(*w) == "Notepad" && is_open(*w);
        window = open_windows().into_iter().find(is_it).unwrap_or_default();
        window.is_some()
    });
    until("it is done with starting", || answers(window, 0.1) && title_of(window).contains("Notepad"));
    raise_window(theirs.window);
    until("their window is in front", || front_window() == theirs.window);
    assert_eq!(work.hands.write(window, "Bread\nMilk"), Ok(Way::Message));
    let is_editor = |w: &Window| ["Edit", "RICHEDIT50W", "RichEditD2DPT"].contains(&class_of(*w).as_str());
    let editor = parts_of(window).into_iter().find(is_editor).expect("it has no editor that we know");
    let lines = || text_in(editor).split_whitespace().collect::<Vec<_>>().join(" ");
    until("both lines are there", || lines() == "Bread Milk");
    assert_eq!(work.hands.press(window, &keys("ctrl+a")), Ok(Way::Message));
    assert_eq!(work.hands.write(window, "Eggs"), Ok(Way::Message));
    until("the other line is there", || lines() == "Eggs");
    assert_eq!(front_window(), theirs.window);
    unsafe {
        let it = OpenProcess(PROCESS_TERMINATE, false, program_of(window)).unwrap();
        TerminateProcess(it, 0).unwrap(); // it would ask whether to save this
        CloseHandle(it).unwrap();
    }
}

#[test]
fn keys_say_where_they_are_on_the_keyboard() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let app = App::start("LightTravelDraws", "Game", &[]);
    let work = Work::new();
    raise_window(app.window);
    until("the game is in front", || front_window() == app.window);
    // Many games know keys only by their place.
    for (name, place) in [("left", 0x4B), ("w", 0x11), ("space", 0x39)] {
        work.hands.press(app.window, &keys(name)).unwrap();
        let line = app.says("key ");
        let scan: i32 = line.split([' ', ',']).nth(3).unwrap().parse().unwrap();
        assert_eq!(scan & 0xFF, place, "{name}: {line}");
        app.says("key up");
    }
}
