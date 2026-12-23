// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The real bar on a thread of the host's process: it comes, it hears, it says what is pressed, and it goes.
//!
//! It opens windows over everything else, so it only runs on GitHub's machine, where nobody works.
#![cfg(windows)]

use std::sync::mpsc::{Receiver, channel};
use std::thread::sleep;
use std::time::{Duration, Instant};

use lightsuit_bar::talk::{Answer, Drive, Event, Kind, State};
use lightsuit_bar::{screen::count_in_pixels, talk::Command};
use lightsuit_host::Overlay;
use lightsuit_windows::{Window, is_ours, open_windows};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Accessibility::{
    CUIAutomation8, IUIAutomation, IUIAutomationInvokePattern, TreeScope_Descendants, UIA_InvokePatternId,
    UIA_NamePropertyId,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId, IsWindowVisible};
use windows::core::{BSTR, w};

/// On a computer that is busy, too.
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

/// The window of the bar, if it is one of this process.
fn window() -> Option<HWND> {
    // SAFETY: questions about a window that may be there or not.
    unsafe {
        let (window, mut process) = (FindWindowW(w!("QtLightsuitBar"), w!("Lightsuit")).ok()?, 0);
        GetWindowThreadProcessId(window, Some(&mut process));
        (process == GetCurrentProcessId()).then_some(window)
    }
}

fn is_seen() -> bool {
    // SAFETY: as above.
    window().is_some_and(|window| unsafe { IsWindowVisible(window) }.as_bool())
}

/// As a screen reader presses a button for somebody. An AI could do that, too.
fn press(name: &str) {
    until(name, || {
        // SAFETY: it only talks to the window through Windows, and holds nothing that ends before it does.
        unsafe {
            let reader: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
            let wanted = reader.CreatePropertyCondition(UIA_NamePropertyId, &BSTR::from(name).into()).ok()?;
            let bar = reader.ElementFromHandle(window()?).ok()?;
            let button = bar.FindFirst(TreeScope_Descendants, &wanted).ok()?;
            let press: IUIAutomationInvokePattern = button.GetCurrentPatternAs(UIA_InvokePatternId).ok()?;
            press.Invoke().ok()
        }
    });
}

fn next(told: &Receiver<Event>) -> Event {
    told.recv_timeout(Duration::from_secs(30)).expect("the bar says nothing")
}

#[test]
fn the_real_bar_comes_hears_and_goes() {
    if std::env::var_os("CI").is_none() {
        return;
    }
    count_in_pixels();
    // SAFETY: once, at the beginning of this thread.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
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
