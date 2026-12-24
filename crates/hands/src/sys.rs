// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What Windows says and does. All of the unsafe code of this crate is here.
//!
//! SAFETY for all calls: Windows checks every handle, also one of a window that is gone by now, and whatever gets a pointer
//! is a local variable that outlives the call.

use std::env;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, Once};
use std::thread;
use std::time::Duration;

use lighttravel_windows::{Area, Desktop, MARKER, Window, this_desktop};
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::{NormalizationKD, NormalizeString};
use windows::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Input::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Interface, PCWSTR, w};

use crate::computer::{Button, Computer, Event, Keyboard, Later, open};
use crate::input::EXTENDED;
use crate::messages::NO_KEY;
use crate::open::Shell as Opens;
use crate::watch::Input;

/// The computer of the person. Whoever asks for it counts in pixels from then on.
pub fn this_computer() -> Arc<dyn Computer> {
    this_desktop();
    Arc::new(Real)
}

struct Real;

fn point((x, y): (i32, i32)) -> POINT {
    POINT { x, y }
}

/// What the last call of Windows on this thread has complained about.
fn trouble() -> u32 {
    unsafe { GetLastError() }.0
}

impl Computer for Real {
    fn desk(&self) -> &dyn Desktop {
        this_desktop()
    }

    fn same(&self) -> Arc<dyn Computer> {
        this_computer()
    }

    fn child_at(&self, window: Window, x: i32, y: i32) -> Window {
        let (x, y) = self.inside_of(window, (x, y));
        let seen = CWP_SKIPINVISIBLE | CWP_SKIPDISABLED | CWP_SKIPTRANSPARENT;
        unsafe { ChildWindowFromPointEx(window.into(), POINT { x, y }, seen) }.into()
    }

    fn inside_of(&self, window: Window, at: (i32, i32)) -> (i32, i32) {
        let mut at = point(at);
        let _ = unsafe { ScreenToClient(window.into(), &mut at) };
        (at.x, at.y)
    }

    fn outside_of(&self, window: Window, at: (i32, i32)) -> (i32, i32) {
        let mut at = point(at);
        let _ = unsafe { ClientToScreen(window.into(), &mut at) };
        (at.x, at.y)
    }

    fn room(&self, window: Window) -> (i32, i32) {
        let mut r = RECT::default();
        let _ = unsafe { GetClientRect(window.into(), &mut r) };
        (r.right, r.bottom)
    }

    fn knows_double_clicks(&self, window: Window) -> bool {
        (unsafe { GetClassLongW(window.into(), GCL_STYLE) }) & CS_DBLCLKS.0 != 0
    }

    fn thread(&self, window: Window) -> u32 {
        unsafe { GetWindowThreadProcessId(window.into(), None) }
    }

    fn keyboard(&self, thread: u32) -> Keyboard {
        let mut found = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let _ = unsafe { GetGUIThreadInfo(thread, &mut found) };
        let r = found.rcCaret;
        let caret = Window::from(found.hwndCaret);
        Keyboard {
            focus: found.hwndFocus.into(),
            capture: found.hwndCapture.into(),
            moved: found.flags.contains(GUI_INMOVESIZE).then(|| found.hwndMoveSize.into()),
            caret: caret.is_some().then(|| (caret, Area::new(r.left, r.top, r.right, r.bottom))),
        }
    }

    fn post(&self, window: Window, message: u32, what: usize, place: isize) -> Result<(), u32> {
        let posted = unsafe { PostMessageW(Some(window.into()), message, WPARAM(what), LPARAM(place)) };
        posted.map_err(|no| no.code().0 as u32 & 0xFFFF)
    }

    fn ask(&self, window: Window, seconds: f64) -> Result<(), u32> {
        let milliseconds = (seconds * 1000.0).round() as u32;
        unsafe {
            SetLastError(NO_ERROR);
            match SendMessageTimeoutW(window.into(), WM_NULL, WPARAM(0), LPARAM(0), SMTO_NORMAL, milliseconds, None) {
                LRESULT(0) => Err(trouble()),
                _ => Ok(()),
            }
        }
    }

    fn join(&self, thread: u32, join: bool) -> bool {
        unsafe {
            // A thread that has not talked to Windows yet has no keys to share.
            let _ = PeekMessageW(&mut MSG::default(), None, WM_USER, WM_USER, PM_NOREMOVE);
            let done = AttachThreadInput(GetCurrentThreadId(), thread, join).as_bool();
            // Windows brings the shared keys up to date when the first of the two asks for one. That must not be the
            // app: it would undo what we let it believe, and the person's ctrl would be in the AI's click.
            if done && join {
                self.is_on(NO_KEY);
            }
            done
        }
    }

    fn table(&self) -> [u8; 256] {
        let mut table = [0; 256];
        let _ = unsafe { GetKeyboardState(&mut table) };
        table
    }

    fn set_table(&self, table: &[u8; 256]) {
        let _ = unsafe { SetKeyboardState(table) };
    }

    fn is_on(&self, key: u16) -> bool {
        (unsafe { GetKeyState(key as i32) }) & 1 != 0
    }

    fn is_down(&self, key: u16) -> bool {
        unsafe { GetAsyncKeyState(key as i32) < 0 }
    }

    fn scan_code(&self, key: u16) -> u16 {
        unsafe { MapVirtualKeyW(key as u32, MAPVK_VK_TO_VSC) as u16 }
    }

    fn key_for(&self, letter: u16) -> Option<u16> {
        let found = unsafe { VkKeyScanW(letter) };
        (found != -1).then_some(found as u16 & 0xFF)
    }

    fn pointer(&self) -> (i32, i32) {
        self.desk(); // so that this thread counts in pixels
        let mut at = POINT::default();
        let _ = unsafe { GetCursorPos(&mut at) };
        (at.x, at.y)
    }

    fn send(&self, events: &[Event]) -> usize {
        if events.is_empty() {
            return 0;
        }
        self.desk();
        let inputs: Vec<INPUT> = events.iter().map(|event| input(*event)).collect();
        if !thread::panicking() {
            LET_GO_IN_A_PANIC.call_once(|| {
                let before = std::panic::take_hook();
                std::panic::set_hook(Box::new(move |about| {
                    let_go();
                    before(about);
                }));
            });
        }
        let mut down = open(&DOWN);
        let taken = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) as usize };
        events[..taken].iter().for_each(|event| event.keep_book(&mut down));
        taken
    }

    fn later(&self, seconds: f64, what: Later) -> Later {
        let what = Arc::new(Mutex::new(Some(what)));
        let run = move || {
            thread::sleep(Duration::from_secs_f64(seconds));
            let what = open(&what).take();
            if let Some(what) = what {
                what();
            }
        };
        match thread::Builder::new().name("lighttravel-later".into()).spawn(run.clone()) {
            Ok(thread) => Box::new(move || drop(thread.join())),
            Err(_) => {
                run(); // there is no thread to be had, so whoever wants it waits
                Box::new(|| ())
            }
        }
    }
}

/// What brings up again the real keys and buttons that are down because of LightTravel.
static DOWN: Mutex<Vec<Event>> = Mutex::new(vec![]);
static LET_GO_IN_A_PANIC: Once = Once::new();

/// Brings them all up at once.
pub fn let_go() {
    // Whoever has it right now may be the one that falls over.
    let Ok(mut down) = DOWN.try_lock() else { return };
    let inputs: Vec<INPUT> = down.drain(..).map(input).collect();
    if !inputs.is_empty() {
        unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
    }
}

fn input(event: Event) -> INPUT {
    let mouse = |mi| INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } };
    let keys = |key: u16, scan: u16, flags: KEYBD_EVENT_FLAGS, down: bool| {
        let flags = if down { flags } else { flags | KEYEVENTF_KEYUP };
        let ki = KEYBDINPUT { wVk: VIRTUAL_KEY(key), wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: MARKER };
        INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
    };
    match event {
        Event::Mouse { x, y, button } => {
            let (dx, dy) = in_all_screens(x, y);
            let flags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
            let flags = button.map_or(flags, |(button, down)| flags | press(button, down));
            mouse(MOUSEINPUT { dx, dy, dwFlags: flags, dwExtraInfo: MARKER, ..Default::default() })
        }
        Event::Wheel { sideways, turn } => {
            let flags = if sideways { MOUSEEVENTF_HWHEEL } else { MOUSEEVENTF_WHEEL };
            mouse(MOUSEINPUT { mouseData: turn as u32, dwFlags: flags, dwExtraInfo: MARKER, ..Default::default() })
        }
        Event::Key { key, down } => {
            let place = unsafe { MapVirtualKeyW(key as u32, MAPVK_VK_TO_VSC) } as u16; // many games read only that
            keys(key, place, if EXTENDED.contains(&key) { KEYEVENTF_EXTENDEDKEY } else { Default::default() }, down)
        }
        Event::Letter { unit, down } => keys(0, unit, KEYEVENTF_UNICODE, down),
    }
}

/// A pixel in 65,536ths of all screens together. Windows rounds down when it turns these back into pixels, so they are
/// rounded up here.
fn in_all_screens(x: i32, y: i32) -> (i32, i32) {
    let size = |which| i64::from(unsafe { GetSystemMetrics(which) });
    let part = |at: i32, begin: i64, length: i64| -((begin - at as i64) * 65536).div_euclid(length.max(1)) as i32;
    (
        part(x, size(SM_XVIRTUALSCREEN), size(SM_CXVIRTUALSCREEN)),
        part(y, size(SM_YVIRTUALSCREEN), size(SM_CYVIRTUALSCREEN)),
    )
}

/// Windows means the button on the mouse itself. Whoever holds the mouse in the left hand may have changed their places.
fn press(button: Button, down: bool) -> MOUSE_EVENT_FLAGS {
    let changed = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    let (goes_down, comes_up) = match button {
        Button::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
        _ if (button == Button::Left) != changed => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        _ => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
    };
    if down { goes_down } else { comes_up }
}

// --- the person --------------------------------------------------------------------------------

/// Hears every key and button on this computer, whichever window gets it, and passes them on. It gives nothing to pass on
/// when there was silence for as long as it was told, and ends when nobody listens any more.
pub fn listen(ready: Sender<u32>, mut hears: impl FnMut(Option<Input>) -> Option<Option<f64>>) {
    unsafe {
        let (class, messages_only) = (w!("STATIC"), Some(HWND_MESSAGE));
        let how = (WINDOW_EX_STYLE::default(), WINDOW_STYLE::default());
        let window = CreateWindowExW(how.0, class, None, how.1, 0, 0, 0, 0, messages_only, None, None, None);
        let Ok(window) = window else { return };
        let device =
            |usage| RAWINPUTDEVICE { usUsagePage: 1, usUsage: usage, dwFlags: RIDEV_INPUTSINK, hwndTarget: window };
        let (mouse, keyboard) = (device(2), device(6));
        if RegisterRawInputDevices(&[mouse, keyboard], size_of::<RAWINPUTDEVICE>() as u32).is_err() {
            return;
        }
        let _ = ready.send(GetCurrentThreadId());
        let (mut message, mut wait) = (MSG::default(), INFINITE);
        loop {
            MsgWaitForMultipleObjects(None, false, wait, QS_ALLINPUT);
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                if message.message == WM_QUIT {
                    return;
                }
                if message.message == WM_INPUT
                    && let Some(input) = read(HRAWINPUT(message.lParam.0 as _))
                    && hears(Some(input)).is_none()
                {
                    return;
                }
                DispatchMessageW(&message);
            }
            let Some(next) = hears(None) else { return };
            wait = next.map_or(INFINITE, |seconds| (seconds * 1000.0).ceil().max(0.0) as u32);
        }
    }
}

fn read(event: HRAWINPUT) -> Option<Input> {
    let mut data = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    let header = size_of::<RAWINPUTHEADER>() as u32;
    // SAFETY: Windows writes no more than the size it is told, and says in the header which of them it is.
    unsafe {
        let read = GetRawInputData(event, RID_INPUT, Some((&raw mut data).cast()), &mut size, header);
        if read == 0 || read as usize > size_of::<RAWINPUT>() {
            return None;
        }
        match data.header.dwType {
            0 => {
                let mouse = data.data.mouse;
                Some(Input::Mouse { buttons: mouse.Anonymous.ulButtons, mark: mouse.ulExtraInformation })
            }
            1 => {
                let key = data.data.keyboard;
                Some(Input::Key { key: key.VKey, up: key.Flags & 1 != 0, mark: key.ExtraInformation })
            }
            _ => None,
        }
    }
}

pub fn end_thread(thread: u32) {
    let _ = unsafe { PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
}

// --- opening things -------------------------------------------------------------------------------

/// Whatever opens something may load parts of other programs, which want a thread that is made for them.
pub fn beside<T: Send + 'static>(does: impl FnOnce(&dyn Opens) -> T + Send + 'static) -> T {
    let work = move || unsafe {
        let ready = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let done = does(&Real);
        if ready.is_ok() {
            CoUninitialize();
        }
        done
    };
    thread::spawn(work).join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

impl Opens for Real {
    fn start(&self, target: &str) -> bool {
        let target = HSTRING::from(target);
        let mut how = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            lpFile: PCWSTR(target.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        unsafe { ShellExecuteExW(&mut how) }.is_ok()
    }

    fn run(&self, program: &Path, arguments: &[&str]) -> bool {
        Command::new(program).args(arguments).creation_flags(CREATE_NO_WINDOW.0).spawn().is_ok()
    }

    fn browser(&self) -> String {
        let choice = r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice";
        let kind = registered(HKEY_CURRENT_USER, choice, "ProgId");
        kind.and_then(|kind| registered(HKEY_CLASSES_ROOT, &format!(r"{kind}\shell\open\command"), ""))
            .unwrap_or_default()
    }

    fn shortcut(&self, file: &Path) -> Option<(String, String)> {
        let text =
            |room: &[u16]| String::from_utf16_lossy(&room[..room.iter().position(|c| *c == 0).unwrap_or(room.len())]);
        let (mut target, mut arguments) = (vec![0; 1 << 15], vec![0; 1 << 15]);
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            link.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(file), STGM_READ).ok()?;
            link.GetPath(&mut target, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32).ok()?;
            link.GetArguments(&mut arguments).ok()?;
        }
        Some((text(&target), text(&arguments)))
    }

    fn apart(&self, text: &str) -> String {
        let units: Vec<u16> = text.encode_utf16().collect();
        if units.is_empty() {
            return String::new();
        }
        let mut room = vec![0; 20 * units.len()]; // one letter becomes at most 18
        let length = unsafe { NormalizeString(NormalizationKD, &units, Some(&mut room)) };
        if length > 0 { String::from_utf16_lossy(&room[..length as usize]) } else { text.into() }
    }

    fn variable(&self, name: &str) -> Option<String> {
        env::var(name).ok()
    }

    fn home(&self) -> PathBuf {
        env::home_dir().unwrap_or_default()
    }
}

fn registered(key: HKEY, path: &str, name: &str) -> Option<String> {
    let (path, name) = (HSTRING::from(path), HSTRING::from(name));
    let mut room = vec![0u16; 4096];
    let mut size = size_of_val(&room[..]) as u32;
    let found = unsafe {
        RegGetValueW(key, &path, &name, RRF_RT_REG_SZ, None, Some(room.as_mut_ptr().cast()), Some(&mut size))
    };
    found.is_ok().then(|| String::from_utf16_lossy(&room[..size as usize / 2]).trim_end_matches('\0').into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_are_read_by_windows() {
        let file = env::temp_dir().join(format!("LightTravel test ã {}.lnk", std::process::id()));
        let (target, arguments) = (r"%SystemRoot%\notepad.exe", "\"a file.txt\" /x");
        let its_file = file.clone();
        let read = beside(move |shell| unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            link.SetPath(&HSTRING::from(target)).unwrap();
            link.SetArguments(&HSTRING::from(arguments)).unwrap();
            link.cast::<IPersistFile>().unwrap().Save(&HSTRING::from(its_file.as_path()), true).unwrap();
            shell.shortcut(&its_file)
        });
        std::fs::remove_file(&file).unwrap();
        let (found, its_arguments) = read.unwrap();
        assert!(found.ends_with(target) && its_arguments == arguments, "{found} {its_arguments}");
        assert_eq!(beside(move |shell| shell.shortcut(&file)), None, "it is not there any more");
    }

    #[test]
    fn letters_and_their_accents_come_apart() {
        for (text, apart) in
            [("Ação", "Ac\u{327}a\u{303}o"), ("ＡＢ ﬁ ½ ①", "AB fi 1\u{2044}2 1"), ("", ""), ("🙂 x", "🙂 x")]
        {
            assert_eq!(beside(move |shell| shell.apart(text)), apart);
        }
    }

    #[test]
    fn pixels_come_out_as_they_went_in() {
        let size = |which| i64::from(unsafe { GetSystemMetrics(which) });
        this_desktop();
        let (left, width) = (size(SM_XVIRTUALSCREEN), size(SM_CXVIRTUALSCREEN));
        for x in left..left + width {
            // This is how Windows turns it back.
            assert_eq!(in_all_screens(x as i32, 0).0 as i64 * width / 65536 + left, x);
        }
    }
}
