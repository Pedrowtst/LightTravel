// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What needs real windows: the keyboard, the mouse, the menus and screen readers.
//!
//! Each test runs on a desktop of its own, which nobody sees. So it takes neither the keyboard nor the
//! mouse from whoever works on this computer. The bar draws nothing there and opens no graphics card.
//! A job holds all of it together: at most 1 GB for each process, and nothing outlives the test.
//! The clipboard would still be that of the person, so nothing here copies, cuts or pastes.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::io::AsRawHandle;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::{self, sleep};
use std::time::{Duration, Instant};

use lighttravel_bar::desktop::in_sight;
use lighttravel_bar::screen::count_in_pixels;
use serde_json::{Value, json};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, SAFEARRAY,
};
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::ProcessStatus::{EnumProcessModules, GetModuleFileNameExW};
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BSTR, HRESULT, HSTRING, PWSTR, Ref, Result, implement, link, w};

const OURS: &str = "lighttravel-test"; // how the names of these desktops begin
const PATIENCE: Duration = Duration::from_secs(10); // with a computer that is busy
const FIELD: &str = "Ask LightTravel or type an instruction";

// --- a desktop of its own ---------------------------------------------------------------

/// Starts this program again on another desktop, and there it runs only the test of this name.
fn alone(name: &str, test: fn()) {
    static ONE_BAR_AT_A_TIME: Mutex<()> = Mutex::new(());
    if this_desktop().starts_with(OURS) {
        count_in_pixels();
        needs_no_keyboard_switch();
        return test();
    }
    let _turn = ONE_BAR_AT_A_TIME.lock().unwrap_or_else(|broken| broken.into_inner());
    let desktop = format!("{OURS}-{name}-{}", std::process::id());
    let program = std::env::current_exe().unwrap();
    let wide = |text: String| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let mut command = wide(format!("\"{}\" --exact {name} --nocapture", program.display()));
    let mut where_ = wide(desktop.clone());
    let (mut says, its_end) = std::io::pipe().unwrap();
    let its_end_too = HANDLE(its_end.as_raw_handle());
    // Safe: every pointer lives until its call is over.
    let (ended, code) = unsafe {
        let _there =
            CreateDesktopW(&HSTRING::from(desktop), None, None, DESKTOP_CONTROL_FLAGS(0), GENERIC_ALL.0, None).unwrap();
        let job = Job::new();
        SetHandleInformation(its_end_too, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT).unwrap();
        let how = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            lpDesktop: PWSTR(where_.as_mut_ptr()),
            dwFlags: STARTF_USESTDHANDLES,
            hStdOutput: its_end_too,
            hStdError: its_end_too,
            ..Default::default()
        };
        let mut child = PROCESS_INFORMATION::default();
        let still = CREATE_SUSPENDED | CREATE_NO_WINDOW; // until the job holds it
        let command = Some(PWSTR(command.as_mut_ptr()));
        CreateProcessW(None, command, None, None, true, still, None, None, &how, &mut child).unwrap();
        AssignProcessToJobObject(job.0, child.hProcess).unwrap();
        ResumeThread(child.hThread);
        let ended = WaitForSingleObject(child.hProcess, 60_000) == WAIT_OBJECT_0;
        let mut code = 0;
        GetExitCodeProcess(child.hProcess, &mut code).unwrap();
        (ended, code)
    }; // with the job, everything in it ends
    drop(its_end);
    let mut said = String::new();
    let _ = says.read_to_string(&mut said);
    assert!(ended && code == 0, "{}{said}", if ended { "" } else { "it hangs\n" });
}

/// Everybody knows Windows' switch for keyboard layouts from beside the clock. On any other desktop it moves
/// into the program that has the keyboard, and draws there. This is how a program says that its desktop
/// needs none.
fn needs_no_keyboard_switch() {
    link!("msctfmonitor.dll" "system" fn InitLocalMsCtfMonitor(flags: u32) -> HRESULT);
    let (without_it, (give, done)) = (2, channel());
    thread::spawn(move || {
        give.send(unsafe { InitLocalMsCtfMonitor(without_it) }).unwrap();
        deliver_messages();
    });
    done.recv().unwrap().unwrap();
}

fn deliver_messages() {
    let mut message = MSG::default();
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        unsafe { DispatchMessageW(&message) };
    }
}

struct Job(HANDLE);

impl Job {
    fn new() -> Job {
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION { ProcessMemoryLimit: 1 << 30, ..Default::default() };
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_PROCESS_MEMORY;
        let (kind, size) = (JobObjectExtendedLimitInformation, size_of_val(&limits) as u32);
        unsafe {
            let job = CreateJobObjectW(None, None).unwrap();
            SetInformationJobObject(job, kind, (&raw const limits).cast(), size).unwrap();
            Job(job)
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn this_desktop() -> String {
    let mut name = [0u16; 128];
    unsafe {
        let desktop = HANDLE(GetThreadDesktop(GetCurrentThreadId()).unwrap().0);
        let size = size_of_val(&name) as u32;
        GetUserObjectInformationW(desktop, UOI_NAME, Some(name.as_mut_ptr().cast()), size, None).unwrap();
    }
    String::from_utf16_lossy(&name).trim_end_matches('\0').to_owned()
}

/// Waits until it is so.
#[track_caller]
fn until(what: &str, mut is_so: impl FnMut() -> bool) {
    let end = Instant::now() + PATIENCE;
    while !is_so() {
        assert!(Instant::now() < end, "never came: {what}");
        sleep(Duration::from_millis(10));
    }
}

// --- the bar ----------------------------------------------------------------------------

struct Bar {
    process: Child,
    commands: Option<ChildStdin>,
    events: Receiver<Value>,
    window: HWND,
    reader: IUIAutomation,
}

impl Bar {
    fn start(arguments: &[&str]) -> Bar {
        let mut process = Command::new(env!("CARGO_BIN_EXE_lighttravel-bar"))
            .arg("--undrawn")
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (give, events) = channel::<Value>();
        let mut lines = BufReader::new(process.stdout.take().unwrap()).lines().map_while(|line| line.ok());
        thread::spawn(move || lines.all(|line: String| give.send(serde_json::from_str(&line).unwrap()).is_ok()));
        assert_eq!(events.recv_timeout(PATIENCE).expect("it does not start")["event"], "ready");
        let window = unsafe { FindWindowW(w!("QtLightTravelBar"), w!("LightTravel")) }.unwrap();
        let reader = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).unwrap()
        };
        let commands = process.stdin.take();
        Bar { process, commands, events, window, reader }
    }

    fn tell(&mut self, command: Value) {
        writeln!(self.commands.as_mut().unwrap(), "{command}").unwrap();
    }

    /// The next thing it says.
    #[track_caller]
    fn says(&self) -> Value {
        self.events.recv_timeout(PATIENCE).expect("it says nothing")
    }

    #[track_caller]
    fn says_nothing(&self) {
        assert_eq!(self.events.recv_timeout(Duration::from_millis(300)).ok(), None);
    }

    /// Ends it like this, and looks whether it was a good end.
    fn ends(mut self, how: impl FnOnce(&mut Bar)) {
        self.opens_no_graphics_card();
        how(&mut self);
        until("its end", || self.process.try_wait().unwrap().is_some());
        assert_eq!(self.process.wait().unwrap().code(), Some(0));
        assert!(unsafe { FindWindowW(w!("QtLightTravelTray"), w!("LightTravel")) }.is_err(), "its icon is still there");
    }

    /// What all these tests have promised: no driver of a graphics card is in there, nor what draws in its
    /// place.
    fn opens_no_graphics_card(&self) {
        let process = HANDLE(self.process.as_raw_handle());
        let (mut modules, mut size) = ([HMODULE::default(); 512], 0);
        unsafe { EnumProcessModules(process, modules.as_mut_ptr(), size_of_val(&modules) as u32, &mut size) }.unwrap();
        let count = size as usize / size_of::<HMODULE>();
        assert!(count > 20);
        for module in &modules[..count] {
            let mut path = [0; 512];
            let length = unsafe { GetModuleFileNameExW(Some(process), Some(*module), &mut path) } as usize;
            let path = String::from_utf16_lossy(&path[..length]).to_lowercase();
            assert!(!path.contains("driverstore") && !path.contains("d3d10warp"), "{path}");
        }
    }

    // --- its windows

    fn shows(&self) -> bool {
        unsafe { IsWindowVisible(self.window) }.as_bool()
    }

    fn area(&self) -> RECT {
        area_of(self.window)
    }

    /// Whether the keyboard is in the bar, and whether there is a caret.
    fn has_keyboard(&self) -> (bool, bool) {
        let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        unsafe { GetGUIThreadInfo(GetWindowThreadProcessId(self.window, None), &mut info) }.unwrap();
        (info.hwndFocus == self.window, info.hwndCaret == self.window)
    }

    // --- a person at the keyboard and with the mouse

    /// It has been dealt with when this comes back.
    fn send(&self, message: u32, w: usize, l: isize) -> isize {
        let mut answer = 0;
        let (w, l, patience) = (WPARAM(w), LPARAM(l), PATIENCE.as_millis() as u32);
        let done = unsafe { SendMessageTimeoutW(self.window, message, w, l, SMTO_NORMAL, patience, Some(&mut answer)) };
        assert!(done.0 != 0, "it does not answer");
        answer as isize
    }

    fn write(&self, text: &str) {
        text.encode_utf16().for_each(|unit| _ = self.send(WM_CHAR, unit as usize, 1));
    }

    fn key(&self, key: VIRTUAL_KEY) {
        self.send(WM_KEYDOWN, key.0 as usize, 1);
        self.send(WM_KEYUP, key.0 as usize, 0xC000_0001);
    }

    /// With Shift or Ctrl held down. This thread shares the state of the keyboard with the bar meanwhile.
    fn key_with(&self, held: VIRTUAL_KEY, key: VIRTUAL_KEY) {
        let (me, it) = unsafe { (GetCurrentThreadId(), GetWindowThreadProcessId(self.window, None)) };
        let hold = |down: bool| unsafe {
            let mut state = [0; 256];
            GetKeyboardState(&mut state).unwrap();
            state[held.0 as usize] = if down { 0x80 } else { 0 };
            SetKeyboardState(&state).unwrap();
        };
        assert!(unsafe { AttachThreadInput(me, it, true) }.as_bool());
        hold(true);
        self.key(key);
        hold(false);
        let _ = unsafe { AttachThreadInput(me, it, false) };
    }

    fn mouse(&self, message: u32, at: (i32, i32)) {
        let (corner, down) = (self.area(), (message != WM_LBUTTONUP) as usize);
        let place = (at.1 - corner.top) << 16 | (at.0 - corner.left) & 0xFFFF;
        unsafe { PostMessageW(Some(self.window), message, WPARAM(down), LPARAM(place as isize)) }.unwrap();
    }

    fn click(&self, at: (i32, i32)) {
        [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP].into_iter().for_each(|message| self.mouse(message, at));
    }

    // --- a person who hears what is there

    fn all(&self) -> Result<Vec<IUIAutomationElement>> {
        unsafe {
            let whole = self.reader.ElementFromHandle(self.window)?;
            let found = whole.FindAll(TreeScope_Children, &self.reader.CreateTrueCondition()?)?;
            (0..found.Length()?).map(|i| found.GetElement(i)).collect()
        }
    }

    /// Everything in the bar, in words. A star is where the keyboard is.
    fn read(&self) -> Vec<String> {
        let words = |e: &IUIAutomationElement| unsafe {
            let kind = match e.CurrentControlType()? {
                kind if kind == UIA_ButtonControlTypeId => "button",
                kind if kind == UIA_EditControlTypeId => "field",
                kind if kind == UIA_TextControlTypeId => "words",
                _ => "?",
            };
            let star = if e.CurrentHasKeyboardFocus()?.as_bool() { " *" } else { "" };
            let off = if e.CurrentIsEnabled()?.as_bool() { "" } else { " (off)" };
            Ok(format!("{kind}: {}{off}{star}", text(e.CurrentName()?)))
        };
        // Something that has just gone is no fault. It is asked again then.
        self.all().and_then(|all| all.iter().map(words).collect::<Result<_>>()).unwrap_or_default()
    }

    /// Waits until exactly this is in the bar.
    #[track_caller]
    fn reads(&self, wanted: &[&str]) {
        let (end, mut last) = (Instant::now() + PATIENCE, vec![]);
        while Instant::now() < end {
            last = self.read();
            if last == wanted {
                return;
            }
            sleep(Duration::from_millis(10));
        }
        assert_eq!(last, wanted);
    }

    #[track_caller]
    fn find(&self, name: &str) -> IUIAutomationElement {
        let mut found = None;
        until(name, || {
            let is_it = |e: &IUIAutomationElement| unsafe { e.CurrentName() }.is_ok_and(|n| text(n) == name);
            found = self.all().ok().and_then(|all| all.into_iter().find(is_it));
            found.is_some()
        });
        found.unwrap()
    }

    #[track_caller]
    fn middle_of(&self, name: &str) -> (i32, i32) {
        let r = unsafe { self.find(name).CurrentBoundingRectangle() }.unwrap();
        ((r.left + r.right) / 2, (r.top + r.bottom) / 2)
    }

    #[track_caller]
    fn press_for_them(&self, name: &str) {
        let button = self.find(name);
        let press: IUIAutomationInvokePattern = unsafe { button.GetCurrentPatternAs(UIA_InvokePatternId) }.unwrap();
        unsafe { press.Invoke() }.unwrap();
    }

    #[track_caller]
    fn field(&self) -> IUIAutomationValuePattern {
        unsafe { self.find(FIELD).GetCurrentPatternAs(UIA_ValuePatternId) }.unwrap()
    }

    /// Waits until exactly this is written in the field.
    #[track_caller]
    fn holds(&self, wanted: &str) {
        let (field, end) = (self.field(), Instant::now() + PATIENCE);
        let value = || text(unsafe { field.CurrentValue() }.unwrap());
        while value() != wanted && Instant::now() < end {
            sleep(Duration::from_millis(10));
        }
        assert_eq!(value(), wanted);
    }
}

fn text(from_windows: BSTR) -> String {
    String::from_utf16_lossy(&from_windows)
}

fn area_of(window: HWND) -> RECT {
    let mut area = RECT::default();
    unsafe { GetWindowRect(window, &mut area) }.unwrap();
    area
}

/// The hidden window of the icon beside the clock. It has a thread of its own, so it may come later.
fn tray() -> HWND {
    let mut tray = HWND::default();
    until("the icon", || {
        tray = unsafe { FindWindowW(w!("QtLightTravelTray"), w!("LightTravel")) }.unwrap_or_default();
        !tray.is_invalid()
    });
    tray
}

/// The menu that is open now.
fn menu() -> HWND {
    let mut menu = HWND::default();
    until("a menu", || {
        menu = unsafe { FindWindowW(w!("#32768"), None) }.unwrap_or_default();
        // It can be seen a moment before it takes keys.
        let mut about = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let thread = unsafe { GetWindowThreadProcessId(menu, None) };
        let listens = unsafe { GetGUIThreadInfo(thread, &mut about) }.is_ok() && about.flags.contains(GUI_INMENUMODE);
        !menu.is_invalid() && unsafe { IsWindowVisible(menu) }.as_bool() && listens
    });
    menu
}

/// A menu takes the keys out of the queue of its owner.
fn choose(owner: HWND, keys: &[VIRTUAL_KEY]) {
    for key in keys {
        unsafe { PostMessageW(Some(owner), WM_KEYDOWN, WPARAM(key.0 as usize), LPARAM(1)) }.unwrap();
    }
    until("the end of the menu", || unsafe { FindWindowW(w!("#32768"), None) }.is_err());
}

fn works_on(state: &str, question: &str) -> Value {
    json!({"cmd": "drive", "who": "Claude", "state": state, "steps": ["Click Save", "Type hi"], "question": question, "detail": "Mail", "id": "7"})
}

// --- the tests --------------------------------------------------------------------------

/// Where the person works, there would be a button to press that nobody can see. So it does not even start.
#[test]
fn it_never_runs_unseen_where_the_person_works() {
    if !in_sight() {
        return; // nobody works here
    }
    let mut command = Command::new(env!("CARGO_BIN_EXE_lighttravel-bar"));
    command.args(["--undrawn", "--guest", "--calm"]).stdin(Stdio::null());
    let done = command.output().unwrap();
    assert_eq!((done.status.code(), done.stdout.len()), (Some(1), 0));
    assert!(String::from_utf8_lossy(&done.stderr).contains("only runs where nobody looks"));
}

#[test]
fn what_is_typed_arrives() {
    alone("what_is_typed_arrives", || {
        let mut bar = Bar::start(&[]);
        bar.reads(&[
            "field: Ask LightTravel or type an instruction *",
            "button: It writes. Let it talk",
            "button: Turn on microphone",
        ]);
        until("the keyboard and a caret", || bar.has_keyboard() == (true, true));
        bar.write("bom dia Marina");
        bar.key_with(VK_SHIFT, VK_HOME);
        bar.write("um três");
        bar.holds("um três");
        bar.key_with(VK_CONTROL, VK_LEFT);
        bar.write("dois ");
        bar.holds("um dois três");
        bar.key_with(VK_CONTROL, VK_BACK);
        bar.holds("um três");
        bar.key_with(VK_CONTROL, VK_Z);
        bar.holds("um dois três");
        bar.key(VK_END);
        bar.write(" 👨‍👩‍👧");
        bar.holds("um dois três 👨‍👩‍👧");
        bar.key(VK_BACK);
        bar.holds("um dois três ");
        if let Some((dead, letter)) = dead_key(&bar) {
            for key in [dead, VK_A] {
                let scan = unsafe { MapVirtualKeyW(key.0 as u32, MAPVK_VK_TO_VSC) } << 16 | 1;
                unsafe { PostMessageW(Some(bar.window), WM_KEYDOWN, WPARAM(key.0 as usize), LPARAM(scan as isize)) }
                    .unwrap();
            }
            // Whoever works on this computer may have Caps Lock on.
            let capital = unsafe { GetKeyState(VK_CAPITAL.0 as i32) } & 1 == 1;
            let letter = if capital { letter.to_uppercase() } else { letter.into() };
            bar.holds(&format!("um dois três {letter}"));
        }
        bar.key_with(VK_CONTROL, VK_A);
        bar.write("abra o calendário");
        bar.key(VK_RETURN);
        assert_eq!(bar.says(), json!({"event": "user_text", "text": "abra o calendário"}));

        // The mouse in the field: a double click takes a word, and dragging takes a part.
        bar.tell(json!({"cmd": "status", "state": "LISTENING"}));
        bar.tell(json!({"cmd": "focus"}));
        until("the keyboard again", || bar.has_keyboard() == (true, true));
        bar.write("open");
        bar.holds("open");
        let r = unsafe { bar.find(FIELD).CurrentBoundingRectangle() }.unwrap();
        let (left, y) = (r.left + 8, (r.top + r.bottom) / 2);
        let twice = [WM_LBUTTONDOWN, WM_LBUTTONUP, WM_LBUTTONDOWN, WM_LBUTTONUP];
        twice.into_iter().for_each(|message| bar.mouse(message, (left, y)));
        bar.reads(&[
            "field: Ask LightTravel or type an instruction *",
            "button: It writes. Let it talk",
            "button: Turn on microphone",
        ]);
        sleep(Duration::from_millis(100));
        bar.write("close");
        bar.holds("close");
        sleep(Duration::from_millis(600)); // or it would be a third click
        bar.mouse(WM_LBUTTONDOWN, (r.right - 8, y));
        bar.mouse(WM_MOUSEMOVE, (r.left - 20, y));
        bar.mouse(WM_LBUTTONUP, (r.left - 20, y));
        sleep(Duration::from_millis(100));
        bar.write("all of it");
        bar.holds("all of it");
        bar.ends(|bar| bar.tell(json!({"cmd": "quit"})));
    });
}

/// A key that waits for the next letter, and what it makes of an "a", if this keyboard has one.
fn dead_key(bar: &Bar) -> Option<(VIRTUAL_KEY, &'static str)> {
    let layout = Some(unsafe { GetKeyboardLayout(GetWindowThreadProcessId(bar.window, None)) });
    [VK_OEM_1, VK_OEM_3, VK_OEM_4, VK_OEM_5, VK_OEM_6, VK_OEM_7].into_iter().find_map(|key| unsafe {
        let (scan, mut text) = (MapVirtualKeyExW(key.0 as u32, MAPVK_VK_TO_VSC, layout), [0; 8]);
        let untouched = 4; // the state of the keyboard stays as it is
        let dead = ToUnicodeEx(key.0 as u32, scan, &[0; 256], &mut text, untouched, layout) < 0;
        let letter = [("´", "á"), ("`", "à"), ("~", "ã"), ("^", "â"), ("¨", "ä")];
        let sign = String::from_utf16_lossy(&text[..1]);
        letter.into_iter().find(|(name, _)| dead && *name == sign).map(|(_, letter)| (key, letter))
    })
}

#[test]
fn the_mouse_answers_and_leaves_the_keyboard_alone() {
    alone("the_mouse_answers_and_leaves_the_keyboard_alone", || {
        let mut bar = Bar::start(&["--guest", "--calm"]);
        sleep(Duration::from_millis(300));
        assert!(!bar.shows() && bar.read().is_empty(), "a guest without work is not there");

        bar.tell(works_on("review", "Click “Send”?"));
        until("the question", || bar.shows());
        let too_soon = bar.middle_of("Allow");
        bar.click(too_soon);
        sleep(Duration::from_millis(500));
        bar.says_nothing();
        let glass = unsafe { FindWindowW(w!("STATIC"), w!("LightTravel glass")) }.unwrap();
        let (whole, screen) =
            (area_of(glass), unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) });
        assert_eq!((whole.right, whole.bottom), (screen.0, screen.1 - 1), "or Windows takes it for a film");
        let r = bar.area();
        let is_bar = |x, y| unsafe { WindowFromPoint(POINT { x, y }) } == bar.window;
        let (x, y) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        assert!(is_bar(x, y) && is_bar(r.left + 1, y), "it takes the mouse where it is");
        assert!(!is_bar(r.left - 3, y) && !is_bar(x, r.bottom + 2) && !is_bar(r.left + 2, r.top + 2), "only there");
        assert_eq!(bar.send(WM_MOUSEACTIVATE, 0, 0), MA_NOACTIVATE as isize);
        bar.click(bar.middle_of("Allow"));
        assert_eq!(bar.says(), json!({"event": "drive_answer", "id": "7", "answer": "allow"}));

        // At its name it can be dragged. It steps aside when the AI needs what is under it.
        until("the small bar", || bar.read().contains(&"words: Claude".to_owned()));
        let before = bar.area();
        let at = (before.left + 60, before.top + 20);
        bar.mouse(WM_LBUTTONDOWN, at);
        bar.mouse(WM_MOUSEMOVE, (at.0 + 100, at.1 + 100));
        until("the new place", || (bar.area().left, bar.area().top) == (before.left + 100, before.top + 100));
        bar.mouse(WM_LBUTTONUP, (at.0 + 100, at.1 + 100));
        let here = bar.area();
        let act = |x: i32, y: i32| json!({"cmd": "act", "kind": "point", "x": x, "y": y, "w": 100, "h": 30, "press": true, "glide": 0.1});
        bar.tell(act((here.left + here.right) / 2, (here.top + here.bottom) / 2));
        until("a step aside", || bar.area().top > (here.top + here.bottom) / 2 + 15);
        bar.tell(act(200, screen.1 - 60));
        until("the way back", || bar.area() == here);

        // Pointing at it shows the plan.
        let plan = "words: Claude: Click Save, Type hi".to_owned();
        until("the plan", || {
            bar.mouse(WM_MOUSEMOVE, (here.left + 60, here.top + 20));
            bar.read().contains(&plan)
        });
        until("the small bar again", || bar.read().contains(&"words: Claude".to_owned()));
        bar.tell(json!({"cmd": "drive", "who": "Codex", "state": "working"}));
        bar.reads(&["words: Codex", "button: Stop"]);
        bar.click(bar.middle_of("Stop"));
        assert_eq!(bar.says(), json!({"event": "drive_stop"}));
        until("nothing", || !bar.shows());
        assert_eq!(bar.has_keyboard(), (false, false));
        bar.ends(|bar| bar.tell(json!({"cmd": "quit"})));
    });
}

#[test]
fn menus_hold_up_nothing() {
    alone("menus_hold_up_nothing", || {
        let mut bar = Bar::start(&[]);
        bar.find(FIELD);
        bar.write("open the calendar");
        bar.holds("open the calendar");
        let in_field = bar.middle_of(FIELD);
        bar.mouse(WM_RBUTTONUP, in_field);
        menu();
        bar.tell(json!({"cmd": "approval_request", "id": "1", "summary": "Open Notepad?"}));
        bar.reads(&["words: Open Notepad?", "button: Allow", "button: Do not allow"]);
        bar.tell(json!({"cmd": "approval_clear", "id": "1"}));
        bar.find(FIELD);
        choose(bar.window, &[VK_UP, VK_RETURN]); // from below, the first one is "Select all"
        sleep(Duration::from_millis(100));
        bar.write("X");
        bar.holds("X");

        // The icon beside the clock.
        let icon = tray();
        let press = |what: u32| {
            let at = 500 << 16 | 700;
            unsafe { PostMessageW(Some(icon), WM_APP + 1, WPARAM(at), LPARAM((1 << 16 | what) as isize)) }.unwrap();
        };
        press(WM_CONTEXTMENU);
        menu();
        choose(icon, &[VK_DOWN, VK_DOWN, VK_DOWN, VK_DOWN, VK_RETURN]);
        assert_eq!(bar.says(), json!({"event": "apps_open"}), "Connect AI apps is the fourth");
        press(WM_CONTEXTMENU);
        menu();
        bar.mouse(WM_RBUTTONUP, in_field);
        bar.ends(|bar| bar.tell(json!({"cmd": "quit"}))); // with both of them open

        let mut guest = Bar::start(&["--guest", "--calm"]);
        let icon = tray();
        let click = || unsafe { PostMessageW(Some(icon), WM_APP + 1, WPARAM(0), LPARAM(1 << 16 | 0x400)) }.unwrap();
        click();
        assert_eq!(guest.says(), json!({"event": "apps_open"}));
        guest.tell(json!({"cmd": "assistant"}));
        until("the keyboard", || guest.has_keyboard() == (true, true));
        // LightTravel itself is gone, without a goodbye.
        let left_over = window_in_a_corner();
        guest.ends(|bar| bar.commands = None);
        until("its old place", || (area_of(left_over).left, area_of(left_over).top) == (300, 200));
    });
}

/// A window that LightTravel has moved out of the way, with a note on it of where it was. The thread that it
/// belongs to goes on, as an app would.
fn window_in_a_corner() -> HWND {
    let (give, get) = channel();
    thread::spawn(move || unsafe {
        let style = WS_POPUP | WS_VISIBLE;
        let window =
            CreateWindowExW(WS_EX_TOPMOST, w!("STATIC"), w!("app"), style, 5, 5, 90, 60, None, None, None, None);
        let window = window.unwrap();
        let half = 1isize << 20;
        let note = HANDLE(((300 + half) << 24 | (200 + half)) as *mut _);
        SetPropW(window, w!("LightTravel place"), Some(note)).unwrap();
        give.send(window.0 as usize).unwrap();
        deliver_messages();
    });
    HWND(get.recv().unwrap() as *mut _)
}

/// Notes that a screen reader is told of something else in the bar. Where the keyboard goes cannot be
/// tested like this: Windows tells it only of the window in front, and here none is.
#[implement(IUIAutomationStructureChangedEventHandler)]
struct Listener(Mutex<Sender<()>>);

impl IUIAutomationStructureChangedEventHandler_Impl for Listener_Impl {
    fn HandleStructureChangedEvent(
        &self,
        _: Ref<IUIAutomationElement>,
        _: StructureChangeType,
        _: *const SAFEARRAY,
    ) -> Result<()> {
        let _ = self.0.lock().unwrap().send(());
        Ok(())
    }
}

#[test]
fn a_screen_reader_finds_everything_but_cannot_press_allow() {
    alone("a_screen_reader_finds_everything_but_cannot_press_allow", || {
        let mut bar = Bar::start(&[]);
        let about = |bar: &Bar| unsafe {
            let whole = bar.reader.ElementFromHandle(bar.window).unwrap();
            (text(whole.CurrentName().unwrap()), text(whole.CurrentHelpText().unwrap()))
        };
        let help = |bar: &Bar, name: &str| text(unsafe { bar.find(name).CurrentHelpText() }.unwrap());
        bar.reads(&[
            "field: Ask LightTravel or type an instruction *",
            "button: It writes. Let it talk",
            "button: Turn on microphone",
        ]);
        assert_eq!(about(&bar), ("LightTravel desktop assistant".into(), "The microphone is off".into()));
        bar.tell(json!({"cmd": "mic_state", "active": true}));
        until("it hears", || about(&bar).1 == "The microphone is on");
        bar.tell(json!({"cmd": "mic_state", "active": false}));
        until("it is deaf again", || about(&bar).1 == "The microphone is off");
        bar.tell(json!({"cmd": "focus"}));
        until("the keyboard again", || bar.has_keyboard() == (true, true));
        unsafe { bar.field().SetValue(&BSTR::from("abrir a calculadora")) }.unwrap();
        bar.holds("abrir a calculadora");

        bar.key(VK_TAB);
        bar.key(VK_TAB);
        bar.reads(&[
            "field: Ask LightTravel or type an instruction",
            "button: It writes. Let it talk",
            "button: Turn on microphone *",
        ]);

        // It is told when something else is there.
        let (give, heard) = channel();
        let listener: IUIAutomationStructureChangedEventHandler = Listener(Mutex::new(give)).into();
        unsafe {
            let whole = bar.reader.ElementFromHandle(bar.window).unwrap();
            bar.reader.AddStructureChangedEventHandler(&whole, TreeScope_Subtree, None, &listener).unwrap();
        }
        bar.tell(json!({"cmd": "approval_request", "id": "1", "summary": "Open Notepad?"}));
        heard.recv_timeout(PATIENCE).expect("nobody tells it");

        // Nobody but a person gives an AI more than it has.
        bar.reads(&["words: Open Notepad?", "button: Allow", "button: Do not allow"]);
        sleep(Duration::from_millis(500));
        assert_eq!(help(&bar, "Allow"), "Go there with Tab and press Space");
        assert_eq!(help(&bar, "Do not allow"), "");
        bar.press_for_them("Allow");
        bar.reads(&["words: Open Notepad?", "button: Allow", "button: Do not allow *"]);
        bar.key(VK_LEFT);
        bar.reads(&["words: Open Notepad?", "button: Allow *", "button: Do not allow"]);
        unsafe { bar.find("Allow").SetFocus() }.unwrap();
        bar.reads(&["words: Open Notepad?", "button: Allow", "button: Do not allow *"]);
        bar.says_nothing();
        bar.key(VK_LEFT);
        bar.reads(&["words: Open Notepad?", "button: Allow *", "button: Do not allow"]);
        bar.key(VK_SPACE);
        assert_eq!(bar.says(), json!({"event": "approval_response", "id": "1", "approved": true}));

        // It can refuse and stop.
        bar.tell(json!({"cmd": "approval_request", "id": "2", "summary": "Open Paint?"}));
        bar.reads(&["words: Open Paint?", "button: Allow", "button: Do not allow"]);
        sleep(Duration::from_millis(500));
        bar.press_for_them("Do not allow");
        assert_eq!(bar.says(), json!({"event": "approval_response", "id": "2", "approved": false}));
        bar.tell(works_on("working", ""));
        bar.reads(&["words: Claude", "button: Stop"]);
        bar.press_for_them("Stop");
        assert_eq!(bar.says(), json!({"event": "drive_stop"}));

        // The list of apps, and the field for the key, which nobody can read out.
        let app = |key: &str, name: &str| json!({"key": key, "name": name, "on": false});
        let apps = json!([app("claude", "Claude"), app("voice", "Voice")]);
        bar.tell(json!({"cmd": "apps", "note": "Two of them.", "apps": apps}));
        let list = [
            "words: Connect your AI apps Two of them.",
            "button: Done",
            "button: Connect: Claude",
            "button: Add a key: Voice",
        ];
        bar.reads(&list);
        bar.press_for_them("Connect: Claude");
        bar.says_nothing();
        bar.press_for_them("Add a key: Voice");
        let field = bar.find(FIELD);
        until("a field for a key", || unsafe { field.CurrentIsPassword() }.is_ok_and(|secret| secret.as_bool()));
        unsafe { bar.field().SetValue(&BSTR::from("0123456789")) }.unwrap();
        sleep(Duration::from_millis(100));
        bar.holds("");
        unsafe { bar.reader.RemoveAllEventHandlers() }.unwrap();
        bar.ends(|bar| bar.tell(json!({"cmd": "quit"})));
    });
}
