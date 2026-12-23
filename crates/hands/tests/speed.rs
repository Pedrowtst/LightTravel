// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! How long the hands take, beside those in Python, with the same windows. It opens windows, clicks and types, so it runs
//! only on GitHub's machine. The table is in the log of each run there.
#![cfg(windows)]

#[path = "../../windows/tests/app/mod.rs"]
mod app;

use std::hint::black_box;
use std::io::Write;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::Instant;

use app::{App, a_desktop_for_us, until};
use lightsuit_hands::*;
use lightsuit_windows::*;

#[test]
fn an_app() {
    app::run_if_it_is_the_app();
}

struct NoControls;

impl Controls for NoControls {
    fn press(&self, _: Window, _: i32, _: i32, _double: bool, _heard: bool) -> Result<String, String> {
        Ok(String::new())
    }
    fn write(&self, _: Window, _: i32, _: i32, _text: &str) -> Result<bool, String> {
        Ok(false)
    }
}

/// The middle one of so many times, in milliseconds.
fn middle(times: usize, mut does: impl FnMut()) -> f64 {
    let mut all = vec![0.0; times];
    for time in &mut all {
        let began = Instant::now();
        does();
        *time = began.elapsed().as_secs_f64() * 1e3;
    }
    all.sort_by(f64::total_cmp);
    all[times / 2]
}

#[test]
fn beside_python() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let page = App::start("Chrome_LightsuitTest", "Page", &[]);
    let old = App::start("LightsuitDraws", "Old app", &[]);
    place_window(old.window, Some((620, 80)), Window::NONE);
    let theirs = App::start("LightsuitTheirs", "Their letter", &[]);
    raise_window(theirs.window);
    until("their window is in front", || front_window() == theirs.window);

    let hands = Hands::new(HumanWatch::new(Box::new(|| ())), Arc::new(NoControls), Box::new(|| false));
    let (keys, text) = (["left", "right"].map(|key| [key.to_owned()]), "Lisbon ".repeat(143));
    let mut turns = keys.iter().cycle();
    let ours = [
        ("A click in a covered window", middle(200, || _ = hands.click(page.window, 320, 230, "left", 1).unwrap())),
        (
            "A key there. It stays down for 40 ms",
            middle(20, || _ = hands.press(page.window, turns.next().unwrap()).unwrap()),
        ),
        ("1,001 letters there", middle(20, || _ = hands.write(page.window, &text).unwrap())),
        ("A click with the real mouse", middle(20, || _ = hands.click(old.window, 820, 230, "left", 1).unwrap())),
        ("Which window shows at a place", middle(200, || _ = black_box(window_at(820.0, 230.0)))),
        ("The list of open windows", middle(100, || _ = black_box(list_top_windows()))),
        ("All windows that show on the screen", middle(100, || _ = black_box(showing()))),
        ("How much of a window can be seen", middle(200, || _ = black_box(visible_share(page.window)))),
    ];
    drop(hands);
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let it = Command::new(here.join("../../.venv/Scripts/python.exe"))
        .args(["-X", "utf8"])
        .arg(here.join("tests/speed.py"))
        .args([page.window, old.window].map(|window| window.0.to_string()))
        .output();
    let theirs: Vec<String> = match it {
        Ok(it) => {
            let said = String::from_utf8_lossy(&it.stdout);
            let times = serde_json::from_str::<Vec<f64>>(said.trim());
            let times = times.unwrap_or_else(|_| panic!("{said}\n{}", String::from_utf8_lossy(&it.stderr)));
            times.iter().map(|time| format!("{time:.3}")).collect()
        }
        Err(_) => vec!["not here".into(); ours.len()], // uv sync has not been run
    };
    let mut table = String::from("\n| In milliseconds | Python | Rust |\n|---|---:|---:|\n");
    for ((what, time), theirs) in ours.into_iter().zip(theirs) {
        table += &format!("| {what} | {theirs} | {time:.3} |\n");
    }
    std::io::stdout().write_all(table.as_bytes()).unwrap(); // past the tests, which would keep it to themselves
}
