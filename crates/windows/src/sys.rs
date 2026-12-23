// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What Windows says and does. All of the unsafe code of this crate is here.
//!
//! None of these calls waits for the program that a window belongs to. That is why some of them are not those of the
//! Python version, which stood still together with an app that hangs.

use std::cell::Cell;
use std::ffi::c_void;
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::SHQueryUserNotificationState;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, PWSTR, Result};

use crate::{Area, Desktop, MARKER, Show, Window};

/// The desktop of the person. Whoever asks for it counts in pixels from then on: Windows tells every thread that has not
/// said so the sizes of a screen without a scale, and clicks would land somewhere else.
pub fn this_desktop() -> &'static dyn Desktop {
    thread_local!(static COUNTS_IN_PIXELS: Cell<bool> = const { Cell::new(false) });
    if !COUNTS_IN_PIXELS.replace(true) {
        // SAFETY: it only changes how Windows answers this thread.
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    }
    &Real
}

thread_local!(static SHARES_KEYS: Cell<bool> = const { Cell::new(false) });

/// Lets this thread share its keys and its focus with the one of an app, or ends that.
pub fn share_keys(thread: u32, share: bool) -> bool {
    // SAFETY: both threads go on whatever happens to the other one.
    let done = unsafe {
        // A thread that has not talked to Windows yet has nothing to share.
        let _ = PeekMessageW(&mut MSG::default(), None, WM_USER, WM_USER, PM_NOREMOVE);
        AttachThreadInput(GetCurrentThreadId(), thread, share).as_bool()
    };
    SHARES_KEYS.set(done && share);
    done
}

struct Real;

impl From<Window> for HWND {
    fn from(window: Window) -> HWND {
        HWND(window.0 as *mut c_void)
    }
}

impl From<HWND> for Window {
    fn from(window: HWND) -> Window {
        Window(window.0 as isize)
    }
}

fn found(window: Result<HWND>) -> Window {
    window.map_or(Window::NONE, Window::from)
}

fn area(r: RECT) -> Area {
    Area::new(r.left, r.top, r.right, r.bottom)
}

/// What a call that fills in a text has written.
fn text<const ROOM: usize>(fill: impl FnOnce(&mut [u16; ROOM]) -> i32) -> String {
    let mut room = [0; ROOM];
    let length = fill(&mut room).max(0) as usize;
    String::from_utf16_lossy(&room[..length])
}

fn attribute<T: Default>(window: Window, which: DWMWINDOWATTRIBUTE) -> Option<T> {
    let mut value = T::default();
    // SAFETY: Windows writes no more than the size it is told.
    unsafe { DwmGetWindowAttribute(window.into(), which, (&raw mut value).cast(), size_of::<T>() as u32) }.ok()?;
    Some(value)
}

fn placement(window: Window) -> WINDOWPLACEMENT {
    let mut found = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    // SAFETY: a place for the answer, with its size.
    let _ = unsafe { GetWindowPlacement(window.into(), &mut found) };
    found
}

/// SAFETY for all calls here: Windows checks every handle, also one of a window that is gone by now, and whatever gets
/// a pointer is a local variable that outlives the call.
impl Desktop for Real {
    fn stack(&self) -> Vec<Window> {
        let mut all = vec![];
        for _ in 0..10 {
            all.clear();
            let mut next = found(unsafe { GetTopWindow(None) });
            while next.is_some() && !all.contains(&next) {
                all.push(next);
                next = found(unsafe { GetWindow(next.into(), GW_HWNDNEXT) });
            }
            // When a window closes at the wrong moment, those behind it would be missing.
            if all.last().is_none_or(|last| self.exists(*last)) {
                break;
            }
        }
        all
    }

    fn owner(&self, window: Window) -> Window {
        found(unsafe { GetWindow(window.into(), GW_OWNER) })
    }

    fn holder(&self, window: Window) -> Window {
        unsafe { GetAncestor(window.into(), GA_ROOT) }.into()
    }

    fn root(&self, window: Window) -> Window {
        unsafe { GetAncestor(window.into(), GA_ROOTOWNER) }.into()
    }

    fn under(&self, x: i32, y: i32) -> Window {
        let look = move || {
            this_desktop();
            Window::from(unsafe { WindowFromPoint(POINT { x, y }) })
        };
        // To a thread that shares its keys with an app, Windows only answers when it has asked that app, which may hang.
        if SHARES_KEYS.get() { std::thread::spawn(look).join().unwrap_or_default() } else { look() }
    }

    fn find(&self, inside: Window, class: &str) -> Window {
        let inside = inside.is_some().then(|| inside.into());
        found(unsafe { FindWindowExW(inside, None, &HSTRING::from(class), None) })
    }

    fn parts(&self, window: Window) -> Vec<Window> {
        unsafe extern "system" fn each(part: HWND, all: LPARAM) -> BOOL {
            unsafe { &mut *(all.0 as *mut Vec<Window>) }.push(part.into());
            true.into()
        }
        let mut all: Vec<Window> = vec![];
        let _ = unsafe { EnumChildWindows(Some(window.into()), Some(each), LPARAM(&raw mut all as isize)) };
        all
    }

    fn front(&self) -> Window {
        unsafe { GetForegroundWindow() }.into()
    }

    fn set_front(&self, window: Window) -> bool {
        unsafe { SetForegroundWindow(window.into()) }.as_bool()
    }

    fn send_nothing(&self) {
        let mi = MOUSEINPUT { dwExtraInfo: MARKER, ..Default::default() };
        let nothing = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } };
        unsafe { SendInput(&[nothing], size_of::<INPUT>() as i32) };
    }

    fn exists(&self, window: Window) -> bool {
        unsafe { IsWindow(Some(window.into())) }.as_bool()
    }

    fn is_visible(&self, window: Window) -> bool {
        unsafe { IsWindowVisible(window.into()) }.as_bool()
    }

    fn is_minimized(&self, window: Window) -> bool {
        unsafe { IsIconic(window.into()) }.as_bool()
    }

    fn is_maximized(&self, window: Window) -> bool {
        unsafe { IsZoomed(window.into()) }.as_bool()
    }

    fn is_enabled(&self, window: Window) -> bool {
        unsafe { IsWindowEnabled(window.into()) }.as_bool()
    }

    fn is_cloaked(&self, window: Window) -> bool {
        attribute::<u32>(window, DWMWA_CLOAKED).is_some_and(|why| why != 0)
    }

    fn is_hung(&self, window: Window) -> bool {
        unsafe { IsHungAppWindow(window.into()) }.as_bool()
    }

    fn shines_through(&self, window: Window) -> bool {
        if self.extra_style(window) & WS_EX_LAYERED.0 == 0 {
            return false;
        }
        let (mut alpha, mut how) = (0, Default::default());
        let known = unsafe { GetLayeredWindowAttributes(window.into(), None, Some(&mut alpha), Some(&mut how)) };
        known.is_err() || how.contains(LWA_COLORKEY) || (how.contains(LWA_ALPHA) && alpha != 255)
    }

    fn style(&self, window: Window) -> u32 {
        unsafe { GetWindowLongW(window.into(), GWL_STYLE) as u32 }
    }

    fn extra_style(&self, window: Window) -> u32 {
        unsafe { GetWindowLongW(window.into(), GWL_EXSTYLE) as u32 }
    }

    /// Not GetWindowText: for a window of this program, such as the bar, that waits for the thread it belongs to.
    fn text(&self, window: Window) -> String {
        text::<300>(|room| unsafe { InternalGetWindowText(window.into(), room) })
    }

    fn class(&self, window: Window) -> String {
        text::<100>(|room| unsafe { GetClassNameW(window.into(), room) })
    }

    fn outline(&self, window: Window) -> Area {
        let mut r = RECT::default();
        let _ = unsafe { GetWindowRect(window.into(), &mut r) };
        area(r)
    }

    fn frame(&self, window: Window) -> Option<Area> {
        attribute(window, DWMWA_EXTENDED_FRAME_BOUNDS).map(area)
    }

    fn show(&self, window: Window, how: Show) {
        let _ = unsafe { ShowWindowAsync(window.into(), SHOW_WINDOW_CMD(how as i32)) };
    }

    fn place(&self, window: Window, spot: Option<(i32, i32)>, behind: Window) {
        let place = if spot.is_some() { Default::default() } else { SWP_NOMOVE };
        let how = SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS | place;
        let (x, y) = spot.unwrap_or_default();
        let _ = unsafe { SetWindowPos(window.into(), Some(behind.into()), x, y, 0, 0, how) };
    }

    fn normal(&self, window: Window) -> (Area, bool) {
        let found = placement(window);
        (area(found.rcNormalPosition), found.flags.contains(WPF_RESTORETOMAXIMIZED))
    }

    fn set_normal(&self, window: Window, to: Area) {
        let mut place = placement(window);
        place.showCmd = SW_SHOWMINNOACTIVE.0 as u32;
        place.flags |= WPF_ASYNCWINDOWPLACEMENT;
        place.rcNormalPosition = RECT { left: to.left, top: to.top, right: to.right, bottom: to.bottom };
        let _ = unsafe { SetWindowPlacement(window.into(), &place) };
    }

    fn close(&self, window: Window) {
        let _ = unsafe { PostMessageW(Some(window.into()), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }

    fn set_note(&self, window: Window, name: &str, note: i64) {
        let name = HSTRING::from(name);
        let _ = unsafe {
            if note == 0 {
                RemovePropW(window.into(), &name).map(drop)
            } else {
                SetPropW(window.into(), &name, Some(HANDLE(note as *mut c_void)))
            }
        };
    }

    fn note(&self, window: Window, name: &str) -> i64 {
        unsafe { GetPropW(window.into(), &HSTRING::from(name)) }.0 as i64
    }

    fn program(&self, window: Window) -> u32 {
        let mut program = 0;
        unsafe { GetWindowThreadProcessId(window.into(), Some(&mut program)) };
        program
    }

    fn app(&self, program: u32) -> String {
        let path = text::<1024>(|room| unsafe {
            let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, program) else { return 0 };
            let mut length = room.len() as u32;
            let done = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(room.as_mut_ptr()), &mut length);
            let _ = CloseHandle(process);
            done.map_or(0, |()| length as i32)
        });
        Path::new(&path).file_stem().map_or(String::new(), |name| name.to_string_lossy().to_lowercase())
    }

    fn programs(&self) -> Vec<(u32, u32, String)> {
        let mut all = vec![];
        let mut one = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        unsafe {
            let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return all };
            let mut more = Process32FirstW(list, &mut one);
            while more.is_ok() {
                let length = one.szExeFile.iter().position(|c| *c == 0).unwrap_or(one.szExeFile.len());
                let name = String::from_utf16_lossy(&one.szExeFile[..length]);
                all.push((one.th32ProcessID, one.th32ParentProcessID, name));
                more = Process32NextW(list, &mut one);
            }
            let _ = CloseHandle(list);
        }
        all
    }

    fn all_screens(&self) -> Vec<(Area, Area)> {
        unsafe extern "system" fn each(monitor: HMONITOR, _: HDC, _: *mut RECT, all: LPARAM) -> BOOL {
            let mut about = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            unsafe {
                if GetMonitorInfoW(monitor, &mut about).as_bool() {
                    (*(all.0 as *mut Vec<(Area, Area)>)).push((area(about.rcMonitor), area(about.rcWork)));
                }
            }
            true.into()
        }
        let mut all: Vec<(Area, Area)> = vec![];
        let _ = unsafe { EnumDisplayMonitors(None, None, Some(each), LPARAM(&raw mut all as isize)) };
        all
    }

    fn notices(&self) -> i32 {
        unsafe { SHQueryUserNotificationState() }.map_or(0, |state| state.0)
    }

    fn now(&self) -> f64 {
        static BEGAN: OnceLock<Instant> = OnceLock::new();
        BEGAN.get_or_init(Instant::now).elapsed().as_secs_f64()
    }

    fn sleep(&self, seconds: f64) {
        std::thread::sleep(Duration::from_secs_f64(seconds.max(0.0)));
    }
}
