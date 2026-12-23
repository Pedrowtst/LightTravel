// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! A program of an AI beside a real window: how often it looks, and how long it takes from a change in the window to the key
//! that it presses. The window belongs to another program, which is this one once more, and keeps the time itself. real.py
//! does the same with the Python version, where that can run.
//!
//! It opens a window and presses keys in it, so it only runs where nobody is disturbed: CI has to be set.

use std::io::{BufRead, BufReader, Write, stdin};
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use std::{env, thread};

use lightsuit_eyes::{Reader, WindowScreen, prepare};
use lightsuit_hands::{Hands, HumanWatch};
use lightsuit_reflex::Eye;
use lightsuit_reflex::program::{Start, play};
use lightsuit_script::{Map, Script};
use lightsuit_windows::Window;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

const PROGRAM: &str = "while look():\n    if things('#dc2828', least=200):\n        press('a')\n";
const SECONDS: f64 = 8.0;

fn main() -> ExitCode {
    if env::args().any(|word| word == "--window") {
        window();
        return ExitCode::SUCCESS;
    }
    if env::var_os("CI").is_none() {
        println!("It opens a window and presses keys, so it only runs where CI is set.");
        return ExitCode::SUCCESS;
    }
    let (rust, changes) = beside(in_rust);
    println!("Rust:   {rust}");
    let own = env!("CARGO_MANIFEST_DIR");
    let python = PathBuf::from(own).join("../../.venv/Scripts/python.exe"); // which uv makes
    if python.is_file() {
        let (python, _) = beside(|window| {
            let mut command = Command::new(&python);
            command.args([&format!("{own}/tests/real.py"), &window.to_string(), &SECONDS.to_string(), PROGRAM]);
            let done = command.env("PYTHONPATH", format!("{own}/../../src")).output().unwrap();
            assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
            String::from_utf8_lossy(&done.stdout).trim().into()
        });
        println!("Python: {python}");
    }
    assert!(changes >= 10, "it saw {changes} changes");
    println!("test a_program_beside_a_real_window ... ok");
    ExitCode::SUCCESS
}

/// Opens the window, lets somebody react to it, and says what the window has measured.
fn beside(react: impl FnOnce(isize) -> String) -> (String, usize) {
    let own = env::current_exe().unwrap();
    let mut other = Command::new(own).arg("--window").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let mut said = BufReader::new(other.stdout.take().unwrap()).lines();
    let window = said.next().unwrap().unwrap().parse().unwrap();
    thread::sleep(Duration::from_millis(500));
    let ran = react(window);
    drop(other.stdin.take()); // that ends it
    let times = said.next().unwrap().unwrap();
    let mut times: Vec<f64> = times.split_whitespace().map(|time| time.parse().unwrap()).collect();
    times.sort_by(f64::total_cmp);
    let at = |part: f64| times.get((times.len() as f64 * part) as usize).copied().unwrap_or(f64::NAN);
    let changes = times.len();
    other.wait().unwrap();
    let (middle, most) = (at(0.5), at(0.9));
    (format!("{ran}; {changes} changes, the key came after {middle:.1} ms, 90 % within {most:.1} ms"), changes)
}

fn in_rust(window: isize) -> String {
    let window = Window(window);
    prepare();
    let stop = AtomicBool::new(false);
    let hands = Hands::new(HumanWatch::new(Box::new(|| {})), Arc::new(Reader::new()), Box::new(|| false));
    let screen = WindowScreen::new(window).unwrap();
    let last = screen.grab().unwrap().image;
    let (wide, high) = (last.width, last.height);
    let start = Start {
        eye: Eye::new(&screen, (0, 0, wide, high), Box::new(|| Ok(false))).unwrap(),
        hands: &hands,
        window,
        last,
        scale: 1.0,
        origin: (0, 0),
        keys: vec!["a".into()],
        seconds: SECONDS,
        stop: &stop,
        judge: None,
        touch: &mut |_, _, _| {},
        part: None,
        shown: (wide, high),
    };
    let done = play(&Script::new(PROGRAM).unwrap(), &mut Map::default(), start);
    assert_eq!(done.run.trouble, "");
    let (mut delays, pace) = (done.run.delays, f64::from(done.looks) / done.run.seconds);
    delays.sort_by(f64::total_cmp);
    let middle = delays.get(delays.len() / 2).copied().unwrap_or(f64::NAN);
    format!("{pace:.0} looks a second at {wide} x {high}, {middle:.1} ms from the picture to the key")
}

// --- the window ----------------------------------------------------------------------------------

static CAME: AtomicBool = AtomicBool::new(false);

extern "system" fn hear(window: HWND, message: u32, word: WPARAM, long: LPARAM) -> LRESULT {
    if message == WM_KEYDOWN {
        CAME.store(true, Ordering::SeqCst);
    }
    // SAFETY: it passes on what it was called with.
    unsafe { DefWindowProcW(window, message, word, long) }
}

/// Something in it always moves. A square turns red at odd moments, and back as soon as a key arrives.
fn window() {
    let over = Arc::new(AtomicBool::new(false));
    let ends = over.clone();
    // SAFETY: all of it is used on this thread only, and lives until the program ends.
    unsafe {
        let (name, title) = (w!("LightsuitPace"), w!("A game to react to"));
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(hear), lpszClassName: name, ..Default::default() });
        let (kind, style) = (WS_EX_NOACTIVATE, WS_OVERLAPPEDWINDOW);
        let window = CreateWindowExW(kind, name, title, style, 80, 80, 1000, 700, None, None, None, None).unwrap();
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        println!("{}", window.0 as isize);
        let _ = std::io::stdout().flush();
        thread::spawn(move || {
            let _ = stdin().lines().count(); // until whoever has started this has had enough
            ends.store(true, Ordering::SeqCst);
        });
        let [ground, grey, red] = [0xFFF5F0, 0x808080, 0x2828DC].map(|color| CreateSolidBrush(COLORREF(color)));
        let (onto, mut turn, mut times) = (GetDC(Some(window)), 0u64, vec![]);
        let (mut turns_red, mut is_red) = (Instant::now() + Duration::from_secs(1), None::<Instant>);
        fill(onto, (0, 0, 2000, 2000), ground);
        fill(onto, (400, 200, 100, 100), grey);
        while !over.load(Ordering::SeqCst) {
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
            if CAME.swap(false, Ordering::SeqCst)
                && let Some(since) = is_red.take()
            {
                times.push(format!("{:.2}", since.elapsed().as_secs_f64() * 1000.0));
                fill(onto, (400, 200, 100, 100), grey);
                turns_red = Instant::now() + Duration::from_millis(120 + turn % 97);
            }
            if is_red.is_none() && Instant::now() >= turns_red {
                fill(onto, (400, 200, 100, 100), red);
                let _ = GdiFlush();
                is_red = Some(Instant::now());
            }
            turn += 1;
            fill(onto, (0, 550, 1000, 20), ground);
            fill(onto, ((turn * 3 % 900) as i32, 550, 60, 20), grey);
            thread::sleep(Duration::from_millis(2));
        }
        println!("{}", times.join(" "));
    }
}

/// # Safety
/// Both have to be there still.
unsafe fn fill(onto: HDC, (left, top, width, height): (i32, i32, i32, i32), color: HBRUSH) {
    let area = RECT { left, top, right: left + width, bottom: top + height };
    // SAFETY: as said above.
    unsafe { FillRect(onto, &area, color) };
}
