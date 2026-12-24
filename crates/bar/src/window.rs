// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The two windows. One lies over the whole screen, shows everything, and lets every click through.
//! The other shows nothing. It lies where the bar is, takes the mouse and the keyboard, and turns
//! what Windows tells it into what the bar understands.
//!
//! Windows sends messages at any moment, also in the middle of something. So they are only written
//! down here, and dealt with one after the other later on.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::mem::{size_of, take};
use std::thread::sleep;
use std::time::Duration;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::UI::Accessibility::{IRawElementProviderSimple, UiaRootObjectId};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::Ime::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Error, PCWSTR, Result, w};

use crate::access;
use crate::area::Area;
use crate::bar::{Input, Pointer};
use crate::screen::Screen;

/// "LSUT": LightTravel's own mouse and keyboard carry it. An AI must never press the buttons of the bar,
/// and what it types must never end up in there.
const MARKER: u32 = 0x4C53_5554;

/// LightTravel knows its own bar by its title and by how the name of its class begins, also that of a version before 0.6.
const CLASS: PCWSTR = w!("QtLightTravelBar");
const TITLE: PCWSTR = w!("LightTravel");

thread_local! {
    static POST: RefCell<Post> = RefCell::default();
    static READER: RefCell<Option<IRawElementProviderSimple>> = const { RefCell::new(None) };
    static MENU_IS_OPEN: Cell<bool> = const { Cell::new(false) };
    static MEANWHILE: Cell<*mut &'static mut dyn FnMut() -> bool> = const { Cell::new(std::ptr::null_mut()) };
}

/// What has arrived, and what an answer to Windows needs to know at once.
#[derive(Default)]
struct Post {
    inputs: Vec<Input>,
    scale: f64,
    typing: RECT, // where a click takes the keyboard
    pointer: Pointer,
    before: HWND, // the window that had the keyboard
    inside: bool, // the mouse, so that Windows tells when it leaves
    last_click: (i32, POINT, u32),
    half: Option<u16>, // of a letter that comes in two parts
    display_changed: bool,
}

fn with<T>(use_: impl FnOnce(&mut Post) -> T) -> T {
    POST.with_borrow_mut(use_)
}

pub struct Windows {
    pub glass: HWND,
    pub bar: HWND,
    pub hidden_from_capture: bool, // else the glass would see itself
    shape: Vec<(RECT, i32)>,       // what of the bar can be pressed, and how round that is
    caret: Option<RECT>,
    glass_shows: bool,
}

impl Windows {
    /// Both stay hidden until there is something to show.
    pub fn new(screen: &Screen) -> Result<Windows> {
        with(|post| *post = Post { scale: screen.scale, ..Default::default() });
        // Safe, like all calls in this file: every pointer lives until its call is over.
        unsafe {
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(on_message),
                hInstance: GetModuleHandleW(None)?.into(),
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassExW(&class); // fails only when it is there already
            let through = WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE;
            // One pixel short of the screen, so Windows does not treat it as a full-screen app.
            let glass = CreateWindowExW(
                through | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("LightTravel glass"),
                WS_POPUP,
                0,
                0,
                screen.width,
                screen.height - 1,
                None,
                None,
                None,
                None,
            )?;
            SetLayeredWindowAttributes(glass, COLORREF(0), 255, LWA_ALPHA)?;
            // Without the last one, Windows takes the keyboard from the window in front with every click on the bar,
            // also when the bar does not want it, and then nobody has it.
            let bar = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                CLASS,
                TITLE,
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(class.hInstance),
                None,
            )?;
            // An AI would see its own notes in every picture of the screen, and the glass itself.
            let hide = |window| SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE);
            let hidden = hide(glass).and(hide(bar));
            if let Err(why) = &hidden {
                eprintln!("LightTravel shows in pictures of the screen: {why}");
            }
            Ok(Windows {
                glass,
                bar,
                hidden_from_capture: hidden.is_ok(),
                shape: vec![],
                caret: None,
                glass_shows: false,
            })
        }
    }

    pub fn follow(&mut self, screen: &Screen) {
        with(|post| post.scale = screen.scale);
        self.shape.clear();
        let _ = unsafe {
            SetWindowPos(self.glass, None, 0, 0, screen.width, screen.height - 1, SWP_NOACTIVATE | SWP_NOZORDER)
        };
    }

    pub fn show_glass(&mut self, show: bool) {
        if show != self.glass_shows {
            self.glass_shows = show;
            self.show(self.glass, show);
        }
    }

    fn show(&self, window: HWND, show: bool) {
        unsafe {
            let _ = ShowWindow(window, if show { SW_SHOWNOACTIVATE } else { SW_HIDE });
            if show {
                let _ = SetWindowPos(window, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
            }
        }
    }

    /// The bar takes the mouse in these round areas, in pixels, and nowhere else.
    pub fn mold(&mut self, shape: Vec<(RECT, i32)>) {
        if shape == self.shape {
            return;
        }
        let before = std::mem::replace(&mut self.shape, shape);
        let Some(area) = around(&self.shape) else { return self.show(self.bar, false) };
        let inside = |parts: &[(RECT, i32)]| -> Vec<(RECT, i32)> {
            let Some(all) = around(parts) else { return vec![] };
            let moved = |r: RECT| RECT {
                left: r.left - all.left,
                top: r.top - all.top,
                right: r.right - all.left,
                bottom: r.bottom - all.top,
            };
            parts.iter().map(|(part, round)| (moved(*part), *round)).collect()
        };
        let parts = inside(&self.shape);
        if inside(&before) == parts {
            let _ = unsafe {
                SetWindowPos(self.bar, None, area.left, area.top, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER)
            };
            return;
        }
        let size = SIZE { cx: area.right - area.left, cy: area.bottom - area.top };
        let _ = catch_clicks(self.bar, POINT { x: area.left, y: area.top }, size, &parts);
        if before.is_empty() {
            self.show(self.bar, true);
        }
    }

    /// Where a click takes the keyboard, and what the mouse pointer looks like.
    pub fn tell(&self, typing: Option<Area>, pointer: Pointer) {
        let changed = with(|post| {
            post.typing = typing.map_or(RECT::default(), |area| pixels(area, post.scale));
            let inside = post.inside && post.pointer != pointer;
            post.pointer = pointer;
            inside
        });
        if changed {
            set_pointer(pointer);
        }
    }

    /// For input methods, which open their windows beside it, and for magnifiers, which follow it.
    pub fn place_caret(&mut self, caret: Option<Area>) {
        let scale = with(|post| post.scale);
        let caret = caret.map(|area| pixels(area, scale));
        if caret == self.caret {
            return;
        }
        let there = std::mem::replace(&mut self.caret, caret).is_some();
        unsafe {
            let Some(area) = caret else {
                let _ = DestroyCaret();
                return;
            };
            if !there {
                let _ = CreateCaret(self.bar, None, 1, area.bottom - area.top);
            }
            let mut spots = [POINT { x: area.left, y: area.top }, POINT { x: area.right, y: area.bottom }];
            MapWindowPoints(None, Some(self.bar), &mut spots);
            let _ = SetCaretPos(spots[0].x, spots[0].y);
            let writer = ImmGetContext(self.bar);
            if !writer.is_invalid() {
                let area = RECT { left: spots[0].x, top: spots[0].y, right: spots[1].x + 1, bottom: spots[1].y };
                let beside = CANDIDATEFORM { dwIndex: 0, dwStyle: CFS_EXCLUDE, ptCurrentPos: spots[0], rcArea: area };
                let _ = ImmSetCandidateWindow(writer, &beside);
                let _ = ImmReleaseContext(self.bar, writer);
            }
        }
    }

    pub fn activate(&self) {
        remember(self.bar);
        take_keyboard(self.bar);
    }

    pub fn give_back(&self) {
        let before = with(|post| post.before);
        unsafe {
            if !before.is_invalid() && GetForegroundWindow() == self.bar {
                let _ = SetForegroundWindow(before);
            }
        }
    }
}

impl Drop for Windows {
    fn drop(&mut self) {
        for window in [self.bar, self.glass] {
            let _ = unsafe { DestroyWindow(window) };
        }
        READER.set(None);
    }
}

/// Another program can be in there for a moment, as those that keep a history are after every copy.
fn open_clipboard(owner: HWND) -> Result<()> {
    let open = || unsafe { OpenClipboard(Some(owner)) };
    for _ in 0..20 {
        if open().is_ok() {
            return Ok(());
        }
        sleep(Duration::from_millis(5));
    }
    open()
}

pub fn set_clipboard(owner: HWND, text: &str) -> Result<()> {
    let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        open_clipboard(owner)?;
        let fill = || -> Result<()> {
            EmptyClipboard()?;
            let memory = GlobalAlloc(GMEM_MOVEABLE, size_of_val(text.as_slice()))?;
            let place = GlobalLock(memory).cast::<u16>();
            if place.is_null() {
                return Err(Error::from_thread());
            }
            place.copy_from_nonoverlapping(text.as_ptr(), text.len());
            let _ = GlobalUnlock(memory);
            SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(memory.0)))?; // it belongs to Windows now
            Ok(())
        };
        let filled = fill();
        CloseClipboard()?;
        filled
    }
}

/// Where the mouse is, in pixels.
pub fn mouse() -> Option<(f64, f64)> {
    let mut at = POINT::default();
    unsafe { GetCursorPos(&mut at) }.ok()?;
    Some((at.x.into(), at.y.into()))
}

pub fn clipboard(owner: HWND) -> Option<String> {
    unsafe {
        open_clipboard(owner).ok()?;
        let text = GetClipboardData(CF_UNICODETEXT.0 as u32).ok().and_then(|data| {
            let memory = HGLOBAL(data.0);
            let place = GlobalLock(memory).cast::<u16>();
            if place.is_null() {
                return None;
            }
            let units = std::slice::from_raw_parts(place, GlobalSize(memory) / 2);
            let end = units.iter().position(|unit| *unit == 0).unwrap_or(units.len());
            let text = String::from_utf16_lossy(&units[..end]);
            let _ = GlobalUnlock(memory);
            Some(text)
        });
        let _ = CloseClipboard();
        text
    }
}

/// The menu that people expect after a click with the right button. Returns which of its lines they
/// have chosen, once it is closed. Until then, "meanwhile" runs sixty times a second. When it says no,
/// the menu closes by itself.
pub fn ask_menu(
    window: HWND,
    at: (f64, f64),
    scale: f64,
    can: [bool; 6],
    meanwhile: &mut dyn FnMut() -> bool,
) -> Option<usize> {
    let words = [w!("Undo"), w!("Cut"), w!("Copy"), w!("Paste"), w!("Delete"), w!("Select all")];
    let mut meanwhile = meanwhile;
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        for (i, word) in words.into_iter().enumerate() {
            let grey = if can[i] { MF_ENABLED } else { MF_GRAYED };
            let _ = AppendMenuW(menu, MF_STRING | grey, i + 1, word);
            if i == 0 || i == 4 {
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            }
        }
        // Safe: Windows calls it only from inside of TrackPopupMenu, and both outlive that.
        MEANWHILE.set((&raw mut meanwhile).cast());
        MENU_IS_OPEN.set(true);
        SetTimer(Some(window), 1, 16, None);
        let (x, y) = ((at.0 * scale) as i32, (at.1 * scale) as i32);
        let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY, x, y, None, window, None);
        let _ = KillTimer(Some(window), 1);
        MEANWHILE.set(std::ptr::null_mut());
        MENU_IS_OPEN.set(false);
        let _ = DestroyMenu(menu);
        (chosen.0 as usize).checked_sub(1)
    }
}

/// Lets Windows deliver what is waiting, and returns what the person has done.
pub fn read() -> Vec<Input> {
    let mut message = MSG::default();
    let to_the_menu = MENU_IS_OPEN.get(); // it has a loop of its own, and needs every key and click
    unsafe {
        while !to_the_menu && PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            let kind = message.message;
            let from_a_hand =
                (WM_KEYFIRST..=WM_KEYLAST).contains(&kind) || (WM_MOUSEFIRST..=WM_MOUSELAST).contains(&kind);
            if from_a_hand && GetMessageExtraInfo().0 as u32 == MARKER {
                continue;
            }
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    with(|post| take(&mut post.inputs))
}

/// Who answers when a screen reader asks what is in the bar.
pub fn set_reader(whole: IRawElementProviderSimple) {
    READER.set(Some(whole));
}

/// True once after the size, the scale or the number of the screens has changed.
pub fn display_changed() -> bool {
    with(|post| take(&mut post.display_changed))
}

fn pixels(area: Area, scale: f64) -> RECT {
    let whole = |units: f64| (units * scale).round() as i32;
    RECT { left: whole(area.x), top: whole(area.y), right: whole(area.right()), bottom: whole(area.bottom()) }
}

fn set_pointer(pointer: Pointer) {
    let name = match pointer {
        Pointer::Arrow => IDC_ARROW,
        Pointer::Hand => IDC_HAND,
        Pointer::Text => IDC_IBEAM,
    };
    unsafe { SetCursor(LoadCursorW(None, name).ok()) };
}

/// The smallest area that holds all of these.
fn around(parts: &[(RECT, i32)]) -> Option<RECT> {
    parts.iter().map(|(part, _)| *part).reduce(|a, b| RECT {
        left: a.left.min(b.left),
        top: a.top.min(b.top),
        right: a.right.max(b.right),
        bottom: a.bottom.max(b.bottom),
    })
}

/// Windows lets a click through where a window like this is empty. So the bar is filled with the
/// weakest black there is, one part of 255, which nobody can see.
fn catch_clicks(window: HWND, at: POINT, size: SIZE, parts: &[(RECT, i32)]) -> Result<()> {
    let (w, h) = (size.cx, size.cy);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    unsafe {
        let mut place: *mut c_void = std::ptr::null_mut();
        let picture = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut place, None, 0)?;
        let rows = std::slice::from_raw_parts_mut(place.cast::<u32>(), (w * h) as usize);
        for (part, round) in parts {
            let (r, wide, high) = (*round as f64, (part.right - part.left) as usize, (part.bottom - part.top) as f64);
            let all = rows.chunks_exact_mut(w as usize).skip(part.top as usize).take(high as usize);
            for (y, row) in all.enumerate() {
                // How far the round corners reach into this row.
                let middle = y as f64 + 0.5;
                let up = (r - middle).max(middle - (high - r)).max(0.0);
                let cut = ((r - (r * r - up * up).max(0.0).sqrt()).round() as usize).min(wide / 2);
                row[part.left as usize..part.right as usize][cut..wide - cut].fill(1 << 24);
            }
        }
        let from = CreateCompatibleDC(None);
        let old = SelectObject(from, picture.into());
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
            ..Default::default()
        };
        let start = POINT::default();
        let done = UpdateLayeredWindow(
            window,
            None,
            Some(&at),
            Some(&size),
            Some(from),
            Some(&start),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );
        SelectObject(from, old);
        let _ = DeleteDC(from);
        let _ = DeleteObject(picture.into());
        done
    }
}

/// Whoever has the keyboard now gets it back later.
fn remember(ours: HWND) {
    let front = unsafe { GetForegroundWindow() };
    if !front.is_invalid() && front != ours {
        with(|post| post.before = front);
    }
}

fn take_keyboard(ours: HWND) {
    unsafe {
        let _ = SetForegroundWindow(ours);
        let _ = SetFocus(Some(ours));
    }
}

fn pressed(key: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(key.0 as i32) < 0 }
}

unsafe extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let done = LRESULT(0);
    let post = |input: Input| {
        with(|post| post.inputs.push(input));
        done
    };
    // In units of the desktop. Windows counts from the corner of the window, or of the screen.
    let spot = || {
        let mut at = POINT { x: l.0 as i16 as i32, y: (l.0 >> 16) as i16 as i32 };
        let _ = unsafe { ClientToScreen(window, &mut at) };
        at
    };
    let units = |at: POINT| with(|post| (at.x as f64 / post.scale, at.y as f64 / post.scale));
    match message {
        WM_MOUSEACTIVATE => {
            remember(window);
            LRESULT(MA_NOACTIVATE as isize)
        }
        WM_SETFOCUS => post(Input::Active(true)),
        WM_KILLFOCUS => post(Input::Active(false)),
        WM_MOUSEMOVE => {
            if !with(|post| std::mem::replace(&mut post.inside, true)) {
                let mut leaving = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: window,
                    dwHoverTime: 0,
                };
                let _ = unsafe { TrackMouseEvent(&mut leaving) };
            }
            post(Input::Move(units(spot())))
        }
        WM_MOUSELEAVE => {
            with(|post| post.inside = false);
            post(Input::Leave)
        }
        WM_LBUTTONDOWN => {
            let at = spot();
            let typing = with(|post| post.typing);
            if at.x >= typing.left && at.x < typing.right && at.y >= typing.top && at.y < typing.bottom {
                take_keyboard(window); // nothing else on the bar does that
            }
            unsafe { SetCapture(window) };
            let again = with(|post| {
                let (when, there, count) = post.last_click;
                let (now, wait) = unsafe { (GetMessageTime(), GetDoubleClickTime() as i32) };
                let near = (at.x - there.x).abs() < 5 && (at.y - there.y).abs() < 5;
                let count = if near && now.wrapping_sub(when) < wait { count + 1 } else { 1 };
                post.last_click = (now, at, count);
                count
            });
            post(Input::Press { at: units(at), again, shift: pressed(VK_SHIFT) })
        }
        WM_LBUTTONUP => {
            let _ = unsafe { ReleaseCapture() };
            post(Input::Release(units(spot())))
        }
        WM_RBUTTONUP => post(Input::Menu(units(spot()))),
        WM_SETCURSOR if l.0 as u16 as u32 == HTCLIENT => {
            set_pointer(with(|post| post.pointer));
            LRESULT(1)
        }
        WM_KEYDOWN => {
            // Both together are the right Alt key, which writes letters on many keyboards.
            let ctrl = pressed(VK_CONTROL) && !pressed(VK_MENU);
            post(Input::Key { key: VIRTUAL_KEY(w.0 as u16), shift: pressed(VK_SHIFT), ctrl })
        }
        WM_KEYUP => post(Input::KeyUp(VIRTUAL_KEY(w.0 as u16))),
        WM_CHAR => {
            let unit = w.0 as u16;
            let text = with(|post| match (post.half.take(), unit) {
                (_, 0xD800..=0xDBFF) => {
                    post.half = Some(unit);
                    None
                }
                (Some(first), _) => String::from_utf16(&[first, unit]).ok(),
                (None, _) => String::from_utf16(&[unit]).ok(),
            });
            text.map_or(done, |text| post(Input::Text(text)))
        }
        WM_IME_SETCONTEXT => {
            // The bar shows by itself what an input method is writing.
            let without = LPARAM(l.0 & !(ISC_SHOWUICOMPOSITIONWINDOW as isize));
            unsafe { DefWindowProcW(window, message, w, without) }
        }
        WM_IME_STARTCOMPOSITION => done,
        WM_IME_COMPOSITION => {
            for input in unsafe { draft(window, l) } {
                post(input);
            }
            done
        }
        WM_IME_ENDCOMPOSITION => post(Input::Draft(None)),
        WM_CLOSE => post(Input::Close),
        WM_GETOBJECT if l.0 as i32 == UiaRootObjectId => match READER.with_borrow(Clone::clone) {
            Some(whole) => access::answer(window, w, l, &whole),
            None => unsafe { DefWindowProcW(window, message, w, l) },
        },
        WM_DESTROY => {
            access::leave(window);
            done
        }
        WM_TIMER => {
            let meanwhile = MEANWHILE.replace(std::ptr::null_mut()); // never one inside of the other
            if !meanwhile.is_null() {
                let goes_on = unsafe { (*meanwhile)() };
                MEANWHILE.set(meanwhile);
                if !goes_on {
                    let _ = unsafe { EndMenu() };
                }
            }
            done
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => {
            with(|post| post.display_changed = true);
            done
        }
        _ => unsafe { DefWindowProcW(window, message, w, l) },
    }
}

/// What an input method has finished, and what it is still writing.
unsafe fn draft(window: HWND, what: LPARAM) -> Vec<Input> {
    let mut inputs = vec![];
    unsafe {
        let writer = ImmGetContext(window);
        let read = |part: IME_COMPOSITION_STRING| {
            let size = ImmGetCompositionStringW(writer, part, None, 0).max(0) as usize;
            let mut text = vec![0u16; size / 2];
            ImmGetCompositionStringW(writer, part, Some(text.as_mut_ptr().cast()), size as u32);
            text
        };
        if what.0 as u32 & GCS_RESULTSTR.0 != 0 {
            inputs.push(Input::Draft(None));
            inputs.push(Input::Text(String::from_utf16_lossy(&read(GCS_RESULTSTR))));
        }
        if what.0 as u32 & GCS_COMPSTR.0 != 0 {
            let text = read(GCS_COMPSTR);
            let caret = ImmGetCompositionStringW(writer, GCS_CURSORPOS, None, 0).clamp(0, text.len() as i32);
            inputs.push(Input::Draft((!text.is_empty()).then_some((text, caret as usize))));
        }
        let _ = ImmReleaseContext(window, writer);
    }
    inputs
}
