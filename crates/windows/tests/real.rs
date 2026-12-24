// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The same with real windows, on GitHub's machine.
#![cfg(windows)]

mod app;

use std::collections::HashSet;
use std::time::Instant;

use app::{App, a_desktop_for_us, a_window_nobody_serves, until};
use lighttravel_windows::*;

#[test]
fn an_app() {
    app::run_if_it_is_the_app();
}

fn middle(area: Area) -> (f64, f64) {
    ((area.left + area.right) as f64 / 2.0, (area.top + area.bottom) as f64 / 2.0)
}

#[test]
fn what_windows_says_about_a_window() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let app = App::start("LightTravelTest", " Some page ", &["Edit", "Button"]);
    let (window, field) = (app.window, app.parts[0]);
    assert_eq!((title_of(window).as_str(), class_of(window).as_str()), ("Some page", "LightTravelTest"));
    assert_eq!((class_of(field).as_str(), main_window(field), root_window(field)), ("Edit", window, window));
    assert_eq!((program_of(window), parts_of(window)), (app.id(), app.parts.clone()));
    assert!(stands_alone(window) && !is_ours(window) && !is_shell(window) && !is_terminal(window, true));
    assert_eq!((why_unseen(window), is_open(window)), (String::new(), true));
    let family = family_of(app.id());
    assert!(HashSet::from([app.id(), std::process::id()]).is_subset(&family), "{family:?}");

    let (outline, frame) = (outline_of(window), frame_of(window));
    assert_eq!((outline.corner(), outline.width(), outline.height()), ((120, 80), 400, 300));
    assert!(outline.left <= frame.left && frame.right <= outline.right && frame.width() > 380, "{frame:?}");
    let listed = list_top_windows().into_iter().find(|w| w.window == window).expect("it is not in the list");
    assert!((listed.title.as_str(), listed.area, listed.minimized) == ("Some page", outline, false), "{listed:?}");
    let name = std::env::current_exe().unwrap().file_stem().unwrap().to_string_lossy().to_lowercase();
    assert_eq!(listed.app, name);

    raise_window(window);
    until("it is in front", || front_window() == window);
    let (x, y) = middle(frame);
    assert_eq!((window_at(x, y), front_app(), part_at(window, x, y)), (window, window, window));
    assert!(is_visible_at(window, x, y) && on_screen(x, y) && !on_screen(-9e5, 0.0));
    assert!(showing().contains(&(window, frame)));
    assert_eq!(visible_share(window), 1.0);
    let mine = app.id();
    drop(app);
    until("it has gone", || why_unseen(window) == "was closed");
    assert_eq!((title_of(window), program_of(window), outline_of(window)), (String::new(), 0, Area::default()));
    assert!(!family_of(mine).contains(&std::process::id()));
}

#[test]
fn windows_go_where_they_are_put() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let (one, two) = (App::start("LightTravelTest", "One", &[]), App::start("LightTravelTest", "Two", &[]));
    raise_window(two.window);
    until("the second one is in front", || front_window() == two.window);
    assert_eq!(visible_share(one.window), 0.0);
    assert_eq!(nearest_cover(one.window), two.window);
    place_window(one.window, Some((40, 50)), ON_TOP);
    assert_eq!(spot_of(one.window), (40, 50));
    until("it is above the other one", || covers(two.window).iter().any(|(window, _)| *window == one.window));
    assert_eq!(front_window(), two.window, "the other one still has the keyboard");
    place_window(one.window, None, NOT_ON_TOP);
    place_window(one.window, None, two.window);
    until("it is behind the other one", || covers(one.window).iter().any(|(window, _)| *window == two.window));

    write_note(one.window, "LightTravel test", (1 << 44) + 7);
    assert_eq!(note_on(one.window, "LightTravel test"), (1 << 44) + 7);
    write_note(one.window, "LightTravel test", 0);
    assert_eq!(note_on(one.window, "LightTravel test"), 0);

    let said = window_control("minimize", Some("One"));
    assert_eq!(said["ok"], true, "{said}");
    until("it is minimized", || why_unseen(one.window) == "is minimized");
    until("its place is known", || spot_of(one.window) == (40, 50));
    move_minimized(one.window, 10, 20);
    until("it will be somewhere else", || spot_of(one.window) == (50, 70));
    assert_eq!(why_unseen(one.window), "is minimized");
    show_window(one.window, two.window);
    until("it is back, in its new place", || outline_of(one.window).corner() == (50, 70));
    assert_eq!(front_window(), two.window);
    until("it came back behind", || covers(one.window).iter().any(|(window, _)| *window == two.window));
    assert_eq!(window_control("close", Some("One"))["ok"], true);
    until("it is closed", || !is_open(one.window));
}

#[test]
fn a_menu_belongs_to_its_window() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let app = App::start("LightTravelTest", "Page", &[]);
    raise_window(app.window);
    until("it is in front", || front_window() == app.window);
    let menu = app.open_menu();
    let (x, y) = middle(outline_of(menu));
    assert!(!is_ours(menu) && !stands_alone(menu));
    assert_eq!((menus_of(app.window), part_at(app.window, x, y), window_at(x, y)), (vec![menu], menu, menu));
    assert!(is_visible_at(app.window, x, y));
}

/// Whatever is asked for, no AI gets to the bar, to its icon beside the clock, or to the menus of both.
#[test]
fn the_bar_is_out_of_reach() {
    let Some(_turn) = a_desktop_for_us() else { return };
    for kind in ["QtLightTravelBar", "QtLightTravelTray", "Qt6112QWindowToolSaveBits"] {
        let page = App::start("LightTravelTest", "Page", &[]);
        let bar = App::start(kind, "LightTravel", &[]);
        place_window(page.window, Some((60, 40)), Window::NONE);
        place_window(bar.window, Some((300, 200)), Window::NONE); // most of the page shows beside it
        raise_window(bar.window);
        until("the bar is in front", || front_window() == bar.window);
        let menu = bar.open_menu();
        let (x, y) = middle(outline_of(menu));
        assert!(is_ours(bar.window) && is_ours(menu), "{kind}");
        assert_eq!((window_at(x, y), front_app()), (page.window, page.window), "seen past the bar");
        assert!(!showing().iter().any(|(window, _)| [menu, bar.window].contains(window)));
        assert!(!open_windows().contains(&bar.window) && menus_of(bar.window).is_empty());
        assert_eq!(window_control("close", Some("LightTravel"))["ok"], false);
    }
}

#[test]
fn an_app_that_hangs_holds_nobody_up() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let app = App::start("LightTravelTest", "Hangs", &["Edit"]);
    window_control("minimize", Some("Hangs"));
    until("it is minimized", || why_unseen(app.window) == "is minimized");
    app.hang(20_000);
    let began = Instant::now();
    assert_eq!(title_of(app.window), "Hangs");
    place_window(app.window, None, ON_TOP);
    move_minimized(app.window, 5, 5);
    window_control("minimize_all", None);
    window_control("close", Some("Hangs"));
    assert!(began.elapsed().as_secs_f64() < 1.0, "{:?}", began.elapsed());
    show_window(app.window, Window::NONE);
    raise_window(app.window);
    assert!(began.elapsed().as_secs_f64() < 12.0, "{:?}", began.elapsed());
}

#[test]
fn neither_does_a_thread_of_our_own() {
    let Some(_turn) = a_desktop_for_us() else { return };
    let (began, window) = (Instant::now(), a_window_nobody_serves("Busy"));
    assert_eq!((title_of(window).as_str(), is_ours(window)), ("Busy", false));
    place_window(window, Some((5, 5)), ON_TOP);
    assert!(began.elapsed().as_secs_f64() < 1.0, "{:?}", began.elapsed());
}
