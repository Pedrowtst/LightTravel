// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! How long the hands take. It opens windows, clicks and types, so it runs only on GitHub's machine. The table is in the
//! log of each run there.
#![cfg(windows)]

#[path = "../../windows/tests/app/mod.rs"]
mod app;

use std::hint::black_box;
use std::io::Write;
use std::sync::Arc;
use std::time::Instant;

use app::{App, a_desktop_for_us, until};
use lighttravel_hands::*;
use lighttravel_windows::*;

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
fn how_long_they_take() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let page = App::start("Chrome_LightTravelTest", "Page", &[]);
    let old = App::start("LightTravelDraws", "Old app", &[]);
    place_window(old.window, Some((620, 80)), Window::NONE);
    let theirs = App::start("LightTravelTheirs", "Their letter", &[]);
    raise_window(theirs.window);
    until("their window is in front", || front_window() == theirs.window);

    let hands = Hands::new(HumanWatch::new(Box::new(|| ())), Arc::new(NoControls), Box::new(|| false));
    let (keys, text) = (["left", "right"].map(|key| [key.to_owned()]), "Lisbon ".repeat(143));
    let mut turns = keys.iter().cycle();
    let all = [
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
    let mut table = String::from("\n| In milliseconds | |\n|---|---:|\n");
    all.iter().for_each(|(what, time)| table += &format!("| {what} | {time:.3} |\n"));
    std::io::stdout().write_all(table.as_bytes()).unwrap(); // past the tests, which would keep it to themselves
}
