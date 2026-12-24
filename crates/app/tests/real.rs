// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The finished program on a real desktop. It opens windows, so this only runs where nobody is disturbed: CI has to be set.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use serde_json::Value;
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;

static ONE: Mutex<()> = Mutex::new(()); // at a time, because all of them look at the same desktop
const PATIENCE: Duration = Duration::from_secs(90); // with a machine that has no graphics card

fn is_disturbing_nobody() -> bool {
    env::var_os("CI").is_some()
}

fn until<T>(what: &str, mut look: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + PATIENCE;
    loop {
        if let Some(found) = look() {
            return found;
        }
        assert!(Instant::now() < end, "it takes too long: {what}");
        thread::sleep(Duration::from_millis(20));
    }
}

/// A program that does not outlive its test.
struct Started(Child);

impl Drop for Started {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn lighttravel(words: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_lighttravel"));
    command.args(words);
    command
}

/// The windows of this program that can be seen.
fn windows_of(process: u32) -> Vec<HWND> {
    unsafe extern "system" fn each(window: HWND, found: LPARAM) -> BOOL {
        // SAFETY: found is the pair below, which nobody else uses meanwhile.
        let (process, all) = unsafe { &mut *(found.0 as *mut (u32, Vec<HWND>)) };
        let (mut its, mut place) = (0, RECT::default());
        // SAFETY: Windows only writes into these two.
        let is_seen = unsafe {
            GetWindowThreadProcessId(window, Some(&mut its));
            IsWindowVisible(window).as_bool() && GetWindowRect(window, &mut place).is_ok() && place.right > place.left
        };
        if is_seen && its == *process {
            all.push(window);
        }
        true.into()
    }
    let mut found = (process, vec![]);
    // SAFETY: each() is only called while this waits for it.
    let _ = unsafe { EnumWindows(Some(each), LPARAM((&raw mut found) as isize)) };
    found.1
}

/// How many pixels in this part of a window are nearly black.
fn dark_ones(window: HWND, (left, top, width, height): (i32, i32, i32, i32)) -> usize {
    let mut pixels = vec![0u32; (width * height) as usize];
    // SAFETY: all of it is made and given back here, and the pixels have the room that the picture says it has.
    unsafe {
        let from = GetDC(Some(window));
        let (to, picture) = (CreateCompatibleDC(Some(from)), CreateCompatibleBitmap(from, width, height));
        let before = SelectObject(to, picture.into());
        BitBlt(to, 0, 0, width, height, Some(from), left, top, SRCCOPY).unwrap();
        SelectObject(to, before);
        let size = size_of::<BITMAPINFOHEADER>() as u32;
        let head = BITMAPINFOHEADER {
            biSize: size,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let mut about = BITMAPINFO { bmiHeader: head, ..Default::default() };
        GetDIBits(to, picture, 0, height as u32, Some(pixels.as_mut_ptr().cast()), &mut about, DIB_RGB_COLORS);
        let _ = (DeleteObject(picture.into()), DeleteDC(to), ReleaseDC(Some(window), from));
    }
    pixels.iter().filter(|pixel| pixel.to_le_bytes()[..3].iter().all(|part| *part < 70)).count()
}

#[test]
fn the_matching_game_can_be_played() {
    if !is_disturbing_nobody() {
        return;
    }
    let _one = ONE.lock();
    let out = env::temp_dir().join(format!("lighttravel-pairs-{}.json", std::process::id()));
    let mut game = Started(lighttravel(&["pairs", "--seconds", "3", "--out", out.to_str().unwrap()]).spawn().unwrap());
    let id = game.0.id();
    let window = until("its window", || windows_of(id).pop());
    // SAFETY: the window is there until the program ends.
    let scale = f64::from(unsafe { GetDpiForWindow(window) }) / 96.0;
    let pixels = |units: f64| (units * scale) as i32;
    let button = (pixels(853.0 / 2.0 - 80.0), pixels(461.0 / 2.0 - 24.0), pixels(160.0), pixels(48.0));
    until("the word on the button", || (dark_ones(window, button) > 40).then_some(()));
    let click = |x: f64, y: f64| {
        let place = LPARAM(((pixels(y) << 16) | pixels(x)) as isize);
        // SAFETY: it is only a message, and nobody's mouse moves.
        unsafe { PostMessageW(Some(window), WM_LBUTTONDOWN, WPARAM(1), place) }.unwrap();
    };
    click(853.0 / 2.0, 461.0 / 2.0);
    let first = (pixels(36.0), pixels(166.0), pixels(780.0), pixels(34.0));
    until("the words on the first row of cards", || (dark_ones(window, first) > 200).then_some(()));
    click(90.0, 180.0); // a card, right or not
    click(5.0, 5.0); // and beside all of them
    let status = until("its end", || game.0.try_wait().unwrap());
    assert!(status.success());
    let said: Value = serde_json::from_str(&fs::read_to_string(&out).unwrap()).unwrap();
    fs::remove_file(out).unwrap();
    assert_eq!(
        (said["mode"].as_str(), said["right"].as_u64().zip(said["wrong"].as_u64()).map(|(a, b)| a + b)),
        (Some("one"), Some(2))
    );
    assert!(said["seconds"].as_f64().is_some_and(|seconds| (3.0..6.0).contains(&seconds)), "{said}");
}

/// Says this at the door, and what the answer is.
fn knock(door: SocketAddr, words: &str) -> Option<String> {
    let mut door = TcpStream::connect_timeout(&door, Duration::from_secs(1)).ok()?;
    door.write_all(words.as_bytes()).ok()?;
    let mut said = String::new();
    let _ = door.read_to_string(&mut said);
    Some(said)
}

#[test]
fn only_one_is_open_and_a_newer_one_takes_its_place() {
    if !is_disturbing_nobody() {
        return;
    }
    let _one = ONE.lock();
    let door = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap(); // a free one
    let pipe = format!(r"\\.\pipe\lighttravel-app-{}", std::process::id());
    let open = || {
        let mut command = lighttravel(&[]);
        command
            .env("LIGHTTRAVEL_DOOR", door.port().to_string())
            .env("LIGHTTRAVEL_PIPE", &pipe)
            .env("GEMINI_API_KEY", "");
        Started(command.spawn().unwrap())
    };
    let began = Instant::now();
    let mut first = open();
    until("its bar", || {
        assert!(first.0.try_wait().unwrap().is_none(), "it has ended: {}", log());
        (!windows_of(first.0.id()).is_empty()).then_some(())
    });
    println!("From opening it to its bar: {} ms", began.elapsed().as_millis());
    until("its door", || knock(door, "WAKE 0.1\n").filter(|said| said.is_empty()));
    let mut second = open();
    assert!(until("the second one goes", || second.0.try_wait().unwrap()).success());
    assert!(first.0.try_wait().unwrap().is_none());
    assert_eq!(knock(door, "WAKE 99.0\n").as_deref(), Some("ROOM"));
    assert!(until("it makes room", || first.0.try_wait().unwrap()).success(), "{}", log());
    assert_eq!(knock(door, ""), None);
}

/// Why something may have gone wrong. In a checkout, the logs are in its own folder.
fn log() -> String {
    let logs = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../logs");
    fs::read_to_string(logs.join("lighttravel.log")).unwrap_or_default()
}
