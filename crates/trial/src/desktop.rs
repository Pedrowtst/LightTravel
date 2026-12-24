// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What the trials ask Windows about its desktop: which windows are there, and what the person's mouse and keyboard do.
//!
//! Nothing here comes from LightTravel. Whoever looks from the outside whether something works cannot ask that very thing.

use std::ffi::c_void;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::programs::program_of;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Area {
    pub fn width(&self) -> i32 {
        self.right - self.left
    }

    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }

    pub fn middle(&self) -> (i32, i32) {
        ((self.left + self.right).div_euclid(2), (self.top + self.bottom).div_euclid(2))
    }
}

impl From<RECT> for Area {
    fn from(r: RECT) -> Area {
        Area { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
    }
}

/// A window by its handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window(isize);

/// What a call that fills in a text has written.
fn text<const ROOM: usize>(fill: impl FnOnce(&mut [u16; ROOM]) -> i32) -> String {
    let mut room = [0; ROOM];
    let length = fill(&mut room).max(0) as usize;
    String::from_utf16_lossy(&room[..length])
}

/// SAFETY for all calls here: Windows checks every handle, also one of a window that is gone by now, and whatever gets
/// a pointer is a local variable that outlives the call.
impl Window {
    fn known(window: HWND) -> Option<Window> {
        (!window.is_invalid()).then_some(Window(window.0 as isize))
    }

    pub fn handle(self) -> HWND {
        HWND(self.0 as *mut c_void)
    }

    pub fn title(self) -> String {
        text::<300>(|room| unsafe { GetWindowTextW(self.handle(), room) }).trim().to_owned()
    }

    pub fn class(self) -> String {
        text::<100>(|room| unsafe { GetClassNameW(self.handle(), room) })
    }

    pub fn process(self) -> u32 {
        let mut process = 0;
        unsafe { GetWindowThreadProcessId(self.handle(), Some(&mut process)) };
        process
    }

    /// LightTravel's own bar and drawings. The page of a browser could have the same title, so its program counts, too.
    pub fn is_ours(self) -> bool {
        matches!(&*self.title(), "LightTravel" | "LightTravel Canvas")
            && program_of(self.process()).is_some_and(|file| {
                let name = file.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
                name.starts_with("lighttravel")
            })
    }

    /// Whether it is on the screen, however small.
    pub fn shows(self) -> bool {
        let mut area = RECT::default();
        let is_there =
            unsafe { IsWindowVisible(self.handle()).as_bool() && GetWindowRect(self.handle(), &mut area).is_ok() };
        is_there && area.right > area.left
    }

    /// Whether somebody can see it or turn to it.
    fn is_open(self) -> bool {
        let mut away = 0u32; // on another desktop, or an app that Windows has put to sleep
        let is_seen = unsafe {
            let _ = DwmGetWindowAttribute(self.handle(), DWMWA_CLOAKED, (&raw mut away).cast(), 4);
            IsWindowVisible(self.handle()).as_bool()
        };
        is_seen && away == 0 && !self.title().is_empty() && !self.is_ours()
    }

    /// What can be seen of it, without the invisible border.
    pub fn frame(self) -> Area {
        let (mut seen, size) = (RECT::default(), size_of::<RECT>() as u32);
        unsafe {
            if DwmGetWindowAttribute(self.handle(), DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut seen).cast(), size).is_err()
            {
                let _ = GetWindowRect(self.handle(), &mut seen);
            }
        }
        seen.into()
    }

    /// As the person does it with a click. Windows lets only that program do it that the last input came from, so one goes
    /// first that does nothing.
    pub fn raise(self) {
        if unsafe { IsIconic(self.handle()) }.as_bool() {
            let _ = unsafe { ShowWindow(self.handle(), SW_RESTORE) };
        }
        if front_window() != Some(self) {
            use_the_mouse(MOUSE_EVENT_FLAGS(0));
            let _ = unsafe { SetForegroundWindow(self.handle()) };
        }
    }

    /// As with its close button.
    pub fn close(self) {
        let _ = unsafe { PostMessageW(Some(self.handle()), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }

    pub fn put(self, (left, top): (i32, i32), (width, height): (i32, i32)) {
        let _ = unsafe { MoveWindow(self.handle(), left, top, width, height, true) };
    }

    pub fn put_on_top(self, (left, top): (i32, i32), (width, height): (i32, i32)) {
        let how = SET_WINDOW_POS_FLAGS(0);
        let _ = unsafe { SetWindowPos(self.handle(), Some(HWND_TOPMOST), left, top, width, height, how) };
    }

    /// Behind all others, and it does not become the active one by that.
    pub fn put_at_the_back(self, (left, top): (i32, i32)) {
        let how = SWP_NOSIZE | SWP_NOACTIVATE;
        let _ = unsafe { SetWindowPos(self.handle(), Some(HWND_BOTTOM), left, top, 0, 0, how) };
    }

    /// How long it takes to answer when it is asked for nothing.
    pub fn answer(self) -> Duration {
        let (began, patience) = (Instant::now(), 10_000);
        unsafe { SendMessageTimeoutW(self.handle(), WM_NULL, WPARAM(0), LPARAM(0), SMTO_NORMAL, patience, None) };
        began.elapsed()
    }
}

/// Every window that is not inside another one, front to back, hidden ones too.
pub fn top_windows() -> Vec<Window> {
    loop {
        let mut all = vec![];
        // SAFETY: these only get handles, which Windows checks.
        let mut next = unsafe { GetTopWindow(None) }.ok().and_then(Window::known);
        while let Some(window) = next.filter(|window| !all.contains(window)) {
            all.push(window);
            next = unsafe { GetWindow(window.handle(), GW_HWNDNEXT) }.ok().and_then(Window::known);
        }
        // When a window closes at the wrong moment, those behind it would be missing.
        if all.last().is_none_or(|last| unsafe { IsWindow(Some(last.handle())) }.as_bool()) {
            return all;
        }
    }
}

/// Those that somebody can see or turn to, front to back. LightTravel's own are not for an AI.
pub fn open_windows() -> Vec<Window> {
    top_windows().into_iter().filter(|window| window.is_open()).collect()
}

pub fn front_window() -> Option<Window> {
    // SAFETY: only questions, and Windows checks the handle.
    unsafe { Window::known(GetAncestor(GetForegroundWindow(), GA_ROOT)) }
}

/// What to call a window that may not be there.
pub fn name_of(window: Option<Window>) -> String {
    let Some(window) = window else { return "nothing".into() };
    let name = Some(window.title()).filter(|title| !title.is_empty()).unwrap_or_else(|| window.class());
    name + if window.is_ours() { " (LightTravel itself)" } else { "" }
}

// --- the person's mouse and keyboard --------------------------------------------------------------

/// Or Windows tells a program about places as if every screen had the same size of letters.
pub fn count_in_pixels() {
    // SAFETY: it only changes how Windows answers this program.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

pub fn pointer() -> (i32, i32) {
    let mut spot = POINT::default();
    // SAFETY: a place for the answer.
    let _ = unsafe { GetCursorPos(&mut spot) };
    (spot.x, spot.y)
}

pub fn move_pointer((x, y): (i32, i32)) {
    // SAFETY: it only gets numbers.
    let _ = unsafe { SetCursorPos(x, y) };
}

/// When somebody has used the mouse or the keyboard last, on a clock of Windows.
pub fn last_input() -> u32 {
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, ..Default::default() };
    // SAFETY: a place for the answer, with its size.
    let _ = unsafe { GetLastInputInfo(&mut last) };
    last.dwTime
}

fn send(kind: INPUT_TYPE, what: INPUT_0) {
    // SAFETY: a list with its length, which Windows only reads.
    unsafe { SendInput(&[INPUT { r#type: kind, Anonymous: what }], size_of::<INPUT>() as i32) };
}

/// Without the mark by which LightTravel knows its own clicks. For Windows and for LightTravel, that is a real mouse.
pub fn use_the_mouse(how: MOUSE_EVENT_FLAGS) {
    send(INPUT_MOUSE, INPUT_0 { mi: MOUSEINPUT { dwFlags: how, ..Default::default() } });
}

pub fn use_the_keyboard(key: VIRTUAL_KEY, how: KEYBD_EVENT_FLAGS) {
    send(INPUT_KEYBOARD, INPUT_0 { ki: KEYBDINPUT { wVk: key, dwFlags: how, ..Default::default() } });
}

/// Where a window begins that nobody can see, beyond the right edge of the last screen.
pub fn beyond_the_edge() -> i32 {
    // SAFETY: questions about the screens.
    unsafe { 200 + GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN) }
}
