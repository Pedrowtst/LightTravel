// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! In place of lightsuit-windows, for the tests in here, as long as others are still at work on that. Only as much of
//! it as the windows of these tests need.

use lightsuit_windows::{Area, Window};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

use crate::win::handle;

fn area(r: RECT) -> Area {
    Area { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
}

fn text(read: impl FnOnce(&mut [u16]) -> i32) -> String {
    let mut text = [0; 300];
    let length = read(&mut text) as usize;
    String::from_utf16_lossy(&text[..length]).trim().to_owned()
}

pub fn title_of(window: Window) -> String {
    text(|text| unsafe { GetWindowTextW(handle(window), text) })
}

fn class_of(window: Window) -> String {
    text(|text| unsafe { GetClassNameW(handle(window), text) })
}

pub fn is_ours(window: Window) -> bool {
    title_of(window) == "Lightsuit" && class_of(window).starts_with("Qt")
}

pub fn outline_of(window: Window) -> Area {
    let mut r = RECT::default();
    _ = unsafe { GetWindowRect(handle(window), &mut r) };
    area(r)
}

pub fn frame_of(window: Window) -> Area {
    let mut r = RECT::default();
    let size = size_of::<RECT>() as u32;
    let known =
        unsafe { DwmGetWindowAttribute(handle(window), DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size) };
    if known.is_ok() { area(r) } else { outline_of(window) }
}

pub fn app_inside(window: Window) -> Window {
    let inside = unsafe { FindWindowExW(Some(handle(window)), None, w!("Windows.UI.Core.CoreWindow"), None) };
    Window(inside.map_or(0, |inside| inside.0 as isize))
}

pub fn why_unseen(window: Window) -> String {
    let window = handle(window);
    let (there, shows, small) = unsafe { (IsWindow(Some(window)), IsWindowVisible(window), IsIconic(window)) };
    match (there.as_bool() && (shows.as_bool() || small.as_bool()), small.as_bool()) {
        (false, _) => "was closed",
        (_, true) => "is minimized",
        _ => "",
    }
    .into()
}

/// The menus and lists that belong to it, back to front.
pub fn menus_of(window: Window) -> Vec<Window> {
    let (mut found, mut above) = (Vec::new(), handle(window));
    while let Ok(next) = unsafe { GetWindow(above, GW_HWNDPREV) } {
        above = next;
        let owner = unsafe { GetWindow(above, GW_OWNER) }.unwrap_or(HWND::default());
        let class = class_of(Window(above.0 as isize));
        let shows = unsafe { IsWindowVisible(above) }.as_bool();
        if shows && owner == handle(window) && (class == "#32768" || class == "ComboLBox" || class == "A test menu") {
            found.push(Window(above.0 as isize));
        }
    }
    found
}
