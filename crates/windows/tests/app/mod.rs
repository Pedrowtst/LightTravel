// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! An app of our own with real windows, in a process of its own, so that it can also hang. It is the test program itself,
//! started once more: `an_app` there does nothing unless it is that second one. Everything here needs a desktop that
//! nobody works at, so it runs only on GitHub's machine.

#![allow(dead_code)] // not every test needs all of it

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use lighttravel_windows::{Window, class_of, is_open, outline_of, program_of, top_windows};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{COLOR_WINDOW, HBRUSH};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

const IT_IS_THE_APP: &str = "LIGHTTRAVEL_TEST_APP";
const PATIENCE: Duration = Duration::from_secs(20); // with a computer that is busy

const HANG: u32 = WM_APP + 1; // for so many milliseconds
const MENU: u32 = WM_APP + 2; // opens one, and tells what was chosen

/// Whether real windows may open here, and the only turn at the one desktop there is.
pub fn a_desktop_for_us() -> Option<MutexGuard<'static, ()>> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    std::env::var_os("CI")?;
    Some(ONE_AT_A_TIME.lock().unwrap_or_else(|broken| broken.into_inner()))
}

/// Waits until it is so.
#[track_caller]
pub fn until(what: &str, mut is_so: impl FnMut() -> bool) {
    let end = Instant::now() + PATIENCE;
    while !is_so() {
        assert!(Instant::now() < end, "never came: {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

/// From outside: the running app, which ends with this.
pub struct App {
    process: Child,
    said: Receiver<String>,
    pub window: Window,
    pub parts: Vec<Window>,
}

impl App {
    /// The kind of its window, and of the parts in it. Each part gets a row of its own, 40 pixels high.
    pub fn start(kind: &str, title: &str, parts: &[&str]) -> App {
        let mut process = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "an_app", "--nocapture", "--test-threads=1"])
            .env(IT_IS_THE_APP, [&[kind, title], parts].concat().join("|"))
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (give, said) = channel();
        let mut lines = BufReader::new(process.stdout.take().unwrap()).lines().map_while(|line| line.ok());
        thread::spawn(move || lines.all(|line| give.send(line).is_ok()));
        let mut app = App { process, said, window: Window::NONE, parts: vec![] };
        let ready = app.says("windows ");
        let mut windows = ready.split(' ').skip(1).map(|number| Window(number.parse().unwrap()));
        app.window = windows.next().unwrap();
        app.parts = windows.collect();
        app
    }

    pub fn id(&self) -> u32 {
        self.process.id()
    }

    /// The next line that begins like this. Others before it are left out.
    #[track_caller]
    pub fn says(&self, beginning: &str) -> String {
        let (end, mut others) = (Instant::now() + PATIENCE, vec![]);
        loop {
            let line = self.said.recv_timeout(end.saturating_duration_since(Instant::now()));
            let line = line.unwrap_or_else(|_| panic!("it never said {beginning:?}, only {others:?}"));
            if let Some(at) = line.find(beginning) {
                return line[at..].to_owned(); // the test program writes something before the first one
            }
            others.push(line);
        }
    }

    /// Everything it has said by now.
    pub fn said(&self) -> Vec<String> {
        thread::sleep(Duration::from_millis(100));
        self.said.try_iter().collect()
    }

    pub fn hang(&self, milliseconds: usize) {
        let window = HWND(self.window.0 as _);
        unsafe { PostMessageW(Some(window), HANG, WPARAM(milliseconds), LPARAM(0)) }.unwrap();
        self.says("hangs");
    }

    /// Opens a menu in the upper left corner of its window, and waits until it is there to stay.
    pub fn open_menu(&self) -> Window {
        let is_menu = |w: &Window| class_of(*w) == "#32768" && program_of(*w) == self.id() && is_open(*w);
        let find = || top_windows().into_iter().find(is_menu).unwrap_or_default();
        let mut menu = Window::NONE;
        until("its menu stays open", || {
            // Something that comes to the front at the same moment closes it again.
            if !find().is_some() {
                unsafe { PostMessageW(Some(HWND(self.window.0 as _)), MENU, WPARAM(0), LPARAM(0)) }.unwrap();
            }
            thread::sleep(Duration::from_millis(200));
            menu = find();
            menu.is_some() && outline_of(menu).height() > 20
        });
        menu
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

/// From inside: opens its windows and tells what they hear, until somebody ends it.
pub fn run_if_it_is_the_app() {
    let Ok(wanted) = std::env::var(IT_IS_THE_APP) else { return };
    let mut wanted = wanted.split('|');
    let (kind, title) = (wanted.next().unwrap(), wanted.next().unwrap());
    FORGETS.store(kind.starts_with("Chrome_"), SeqCst);
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let window = open(kind, title, WS_OVERLAPPEDWINDOW | WS_VISIBLE, (120, 80, 400, 300), None);
        let parts: Vec<HWND> = wanted
            .enumerate()
            .map(|(i, kind)| {
                let (kind, style) = kind.split_once(':').unwrap_or((kind, "0"));
                let style = WINDOW_STYLE(style.parse().unwrap()) | WS_CHILD | WS_VISIBLE | WS_TABSTOP;
                open(kind, "", style, (10, 10 + 40 * i as i32, 300, 30), Some(window))
            })
            .collect();
        let numbers: Vec<String> =
            [&[window], &parts[..]].concat().iter().map(|w| (w.0 as isize).to_string()).collect();
        println!("windows {}", numbers.join(" "));
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    std::process::exit(0);
}

/// A class that Windows does not know is one of ours, which tells everything it hears.
unsafe fn open(
    kind: &str,
    title: &str,
    style: WINDOW_STYLE,
    (x, y, w, h): (i32, i32, i32, i32),
    inside: Option<HWND>,
) -> HWND {
    let (kind, title) = (HSTRING::from(kind), HSTRING::from(title));
    unsafe {
        let class = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(hears),
            lpszClassName: PCWSTR(kind.as_ptr()),
            hbrBackground: HBRUSH((COLOR_WINDOW.0 + 1) as _),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap(),
            ..Default::default()
        };
        if GetClassInfoW(None, PCWSTR(kind.as_ptr()), &mut WNDCLASSW::default()).is_err() {
            RegisterClassW(&class);
        }
        CreateWindowExW(Default::default(), &kind, &title, style, x, y, w, h, inside, None, None, None).unwrap()
    }
}

/// Chrome takes no keys any more when another window comes to the front, until somebody clicks in it or tells it that it is
/// active. A key that has not come up in between is only repeated for it, whatever Windows says. So does an app here with a
/// name like Chrome's.
static FORGETS: AtomicBool = AtomicBool::new(false);
static HAS_FORGOTTEN: AtomicBool = AtomicBool::new(false);
static DOWN: Mutex<Vec<usize>> = Mutex::new(vec![]);

unsafe extern "system" fn hears(window: HWND, message: u32, what: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_ACTIVATE if FORGETS.load(SeqCst) => {
            let forgets = what.0 & 0xFFFF == 0;
            HAS_FORGOTTEN.store(forgets, SeqCst);
            println!("{}", if forgets { "forgets its keys" } else { "is active" });
        }
        WM_LBUTTONDOWN => HAS_FORGOTTEN.store(false, SeqCst),
        WM_KEYDOWN if FORGETS.load(SeqCst) && l.0 & 1 << 30 == 0 && DOWN.lock().unwrap().contains(&what.0) => {
            println!("takes a new key for a repeated one");
        }
        _ => {}
    }
    if [WM_KEYDOWN, WM_KEYUP].contains(&message) {
        let mut down = DOWN.lock().unwrap();
        down.retain(|key| *key != what.0);
        down.extend((message == WM_KEYDOWN).then_some(what.0));
    }
    if [WM_KEYDOWN, WM_KEYUP, WM_CHAR].contains(&message) && HAS_FORGOTTEN.load(SeqCst) {
        return LRESULT(0);
    }
    let held = || {
        let keys = [(VK_SHIFT, "shift"), (VK_CONTROL, "ctrl"), (VK_MENU, "alt"), (VK_LBUTTON, "left")];
        let held: Vec<&str> =
            keys.iter().filter(|(key, _)| unsafe { GetKeyState(key.0 as i32) } < 0).map(|(_, name)| *name).collect();
        held.join("+")
    };
    let name = match message {
        WM_MOUSEMOVE => "move",
        WM_LBUTTONDOWN => "down",
        WM_LBUTTONUP => "up",
        WM_LBUTTONDBLCLK => "again",
        WM_RBUTTONDOWN => "right down",
        WM_RBUTTONUP => "right up",
        WM_MOUSEWHEEL => "wheel",
        WM_KEYDOWN => "key",
        WM_KEYUP => "key up",
        WM_CHAR => "char",
        WM_COMMAND => "command",
        HANG => {
            println!("hangs");
            thread::sleep(Duration::from_millis(what.0 as u64));
            println!("hangs no more");
            return LRESULT(0);
        }
        MENU => unsafe {
            let (menu, mut corner) = (CreatePopupMenu().unwrap(), RECT::default());
            AppendMenuW(menu, MF_STRING, 1, w!("The first line")).unwrap();
            AppendMenuW(menu, MF_STRING, 2, w!("The second line")).unwrap();
            GetWindowRect(window, &mut corner).unwrap();
            let chosen = TrackPopupMenu(menu, TPM_RETURNCMD, corner.left + 20, corner.top + 40, None, window, None);
            println!("chose {}", chosen.0);
            return LRESULT(0);
        },
        WM_DESTROY if unsafe { GetParent(window) }.is_err() => {
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        _ => return unsafe { DefWindowProcW(window, message, what, l) },
    };
    let (x, y) = (l.0 as i16, (l.0 >> 16) as i16);
    println!("{name} {:#x} {x},{y} [{}]", what.0, held());
    if message == WM_LBUTTONDOWN {
        let _ = unsafe { SetFocus(Some(window)) };
    }
    unsafe { DefWindowProcW(window, message, what, l) }
}

/// A window of this very process, on a thread that does nothing for it.
pub fn a_window_nobody_serves(title: &str) -> Window {
    let title = HSTRING::from(title);
    let (give, take) = channel();
    thread::spawn(move || unsafe {
        let window =
            CreateWindowExW(WS_EX_TOOLWINDOW, w!("STATIC"), &title, WS_POPUP, 0, 0, 10, 10, None, None, None, None);
        give.send(window.unwrap().0 as isize).unwrap();
        thread::sleep(Duration::from_secs(600));
    });
    Window(take.recv().unwrap())
}
