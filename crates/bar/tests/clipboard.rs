// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Copies and pastes in a window station of its own. That one has a clipboard of its own, so whoever
//! works on this computer keeps theirs.

use std::ffi::c_void;
use std::ptr::{null, null_mut};

use lightsuit_bar::window::{clipboard, set_clipboard};
use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, WINDOW_EX_STYLE, WINDOW_STYLE};
use windows::core::{BOOL, PCWSTR, link, w};

link!("user32.dll" "system" fn CreateWindowStationW(name: PCWSTR, flags: u32, access: u32, rights: *const c_void) -> *mut c_void);
link!("user32.dll" "system" fn SetProcessWindowStation(station: *mut c_void) -> BOOL);
link!("user32.dll" "system" fn CreateDesktopW(name: PCWSTR, device: *const c_void, mode: *const c_void, flags: u32, access: u32, rights: *const c_void) -> *mut c_void);
link!("user32.dll" "system" fn SetThreadDesktop(desktop: *mut c_void) -> BOOL);

const ALL: u32 = 0x1000_0000;

#[test]
fn text_goes_there_and_back() {
    let window = unsafe {
        let station = CreateWindowStationW(PCWSTR::null(), 0, ALL | 0x37F, null());
        assert!(
            station != null_mut() && SetProcessWindowStation(station).as_bool(),
            "or it would be the person's clipboard"
        );
        let desktop = CreateDesktopW(w!("test"), null(), null(), 0, ALL, null());
        assert!(desktop != null_mut() && SetThreadDesktop(desktop).as_bool());
        let (plain, style) = (WINDOW_EX_STYLE::default(), WINDOW_STYLE::default());
        CreateWindowExW(plain, w!("STATIC"), w!("test"), style, 0, 0, 1, 1, None, None, None, None).unwrap()
    };
    assert_eq!(clipboard(window), None);
    for text in ["abc", "Olá, ação 👋\r\nsecond line", ""] {
        set_clipboard(window, text).unwrap();
        assert_eq!(clipboard(window).as_deref(), Some(text));
    }
}
