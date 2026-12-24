// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The icon beside the clock, and its menu. They have a thread of their own, because Windows comes back
//! from a menu only when it is closed, and because the bar shall not wait for the taskbar.

use std::cell::RefCell;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{MSAA_MENU_SIG, MSAAMENUINFO};
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODS_SELECTED};
use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, PWSTR, Result, w};

use crate::screen::{Screen, count_in_pixels};
use crate::show::{Mail, Word};
use crate::talk::{Command, Event};

const PRESSED: u32 = WM_APP + 1;
const NIN_KEYSELECT: u32 = NIN_SELECT | NINF_KEY; // the same with the keyboard
const ICONS: &[u8] = include_bytes!("../../../assets/lighttravel.ico");

/// A line of the menu: what it says, whether it is only for a bar that the person can talk to, and
/// what choosing it does.
struct Line {
    says: &'static str,
    talk: bool,
    does: fn() -> Word,
}

const fn line(says: &'static str, talk: bool, does: fn() -> Word) -> Line {
    Line { says, talk, does }
}

const LINES: [Line; 9] = [
    line("Ask LightTravel", true, || Word::Hear(Command::Focus)),
    line("Microphone on or off", true, || Word::Say(Event::ToggleMic)),
    line("Let it talk, or write", true, || Word::Say(Event::ToggleTalk)),
    line("Connect AI apps", false, || Word::Say(Event::AppsOpen)),
    line("Clear the notes on screen", false, || Word::Hear(Command::ClearAnnotations)),
    line("Check for updates", false, || Word::Say(Event::UpdateLook)),
    line("Give feedback", false, || Word::Say(Event::FeedbackPage)),
    line("", false, || Word::Close), // only a line between the others, nobody can choose it
    line("Quit LightTravel", false, || Word::Close),
];

const GROUND: COLORREF = COLORREF(0x25_1D_1A); // blue, green and red
const LETTERS: COLORREF = COLORREF(0xFA_F6_F4);
const CHOSEN: (COLORREF, COLORREF) = (COLORREF(0x53_40_21), COLORREF(0xFF_FF_FF));
const BETWEEN: COLORREF = COLORREF(0x39_32_2F);

pub struct Tray {
    window: Arc<OnceLock<usize>>, // 0 when there is none
    assistant: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Tray {
    pub fn open(mail: Mail, assistant: bool) -> Tray {
        let (window, assistant) = (Arc::new(OnceLock::new()), Arc::new(AtomicBool::new(assistant)));
        let (there, talks) = (window.clone(), assistant.clone());
        let work = move || {
            count_in_pixels();
            if let Err(why) = serve(mail, talks, &there) {
                eprintln!("LightTravel has no icon beside the clock: {why}");
            }
            let _ = there.set(0);
        };
        let thread = thread::Builder::new().name("lighttravel-tray".into()).spawn(work).ok();
        Tray { window, assistant, thread }
    }

    /// The window that the icon belongs to, once it is there.
    pub fn window(&self) -> Option<HWND> {
        self.window.get().filter(|window| **window != 0).map(|window| HWND(*window as *mut _))
    }

    /// The person can talk to it from now on.
    pub fn becomes_assistant(&self) {
        self.assistant.store(true, Relaxed);
    }
}

impl Drop for Tray {
    /// Without a goodbye, the icon would stay there until the mouse comes by.
    fn drop(&mut self) {
        let Some(thread) = self.thread.take() else { return };
        let window = HWND(*self.window.wait() as *mut _);
        if !window.is_invalid() {
            unsafe { SendMessageTimeoutW(window, WM_CLOSE, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 1000, None) };
        }
        let _ = thread.join();
    }
}

struct Icon {
    mail: Mail,
    assistant: Arc<AtomicBool>,
    taskbar_is_new: u32, // the message that says so
    data: NOTIFYICONDATAW,
}

thread_local! { static ICON: RefCell<Option<Icon>> = const { RefCell::new(None) }; }

fn serve(mail: Mail, assistant: Arc<AtomicBool>, there: &OnceLock<usize>) -> Result<()> {
    // Safe, like all calls in this file: every pointer lives until its call is over.
    unsafe {
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(on_message),
            hInstance: GetModuleHandleW(None)?.into(),
            lpszClassName: w!("QtLightTravelTray"), // see CLASS in window.rs
            ..Default::default()
        };
        RegisterClassExW(&class);
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.lpszClassName,
            w!("LightTravel"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(class.hInstance),
            None,
        )?;
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: window,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: PRESSED,
            hIcon: icon()?,
            ..Default::default()
        };
        for (to, from) in data.szTip.iter_mut().zip("LightTravel".encode_utf16()) {
            *to = from;
        }
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        let taskbar_is_new = RegisterWindowMessageW(w!("TaskbarCreated"));
        show(&data);
        ICON.set(Some(Icon { mail, assistant, taskbar_is_new, data }));
        let _ = there.set(window.0 as usize);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    Ok(())
}

/// If there is no taskbar yet, it asks for its icons as soon as it is there.
unsafe fn show(data: &NOTIFYICONDATAW) {
    unsafe {
        let _ = Shell_NotifyIconW(NIM_ADD, data);
        let _ = Shell_NotifyIconW(NIM_SETVERSION, data);
    }
}

/// The one of the pictures in the file that has the size of icons there.
fn icon() -> Result<HICON> {
    let side = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, (Screen::main().scale * 96.0) as u32) };
    let number = |at: usize| u32::from_le_bytes(ICONS[at..at + 4].try_into().unwrap()) as usize;
    let count = u16::from_le_bytes([ICONS[4], ICONS[5]]) as usize;
    let entries = (0..count).map(|i| 6 + 16 * i);
    let wide = |entry: &usize| if ICONS[*entry] == 0 { 256 } else { ICONS[*entry] as i32 };
    let entry = entries.clone().find(|entry| wide(entry) >= side).unwrap_or(6 + 16 * (count - 1));
    let (size, from) = (number(entry + 8), number(entry + 12));
    unsafe { CreateIconFromResourceEx(&ICONS[from..from + size], true, 0x0003_0000, side, side, LR_DEFAULTCOLOR) }
}

fn with<T>(use_: impl FnOnce(&mut Icon) -> T) -> Option<T> {
    ICON.with_borrow_mut(|icon| icon.as_mut().map(use_))
}

unsafe extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        PRESSED => {
            match l.0 as u16 as u32 {
                NIN_SELECT | NIN_KEYSELECT => {
                    with(|icon| {
                        let talks = icon.assistant.load(Relaxed);
                        icon.mail.send(if talks { Word::Hear(Command::Focus) } else { Word::Say(Event::AppsOpen) });
                    });
                }
                WM_CONTEXTMENU => {
                    let at = POINT { x: w.0 as i16 as i32, y: (w.0 >> 16) as i16 as i32 };
                    if let Some(i) = unsafe { ask(window, at) } {
                        with(|icon| icon.mail.send((LINES[i].does)()));
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_MEASUREITEM => unsafe { measure(&mut *(l.0 as *mut MEASUREITEMSTRUCT)) },
        WM_DRAWITEM => unsafe { draw(&*(l.0 as *const DRAWITEMSTRUCT)) },
        WM_CLOSE => unsafe {
            let _ = EndMenu();
            with(|icon| Shell_NotifyIconW(NIM_DELETE, &icon.data));
            let _ = DestroyWindow(window);
            LRESULT(0)
        },
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ if with(|icon| icon.taskbar_is_new) == Some(message) => {
            // Explorer has started again, or the size of its icons has changed.
            with(|icon| unsafe {
                if let Ok(picture) = self::icon() {
                    let _ = DestroyIcon(std::mem::replace(&mut icon.data.hIcon, picture));
                }
                show(&icon.data);
            });
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(window, message, w, l) },
    }
}

/// Opens the menu, and returns the line that was chosen.
unsafe fn ask(window: HWND, at: POINT) -> Option<usize> {
    let talks = with(|icon| icon.assistant.load(Relaxed)).unwrap_or(false);
    // Lines that are painted here have no text for screen readers, unless they carry it like this.
    let mut texts: Vec<Vec<u16>> = LINES.iter().map(|line| line.says.encode_utf16().chain([0]).collect()).collect();
    let spoken: Vec<MSAAMENUINFO> = texts
        .iter_mut()
        .map(|text| MSAAMENUINFO {
            dwMSAASignature: MSAA_MENU_SIG as u32,
            cchWText: text.len() as u32 - 1,
            pszWText: PWSTR(text.as_mut_ptr()),
        })
        .collect();
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        let ground = CreateSolidBrush(GROUND);
        let look = MENUINFO {
            cbSize: size_of::<MENUINFO>() as u32,
            fMask: MIM_BACKGROUND | MIM_STYLE,
            dwStyle: MNS_NOCHECK,
            hbrBack: ground,
            ..Default::default()
        };
        let _ = SetMenuInfo(menu, &look);
        for (i, line) in LINES.iter().enumerate().filter(|(_, line)| talks || !line.talk) {
            let between = line.says.is_empty();
            let item = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_FTYPE | MIIM_ID | MIIM_DATA | MIIM_STATE,
                fType: if between { MFT_OWNERDRAW | MFT_SEPARATOR } else { MFT_OWNERDRAW },
                fState: MFS_ENABLED,
                wID: i as u32 + 1,
                dwItemData: &raw const spoken[i] as usize,
                ..Default::default()
            };
            let _ = InsertMenuItemW(menu, u32::MAX, true, &item);
        }
        // Without this, the menu would stay open when the person clicks somewhere else.
        let _ = SetForegroundWindow(window);
        let chosen =
            TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, at.x, at.y, None, window, None);
        let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        let _ = DeleteObject(ground.into());
        (chosen.0 as usize).checked_sub(1)
    }
}

fn font(k: f64) -> HFONT {
    let height = -(12.0 * k).round() as i32;
    let (w, no) = (FW_NORMAL.0 as i32, 0);
    unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            w,
            no,
            no,
            no,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            DEFAULT_PITCH.0 as u32,
            PCWSTR(w!("Segoe UI").0),
        )
    }
}

unsafe fn measure(item: &mut MEASUREITEMSTRUCT) -> LRESULT {
    let (k, line) = (Screen::main().scale, &LINES[item.itemID as usize - 1]);
    let pixels = |units: f64| (units * k).round() as u32;
    if line.says.is_empty() {
        (item.itemWidth, item.itemHeight) = (10, pixels(9.0));
        return LRESULT(1);
    }
    unsafe {
        let page = GetDC(None);
        let letters = font(k);
        let before = SelectObject(page, letters.into());
        let (text, mut size): (Vec<u16>, _) = (line.says.encode_utf16().collect(), SIZE::default());
        let _ = GetTextExtentPoint32W(page, &text, &mut size);
        SelectObject(page, before);
        let _ = DeleteObject(letters.into());
        ReleaseDC(None, page);
        (item.itemWidth, item.itemHeight) = (size.cx as u32 + pixels(36.0), pixels(28.0));
    }
    LRESULT(1)
}

unsafe fn draw(item: &DRAWITEMSTRUCT) -> LRESULT {
    let (k, line, page) = (Screen::main().scale, &LINES[item.itemID as usize - 1], item.hDC);
    let pixels = |units: f64| (units * k).round() as i32;
    let mut area = item.rcItem;
    unsafe {
        let ground = CreateSolidBrush(GROUND);
        FillRect(page, &area, ground);
        let _ = DeleteObject(ground.into());
        if line.says.is_empty() {
            let brush = CreateSolidBrush(BETWEEN);
            let top = area.top + pixels(4.0);
            let thin =
                RECT { left: area.left + pixels(8.0), top, right: area.right - pixels(8.0), bottom: top + pixels(1.0) };
            FillRect(page, &thin, brush);
            let _ = DeleteObject(brush.into());
            return LRESULT(1);
        }
        let chosen = item.itemState.0 & ODS_SELECTED.0 != 0;
        if chosen {
            let (brush, pen) = (CreateSolidBrush(CHOSEN.0), CreatePen(PS_SOLID, 1, CHOSEN.0));
            let before = (SelectObject(page, brush.into()), SelectObject(page, pen.into()));
            let round = pixels(10.0);
            let _ =
                RoundRect(page, area.left + pixels(4.0), area.top, area.right - pixels(4.0), area.bottom, round, round);
            SelectObject(page, before.0);
            SelectObject(page, before.1);
            let _ = DeleteObject(brush.into());
            let _ = DeleteObject(pen.into());
        }
        let letters = font(k);
        let before = SelectObject(page, letters.into());
        SetBkMode(page, TRANSPARENT);
        SetTextColor(page, if chosen { CHOSEN.1 } else { LETTERS });
        area.left += pixels(18.0);
        let mut text: Vec<u16> = line.says.encode_utf16().collect();
        DrawTextW(page, &mut text, &mut area, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
        SelectObject(page, before);
        let _ = DeleteObject(letters.into());
    }
    LRESULT(1)
}
