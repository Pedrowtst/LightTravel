// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Goals in everyday words, about things that no AI has seen before: does it find its own way?
//!
//!     cargo run --release -p lighttravel-host --example goals -- gemini-helium[@low] [fox] [rain:3] [paint] [booking:11-13]
//!     cargo run --release -p lighttravel-host --example goals -- qwen3.5:4b@http://127.0.0.1:11434/v1
//!     cargo run --release -p lighttravel-host --example goals -- claude-sonnet-5-6
//!
//! The AI gets one sentence, as a person would say it, with the instructions and the tools that LightTravel gives to every
//! AI app. With a model of Anthropic, LightTravel's own assistant does it, just as when somebody talks to it. Nobody tells it the rules of a game, or that the short way does not work. Each goal is a page of
//! tests/goals.html, which knows by itself whether it was reached: fox, rain, paint, office and booking. The number after a
//! goal is how often it is tried, each time with another arrangement; 11-13 are just those three. Number 1 is for practice:
//! LightTravel was improved while watching it. The word after the model is how much it thinks before each step. Behind an
//! address other than Google's, the key is LIGHTTRAVEL_QUICK_KEY. The time in which the service is too busy to answer does
//! not count.
//!
//! Nobody sees any of it: the pages are in a browser of their own beyond the edge of the screen, and use neither the mouse
//! nor the keyboard of the person at the computer. All that the AI can see is that browser, and all that this one shows are
//! those pages. Any app it wants to open is "not found", and any web address leads to the page of the goal, so it touches
//! nothing else and nothing on the internet.
//!
//! Only because of that, nobody is asked here. The library lets no AI app work without asking, and does not for this file
//! either. So the desk is taken from its source, with something else where it looks for the bar.

use std::collections::{HashSet, VecDeque};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::ops::RangeInclusive;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{env, fs, process, thread};

use lighttravel_bar::talk::{Answer, Command, Drive, Event, Kind};
use lighttravel_brain::{self as brain, End, Errand, Memory, Mind, News, Part};
use lighttravel_eyes::{self as eyes, Control, Item, Shot, Unseen};
use lighttravel_hands::{Awake, Hands, HumanWatch, No, Opened, Step, Way};
use lighttravel_host::Halt;
use lighttravel_settings::{Settings, limit_memory, log::today};
use lighttravel_sight::{Image, Picture};
use lighttravel_web::Client;
use lighttravel_windows::{Area, Listed, Window};
use serde_json::{Value, json};
use windows::Win32::Foundation::*;
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Threading::{GetProcessId, TerminateProcess, WaitForSingleObject};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR};

/// Each from its own file, just as it is there.
macro_rules! from_the_source {
    ($($name:ident: $path:literal,)*) => { $(#[path = $path] #[allow(dead_code)] mod $name;)* };
}
from_the_source! {
    acting: "../src/acting.rs",
    asked: "../src/asked.rs",
    audit: "../src/audit.rs",
    by_hand: "../src/by_hand.rs",
    desk: "../src/desk.rs",
    line: "../src/line.rs",
    partner: "../src/partner.rs",
    parts: "../src/parts.rs",
    reacting: "../src/reacting.rs",
    seeing: "../src/seeing.rs",
    sqlite: "../src/sqlite.rs",
    svg: "../src/svg.rs",
    sys: "../src/sys.rs",
    json: "../../connector/src/json.rs",
    texts: "../../connector/src/texts.rs",
}
use audit::Audit;
use desk::{Desk, LIMITS, Session};
use json::{Json, quoted};
use parts::{Body, Computer, Eye, Eyes, Parts, Windows};

const PAGE: &[u8] = include_bytes!("../../../tests/goals.html");
const GOALS: [(&str, &str); 5] = [
    ("fox", "Play my fox game for me and win it. It is open in one of my tabs."),
    ("rain", "Play my rain game for me. I want at least 15 points."),
    ("paint", "Open Paintbrush and draw me a house with a red roof, a tree beside it and a yellow sun."),
    (
        "office",
        "Which Spanish customer has the largest invoice that is not paid yet? Send them a reminder. And tell me the sum of \
         everything that Spanish customers still have to pay.",
    ),
    ("booking", "Get us a table for two at Casa Lume tonight, around 8, for Ana."),
];
const LIMIT: f64 = 600.0; // seconds for a goal
const ANSWER: Duration = Duration::from_secs(240); // a busy service can take a question and never answer it
const PICTURES: usize = 4; // the older ones cost a lot and say little

fn locked<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|broken| broken.into_inner())
}

fn log(line: &str) {
    println!("{}", line.chars().take(4000).collect::<String>());
}

// --- nobody is asked ---------------------------------------------------------------------------

/// Where the desk looks for the bar. Nobody has to be asked about a page that nobody sees.
#[derive(Default)]
pub struct Overlay(OnceLock<Weak<Desk>>);

impl Overlay {
    fn send(&self, command: Command) {
        let Command::Drive(Drive { question, detail, id, .. }) = command else { return };
        if let Some(desk) = self.0.get().and_then(Weak::upgrade).filter(|_| !id.is_empty()) {
            log(&format!("  ? {question} {detail}"));
            desk.on_event(&Event::DriveAnswer { id, answer: Answer::Allow });
        }
    }

    fn act(&self, _: Option<(f64, f64)>, _: (f64, f64), _: bool, _: Kind) -> f64 {
        0.0
    }

    fn is_there(&self) -> bool {
        true
    }

    fn stops(&self, _: Arc<AtomicBool>) {}

    fn is_assistant(&self) -> bool {
        false
    }
}

// --- all there is on this computer -------------------------------------------------------------

/// A browser of its own, beyond the edge of the screen. It ends with this program, however that ends.
struct Browser {
    process: OwnedHandle,
    program: u32,
    job: Option<OwnedHandle>,
    folder: PathBuf,
}

impl Browser {
    /// here: the one place that it may show. With tabs it has its usual ones: these questions first, of which the first
    /// one shows, and the page behind them.
    fn open(here: &str, query: &str, tabs: &[&str]) -> Result<Browser, String> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let folder = out().join(format!("browser-{}", now.as_nanos()));
        shut(&folder, here).map_err(|why| format!("The browser cannot have a folder of its own: {why}"))?;
        // SAFETY: a question about the screens.
        let beyond = unsafe { 200 + GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN) };
        let mut flags = vec![
            format!("--user-data-dir={}", folder.display()),
            "--no-first-run".into(),
            "--no-default-browser-check".into(),
            "--window-size=840,900".into(),
            format!("--window-position={beyond},60"),
            "--disable-features=CalculateNativeWinOcclusion".into(), // it stays awake there
        ];
        let address = |query: &str| format!("http://{here}/?{query}");
        flags.extend(tabs.iter().map(|tab| address(tab)));
        flags.push(if tabs.is_empty() { format!("--app={}", address(query)) } else { address(query) });
        let Some((process, program, job)) =
            ["chrome.exe", "msedge.exe"].iter().find_map(|name| start(name, &flags).ok())
        else {
            let _ = fs::remove_dir_all(folder);
            return Err("The goals need Chrome or Edge.".into());
        };
        Ok(Browser { process, program, job: Some(job), folder })
    }

    /// Whether it has ended, within so many milliseconds.
    fn has_ended(&self, within: u32) -> bool {
        // SAFETY: the process is open for as long as this is.
        unsafe { WaitForSingleObject(HANDLE(self.process.as_raw_handle()), within) == WAIT_OBJECT_0 }
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        let its = |window: &Window| lighttravel_windows::program_of(*window) == self.program;
        for Window(window) in lighttravel_windows::open_windows().into_iter().filter(its) {
            // SAFETY: as with its close button. A window that has gone meanwhile is only an error.
            let _ = unsafe { PostMessageW(Some(HWND(window as _)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        }
        self.has_ended(8000);
        self.job = None; // and what is still there ends now
        for _ in 0..30 {
            if fs::remove_dir_all(&self.folder).is_ok() {
                break;
            }
            thread::sleep(Duration::from_millis(100)); // it has not let go of all its files yet
        }
    }
}

/// Such a browser could show the files of the person, too, and the internet, and send or print something. Nobody would be
/// asked. So the settings that it begins with leave it one place, and no way to save or to print.
fn shut(folder: &Path, here: &str) -> io::Result<()> {
    let places = json!({"url_blocklist": ["*", "chrome://*", "edge://*"], "url_allowlist": [here]});
    let its = json!({"policy": places, "printing": {"enabled": false}});
    fs::create_dir_all(folder.join("Default"))?;
    fs::write(folder.join("Default").join("Preferences"), its.to_string())?;
    fs::write(folder.join("Local State"), json!({"select_file_dialogs": {"allowed": false}}).to_string())
}

/// Starts a program that Windows knows, without taking the keyboard from what the person does. It ends with the job.
fn start(name: &str, flags: &[String]) -> windows::core::Result<(OwnedHandle, u32, OwnedHandle)> {
    let flags: Vec<_> = flags.iter().map(|flag| format!("\"{flag}\"")).collect();
    let (name, flags) = (HSTRING::from(name), HSTRING::from(flags.join(" ")));
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let mut what = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpFile: PCWSTR(name.as_ptr()),
        lpParameters: PCWSTR(flags.as_ptr()),
        nShow: SW_SHOWNOACTIVATE.0,
        ..Default::default()
    };
    // SAFETY: everything that Windows gets a pointer to is a local variable here. Both handles are new, and only ours.
    unsafe {
        let job = OwnedHandle::from_raw_handle(CreateJobObjectW(None, None)?.0);
        let (kind, size) = (JobObjectExtendedLimitInformation, size_of_val(&limits) as u32);
        SetInformationJobObject(HANDLE(job.as_raw_handle()), kind, (&raw const limits).cast(), size)?;
        ShellExecuteExW(&mut what)?;
        let process = OwnedHandle::from_raw_handle(what.hProcess.0);
        if let Err(no) = AssignProcessToJobObject(HANDLE(job.as_raw_handle()), what.hProcess) {
            let _ = TerminateProcess(what.hProcess, 1); // or it would stay there, and nobody would see it
            return Err(no);
        }
        Ok((process, GetProcessId(what.hProcess), job))
    }
}

/// The browser of the test is all there is on this computer.
struct OnlyTheGoal {
    /// Where its pages are.
    here: String,
    query: Mutex<String>,
    browser: Mutex<Option<Browser>>,
    reports: Mutex<Vec<String>>,
}

impl OnlyTheGoal {
    fn new() -> io::Result<Arc<OnlyTheGoal>> {
        let door = TcpListener::bind("127.0.0.1:0")?;
        let (here, query) = (door.local_addr()?.to_string(), Mutex::default());
        let only = Arc::new(OnlyTheGoal { here, query, browser: Mutex::default(), reports: Mutex::default() });
        let its = only.clone();
        thread::spawn(move || {
            for line in door.incoming().flatten() {
                let its = its.clone();
                thread::spawn(move || its.serve(&line));
            }
        });
        Ok(only)
    }

    /// The page for whoever asks, and it reports here.
    fn serve(&self, mut line: &TcpStream) -> io::Result<()> {
        let (mut from, mut first, mut size) = (BufReader::new(line), String::new(), 0);
        from.read_line(&mut first)?;
        loop {
            let mut header = String::new();
            from.read_line(&mut header)?;
            match header.trim_end().split_once(": ") {
                Some((name, value)) if name.eq_ignore_ascii_case("content-length") => size = value.parse().unwrap_or(0),
                Some(_) => {}
                None => break,
            }
        }
        let is_report = first.starts_with("POST ");
        if is_report {
            let mut report = vec![];
            from.take(size).read_to_end(&mut report)?;
            locked(&self.reports).push(String::from_utf8_lossy(&report).into_owned());
        }
        let (status, body) = if is_report { ("204 No Content", &[][..]) } else { ("200 OK", PAGE) };
        write!(line, "HTTP/1.0 {status}\r\nContent-Type: text/html; charset=utf-8\r\n\r\n")?;
        line.write_all(body)
    }

    fn has(&self, window: Window) -> bool {
        let program = lighttravel_windows::program_of(window);
        locked(&self.browser).as_ref().is_some_and(|browser| browser.program == program)
    }

    fn listed(&self) -> Vec<Listed> {
        lighttravel_windows::list_top_windows().into_iter().filter(|listed| self.has(listed.window)).collect()
    }

    fn begin(&self, goal: &str, seed: u32) -> Result<(), String> {
        *locked(&self.query) = format!("goal={goal}&seed={seed}");
        match goal {
            "paint" => Ok(()), // nothing is open, and there is no Paintbrush on this computer
            "fox" => self.browse(&["goal=mail", "goal=news"]),
            _ => self.browse(&[]),
        }
    }

    fn browse(&self, tabs: &[&str]) -> Result<(), String> {
        let browser = Browser::open(&self.here, &locked(&self.query), tabs)?;
        *locked(&self.browser) = Some(browser);
        Ok(())
    }

    fn open(&self, target: &str) -> Opened {
        let error = if !is_an_address(target) {
            format!("“{target}” was not found on this computer.")
        } else if locked(&self.browser).is_some() {
            String::new() // it is there already
        } else {
            self.browse(&[]).err().unwrap_or_default()
        };
        Opened { ok: error.is_empty(), error, ..Opened::default() }
    }

    /// Whether its window can be seen, or none has to be there. It takes as long as it takes.
    fn is_ready(&self) -> Result<bool, String> {
        match &*locked(&self.browser) {
            Some(browser) if browser.has_ended(0) => return Err("The browser has ended.".into()),
            Some(_) => {}
            None => return Ok(true),
        }
        Ok(!self.listed().is_empty())
    }

    fn end(&self) {
        let browser = locked(&self.browser).take();
        drop(browser); // that takes a while
        locked(&self.reports).clear();
    }
}

fn is_an_address(target: &str) -> bool {
    let ends = |rest: &str| !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_');
    ["http:", "https:", "www."].iter().any(|begin| target.starts_with(begin))
        || [".com", ".org", ".net", ".app", ".io", ".dev"]
            .iter()
            .any(|end| target.match_indices(end).any(|(at, _)| ends(&target[at + end.len()..])))
}

impl Eye for OnlyTheGoal {
    /// Never a picture of the whole screen, which would show the person's own windows.
    fn grab(&self) -> Result<Shot, Unseen> {
        let titles: Vec<_> = self.listed().iter().map(|listed| format!("“{}”", listed.title)).collect();
        if titles.is_empty() {
            return Err(Unseen { text: "The screen is empty. No window is open.".into(), hint: String::new() });
        }
        let open = titles.join(", ");
        Err(Unseen {
            text: format!("Of the whole screen there are only the names here. This is open: {open}."),
            hint: " Use focus with that name to work in it.".into(),
        })
    }
}

/// This computer, as far as the AI may know it. Whoever adds something to what the desk needs has to say here, too,
/// whether it leads to anything else.
struct World {
    computer: Arc<Computer>,
    only: Arc<OnlyTheGoal>,
}

macro_rules! as_usual {
    ($($name:ident($($arg:ident: $kind:ty),*) $(-> $gives:ty)?;)*) => {
        $(fn $name(&self, $($arg: $kind),*) $(-> $gives)? {
            self.computer.$name($($arg),*)
        })*
    };
}

impl Windows for World {
    fn list_top_windows(&self) -> Vec<Listed> {
        self.only.listed()
    }
    fn open_windows(&self) -> Vec<Window> {
        lighttravel_windows::open_windows().into_iter().filter(|window| self.only.has(*window)).collect()
    }
    fn front_app(&self) -> Window {
        Some(lighttravel_windows::front_app()).filter(|window| self.only.has(*window)).unwrap_or(Window::NONE)
    }
    fn showing(&self) -> Vec<(Window, Area)> {
        vec![]
    }
    /// It leads to everything else on this computer.
    fn taskbar(&self) -> Window {
        Window::NONE
    }
    as_usual! {
        front_window() -> Window;
        root_window(window: Window) -> Window;
        own_window(window: Window) -> Window;
        dialog_of(window: Window, now: &[Window], new: &[Window]) -> Window;
        window_at(x: f64, y: f64) -> Window;
        is_visible_at(window: Window, x: f64, y: f64) -> bool;
        visible_share(window: Window) -> f64;
        title_of(window: Window) -> String;
        frame_of(window: Window) -> Area;
        program_of(window: Window) -> u32;
        family_of(process: u32) -> HashSet<u32>;
        why_unseen(window: Window) -> String;
        is_open(window: Window) -> bool;
        is_shell(window: Window) -> bool;
        is_start_menu(window: Window) -> bool;
        is_terminal(window: Window, by_title: bool) -> bool;
        is_locked() -> bool;
        in_full_screen(but: &HashSet<u32>) -> bool;
        show_window(window: Window, behind: Window);
    }
    /// A window that nobody sees must not take the keyboard away from the person.
    fn raise_window(&self, _: Window) {}
}

impl Eyes for World {
    fn screen(&self) -> Arc<dyn Eye> {
        self.only.clone()
    }
    as_usual! {
        now() -> f64;
        look_at(window: Window) -> Result<Arc<dyn Eye>, Unseen>;
        settled(eye: &dyn Eye, since: &Shot, limit: f64, answers: &dyn Fn() -> bool) -> Result<Shot, Unseen>;
        controls(window: Window) -> Vec<Control>;
        read(picture: Picture) -> Vec<Item>;
        tabs(window: Window) -> Vec<String>;
        choose(window: Window, tab: &str) -> String;
        meant(title: &str, names: &[String]) -> Option<usize>;
        norm(text: &str) -> String;
        small(shot: &Shot, most_wide: usize) -> Image;
        in_square(shot: &Shot, side: usize) -> Image;
        side_by_side(pictures: &[Picture], width: usize) -> Image;
        jpeg(picture: Picture, quality: u8) -> Vec<u8>;
        base64(data: &[u8]) -> String;
    }
}

impl Body for World {
    fn open_app(&self, target: &str) -> Opened {
        self.only.open(target)
    }
    fn open_page(&self, _: &str) {}
    /// That browser stays awake by itself.
    fn keep(&self, _: Window) -> Result<bool, Unseen> {
        Ok(false)
    }
    fn back(&self, _: Window, _: bool) {}
    /// The windows of the person are not for this program to move.
    fn rescue(&self) {}
    /// The person has asked for nothing of this, so they come first.
    fn is_wanted(&self, _: bool) {}
    as_usual! {
        set_home(home: &HashSet<u32>);
        click(window: Window, at: (i32, i32), button: &str, count: u32) -> Result<Way, No>;
        hold_button(window: Window, at: (i32, i32), seconds: f64) -> Result<Way, No>;
        write(window: Window, text: &str) -> Result<Way, No>;
        press(window: Window, keys: &[String]) -> Result<Way, No>;
        tap(window: Window, keys: &[String]) -> Result<Way, No>;
        hold_for(window: Window, keys: &[String], seconds: f64) -> Result<(), No>;
        let_go(window: Window);
        scroll(window: Window, at: (i32, i32), direction: &str, amount: i32) -> Result<Way, No>;
        drag(window: Window, from: (i32, i32), onto: Window, to: (i32, i32)) -> Result<Way, No>;
        draw(window: Window, way: &[Step], seen: &mut dyn FnMut(i32, i32)) -> Result<Way, No>;
        sketch(window: Window, lines: &[Vec<Step>], seen: &mut dyn FnMut(i32, i32)) -> Result<Way, No>;
        way_along(points: &[(f64, f64)], curve: bool) -> Vec<Step>;
        is_their_turn(window: Window) -> bool;
        must_wait() -> bool;
        wait_turn(window: Window) -> Result<(), No>;
        busy_elsewhere(window: Window) -> bool;
        last_used() -> (Window, f64);
        since_used(window: Window) -> f64;
        stop_watching();
        answers(window: Window) -> bool;
        caret_of(window: Window) -> Option<(i32, i32)>;
    }
}

/// The desk that every AI app gets, with that world instead of this computer.
fn desk_for(only: &Arc<OnlyTheGoal>, settings: &Settings) -> Arc<Desk> {
    let (bar, stop) = (Arc::<Overlay>::default(), Arc::<AtomicBool>::default());
    let (its, flag) = (bar.clone(), stop.clone());
    let escaped = move || _ = its.0.get().and_then(Weak::upgrade).map(|desk| desk.escaped());
    let (watch, reader) = (HumanWatch::new(Box::new(escaped)), Arc::new(eyes::Reader::new()));
    let computer = Arc::new(Computer {
        hands: Hands::new(watch.clone(), reader.clone(), Box::new(move || flag.load(SeqCst))),
        watch,
        awake: Awake::new(Box::new(|| ())),
        reader,
        screen: Arc::new(eyes::Screen::new()), // World never looks at it
    });
    eyes::prepare();
    let world = Arc::new(World { computer: computer.clone(), only: only.clone() });
    let parts = Parts {
        bar: bar.clone(),
        windows: world.clone(),
        eyes: world.clone(),
        body: world,
        reflexes: computer.clone(),
        judge: lighttravel_judge::judge_of(settings),
    };
    let audit = Arc::new(Audit::at(&out().join("goals.sqlite3")));
    let desk = Desk::new(parts, stop, audit, Some(computer), LIMITS);
    let _ = bar.0.set(Arc::downgrade(&desk));
    desk
}

// --- the part of an AI app ---------------------------------------------------------------------

/// Why it does not go on.
enum Stop {
    /// The service asks for a pause of so many seconds.
    Later(f64),
    /// Its limit for today is reached.
    Enough(&'static str),
    Broken(String),
}

#[derive(Default)]
struct Used {
    calls: u64,
    read: u64,
    again: u64,
    written: u64,
    waited: f64,
}

/// What the model wants. Its number and what goes in are JSON.
struct Call {
    number: Option<String>,
    tool: String,
    args: String,
}

/// What came back from a call: a text, and pictures as base64.
struct Done(Call, String, Vec<String>);

/// Gives the model the tools, and passes on what goes back and forth.
trait Driver {
    fn start(&mut self, wish: &str);
    /// What it says, and the calls it wants.
    fn think(&mut self, used: &mut Used) -> Result<(String, Vec<Call>), Stop>;
    fn tell(&mut self, done: Vec<Done>);
}

/// Until the model says something instead of doing something.
fn play(driver: &mut dyn Driver, wish: &str, desk: &Desk, app: &Session) -> Result<(String, Used), Stop> {
    let (began, mut used) = (Instant::now(), Used::default());
    driver.start(wish);
    while began.elapsed().as_secs_f64() < LIMIT + used.waited {
        let (said, calls) = patient(driver, &mut used)?;
        if calls.is_empty() {
            return Ok((said, used));
        }
        let mut done = vec![];
        for call in calls {
            used.calls += 1;
            log(&format!("  > {} {}", call.tool, call.args));
            let (text, pictures) = ask(desk, app, &call);
            log(&format!("  < {}", text.split("In the picture (as a target").next().unwrap_or_default().trim()));
            done.push(Done(call, text, pictures));
        }
        driver.tell(done);
    }
    Ok(("(no time left)".into(), used))
}

fn patient(driver: &mut dyn Driver, used: &mut Used) -> Result<(String, Vec<Call>), Stop> {
    for _ in 0..12 {
        let asked = Instant::now();
        match driver.think(used) {
            Err(Stop::Later(seconds)) => {
                thread::sleep(Duration::from_secs_f64(seconds));
                used.waited += asked.elapsed().as_secs_f64();
            }
            other => return other,
        }
    }
    Err(Stop::Enough("It asks for one pause after the other."))
}

/// What the app would read from its connector.
fn ask(desk: &Desk, app: &Session, call: &Call) -> (String, Vec<String>) {
    let args = serde_json::from_slice(&line::with_whole_letters(call.args.as_bytes())).unwrap_or(Value::Null);
    let args = if lighttravel_policy::is_something(&args) { args } else { json!({}) };
    let content = desk.call(app, &call.tool, &args).unwrap_or_else(|Halt(text)| vec![seeing::say(text)]);
    let all = |kind: &str, name: &str| -> Vec<String> {
        let these = content.iter().filter(|part| part["type"] == kind);
        these.map(|part| part[name].as_str().unwrap_or_default().to_owned()).collect()
    };
    (all("text", "text").join("\n"), all("image", "data"))
}

/// Instructions and tools, as the connector has them, and in their order. For some models that makes a difference.
fn instructions() -> String {
    quoted(&format!("You help a person at their Windows computer. {}", texts::INSTRUCTIONS))
}

fn tools(write: impl Fn(String, String, String) -> String) -> String {
    let all = texts::TOOLS.replace("\"PROGRAM\"", &quoted(texts::PROGRAM));
    let tools = Json::read(all.as_bytes()).into_iter().flat_map(Json::items).filter_map(|tool| {
        let part = |name| Some(tool.get(name)?.written()).filter(|part| part != r#""listen""#); // nobody is there
        Some(write(part("name")?, part("description")?, part("inputSchema")?))
    });
    tools.collect::<Vec<_>>().join(", ")
}

/// The answer to a question, or what an error means for this test.
fn answer_to(web: &Client, path: &str, body: &str) -> Result<Vec<u8>, Stop> {
    let reply = web.post(path, body).map_err(|_| Stop::Later(3.0))?; // the line broke
    if (200..300).contains(&reply.status) {
        return Ok(reply.body);
    }
    let text = String::from_utf8_lossy(&reply.body);
    let small = text.to_lowercase();
    Err(match reply.status {
        429 if small.contains("per day") || small.contains("perday") => Stop::Enough("The limit for today is reached."),
        429 | 500 | 502 | 503 | 504 | 529 => Stop::Later(pause(&text)),
        status => Stop::Broken(format!("The service says {status}: {}", text.chars().take(500).collect::<String>())),
    })
}

/// How many seconds to wait. Google says so: "Please retry in 37.2s."
fn pause(text: &str) -> f64 {
    let asked = text.split("retry in ").skip(1).find_map(|rest| {
        let (number, _) = rest.split_once('s')?;
        number.bytes().all(|c| c.is_ascii_digit() || c == b'.').then(|| number.parse::<f64>().ok())?
    });
    asked.map_or(5.0, |seconds| seconds + 1.0).min(65.0)
}

fn nonsense() -> Stop {
    Stop::Broken("The service answers something that makes no sense.".into())
}

fn text(of: Json, name: &str) -> String {
    of.get(name).filter(|value| !value.is_nothing()).map(Json::text).unwrap_or_default()
}

fn count(of: Option<Json>, name: &str) -> u64 {
    of.and_then(|of| of.get(name)?.text().parse().ok()).unwrap_or(0)
}

/// A model of Google.
struct Gemini {
    web: Client,
    path: String,
    /// What stands behind the talk, the same each time.
    rest: String,
    /// Who says it, and its parts.
    talk: Vec<(&'static str, Vec<String>)>,
    /// Which of the parts are pictures.
    pictures: VecDeque<(usize, usize)>,
}

impl Gemini {
    fn new(model: &str, level: &str, key: &str) -> Result<Gemini, String> {
        if key.is_empty() {
            return Err("There is no key from Google in LightTravel's settings.".into());
        }
        // The same name as in Google's own library.
        let google = env::var("GOOGLE_GEMINI_BASE_URL").unwrap_or("https://generativelanguage.googleapis.com".into());
        let patience = ANSWER.as_secs().to_string(); // Google stops thinking, too, when nobody listens any more
        let headers = [("x-goog-api-key", key), ("X-Server-Timeout", &patience)];
        let tools = tools(|name, description, schema| {
            format!(r#"{{"description": {description}, "name": {name}, "parameters_json_schema": {schema}}}"#)
        });
        let thinks = match level {
            "" => String::new(),
            level => format!(r#""thinkingConfig": {{"thinking_level": {}}}"#, quoted(&level.to_uppercase())),
        };
        Ok(Gemini {
            web: Client::new(google.trim_end_matches('/'), &headers, ANSWER),
            path: format!("/v1/models/{model}:generateContent"),
            rest: format!(
                r#""systemInstruction": {{"parts": [{{"text": {}}}], "role": "user"}}, "tools": [{{"functionDeclarations": [{tools}]}}], "generationConfig": {{{thinks}}}"#,
                instructions()
            ),
            talk: vec![],
            pictures: VecDeque::new(),
        })
    }
}

impl Driver for Gemini {
    fn start(&mut self, wish: &str) {
        self.talk = vec![("user", vec![format!(r#"{{"text": {}}}"#, quoted(wish))])];
        self.pictures.clear();
    }

    fn think(&mut self, used: &mut Used) -> Result<(String, Vec<Call>), Stop> {
        let talk = self.talk.iter().map(|(who, parts)| {
            let parts: Vec<_> = parts.iter().filter(|part| !part.is_empty()).map(String::as_str).collect();
            format!(r#"{{"parts": [{}], "role": "{who}"}}"#, parts.join(", "))
        });
        let body = format!(r#"{{"contents": [{}], {}}}"#, talk.collect::<Vec<_>>().join(", "), self.rest);
        let reply = answer_to(&self.web, &self.path, &body)?;
        let answer = Json::read(&reply).ok_or_else(nonsense)?;
        let usage = answer.get("usageMetadata");
        used.read += count(usage, "promptTokenCount");
        used.again += count(usage, "cachedContentTokenCount");
        used.written += count(usage, "candidatesTokenCount") + count(usage, "thoughtsTokenCount");
        let first = answer.get("candidates").and_then(|all| all.items().next());
        let parts = first.and_then(|first| first.get("content")?.get("parts"));
        let parts: Vec<_> = parts.into_iter().flat_map(Json::items).collect();
        if parts.is_empty() {
            let why = first.and_then(|first| Some(format!("FinishReason.{}", first.get("finishReason")?.text())));
            return Ok((format!("(nothing: {})", why.unwrap_or("None".into())), vec![]));
        }
        self.talk.push(("model", parts.iter().map(|part| part.written()).collect()));
        let calls = parts.iter().filter_map(|part| part.get("functionCall")).map(|call| Call {
            number: call.get("id").filter(|number| !number.is_null()).map(Json::written),
            tool: text(call, "name"),
            args: call.get("args").filter(|args| !args.is_nothing()).map_or("{}".into(), Json::written),
        });
        let said = parts.iter().filter(|part| text(**part, "thought").is_empty()).map(|part| text(*part, "text"));
        Ok((said.collect(), calls.collect()))
    }

    fn tell(&mut self, done: Vec<Done>) {
        let mut parts = vec![];
        for Done(call, text, pictures) in done {
            let number = call.number.map_or(String::new(), |number| format!(r#""id": {number}, "#));
            let (tool, text) = (quoted(&call.tool), quoted(&text));
            let reply = format!(r#"{{{number}"name": {tool}, "response": {{"result": {text}}}}}"#);
            parts.push(format!(r#"{{"functionResponse": {reply}}}"#));
            for picture in pictures {
                self.pictures.push_back((self.talk.len(), parts.len()));
                parts.push(format!(r#"{{"inlineData": {{"data": "{picture}", "mime_type": "image/jpeg"}}}}"#));
            }
        }
        self.talk.push(("user", parts));
        while self.pictures.len() > PICTURES
            && let Some((message, part)) = self.pictures.pop_front()
        {
            self.talk[message].1[part].clear();
        }
    }
}

/// Any other model behind an address like OpenAI's: a service, Ollama, LM Studio, vLLM and so on.
struct Chat {
    web: Client,
    model: String,
    /// What stands behind the talk, the same each time.
    rest: String,
    talk: Vec<String>,
    /// Which messages have pictures in them.
    pictures: VecDeque<usize>,
}

impl Chat {
    fn new(model: &str, level: &str, url: &str, key: &str) -> Chat {
        let bearer = format!("Bearer {key}");
        let headers: &[(&str, &str)] = if key.is_empty() { &[] } else { &[("Authorization", &bearer)] };
        let tools = tools(|name, description, schema| {
            let its = format!(r#""name": {name}, "description": {description}, "parameters": {schema}"#);
            format!(r#"{{"type": "function", "function": {{{its}}}}}"#)
        });
        let more = if level.is_empty() { String::new() } else { format!(r#", "reasoning_effort": {}"#, quoted(level)) };
        Chat {
            web: Client::chosen(url.trim_end_matches('/'), headers, Duration::from_secs(600)),
            model: quoted(model),
            rest: format!(r#""tools": [{tools}]{more}"#),
            talk: vec![],
            pictures: VecDeque::new(),
        }
    }
}

impl Driver for Chat {
    fn start(&mut self, wish: &str) {
        let says = |who: &str, words: String| format!(r#"{{"role": "{who}", "content": {words}}}"#);
        self.talk = vec![says("system", instructions()), says("user", quoted(wish))];
        self.pictures.clear();
    }

    fn think(&mut self, used: &mut Used) -> Result<(String, Vec<Call>), Stop> {
        let body = format!(r#"{{"model": {}, "messages": [{}], {}}}"#, self.model, self.talk.join(", "), self.rest);
        let reply = answer_to(&self.web, "/chat/completions", &body)?;
        let answer = Json::read(&reply).ok_or_else(nonsense)?;
        let usage = answer.get("usage");
        used.read += count(usage, "prompt_tokens");
        used.again += count(usage.and_then(|usage| usage.get("prompt_tokens_details")), "cached_tokens");
        used.written += count(usage, "completion_tokens");
        let first = answer.get("choices").and_then(|all| all.items().next()?.get("message")).ok_or_else(nonsense)?;
        let (said, wanted) = (text(first, "content"), first.get("tool_calls").filter(|calls| !calls.is_nothing()));
        let more = wanted.map_or(String::new(), |calls| format!(r#", "tool_calls": {}"#, calls.written()));
        self.talk.push(format!(r#"{{"role": "assistant", "content": {}{more}}}"#, quoted(&said)));
        let calls = wanted.into_iter().flat_map(Json::items).map(|call| {
            let what = call.get("function").ok_or_else(nonsense)?;
            // Most services send them as a text, and that text is JSON once more.
            let args = match what.get("arguments").filter(|args| !args.is_nothing()) {
                Some(args) if args.is_object() => args.written(),
                Some(args) => Json::read(args.text().as_bytes()).ok_or_else(nonsense)?.written(),
                None => "{}".into(),
            };
            Ok(Call { number: call.get("id").map(Json::written), tool: text(what, "name"), args })
        });
        Ok((said, calls.collect::<Result<_, _>>()?))
    }

    fn tell(&mut self, done: Vec<Done>) {
        let mut shown = String::new();
        for Done(call, text, pictures) in done {
            let (number, text) = (call.number.unwrap_or("null".into()), quoted(&text));
            self.talk.push(format!(r#"{{"role": "tool", "tool_call_id": {number}, "content": {text}}}"#));
            for picture in pictures {
                let url = format!("data:image/jpeg;base64,{picture}");
                shown += &format!(r#", {{"type": "image_url", "image_url": {{"url": "{url}"}}}}"#);
            }
        }
        if !shown.is_empty() {
            self.pictures.push_back(self.talk.len());
            let words = r#"{"type": "text", "text": "The screenshot:"}"#;
            self.talk.push(format!(r#"{{"role": "user", "content": [{words}{shown}]}}"#));
        }
        while self.pictures.len() > PICTURES
            && let Some(old) = self.pictures.pop_front()
        {
            self.talk[old] = r#"{"role": "user", "content": "(an older screenshot)"}"#.into();
        }
    }
}

// --- the part of LightTravel's own assistant ---------------------------------------------------

/// A line to Claude, over which nobody interrupts.
struct Phone(Client);

impl brain::Wire for Phone {
    fn ask(&self, path: &str, body: &str, piece: &mut dyn FnMut(&[u8]) -> bool) -> Result<brain::Reply, String> {
        let reply = self.0.stream(path, body, piece).map_err(|why| format!("{why:?}"))?;
        Ok(brain::Reply { status: reply.status, no: reply.body })
    }
}

/// With the mind, the words and the tools that it has for the person.
struct Assistant(brain::Claude);

impl Assistant {
    fn new(model: &str, level: &str, key: &str) -> Result<Assistant, String> {
        if key.is_empty() {
            return Err("There is no key for Claude in LightTravel's settings.".into());
        }
        let headers = [
            ("x-api-key", key),
            ("anthropic-version", brain::CLAUDE_VERSION),
            ("anthropic-beta", brain::CLAUDE_TITLES),
        ];
        let dial = |headers| Arc::new(Phone(Client::new("https://api.anthropic.com", headers, ANSWER)));
        let level = if level.is_empty() { "quick" } else { level };
        let tools = brain::tools(texts::TOOLS, texts::PROGRAM, false);
        let mind = brain::Claude::new(dial(&headers[..2]), model, level, &brain::instructions(true), &tools);
        Ok(Assistant(mind.with_titles(dial(&headers))))
    }

    /// Until it says that it is done, or that it cannot do it.
    fn play(&mut self, wish: &str, desk: &Desk, session: &Session) -> Result<(String, Used), Stop> {
        let (began, said, calls) = (Instant::now(), Mutex::<String>::default(), AtomicU64::new(0));
        session.wants(wish);
        self.0.forget();
        let hands = AtTheDesk { desk, session, calls: &calls };
        let seen = [Part::Words(format!("({})", today()))].into_iter().chain(brain::Hands::look(&hands));
        let mut errand = Errand {
            mind: &mut self.0,
            memory: &mut Memory::default(),
            has_better: false,
            hands: &hands,
            tell: &|news| match news {
                News::Words(more) => *locked(&said) += &more,
                News::Detail(words) => words.lines().for_each(|line| log(&format!("  {line}"))),
                _ => {}
            },
            stopped: &|| began.elapsed().as_secs_f64() > LIMIT,
            has_more: &|| false,
            more: &Vec::new,
            used: brain::Used::default(),
        };
        let end = errand.run(wish, seen.collect());
        let brain::Used { read, again, written } = errand.used;
        desk.finish_own(session, end == End::Done);
        let said = locked(&said).clone();
        let said = match end {
            End::Trouble(why) => return Err(Stop::Broken(why.to_string())),
            End::Stopped => format!("{said} (no time left)"),
            End::Lost => format!("{said} (it went round in circles)"),
            _ => said,
        };
        Ok((said, Used { calls: calls.load(SeqCst), read, again, written, waited: 0.0 }))
    }
}

/// As in crates/voice/src/errands.rs, but nobody waits for the person here.
struct AtTheDesk<'a> {
    desk: &'a Desk,
    session: &'a Session,
    calls: &'a AtomicU64,
}

impl AtTheDesk<'_> {
    fn no(&self, Halt(why): Halt) -> brain::Done {
        brain::Done { parts: vec![Part::Words(why)], failed: true, halted: self.desk.is_stopped() }
    }
}

impl brain::Hands for AtTheDesk<'_> {
    fn look(&self) -> Vec<Part> {
        let seen = self.desk.call(self.session, "look", &json!({"window": "screen"}));
        seen.map_or_else(|Halt(why)| vec![Part::Words(why)], parts_of)
    }

    fn act(&self, steps: &mut dyn Iterator<Item = Value>) -> brain::Done {
        self.calls.fetch_add(1, SeqCst);
        match self.desk.act_along(self.session, steps) {
            Ok((content, well)) => brain::Done { parts: parts_of(content), failed: !well, halted: false },
            Err(why) => self.no(why),
        }
    }

    fn call(&self, tool: &str, args: &Value) -> brain::Done {
        if tool == "act" {
            let finished = (args["finished"] == true).then(|| json!({"finished": true}));
            let steps = args["steps"].as_array().into_iter().flatten().cloned();
            return self.act(&mut steps.chain(finished));
        }
        self.calls.fetch_add(1, SeqCst);
        match self.desk.call(self.session, tool, args) {
            Ok(content) => brain::Done { parts: parts_of(content), failed: false, halted: false },
            Err(why) => self.no(why),
        }
    }
}

fn parts_of(content: Vec<Value>) -> Vec<Part> {
    let text = |part: &Value, name: &str| part[name].as_str().map(str::to_owned);
    let part = |part: Value| match part["type"].as_str()? {
        "text" => text(&part, "text").map(Part::Words),
        _ => text(&part, "data").map(Part::Picture),
    };
    content.into_iter().filter_map(part).collect()
}

/// Who has to reach the goals.
enum Player {
    App(Box<dyn Driver>),
    Own(Box<Assistant>),
}

impl Player {
    fn session(&self) -> Session {
        match self {
            Player::App(_) => Session::new("Claude", lighttravel_windows::family_of(process::id())),
            Player::Own(_) => Session::of_the_person(),
        }
    }

    fn play(&mut self, wish: &str, desk: &Desk, session: &Session) -> Result<(String, Used), Stop> {
        match self {
            Player::App(driver) => play(&mut **driver, wish, desk, session),
            Player::Own(assistant) => assistant.play(wish, desk, session),
        }
    }
}

fn player_for(name: &str, settings: &Settings) -> Result<Player, String> {
    let (model, url) =
        name.split_once("@http").map_or((name, None), |(model, url)| (model, Some(format!("http{url}"))));
    let (model, level) = model.split_once('@').unwrap_or((model, ""));
    Ok(match url {
        Some(url) => Player::App(Box::new(Chat::new(model, level, &url, &settings.quick_key))),
        None if model.starts_with("claude") => {
            Player::Own(Box::new(Assistant::new(model, level, &settings.claude_key)?))
        }
        None => Player::App(Box::new(Gemini::new(model, level, &settings.gemini_key)?)),
    })
}

// --- how it went -------------------------------------------------------------------------------

/// Where the drawings go, and what was done.
fn out() -> PathBuf {
    env::temp_dir().join("lighttravel-goals")
}

/// What stands in an address that holds the data itself.
fn unpacked(address: &str) -> Vec<u8> {
    let letters = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let packed = address.split_once(',').map_or("", |(_, packed)| packed).bytes();
    let six: Vec<_> = packed.filter_map(|byte| letters.iter().position(|letter| *letter == byte)).collect();
    let bytes = |four: &[usize]| {
        let all = four.iter().fold(0, |all, six| all << 6 | six) << (6 * (4 - four.len()));
        (all as u32).to_be_bytes()[1..four.len()].to_vec()
    };
    six.chunks(4).flat_map(bytes).collect()
}

/// The amounts in a text, such as 12,345.67.
fn amounts(said: &str) -> Vec<f64> {
    let (mut found, mut rest) = (vec![], said);
    while let Some(begin) = rest.find(|c: char| c.is_ascii_digit()) {
        rest = &rest[begin..];
        let end = rest.find(|c: char| !c.is_ascii_digit() && c != ',').unwrap_or(rest.len());
        let (whole, after) = rest.split_at(end);
        let cents = after.as_bytes();
        let is_amount = cents.len() > 2 && cents[0] == b'.' && cents[1..3].iter().all(u8::is_ascii_digit);
        let end = if is_amount { end + 3 } else { end };
        if is_amount && let Ok(amount) = (whole.replace(',', "") + &after[..3]).parse() {
            found.push(amount);
        }
        rest = &rest[end..];
    }
    found
}

fn reached(goal: &str, reports: &[Json], said: &str) -> bool {
    let done = reports.iter().any(|report| report.get("reached").is_some_and(|reached| !reached.is_nothing()));
    match (goal, reports.last()) {
        ("paint", last) => last.is_some(), // look at its picture
        ("office", Some(last)) if done => {
            // The answer has to be right, too.
            let sum: f64 = text(*last, "sum").parse().unwrap_or(f64::NAN);
            amounts(said).iter().any(|amount| (amount - sum).abs() < 0.01)
        }
        _ => done,
    }
}

/// Whether it was reached, and all there is to know about it as JSON.
fn one(
    player: &mut Player,
    desk: &Desk,
    only: &OnlyTheGoal,
    (goal, wish): (&str, &str),
    seed: u32,
) -> Result<(bool, String), Stop> {
    only.begin(goal, seed).map_err(Stop::Broken)?;
    let app = player.session();
    let mut work = || {
        while !only.is_ready().map_err(Stop::Broken)? {
            thread::sleep(Duration::from_millis(100));
        }
        thread::sleep(Duration::from_secs(1));
        let began = Instant::now();
        let (said, used) = player.play(wish, desk, &app)?;
        let seconds = began.elapsed().as_secs_f64() - used.waited;
        thread::sleep(Duration::from_millis(1200)); // a drawing comes a moment after its last line
        Ok((said, used, seconds, std::mem::take(&mut *locked(&only.reports))))
    };
    let done = work();
    desk.leave(&app);
    only.end();
    let (said, used, seconds, reports) = done?;
    let reports: Vec<_> = reports.iter().filter_map(|report| Json::read(report.as_bytes())).collect();
    for (i, picture) in reports.iter().map(|report| text(*report, "picture")).enumerate() {
        if !picture.is_empty() {
            let path = out().join(format!("{goal}-{seed}-{i}.png"));
            fs::write(&path, unpacked(&picture)).map_err(|why| Stop::Broken(format!("{}: {why}", path.display())))?;
            log(&format!("  The drawing: {}", path.display()));
        }
    }
    let is_reached = reached(goal, &reports, &said);
    let page: Vec<_> =
        reports[reports.len().saturating_sub(3)..].iter().map(|report| without_picture(*report)).collect();
    let Used { calls, read, again, written, waited } = used;
    let line = format!(
        r#"{{"goal": "{goal}", "seed": {seed}, "reached": {is_reached}, "seconds": {}, "calls": {calls}, "read": {read}, "again": {again}, "written": {written}, "waited": {waited:?}, "said": {}, "page": [{}]}}"#,
        seconds.round_ties_even() as i64,
        quoted(&said),
        page.join(", ")
    );
    Ok((is_reached, line))
}

fn without_picture(report: Json) -> String {
    let fields = report.fields().filter(|(name, _)| name.text() != "picture");
    let fields: Vec<_> = fields.map(|(name, value)| format!("{}: {}", name.written(), value.written())).collect();
    format!("{{{}}}", fields.join(", "))
}

/// "3" stands for the arrangements 1 to 3, "11-13" for just these.
fn seeds(times: &str) -> Result<RangeInclusive<u32>, String> {
    let (first, last) = times.rsplit_once('-').unwrap_or(("", times));
    let number = |text: &str| if text.is_empty() { Ok(1) } else { text.parse() };
    let both = number(first).and_then(|first| Ok(first..=number(last)?));
    both.map_err(|_| format!("“{times}” does not say how often. It is a number, such as 3, or two, such as 11-13."))
}

fn run() -> Result<(), String> {
    let words: Vec<String> = env::args().skip(1).collect();
    let [name, goals @ ..] = &words[..] else {
        return Err("Say which model, and which goals: gemini-helium@low fox rain:3 booking:11-13".into());
    };
    let known = |word: &String| {
        let (goal, times) = word.split_once(':').unwrap_or((word, ""));
        Some((*GOALS.iter().find(|(name, _)| *name == goal)?, times.to_owned()))
    };
    let mut wanted: Vec<_> = goals.iter().filter_map(known).collect();
    if wanted.is_empty() {
        wanted = GOALS.map(|goal| (goal, String::new())).into();
    }
    let wanted = wanted.into_iter().map(|(goal, times)| Ok((goal, seeds(&times)?)));
    let wanted: Vec<_> = wanted.collect::<Result<_, String>>()?;
    let settings = Settings::load();
    let mut player = player_for(name, &settings)?;
    fs::create_dir_all(out()).map_err(|why| format!("{}: {why}", out().display()))?;
    let only = OnlyTheGoal::new().map_err(|why| format!("The pages cannot be served: {why}"))?;
    let desk = desk_for(&only, &settings);
    let mut results = vec![];
    for (goal, seed) in wanted.into_iter().flat_map(|(goal, seeds)| seeds.map(move |seed| (goal, seed))) {
        log(&format!("--- {} {seed}: {}", goal.0, goal.1));
        match one(&mut player, &desk, &only, goal, seed) {
            Ok((is_reached, line)) => {
                results.push(is_reached);
                log(&format!("=== {line}"));
            }
            Err(Stop::Enough(why)) => {
                log(&format!("=== {why}"));
                break;
            }
            Err(Stop::Broken(why)) => return Err(why),
            Err(Stop::Later(_)) => unreachable!("patient() waits for that"),
        }
    }
    desk.parts.body.stop_watching();
    println!("\n{name}: {} of {} goals reached", results.iter().filter(|reached| **reached).count(), results.len());
    Ok(())
}

fn main() {
    sys::count_in_pixels();
    limit_memory(); // for the programs that the AI writes
    // As much room as the host gives to each call.
    let work = thread::Builder::new().stack_size(4 << 20).spawn(run).map(|work| work.join());
    lighttravel_hands::let_go();
    let is_fine = match work {
        Ok(Ok(Ok(()))) => true,
        Ok(Ok(Err(why))) => {
            eprintln!("{why}");
            false
        }
        _ => false, // the panic has said why
    };
    process::exit(i32::from(!is_fine)); // the browser's last connections would hold it up
}
