// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The host as it is for people: the real bar on a thread of its process, real eyes and hands, and an app with a real
//! window. The person is played, and their clicks are those without LightTravel's mark.
//!
//! It opens windows over everything else and moves the mouse, so it only runs on GitHub's machine, where nobody works.
#![cfg(windows)]

#[path = "../../windows/tests/app/mod.rs"]
mod app;

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::thread::{self, sleep};
use std::time::{Duration, Instant};

use app::{App, a_desktop_for_us};
use lighttravel_bar::screen::count_in_pixels;
use lighttravel_bar::talk::{Answer, Command, Drive, Event, Kind, State};
use lighttravel_host::{Desk, Halt, Host, Overlay, Session};
use lighttravel_settings::Settings;
use lighttravel_windows::{Window, frame_of, is_ours, open_windows, outline_of};
use serde_json::{Value, json};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BSTR, HSTRING, w};

#[test]
fn an_app() {
    app::run_if_it_is_the_app();
}

/// On a computer that is busy, too.
#[track_caller]
fn until<T>(what: &str, mut there: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(it) = there() {
            return it;
        }
        assert!(Instant::now() < end, "never came: {what}");
        sleep(Duration::from_millis(10));
    }
}

// --- the bar ------------------------------------------------------------------------------------

/// The window of the bar, if it is one of this process.
fn window() -> Option<HWND> {
    // SAFETY: questions about a window that may be there or not.
    unsafe {
        let (window, mut process) = (FindWindowW(w!("QtLightTravelBar"), w!("LightTravel")).ok()?, 0);
        GetWindowThreadProcessId(window, Some(&mut process));
        (process == GetCurrentProcessId()).then_some(window)
    }
}

fn is_seen() -> bool {
    // SAFETY: as above.
    window().is_some_and(|window| unsafe { IsWindowVisible(window) }.as_bool())
}

fn button(name: &str) -> Option<IUIAutomationElement> {
    // SAFETY: it only talks to the window through Windows, and holds nothing that ends before it does.
    unsafe {
        let reader: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
        let wanted = reader.CreatePropertyCondition(UIA_NamePropertyId, &BSTR::from(name).into()).ok()?;
        reader.ElementFromHandle(window()?).ok()?.FindFirst(TreeScope_Descendants, &wanted).ok()
    }
}

/// As a screen reader presses a button for somebody. An AI could do that, too.
#[track_caller]
fn press(name: &str) {
    until(name, || {
        let button = button(name)?;
        // SAFETY: as above.
        unsafe { button.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId).ok()?.Invoke().ok() }
    });
}

/// As the person does it, with their own mouse.
#[track_caller]
fn press_by_hand(name: &str) {
    until(name, || button(name));
    sleep(Duration::from_secs(1)); // nobody can press what has only just appeared
    // SAFETY: the events live until the end of the call.
    unsafe {
        let area = button(name).unwrap().CurrentBoundingRectangle().unwrap();
        SetCursorPos((area.left + area.right) / 2, (area.top + area.bottom) / 2).unwrap();
        for flags in [MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP] {
            let mi = MOUSEINPUT { dwFlags: flags, ..Default::default() };
            SendInput(&[INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } }], size_of::<INPUT>() as i32);
            sleep(Duration::from_millis(60));
        }
    }
}

fn next(told: &Receiver<Event>) -> Event {
    told.recv_timeout(Duration::from_secs(30)).expect("the bar says nothing")
}

fn begin() {
    count_in_pixels();
    // SAFETY: once, at the beginning of this thread.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

#[test]
fn the_real_bar_comes_hears_and_goes() {
    let Some(_desktop) = a_desktop_for_us() else { return };
    begin();
    // Twice, because one that does not come at once is started once more in the same process.
    for round in 1..=2 {
        let begun = Instant::now();
        let bar = Overlay::open(false, true).unwrap();
        println!("{round}: there after {:?}", begun.elapsed());
        assert!(bar.is_there() && !bar.is_assistant());
        let (tell, told) = channel();
        bar.listen(Box::new(move |event| _ = tell.send(event.clone())));
        assert!(!is_seen(), "as long as no AI does anything, there is nothing to see");

        let steps = vec!["Click “Send”".to_owned()];
        let works = Drive { who: "Claude".into(), state: State::Working, steps, ..Drive::default() };
        let id = format!("question {round}");
        bar.send(Command::Drive(works.clone()));
        until("the bar", || is_seen().then_some(()));
        // The hands refuse what this calls ours, and nobody may work in it, although all of it is one process now.
        let its = Window(window().unwrap().0 as isize);
        assert!(is_ours(its) && !open_windows().contains(&its));
        let question = "Click “Send”?".to_owned();
        bar.send(Command::Drive(Drive { state: State::Review, question, id: id.clone(), ..works.clone() }));
        press("Allow");
        assert!(told.recv_timeout(Duration::from_secs(1)).is_err(), "that one takes a hand");
        press("Do not allow");
        assert_eq!(next(&told), Event::DriveAnswer { id, answer: Answer::Deny });
        bar.send(Command::Drive(works));
        assert!(bar.act(Some((300.0, 300.0)), (80.0, 24.0), true, Kind::Point) > 0.0);
        press("Stop");
        assert_eq!(next(&told), Event::DriveStop);

        let begun = Instant::now();
        bar.stop();
        println!("{round}: gone after {:?}", begun.elapsed());
        assert!(!bar.is_there() && window().is_none());
        assert!(told.try_recv().is_err(), "one that was told to end is no reason for an alarm");
    }
}

// --- all of it ----------------------------------------------------------------------------------

type Told = Receiver<Result<Vec<Value>, Halt>>;

/// A call of an AI, while the person does something.
fn ask(desk: &Arc<Desk>, session: &Session, tool: &'static str, args: Value) -> Told {
    let (desk, session, (tell, told)) = (desk.clone(), session.clone(), channel());
    thread::spawn(move || tell.send(desk.call(&session, tool, &args)));
    told
}

#[track_caller]
fn ends(told: Told) -> Result<Vec<Value>, String> {
    told.recv_timeout(Duration::from_secs(60)).expect("it does not end").map_err(|Halt(text)| text)
}

fn text(content: &[Value]) -> &str {
    content[0]["text"].as_str().unwrap()
}

fn write_on(part: Window, text: &str) {
    let text = HSTRING::from(text);
    // SAFETY: Windows takes the text over to the other process before this comes back.
    unsafe { SendMessageW(HWND(part.0 as _), WM_SETTEXT, None, Some(LPARAM(text.as_ptr() as isize))) };
}

fn written_in(part: Window) -> String {
    let mut text = [0u16; 200];
    let (most, room) = (WPARAM(text.len()), LPARAM(text.as_mut_ptr() as isize));
    // SAFETY: Windows writes no more than most.
    let length = unsafe { SendMessageW(HWND(part.0 as _), WM_GETTEXT, Some(most), Some(room)) };
    String::from_utf16_lossy(&text[..length.0 as usize])
}

#[test]
fn an_ai_works_in_a_real_window_until_it_is_stopped() {
    let Some(_desktop) = a_desktop_for_us() else { return };
    begin();
    let form = App::start("LightTravelForm", "Order form", &["BUTTON", "EDIT"]);
    write_on(form.parts[0], "Save");
    let data = std::env::temp_dir().join(format!("lighttravel-real-{}", std::process::id()));
    let settings = Settings { data: data.clone(), ..Settings::default() };
    let bar = Overlay::open(false, true).unwrap();
    let host = Host::open(bar.clone(), &settings, false).unwrap();
    let (desk, claude) = (host.desk(), Session::new("Claude", HashSet::new()));

    // Nothing before the person has pressed Allow.
    let call = ask(&desk, &claude, "look", json!({"window": "order form"}));
    press_by_hand("Allow");
    let seen = ends(call).unwrap();
    println!("{}", text(&seen));
    assert!(text(&seen).contains(" of “Order form”, the window you work in."));
    assert!(seen[1]["data"].as_str().unwrap().starts_with("/9j/"), "a JPEG");
    // The first question for the names in a window can take longer than a look waits for the answer.
    let look = || desk.call(&claude, "look", &json!({"window": "order form"})).unwrap();
    until("its button", || text(&look()).contains(" button “Save” ").then_some(()));

    // The bar records the screen, too, and Windows lets a program do that only once.
    let screen = desk.call(&claude, "look", &json!({"window": "screen"})).unwrap();
    println!("{}", text(&screen));
    assert!(text(&screen).contains("of the whole screen. Open windows, front to back:\n"));
    assert!(text(&screen).contains("“Order form”"));

    let (whole, field) = (frame_of(form.window), outline_of(form.parts[1]));
    let (x, y) = (field.left - whole.left + 20, field.top - whole.top + 12);
    let steps = json!([
        {"do": "focus", "target": "order form"},
        {"do": "click", "target": "Save"},
        {"do": "type", "x": x, "y": y, "text": "ação 123"},
    ]);
    look();
    let done = desk.call(&claude, "act", &json!({"steps": steps})).unwrap();
    println!("{}", text(&done));
    assert!(
        text(&done)
            .starts_with("1. Done: Switch to order form\n2. Done: Click “Save”\n3. Done: Type “ação 123”\nScreenshot ")
    );
    form.says("command 0x0 "); // that is how a button tells its window
    assert_eq!(written_in(form.parts[1]), "ação 123");

    // A program of its own, which the person has to allow, too.
    let call = ask(&desk, &claude, "react", json!({"program": "look()\nnote(width, height)", "seconds": 5}));
    press_by_hand("Allow");
    let ran = ends(call).unwrap();
    println!("{}", text(&ran));
    assert!(text(&ran).contains(" and ended by itself. ") && text(&ran).contains("Its notes, "));

    // Stopped in the middle of a step, and then it has to ask again.
    form.said();
    let steps = json!([{"do": "wait", "seconds": 5}, {"do": "click", "target": "Save"}]);
    let call = ask(&desk, &claude, "act", json!({"steps": steps}));
    press("Stop");
    let why = "The person stopped you. Stop, and ask them before you do anything else.";
    assert!(ends(call).unwrap_err().contains(why));
    let call = ask(&desk, &claude, "look", json!({}));
    press_by_hand("Do not allow");
    assert_eq!(ends(call).unwrap_err(), "The person said no. Do not try it another way.");
    assert!(!form.said().iter().any(|line| line.contains("command 0x0 ")), "nothing is clicked after a stop");

    drop((desk, host));
    bar.stop();
    assert!(window().is_none());
    assert!(data.join("lighttravel_audit.sqlite3").metadata().unwrap().len() > 0);
    let _ = std::fs::remove_dir_all(data);
}
