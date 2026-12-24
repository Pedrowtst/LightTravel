// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Copies and pastes in a window station of its own. That one has a clipboard of its own, so whoever
//! works on this computer keeps theirs.

use std::sync::mpsc::channel;
use std::thread::{self, sleep};
use std::time::Duration;

use lighttravel_bar::window::{clipboard, set_clipboard};
use windows::Win32::Foundation::{GENERIC_ALL, HANDLE};
use windows::Win32::System::DataExchange::{CloseClipboard, OpenClipboard};
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, WINDOW_EX_STYLE, WINDOW_STYLE};
use windows::core::w;

#[test]
fn text_goes_there_and_back() {
    let window = unsafe {
        let station = CreateWindowStationW(None, 0, GENERIC_ALL.0, None).unwrap();
        let mut name = [0u16; 64];
        let size = size_of_val(&name) as u32;
        GetUserObjectInformationW(HANDLE(station.0), UOI_NAME, Some(name.as_mut_ptr().cast()), size, None).unwrap();
        assert!(!String::from_utf16_lossy(&name).starts_with("WinSta0"), "that is where the person works");
        SetProcessWindowStation(station).unwrap();
        let desktop = CreateDesktopW(w!("test"), None, None, DESKTOP_CONTROL_FLAGS(0), GENERIC_ALL.0, None).unwrap();
        SetThreadDesktop(desktop).unwrap();
        let (plain, style) = (WINDOW_EX_STYLE::default(), WINDOW_STYLE::default());
        CreateWindowExW(plain, w!("STATIC"), w!("test"), style, 0, 0, 1, 1, None, None, None, None).unwrap()
    };
    for text in ["abc", "Olá, ação 👋\r\nsecond line", ""] {
        set_clipboard(window, text).unwrap();
        assert_eq!(clipboard(window).as_deref(), Some(text));
    }

    // Some other program is just having a look.
    let (give, open) = channel();
    let other = thread::spawn(move || unsafe {
        give.send(OpenClipboard(None)).unwrap();
        sleep(Duration::from_millis(40));
        CloseClipboard().unwrap();
    });
    open.recv().unwrap().unwrap();
    set_clipboard(window, "all the same").unwrap();
    other.join().unwrap();
    assert_eq!(clipboard(window).as_deref(), Some("all the same"));
}
