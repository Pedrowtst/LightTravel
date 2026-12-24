// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The little that the bar has to know about the windows of others.

use std::mem::size_of;
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
use windows::Win32::System::StationsAndDesktops::{GetThreadDesktop, GetUserObjectInformationW, UOI_IO};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Shell::{
    QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, w};

use crate::screen::count_in_pixels;

/// Whether this program runs on the desktop that the person sees.
pub fn in_sight() -> bool {
    let (mut seen, size) = (BOOL::default(), size_of::<BOOL>() as u32);
    unsafe {
        let ours = GetThreadDesktop(GetCurrentThreadId()).map(|desktop| HANDLE(desktop.0)).unwrap_or_default();
        // If Windows does not tell, somebody may be there.
        let told = GetUserObjectInformationW(ours, UOI_IO, Some((&raw mut seen).cast()), size, None);
        told.is_err() || seen.as_bool()
    }
}

/// Whether the person plays, watches or presents something. "but" are programs to leave out.
pub fn in_full_screen(but: &[u32], ours: HWND) -> bool {
    // Safe, like all calls in this file: they take any window, also one that is gone by now.
    let front = unsafe { ancestor(front_window(), GA_ROOTOWNER) };
    if front.is_invalid() || front == ours || but.contains(&program_of(front)) {
        return false;
    }
    let frame = frame_of(front);
    let fills =
        |s: &RECT| frame.left <= s.left && frame.top <= s.top && frame.right >= s.right && frame.bottom >= s.bottom;
    screens().iter().any(fills)
        && unsafe { SHQueryUserNotificationState() }
            .is_ok_and(|state| [QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN, QUNS_PRESENTATION_MODE].contains(&state))
}

unsafe fn ancestor(window: HWND, which: GET_ANCESTOR_FLAGS) -> HWND {
    let found = unsafe { GetAncestor(window, which) };
    if found.is_invalid() { window } else { found }
}

fn front_window() -> HWND {
    unsafe { ancestor(GetForegroundWindow(), GA_ROOT) }
}

fn program_of(window: HWND) -> u32 {
    let mut program = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut program)) };
    program
}

fn outline_of(window: HWND) -> RECT {
    let mut r = RECT::default();
    let _ = unsafe { GetWindowRect(window, &mut r) };
    r
}

/// What can be seen of it, without its invisible border.
fn frame_of(window: HWND) -> RECT {
    let mut r = RECT::default();
    let size = size_of::<RECT>() as u32;
    match unsafe { DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size) } {
        Ok(()) => r,
        Err(_) => outline_of(window),
    }
}

fn screens() -> Vec<RECT> {
    unsafe extern "system" fn each(monitor: HMONITOR, _: HDC, _: *mut RECT, found: LPARAM) -> BOOL {
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        unsafe {
            if GetMonitorInfoW(monitor, &mut info).as_bool() {
                (*(found.0 as *mut Vec<RECT>)).push(info.rcMonitor);
            }
        }
        true.into()
    }
    let mut found: Vec<RECT> = vec![];
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(each), LPARAM(&raw mut found as isize)) };
    found
}

const HALF: isize = 1 << 20; // places left of the main screen or above it are negative

/// Puts back the windows that a LightTravel has left in a corner of the screen, to keep them awake, when
/// it has ended without a goodbye. It has written on each of them where that was.
pub fn rescue() {
    count_in_pixels(); // on whatever thread this is, or they would land somewhere else
    let name = w!("LightTravel place");
    let mut windows = vec![];
    let mut next = unsafe { GetTopWindow(None) };
    while let Ok(window) = next {
        windows.push(window);
        next = unsafe { GetWindow(window, GW_HWNDNEXT) };
    }
    for window in windows {
        let note = unsafe { GetPropW(window, name) }.0 as isize;
        if note != 0 {
            put_back(window, ((note >> 24) - HALF) as i32, ((note & 0xFF_FFFF) - HALF) as i32);
            let _ = unsafe { RemovePropW(window, name) };
        }
    }
}

fn put_back(window: HWND, x: i32, y: i32) {
    let still = SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
    let mut cloaked = 0u32;
    // An ordinary window again, which was always in front while it stood in the corner.
    unsafe {
        let _ = SetWindowPos(window, Some(HWND_NOTOPMOST), 0, 0, 0, 0, still | SWP_NOMOVE);
        if IsIconic(window).as_bool() {
            let mut place = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            if GetWindowPlacement(window, &mut place).is_ok() && !place.flags.contains(WPF_RESTORETOMAXIMIZED) {
                let r = &mut place.rcNormalPosition;
                (r.right, r.bottom) = (r.right + x - r.left, r.bottom + y - r.top);
                (r.left, r.top, place.showCmd) = (x, y, SW_SHOWMINNOACTIVE.0 as u32);
                let _ = SetWindowPlacement(window, &place);
            }
            return;
        }
        let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
        let front = Some(front_window()).filter(|front| *front != window && cloaked == 0);
        let _ = SetWindowPos(window, front, x, y, 0, 0, still);
    }
    let end = Instant::now() + Duration::from_millis(200); // an app that hangs must not hold up the rest
    while (outline_of(window).left, outline_of(window).top) != (x, y) && Instant::now() < end {
        sleep(Duration::from_millis(2));
    }
}
