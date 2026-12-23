// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What needs real windows. They run only on GitHub's machine, or wherever CI is set, and each test in a program of its
//! own.

use std::collections::BTreeMap;
use std::env;
use std::io::{BufRead, BufReader, Write, stderr};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Mutex, RwLock};
use std::thread::{self, sleep};
use std::time::Duration;

use lightsuit_sight::{Image, Picture, Rgb};
use lightsuit_windows::{Area, Window, frame_of, menus_of, outline_of, title_of, window_at};
use windows::Media::Ocr::OcrEngine;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::CoGetApartmentType;
use windows::Win32::UI::Controls::BST_CHECKED;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

use crate::gpu::gpu;
use crate::paper::Paper;
use crate::reading::bitmap_of;
use crate::win::{count_in_pixels, handle};
use crate::*;

const OURS: &str = "A test";
/// With a button in the taskbar, because many versions of Windows record no other windows, and without one.
const LISTED: WINDOW_EX_STYLE = WINDOW_EX_STYLE(WS_EX_NOACTIVATE.0 | WS_EX_APPWINDOW.0);
const QUIET: WINDOW_EX_STYLE = WINDOW_EX_STYLE(WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0);
const SHOWN: WINDOW_STYLE = WINDOW_STYLE(WS_POPUP.0 | WS_VISIBLE.0);

const TELL: &str = "measured: "; // what follows this gets into the log on GitHub
const MEASURES: &str = "how_long_a_look_takes";
/// These have the screen to themselves, because time or what lies above what counts.
const BY_THEMSELVES: [&str; 3] =
    [MEASURES, "a_window_behind_others_goes_on_being_seen_alone", "who_else_is_in_the_picture"];

/// Once more in a program of its own, where nothing else has touched COM, the graphics card or the desktop.
fn alone(name: &str, test: fn()) {
    const TOLD: &str = "LIGHTSUIT_TEST";
    if env::var_os("CI").is_none() {
        return;
    }
    if env::var(TOLD).as_deref() == Ok(name) {
        count_in_pixels();
        return test();
    }
    static QUIET: RwLock<()> = RwLock::new(());
    let (_all, _some) =
        if BY_THEMSELVES.contains(&name) { (Some(QUIET.write()), None) } else { (None, Some(QUIET.read())) };
    let name_here = format!("tests::{name}");
    let program = env::current_exe().unwrap();
    let done = Command::new(program).args(["--exact", &name_here, "--nocapture"]).env(TOLD, name).output().unwrap();
    let said = [done.stdout, done.stderr].concat();
    let said = String::from_utf8_lossy(&said);
    assert!(done.status.success(), "{said}");
    // Past the test harness, which keeps to itself what a good test says.
    said.lines().filter_map(|line| line.split_once(TELL)).for_each(|(_, line)| _ = writeln!(stderr(), "{TELL}{line}"));
}

/// What a window of ours does with messages: it is of one colour, which lies in its memory, and counts what it is told.
unsafe extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match message {
            WM_PAINT | WM_PRINTCLIENT => {
                let (mut how, mut place) = (PAINTSTRUCT::default(), RECT::default());
                let page = if message == WM_PAINT { BeginPaint(window, &mut how) } else { HDC(w.0 as *mut _) };
                _ = GetClientRect(window, &mut place);
                let ink = CreateSolidBrush(COLORREF(GetWindowLongPtrW(window, GWLP_USERDATA) as u32));
                FillRect(page, &place, ink);
                _ = DeleteObject(ink.into());
                if message == WM_PAINT {
                    _ = EndPaint(window, &how);
                }
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            CHANGE => {
                paint(Window(window.0 as isize), (w.0 as u8, 90, 160));
                LRESULT(i32::from(UpdateWindow(window).as_bool()) as isize)
            }
            WM_COMMAND if w.0 >> 16 == BN_CLICKED as usize => {
                CLICKED.store(w.0 & 0xFFFF, Ordering::Release);
                if w.0 & 0xFFFF == ONLY_ONCE {
                    _ = DestroyWindow(HWND(l.0 as *mut _));
                }
                if env::var("LIGHTSUIT_WINDOW").as_deref() == Ok("slow") {
                    static COUNT: AtomicUsize = AtomicUsize::new(1);
                    let title = HSTRING::from(format!("pressed {}", COUNT.fetch_add(1, Ordering::Relaxed)));
                    _ = SetWindowTextW(window, &title);
                    sleep(Duration::from_millis(1500));
                }
                LRESULT(0)
            }
            OPEN_MENU => {
                let menu = CreatePopupMenu().unwrap();
                for (n, name) in [w!("Cut"), w!("Copy"), w!("Paste as plain text")].into_iter().enumerate() {
                    AppendMenuW(menu, MF_STRING, n + 1, name).unwrap();
                }
                LRESULT(TrackPopupMenuEx(menu, 0, 100, 100, window, None).0 as isize)
            }
            _ => DefWindowProcW(window, message, w, l),
        }
    }
}

/// The number of a button that goes away with its first click.
const ONLY_ONCE: usize = 16;

/// The number of the button that was clicked last.
static CLICKED: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy)]
struct Look {
    class: &'static str,
    title: &'static str,
    style: WINDOW_STYLE,
    how: WINDOW_EX_STYLE,
    place: (i32, i32, i32, i32), // left, top, width and height
}

const PLAIN: Look = Look { class: OURS, title: "A test window", style: SHOWN, how: LISTED, place: (60, 60, 200, 120) };

/// Only on the thread that answers for the window from then on.
fn open(look: Look, parent: Window, number: usize) -> Window {
    let ([kind, title], (x, y, width, height)) = ([look.class, look.title].map(HSTRING::from), look.place);
    let (parent, number) = (parent.is_some().then(|| handle(parent)), Some(HMENU(number as *mut _)));
    // Safe: every pointer lives until its call is over.
    unsafe {
        // Windows has some kinds of its own, such as BUTTON. Those must not be replaced.
        let (kind, mut there) = (PCWSTR(kind.as_ptr()), WNDCLASSW::default());
        if GetClassInfoW(None, kind, &mut there).is_err() {
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(on_message), lpszClassName: kind, ..Default::default() });
        }
        let number = number.filter(|_| look.style.contains(WS_CHILD));
        let made = CreateWindowExW(look.how, kind, &title, look.style, x, y, width, height, parent, number, None, None);
        let window = Window(made.unwrap().0 as isize);
        paint(window, (90, 80, 70)); // all black would mean that it has not drawn anything yet
        window
    }
}

/// Makes windows on a thread that answers for them until the end.
fn stage<T: Send + 'static>(make: impl FnOnce() -> T + Send + 'static) -> T {
    let (tell, told) = channel();
    thread::spawn(move || {
        count_in_pixels();
        tell.send(make()).unwrap();
        let mut message = MSG::default();
        while unsafe { GetMessageW(&mut message, None, 0, 0) }.as_bool() {
            unsafe { DispatchMessageW(&message) };
        }
    });
    told.recv().unwrap()
}

fn on_a_thread<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    thread::scope(|scope| scope.spawn(work).join().unwrap())
}

fn paint(window: Window, (r, g, b): Rgb) {
    let color = u32::from_le_bytes([r, g, b, 0]);
    // Safe: only our own windows get this, and they know what it is.
    unsafe {
        SetWindowLongPtrW(handle(window), GWLP_USERDATA, color as isize);
        _ = InvalidateRect(Some(handle(window)), None, false);
    }
}

fn place(window: Window, (x, y, width, height): (i32, i32, i32, i32)) {
    unsafe { SetWindowPos(handle(window), None, x, y, width, height, SWP_NOZORDER | SWP_NOACTIVATE) }.unwrap();
}

fn close(window: Window) {
    unsafe { SendMessageW(handle(window), WM_CLOSE, None, None) };
}

#[track_caller]
fn within<T>(seconds: f64, mut done: impl FnMut() -> Option<T>) -> T {
    let end = now() + seconds;
    loop {
        if let Some(done) = done() {
            return done;
        }
        assert!(now() < end, "not within {seconds} s");
        sleep(Duration::from_millis(1));
    }
}

/// Looks at a window that Windows records. A printed one would pass most tests, too, and nobody would notice.
#[track_caller]
fn recorded(window: Window) -> WindowScreen {
    let eye = WindowScreen::new(window).unwrap();
    assert!(eye.is_recorded(), "Windows does not record this one");
    eye
}

#[track_caller]
fn why<T>(no: Result<T, Unseen>) -> String {
    no.err().expect("no picture").text
}

/// Windows gives a new window its colours a moment later, and may round its corners. So only what is inside counts.
fn shows(eye: &WindowScreen, color: Rgb) -> bool {
    let shot = eye.grab().unwrap();
    let inner = shot.view().part(12, 12, shot.width() - 12, shot.height() - 12);
    (0..inner.height).all(|y| (0..inner.width).all(|x| inner.color(x, y) == color))
}

/// Its size, and which colours are where, the most frequent ones first. For a test that fails.
fn told(shot: &Shot) -> String {
    let mut colors = BTreeMap::<Rgb, (usize, [usize; 4])>::new();
    for (y, row) in shot.view().rows().enumerate() {
        for (x, p) in row.iter().enumerate() {
            let (count, [left, top, right, bottom]) = colors.entry((p[2], p[1], p[0])).or_insert((0, [x, y, x, y]));
            *count += 1;
            (*left, *right, *top, *bottom) = (x.min(*left), x.max(*right), y.min(*top), y.max(*bottom));
        }
    }
    let mut colors: Vec<_> = colors.into_iter().collect();
    colors.sort_by_key(|(_, (count, _))| std::cmp::Reverse(*count));
    colors.truncate(6);
    format!("{} x {}, number {}: {colors:?}", shot.width(), shot.height(), shot.number)
}

/// Waits until a window has this colour.
#[track_caller]
fn turns(eye: &WindowScreen, color: Rgb) {
    let end = now() + 3.0;
    while !shows(eye, color) {
        assert!(now() < end, "it does not turn {color:?}, but is {}", told(&eye.grab().unwrap()));
        sleep(Duration::from_millis(1));
    }
}

#[test]
fn it_outlives_the_thread_that_warmed_it_up() {
    alone("it_outlives_the_thread_that_warmed_it_up", || {
        on_a_thread(|| gpu().map(drop)).unwrap();
        sleep(Duration::from_millis(200));
        let com = on_a_thread(|| unsafe { CoGetApartmentType(&mut Default::default(), &mut Default::default()) });
        com.expect("Windows takes its capture objects away with the last thread that uses COM");
        let window = stage(|| open(PLAIN, Window::NONE, 0));
        let eye = on_a_thread(|| recorded(window));
        let shot = on_a_thread(|| eye.grab()).unwrap();
        assert_eq!((shot.width(), shot.height(), shot.left, shot.top), (200, 120, 60, 60));
        place(window, (160, 110, 200, 120));
        let moved = on_a_thread(|| eye.grab()).unwrap();
        assert_eq!((moved.left, moved.top), (160, 110), "it knows where the window is now");
        eye.close();
        assert_eq!(why(eye.grab()), "Lightsuit has stopped looking at “A test window”.");
        assert_eq!(why(eye.watch((0, 0, 9, 9), 0)), "Lightsuit has stopped looking at “A test window”.");
        close(window);
        assert_eq!(why(WindowScreen::new(window).map(drop)), "“” was closed.");
    });
}

#[test]
fn it_sees_what_a_window_draws_and_how_large_it_is() {
    alone("it_sees_what_a_window_draws_and_how_large_it_is", || {
        for prints in [false, true] {
            let window = stage(|| open(PLAIN, Window::NONE, 0));
            crate::window_screen::REFUSES.set(prints);
            let eye = if prints { WindowScreen::new(window).unwrap() } else { recorded(window) };
            for color in [(200, 40, 40), (40, 200, 40), (31, 122, 224)] {
                let (part, before) = ((60, 40, 100, 60), now());
                let mut seen = eye.watch(part, 0).unwrap().map_or(0, |(.., seen)| seen);
                paint(window, color);
                let when = within(3.0, || {
                    let (picture, when, number) = eye.watch(part, seen).unwrap()?;
                    seen = number;
                    let new = (picture.view().color(5, 5) == color).then_some(when);
                    new.inspect(|_| assert_eq!((picture.width, picture.height), (40, 20)))
                });
                assert!(before <= when && when <= now(), "drawn at {when}, and that is between {before} and {}", now());
                turns(&eye, color);
            }
            let (first, second) = (eye.grab().unwrap(), eye.grab().unwrap());
            assert_eq!(first.number, second.number, "nothing has changed");
            assert!(second.at >= first.at);

            for (width, height) in [(420, 260), (150, 90)] {
                place(window, (60, 60, width, height));
                within(3.0, || {
                    let shot = eye.grab().unwrap();
                    ((shot.width(), shot.height()) == (width as usize, height as usize)).then_some(())
                });
                let turn = eye.turn();
                (0..5).for_each(|_| _ = eye.grab().unwrap());
                assert_eq!(eye.turn(), turn, "one recording is enough for a window of this size");
            }
            assert_eq!(why(eye.watch((0, 0, 420, 9), 0)), "“A test window” has become smaller.");
            unsafe { SetWindowTextW(handle(window), w!("Another name")) }.unwrap();
            eye.grab().unwrap();
            assert_eq!(eye.title(), "Another name");
            assert!(eye.wake(&mut || true) && !eye.wake(&mut || false));
            close(window);
            assert_eq!(
                why(eye.watch((0, 0, 420, 9), 0)),
                "“Another name” was closed.",
                "and not that it is smaller now"
            );
        }
    });
}

#[test]
fn a_dialog_is_printed_where_windows_does_not_record_it() {
    alone("a_dialog_is_printed_where_windows_does_not_record_it", || {
        let (dialog, label) = stage(|| {
            let page = open(Look { title: "A page", place: (9000, 100, 80, 40), ..PLAIN }, Window::NONE, 0);
            let ask = Look {
                class: "#32770",
                title: "Save as",
                style: SHOWN | WS_CAPTION,
                how: QUIET,
                place: (9000, 200, 420, 260),
            };
            let ask = open(ask, page, 0);
            let inside = Look {
                class: "STATIC",
                title: "shopping list",
                style: WS_CHILD | WS_VISIBLE,
                how: Default::default(),
                place: (20, 30, 200, 40),
            };
            (ask, open(inside, ask, 1))
        });
        sleep(Duration::from_millis(500)); // Windows gives its frame the last colours a moment later
        println!("{TELL}this Windows records dialogs: {}", WindowScreen::new(dialog).unwrap().is_recorded());
        crate::window_screen::REFUSES.set(true);
        let eye = WindowScreen::new(dialog).unwrap();
        let (shot, frame) = (eye.grab().unwrap(), frame_of(dialog));
        assert_eq!((shot.width() as i32, shot.height() as i32), (frame.width(), frame.height()));
        let words =
            |shot: &Shot| shot.view().part(12, 40, 230, 120).all().filter(|p| p[..3].iter().all(|c| *c < 90)).count();
        assert!(words(&shot) > 0, "its words are in the picture");
        assert_eq!(eye.grab().unwrap().number, shot.number);
        assert!(eye.watch((0, 0, 9, 9), 1).unwrap().is_none());
        unsafe {
            SetWindowTextW(handle(label), w!("something else")).unwrap();
            _ = InvalidateRect(Some(handle(label)), None, true);
        }
        let (part, _, number) = within(2.0, || eye.watch((12, 40, 230, 120), 1).unwrap());
        assert!((part.width, part.height) == (218, 80) && number > 1);
        assert_ne!(eye.grab().unwrap().number, shot.number);
        assert!(eye.wake(&mut || true) && !eye.wake(&mut || false));
        assert_eq!(why(eye.watch((0, 0, 9000, 9), 0)), "“Save as” has become smaller.");
        close(dialog);
        unsafe { _ = ShowWindow(handle(dialog), SW_HIDE) };
        assert_eq!(why(eye.grab()), "“Save as” was closed.");
    });
}

/// Settings and others live in a frame of Windows, and move in when it is already on the screen.
#[test]
fn an_app_that_moves_into_its_frame_later_is_seen() {
    alone("an_app_that_moves_into_its_frame_later_is_seen", || {
        const MOVE_IN: u32 = WM_APP + 1;
        unsafe extern "system" fn lets_in(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            if message == MOVE_IN {
                let inside = Look {
                    class: "Windows.UI.Core.CoreWindow",
                    title: "The app",
                    style: WS_CHILD | WS_VISIBLE,
                    how: Default::default(),
                    place: (0, 0, 200, 120),
                };
                let app = open(inside, Window(window.0 as isize), 1);
                paint(app, (250, 250, 250));
                return LRESULT(app.0);
            }
            unsafe { on_message(window, message, w, l) }
        }
        let frame = stage(|| {
            let class = WNDCLASSW { lpfnWndProc: Some(lets_in), lpszClassName: w!("A frame"), ..Default::default() };
            unsafe { RegisterClassW(&class) };
            open(Look { class: "A frame", ..PLAIN }, Window::NONE, 0)
        });
        let eye = recorded(frame);
        let before = eye.grab().unwrap();
        assert_ne!(unsafe { SendMessageW(handle(frame), MOVE_IN, None, None) }, LRESULT(0));
        within(3.0, || eye.watch((0, 0, 9, 9), u64::MAX).unwrap());
        turns(&eye, (250, 250, 250));
        let after = eye.grab().unwrap();
        assert_eq!((after.width(), after.height()), (200, 120));
        assert_ne!(after.number, before.number);
    });
}

#[test]
fn turning_from_one_window_to_another_is_safe_at_any_moment() {
    alone("turning_from_one_window_to_another_is_safe_at_any_moment", || {
        let windows =
            stage(|| [0, 1].map(|n| open(Look { place: (60, 60 + 200 * n, 200, 120), ..PLAIN }, Window::NONE, 0)));
        for n in 0..60u8 {
            let window = windows[usize::from(n) % 2];
            let eye = recorded(window);
            thread::scope(|scope| {
                scope.spawn(|| (0..20).for_each(|shade| paint(window, (shade * 10, n, 90))));
                for _ in 0..n % 5 {
                    eye.grab().unwrap();
                }
                eye.close();
            });
        }
    });
}

/// Nothing but this window can get into its picture, not even another one of the same program.
#[test]
fn a_window_behind_others_goes_on_being_seen_alone() {
    alone("a_window_behind_others_goes_on_being_seen_alone", || {
        let above = Look { title: "Another window", place: (40, 40, 400, 300), ..PLAIN };
        let (window, own) = stage(move || (open(PLAIN, Window::NONE, 0), open(above, Window::NONE, 0)));
        let app = App::start("answers");
        for above in [own, app.1] {
            unsafe {
                SetWindowPos(handle(above), Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)
            }
            .unwrap();
            within(3.0, || (window_at(160.0, 120.0) == above).then_some(()));
            for prints in [false, true] {
                crate::window_screen::REFUSES.set(prints);
                let eye = if prints { WindowScreen::new(window).unwrap() } else { recorded(window) };
                for color in [(200, 40, 40), (31, 122, 224)] {
                    paint(window, color);
                    turns(&eye, color);
                }
            }
        }
    });
}

/// Windows records it there, too, but after the first picture it never sends another one.
#[test]
fn a_window_beside_the_screen_is_printed() {
    alone("a_window_beside_the_screen_is_printed", || {
        let window = stage(|| open(PLAIN, Window::NONE, 0));
        let eye = recorded(window);
        for (x, color) in [(9000, (200, 40, 40)), (9000, (40, 200, 40)), (60, (31, 122, 224))] {
            place(window, (x, 60, 200, 120));
            paint(window, color);
            turns(&eye, color);
            assert_eq!(eye.is_recorded(), x < 9000);
        }
    });
}

#[test]
fn an_open_menu_is_in_the_picture() {
    alone("an_open_menu_is_in_the_picture", || {
        let menu = Look {
            class: "A test menu",
            title: "",
            style: SHOWN,
            how: QUIET | WS_EX_TOPMOST,
            place: (160, 120, 400, 300),
        };
        let (page, menu) = stage(move || {
            let page = open(PLAIN, Window::NONE, 0);
            (page, open(menu, page, 0))
        });
        paint(page, (10, 90, 10));
        paint(menu, (200, 200, 20));
        let in_both_ways = |right: &dyn Fn(Picture) -> bool| {
            for prints in [false, true] {
                crate::window_screen::REFUSES.set(prints);
                let eye = if prints { WindowScreen::new(page).unwrap() } else { recorded(page) };
                within(3.0, || right(eye.grab().unwrap().view()).then_some(()));
            }
        };
        in_both_ways(&|seen| seen.color(50, 30) == (10, 90, 10) && seen.color(150, 90) == (200, 200, 20));
        close(menu);
        unsafe { PostMessageW(Some(handle(page)), OPEN_MENU, WPARAM(0), LPARAM(0)) }.unwrap();
        within(3.0, || menus_of(page).first().copied());
        in_both_ways(&|seen| seen.color(30, 30) == (10, 90, 10) && seen.color(60, 60) != (10, 90, 10));
    });
}

#[test]
fn the_screen_is_seen_without_lightsuit() {
    alone("the_screen_is_seen_without_lightsuit", || {
        let look = |n| Look { place: (100 + 150 * n, 520, 100, 100), how: QUIET | WS_EX_TOPMOST, ..PLAIN };
        let [plain, layered, hidden] = stage(move || {
            let layered = open(Look { how: look(1).how | WS_EX_LAYERED, ..look(1) }, Window::NONE, 0);
            unsafe { SetLayeredWindowAttributes(handle(layered), COLORREF(0), 255, LWA_ALPHA) }.unwrap();
            [open(look(0), Window::NONE, 0), layered, open(look(2), Window::NONE, 0)]
        });
        let color = (250, 10, 200);
        [plain, layered, hidden].into_iter().for_each(|window| paint(window, color));
        let (screen, middle) = (Screen::new(), |shot: &Shot, n: usize| shot.view().color(150 + 150 * n, 570));
        within(3.0, || {
            let shot = screen.grab().unwrap();
            (0..3).all(|n| middle(&shot, n) == color).then_some(())
        });
        let shot = screen.grab().unwrap();
        let size = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
        assert_eq!((shot.width() as i32, shot.height() as i32, shot.left, shot.top), (size.0, size.1, 0, 0));
        // This is how Lightsuit's own windows stay out of every picture.
        unsafe { SetWindowDisplayAffinity(handle(hidden), WDA_EXCLUDEFROMCAPTURE) }.unwrap();
        let shot = within(3.0, || Some(screen.grab().unwrap()).filter(|shot| middle(shot, 2) != color));
        assert_eq!([middle(&shot, 0), middle(&shot, 1)], [color, color]);
        let still = || {
            let (a, b) = (screen.grab().unwrap(), screen.grab().unwrap());
            (a.number == b.number && b.at > a.at).then_some(())
        };
        within(5.0, still);
    });
}

/// Two buttons on a light page, as in tests/live_probe.py.
fn scene() -> Image {
    let mut paper = Paper::new(1280, 720).unwrap();
    unsafe {
        let fill = |left, top, right, bottom, color| {
            let ink = CreateSolidBrush(COLORREF(color));
            FillRect(paper.page(), &RECT { left, top, right, bottom }, ink);
            _ = DeleteObject(ink.into());
        };
        fill(0, 0, 1280, 720, 0x00F6_F2F1);
        let font = CreateFontW(
            -30,
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            0,
            w!("Segoe UI"),
        );
        let before = SelectObject(paper.page(), font.into());
        SetBkMode(paper.page(), TRANSPARENT);
        SetTextColor(paper.page(), COLORREF(0x00FF_FFFF));
        SetTextAlign(paper.page(), TA_CENTER);
        for (x, label) in [(90, "Save"), (970, "Export")] {
            fill(x, 300, x + 220, 380, 0x00BA_6517);
            _ = TextOutW(paper.page(), x + 110, 319, &HSTRING::from(label));
        }
        SelectObject(paper.page(), before);
        _ = DeleteObject(font.into());
    }
    paper.image()
}

#[test]
fn words_are_read_where_they_are() {
    alone("words_are_read_where_they_are", || {
        let rows = read_labels(scene().view()).unwrap();
        for (name, x) in [("Save", 200.0), ("export", 1080.0)] {
            let [label] = &labels_of(&rows, name)[..] else { panic!("no {name} in {rows:?}") };
            let (dx, dy) = (label.x * 1.28 - x, label.y * 0.72 - 340.0);
            assert!(dx.abs() < 8.0 && dy.abs() < 8.0, "{label:?}");
        }
        let empty = Image::new(vec![255; 50 * 40 * 4], 50, 40);
        assert_eq!(read_labels(empty.view()), Ok(vec![]));
    });
}

#[test]
fn pictures_become_files() {
    alone("pictures_become_files", || {
        let scene = scene();
        let small = small(scene.view(), 640);
        let [large_file, file] = [90, 35].map(|quality| jpeg(small.view(), quality));
        assert!(file.starts_with(&[0xFF, 0xD8]) && file.ends_with(&[0xFF, 0xD9]) && file.len() < large_file.len());
        assert!(png(small.view()).starts_with(b"\x89PNG\r\n\x1a\n"));
        // A quality means the same as in Python: these numbers say how coarse the first sixteen shades are.
        const USUAL: [u32; 16] = [16, 11, 12, 14, 12, 10, 16, 14, 13, 14, 18, 17, 16, 19, 24, 40];
        for quality in [35, 48, 61, 74, 90] {
            let file = jpeg(small.view(), quality as u8);
            let begin = file.windows(2).position(|two| two == [0xFF, 0xDB]).unwrap() + 5;
            let scale = if quality < 50 { 5000 / quality } else { 200 - 2 * quality };
            let wanted = USUAL.map(|n| ((n * scale + 50) / 100).clamp(1, 255) as u8);
            assert_eq!(file[begin..begin + 16], wanted, "quality {quality}");
        }
        // What is written on a picture lies where it should, and is dark.
        let white = Image::new(vec![255; 100 * 60 * 4], 100, 60);
        let written = with_texts(white.view(), &[(20.0, 10.0, "A"), (80.0, 45.5, "16")]);
        let dark =
            |x: usize, y: usize| written.view().part(x - 8, y - 8, x + 8, y + 8).all().filter(|p| p[0] < 128).count();
        assert!(dark(20, 10) > 8 && dark(80, 45) > 8 && dark(50, 28) == 0);
    });
}

fn middle(window: Window) -> (i32, i32) {
    let Area { left, top, right, bottom } = outline_of(window);
    ((left + right) / 2, (top + bottom) / 2)
}

#[test]
fn controls_are_read_and_pressed() {
    alone("controls_are_read_and_pressed", || {
        // In view, because those beside the screen count as hidden.
        let form = Look { title: "A form", style: SHOWN | WS_CAPTION, how: QUIET, place: (60, 60, 420, 300), ..PLAIN };
        let part = |class, title, style: i32, y| Look {
            class,
            title,
            style: WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style as u32),
            how: Default::default(),
            place: (20, y, 200, 28),
        };
        let [form, save, tick, field, fixed, once] = stage(move || {
            let form = open(form, Window::NONE, 0);
            [
                form,
                open(part("BUTTON", "Save  now", BS_PUSHBUTTON, 20), form, 11),
                open(part("BUTTON", "Remember me", BS_AUTOCHECKBOX, 60), form, 12),
                open(part("EDIT", "Ana", 0, 100), form, 13),
                open(part("EDIT", "fixed", ES_READONLY, 140), form, 14),
                open(part("BUTTON", "Only once", BS_PUSHBUTTON, 180), form, ONLY_ONCE),
            ]
        });
        let reader = Reader::new();
        let seen = within(10.0, || Some(reader.controls(form, Duration::from_secs(2))).filter(|seen| seen.len() >= 5));
        let named = |kind, name: &str| {
            seen.iter()
                .find(|c| c.kind == kind && c.name.starts_with(name))
                .unwrap_or_else(|| panic!("no {name} in {seen:?}"))
        };
        assert_eq!(named("button", "Save now").area, outline_of(save));
        named("checkbox", "Remember me");
        assert_eq!(seen.iter().filter(|c| c.kind == "field").count(), 2);

        let ((x, y), ticked) =
            (middle(save), || unsafe { SendMessageW(handle(tick), BM_GETCHECK, None, None).0 as u32 } == BST_CHECKED.0);
        assert_eq!(reader.press(form, x, y, false, true).unwrap(), "button");
        within(2.0, || (CLICKED.load(Ordering::Acquire) == 11).then_some(()));
        let (x, y) = middle(tick);
        assert_eq!(
            (reader.press(form, x, y, false, true).unwrap(), ticked()),
            (String::new(), false),
            "its app would not hear of it"
        );
        assert_eq!(reader.press(form, x, y, false, false).unwrap(), "checkbox");
        within(2.0, || ticked().then_some(()));
        assert_eq!(reader.press(form, 65, 350, false, true).unwrap(), "", "nothing is there");
        let (x, y) = middle(once);
        assert_eq!(reader.press(form, x, y, true, true).unwrap(), "button", "no real mouse may click there now");
        within(2.0, || (CLICKED.load(Ordering::Acquire) == ONLY_ONCE).then_some(()));

        let ((x, y), (fixed_x, fixed_y)) = (middle(field), middle(fixed));
        assert_eq!(reader.press(form, x, y, false, true).unwrap(), "field");
        assert!(reader.write(form, x, y, " & Zoë 🦊").unwrap() && !reader.write(form, fixed_x, fixed_y, "no").unwrap());
        let mut text = [0u16; 50];
        let length = unsafe {
            SendMessageW(handle(field), WM_GETTEXT, Some(WPARAM(50)), Some(LPARAM(text.as_mut_ptr() as isize)))
        };
        assert_eq!(String::from_utf16_lossy(&text[..length.0 as usize]), "Ana & Zoë 🦊");
        assert_eq!(reader.tabs(form).unwrap(), [""; 0]);
        assert_eq!(reader.choose(form, "Save").unwrap(), "");

        let bar = Look { class: "Qt of Lightsuit", title: "Lightsuit", how: QUIET, place: (500, 60, 200, 60), ..PLAIN };
        let allow = part("BUTTON", "Allow", BS_PUSHBUTTON, 10);
        let (bar, allow) = stage(move || {
            let bar = open(bar, Window::NONE, 0);
            (bar, open(allow, bar, 15))
        });
        let (x, y) = middle(allow);
        assert_eq!(reader.press(bar, x, y, false, true), Err("Lightsuit's own window is for the person alone.".into()));
        assert!(reader.write(bar, x, y, "yes").is_err() && reader.choose(bar, "Allow").is_err());
        sleep(Duration::from_millis(200));
        assert_ne!(CLICKED.load(Ordering::Acquire), 15, "no AI can press Allow");
    });
}

const CHANGE: u32 = WM_APP + 2; // makes a window of ours as light as w says
const OPEN_MENU: u32 = CHANGE + 1; // at 40, 40 in a window like PLAIN

/// In a program of its own: opens a window, says which one it is, and answers for it, or does nothing any more.
#[test]
fn another_app() {
    let Ok(hangs) = env::var("LIGHTSUIT_WINDOW") else { return };
    count_in_pixels();
    let kind = if hangs == "dialog" { QUIET } else { LISTED };
    let form = Look { title: "Another app", style: SHOWN | WS_CAPTION, how: kind, place: (60, 60, 900, 600), ..PLAIN };
    let window = open(form, Window::NONE, 0);
    for (n, title) in ["Go", "Open", "Save as", "Export", "Find a customer", "Help"].into_iter().enumerate() {
        let place = (20, 60 + 50 * n as i32, 200, 34);
        open(
            Look { class: "BUTTON", title, style: WS_CHILD | WS_VISIBLE, how: Default::default(), place },
            window,
            20 + n,
        );
    }
    let mut message = MSG::default();
    while hangs != "hangs" && unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
        unsafe { DispatchMessageW(&message) };
    }
    println!("window {}", window.0);
    while hangs != "hangs" && unsafe { GetMessageW(&mut message, None, 0, 0) }.as_bool() {
        unsafe { DispatchMessageW(&message) };
    }
    sleep(Duration::from_secs(60));
}

/// Ends with whoever has started it.
struct App(Child, Window);

impl App {
    fn start(how: &str) -> App {
        let mut command = Command::new(env::current_exe().unwrap());
        command.args(["--exact", "tests::another_app", "--nocapture"]).env("LIGHTSUIT_WINDOW", how);
        let mut child = command.stdout(Stdio::piped()).spawn().unwrap();
        let said = BufReader::new(child.stdout.take().unwrap()).lines().map_while(Result::ok);
        let window = said.filter_map(|line| line.split("window ").nth(1)?.trim().parse().ok()).next();
        App(child, Window(window.expect("a window")))
    }
}

impl Drop for App {
    fn drop(&mut self) {
        _ = self.0.kill().and_then(|()| self.0.wait());
    }
}

#[test]
fn an_app_that_hangs_holds_nobody_up() {
    alone("an_app_that_hangs_holds_nobody_up", || {
        let (app, reader) = (App::start("hangs"), Reader::new());
        reader.tabs(Window::NONE).unwrap(); // it is ready now
        let took = |what: &dyn Fn()| {
            let began = now();
            what();
            now() - began
        };
        for _ in 0..2 {
            let took = took(&|| assert_eq!(reader.controls(app.1, Duration::from_millis(500)), []));
            assert!(took < 0.7, "{took}");
        }
        let took = took(&|| _ = reader.press(app.1, 130, 160, false, true));
        assert!(took < 4.3, "{took}");
    });
}

#[test]
fn a_press_that_takes_long_is_made_only_once() {
    alone("a_press_that_takes_long_is_made_only_once", || {
        let (app, reader) = (App::start("slow"), Reader::new());
        let limit = Duration::from_secs(2);
        let go = within(10.0, || reader.controls(app.1, limit).into_iter().find(|control| control.name == "Go")).area;
        let said = reader.press(app.1, (go.left + go.right) / 2, (go.top + go.bottom) / 2, false, true);
        let not_yet = "That app has not answered yet and may still do it, so look before you repeat that.";
        assert!(
            [Ok("button".to_owned()), Err(not_yet.to_owned())].contains(&said),
            "no real mouse may try it: {said:?}"
        );
        println!("{TELL}a press that keeps its app busy for 1.5 s: {said:?}");
        sleep(Duration::from_secs(3));
        assert_eq!(title_of(app.1), "pressed 1");
    });
}

/// How long things take, in milliseconds, by their names.
#[derive(Default)]
struct Times(Mutex<BTreeMap<&'static str, Vec<f64>>>);

impl Times {
    fn add(&self, name: &'static str, time: f64) {
        self.0.lock().unwrap().entry(name).or_default().push(time);
    }

    fn of<T>(&self, name: &'static str, work: impl FnOnce() -> T) -> T {
        let began = now();
        let done = work();
        self.add(name, (now() - began) * 1000.0);
        done
    }
}

/// Lets a window change its colour and waits for the picture. Says how many milliseconds ago that was drawn.
fn change(eye: &WindowScreen, window: Window, shade: usize) -> f64 {
    let (part, mut seen, late) = ((400, 300, 420, 320), 0, now() + 5.0);
    let before = eye.watch(part, seen).unwrap().unwrap().0;
    unsafe { PostMessageW(Some(handle(window)), CHANGE, WPARAM(shade), LPARAM(0)) }.unwrap();
    loop {
        if let Some((picture, when, number)) = eye.watch(part, seen).unwrap() {
            if picture.view().color(9, 9) != before.view().color(9, 9) {
                return (now() - when) * 1000.0;
            }
            seen = number;
        }
        assert!(now() < late, "the change does not show");
        sleep(Duration::from_micros(400));
    }
}

/// Not a test, but numbers for docs/tests.md: the same looks at the same window in Rust and in Python (tests/looks.py).
///
///     cargo test --release -p lightsuit-eyes how_long -- --nocapture        on Windows, with CI set
///
/// A first look is a picture, then the words and the controls at the same time, and then the file for the AI. "reader" is
/// the part of the words that Windows needs. "change" begins when the window is told to look different, "arrival" when
/// it has drawn that, and "copy" is the whole picture after that.
#[test]
fn how_long_a_look_takes() {
    if cfg!(debug_assertions) {
        return; // that would say nothing about the finished program
    }
    alone(MEASURES, || {
        gpu().map(drop).unwrap();
        for how in ["answers", "dialog"] {
            let (app, reader) = (App::start(how), Reader::new());
            let (window, limit, mut times) = (app.1, Duration::from_millis(500), Times::default());
            reader.controls(window, limit);
            for round in 0..7 {
                if round == 1 {
                    times = Times::default(); // the first one only warms up
                }
                let file = |shot: &Shot| times.of("file", || base64(&jpeg(shot.small(1280).view(), 74)));
                let (eye, shot) = times.of("first", || {
                    let eye = times.of("open", || WindowScreen::new(window).unwrap());
                    let shot = times.of("picture", || eye.grab().unwrap());
                    thread::scope(|scope| {
                        scope.spawn(|| times.of("controls", || reader.controls(window, limit)));
                        let words = || phrases(&read_labels(shot.view()).unwrap_or_default(), shot.view());
                        times.of("words", words);
                    });
                    file(&shot);
                    (eye, shot)
                });
                if let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() {
                    let bitmap = bitmap_of(shot.view()).unwrap();
                    times.of("reader", || engine.RecognizeAsync(&bitmap).unwrap().join().unwrap());
                }
                for n in 0..20 {
                    sleep(Duration::from_micros(833 * n as u64)); // at every moment between two pictures of the screen
                    times.add("arrival", times.of("change", || change(&eye, window, 60 + 7 * n)));
                    let shot = times.of("copy", || eye.grab().unwrap());
                    file(&shot);
                    times.of("next", || file(&eye.grab().unwrap()));
                }
                times.add("printed", f64::from(u8::from(!eye.is_recorded())));
            }
            let theirs = in_python(window);
            for (name, own) in &mut *times.0.lock().unwrap() {
                let mut theirs = theirs.get(*name).cloned().unwrap_or_default();
                println!("{TELL}{how}: {name:<8} in Rust {}, in Python {}", usual(own), usual(&mut theirs));
            }
        }
    });
}

/// The one in the middle, the least, and what only one in twenty is above.
fn usual(times: &mut [f64]) -> String {
    times.sort_by(f64::total_cmp);
    let at = |share: f64| times.get((times.len() as f64 * share) as usize).copied().unwrap_or(f64::NAN);
    format!("{:.1} ({:.1} to {:.1})", at(0.5), at(0.0), at(0.95))
}

fn in_python(window: Window) -> BTreeMap<String, Vec<f64>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut python = Command::new(root.join(".venv/Scripts/python.exe"));
    python.args(["-X", "utf8", "crates/eyes/tests/looks.py", &window.0.to_string(), &CHANGE.to_string()]);
    let done = python.env("PYTHONPATH", root.join("src")).current_dir(&root).output();
    let (said, trouble) = done.map_or_else(|why| (vec![], why.to_string().into()), |done| (done.stdout, done.stderr));
    serde_json::from_slice(&said).unwrap_or_else(|_| {
        println!("{TELL}nothing from Python: {:?}", String::from_utf8_lossy(&trouble));
        BTreeMap::new()
    })
}

// TEMPORARY: does anything else get into a picture while other windows open and close above it? It always fails, so that
// nobody joins this commit.
#[test]
fn who_else_is_in_the_picture() {
    alone("who_else_is_in_the_picture", || {
        static RUNS: AtomicUsize = AtomicUsize::new(1);
        static SHOWN_TOOL: AtomicUsize = AtomicUsize::new(1);
        static OPENED: AtomicUsize = AtomicUsize::new(0);
        let red = (200, 40, 40);
        let (window, tool) = stage(|| {
            let above = Look { place: (40, 40, 400, 300), how: QUIET | WS_EX_TOPMOST, ..PLAIN };
            (open(PLAIN, Window::NONE, 0), open(above, Window::NONE, 0))
        });
        paint(window, red);
        paint(tool, (250, 250, 250));
        sleep(Duration::from_millis(500));
        let opens = thread::spawn(|| {
            while RUNS.load(Ordering::Relaxed) == 1 {
                let app = App::start("answers");
                OPENED.fetch_add(1, Ordering::Relaxed);
                sleep(Duration::from_millis(60));
                drop(app);
                sleep(Duration::from_millis(20));
            }
        });
        let shows_tool = thread::spawn(move || {
            while RUNS.load(Ordering::Relaxed) == 1 {
                for (how, is) in [(SW_HIDE, 0), (SW_SHOWNOACTIVATE, 1)] {
                    _ = unsafe { ShowWindow(handle(tool), how) };
                    SHOWN_TOOL.store(is, Ordering::Relaxed);
                    sleep(Duration::from_millis(170));
                }
            }
        });
        let (mut tries, mut foreign, end) = ([0; 2], [0; 2], now() + 45.0);
        for n in 0.. {
            if now() > end {
                break;
            }
            let with = n % 2;
            crate::window_screen::SECONDARY.set(with == 1);
            let eye = recorded(window);
            tries[with] += 1;
            for look in 0..12 {
                let shot = eye.grab().unwrap();
                let inner = shot.view().part(12, 12, shot.width() - 12, shot.height() - 12);
                if (0..inner.height).any(|y| (0..inner.width).any(|x| inner.color(x, y) != red)) {
                    foreign[with] += 1;
                    if foreign[with] <= 4 {
                        let tool = SHOWN_TOOL.load(Ordering::Relaxed);
                        println!(
                            "{TELL}foreign, setting {with}, recording {n}, look {look}, tool {tool}: {}",
                            told(&shot)
                        );
                    }
                    break;
                }
                sleep(Duration::from_millis(4));
            }
        }
        let opened = OPENED.load(Ordering::Relaxed);
        println!(
            "{TELL}{opened} windows opened meanwhile. Without the setting {} of {} recordings had something foreign, with it {} of {}",
            foreign[0], tries[0], foreign[1], tries[1]
        );
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut python = Command::new(root.join(".venv/Scripts/python.exe"));
        let script = r#"
import sys, time
import numpy as np
from lightsuit.fast_input import ensure_dpi_aware
from lightsuit.window_screen import WindowScreen, prepare
ensure_dpi_aware(); prepare()
tries, foreign, first, end = 0, 0, "", time.monotonic() + 45
while time.monotonic() < end:
    eye = WindowScreen(int(sys.argv[1])); tries += 1
    for look in range(12):
        shot = eye.grab()
        pixels = np.frombuffer(bytes(shot.pixels), np.uint8).reshape(shot.height, shot.width, 4)[12:-12, 12:-12, 2::-1]
        if not (pixels == (200, 40, 40)).all():
            foreign += 1
            colors, count = np.unique(pixels.reshape(-1, 3), axis=0, return_counts=True)
            first = first or str([(tuple(map(int, colors[i])), int(count[i])) for i in np.argsort(-count)[:5]])
            break
        time.sleep(0.004)
    eye.close()
print(f"{foreign} of {tries} recordings had something foreign {first}")
"#;
        python.args(["-X", "utf8", "-c", script, &window.0.to_string()]);
        let done = python.env("PYTHONPATH", root.join("src")).current_dir(&root).output();
        let said = done.map_or_else(|why| why.to_string().into(), |done| [done.stdout, done.stderr].concat());
        println!("{TELL}in Python {}", String::from_utf8_lossy(&said).trim().replace(['\r', '\n'], " | "));
        RUNS.store(0, Ordering::Relaxed);
        _ = (opens.join(), shows_tool.join());
        panic!("this is known now, and red on purpose");
    });
}
