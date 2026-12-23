// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Which window is which, on a made-up desktop. The tests of tests/test_hands.py and tests/test_awake.py that belong to
//! win_control.py, with the same names.

use std::collections::HashSet;
use std::sync::Arc;

use serde_json::json;

use crate::fake::*;
use crate::*;

const WIDE: (i32, i32, i32, i32) = (0, 0, WIDTH, HEIGHT);

/// The bar in Python, as it was on the screen.
fn bar() -> Pane {
    Pane {
        program: 9,
        look: Look::Menu,
        kind: "Qt6112QWindowToolSaveBits",
        ..Pane::new(99, "Lightsuit", (200, 0, 440, 60))
    }
}

/// The one in Rust.
fn new_bar() -> Pane {
    Pane { kind: "QtLightsuitBar", ..bar() }
}

fn menu(id: isize, area: (i32, i32, i32, i32)) -> Pane {
    Pane { look: Look::Menu, ..Pane::new(id, "", area) }
}

fn desk(panes: impl IntoIterator<Item = Pane>) -> Arc<Made> {
    Made::new(panes)
}

fn on(made: &Arc<Made>) -> &dyn Desktop {
    &**made
}

fn ids(windows: &[Window]) -> Vec<isize> {
    windows.iter().map(|window| window.0).collect()
}

#[test]
fn what_a_picture_of_the_screen_shows() {
    for bar in [bar(), new_bar()] {
        let veil = Pane { program: 7, look: Look::Ghost, ..Pane::new(7, "Screen recorder", WIDE) };
        let glass =
            Pane { program: 9, look: Look::ClickThrough, kind: "Static", ..Pane::new(8, "Lightsuit glass", WIDE) };
        let hidden = Pane { program: 6, ..Pane::new(6, "Hidden", (320, 20, 400, 100)) };
        let front = Pane::new(1, "Front", (300, 0, 640, 200));
        let back = Pane { program: 2, ..Pane::new(2, "Back", WIDE) };
        let made = desk([bar, glass, veil, front.clone(), hidden, back.clone()]);
        assert_eq!(on(&made).showing(), [(Window(1), front.area), (Window(2), back.area)]);
        let seen: Vec<_> = [250.0, 320.0, 600.0].iter().map(|x| on(&made).window_at(*x, 30.0).0).collect();
        assert_eq!(seen, [2, 1, 1], "also under the bar");
    }
}

#[test]
fn lightsuits_bar_is_never_a_window_to_work_in() {
    for bar in [bar(), new_bar()] {
        let code = Pane { look: Look::OwnFrame, ..Pane::new(1, "lightsuit - Visual Studio Code", WIDE) };
        let made = desk([bar, code]);
        assert_eq!(on(&made).window_at(300.0, 30.0), Window(1), "seen past the bar");
        assert_eq!(on(&made).front_app(), Window(1));
        let listed: Vec<_> = on(&made).list_top_windows().iter().map(|w| w.window.0).collect();
        assert_eq!(listed, [1], "a project of that name is fine");
    }
}

#[test]
fn everything_of_the_bar_is_ours() {
    let of_the_bar = |id, title, kind| Pane { program: 9, kind, ..menu(id, WIDE).titled(title) };
    let made = desk([
        of_the_bar(20, "", "#32768"), // the menu of its text field, or of the icon beside the clock
        of_the_bar(21, "", "Qt6112QWindowPopupDropShadowSaveBits"), // the same in Python
        new_bar(),
        of_the_bar(22, "Lightsuit", "QtLightsuitTray"),
        of_the_bar(23, "Lightsuit Canvas", "Qt6112QWindowToolSaveBits"),
        of_the_bar(24, "Lightsuit glass", "Static"),
        Pane { kind: "#32768", ..menu(1, WIDE) },
        Pane { kind: "Qt6112QWindowIcon", ..Pane::new(2, "Notes", WIDE) },
        Pane { kind: "CabinetWClass", ..Pane::new(3, "Lightsuit", WIDE) }, // a folder of that name
        Pane { kind: "Chrome_WidgetWin_1", ..Pane::new(4, "Lightsuit glass", WIDE) },
    ]);
    let ours: Vec<_> = made.order().into_iter().filter(|id| on(&made).is_ours(Window(*id))).collect();
    assert_eq!(ours, [20, 21, 99, 22, 23, 24]);
}

#[test]
fn menus_belong_to_a_window_and_dialogs_are_their_own() {
    let made = desk([
        Pane { owner: 1, ..menu(4, (20, 20, 90, 90)) },
        Pane { owner: 1, ..Pane::new(3, "Save as", (50, 50, 300, 200)) },
        Pane { program: 2, look: Look::OwnFrame, ..Pane::new(2, "Chat", WIDE) },
        Pane::new(1, "Page", WIDE),
    ]);
    assert_eq!([4, 3, 2, 1, 0].map(|w| on(&made).own_window(Window(w)).0), [1, 3, 2, 1, 0]);
    assert_eq!(ids(&on(&made).open_windows()), [3, 2, 1]);
    let listed: Vec<_> = on(&made).list_top_windows().iter().map(|w| w.window.0).collect();
    assert_eq!(listed, [2, 1]);
}

#[test]
fn the_part_that_is_open_at_a_place() {
    let made = desk([
        Pane { kind: "tooltips_class32", ..menu(5, (20, 20, 90, 90)) },
        menu(4, (20, 20, 90, 90)),
        Pane::new(3, "Another page", WIDE),
        Pane::new(1, "Page", WIDE),
    ]);
    assert_eq!(on(&made).part_at(Window(1), 40.0, 40.0), Window(4));
    assert_eq!(on(&made).part_at(Window(1), 200.0, 200.0), Window(1), "not the same app's other window");
    assert!(!on(&made).is_visible_at(Window(1), 200.0, 200.0));
    assert!(on(&made).is_visible_at(Window(3), 200.0, 200.0));
}

/// A click in one of them went to whatever lies under it, because of the shadow in its name.
#[test]
fn the_menus_of_qt() {
    let place = (20, 20, 90, 90);
    let of_qt = |id, kind| Pane { kind, ..menu(id, place) };
    let made = desk([
        of_qt(5, "Qt6121QWindowToolTipDropShadowSaveBits"),
        Pane { kind: "SysShadow", ..menu(6, place) },
        Pane { owner: 1, ..of_qt(4, "Qt6121QWindowPopupDropShadowSaveBits") },
        Pane { kind: "Qt6121QWindowIcon", ..Pane::new(1, "Page", WIDE) },
    ]);
    assert_eq!(on(&made).part_at(Window(1), 40.0, 40.0), Window(4));
    assert_eq!(ids(&on(&made).menus_of(Window(1))), [4]);
}

#[test]
fn the_menus_a_window_has_open() {
    let small = (0, 0, 60, 60);
    let made = desk([
        Pane { owner: 3, ..menu(9, small) },
        Pane { kind: "tooltips_class32", ..menu(8, small) },
        Pane { program: 2, kind: "#32768", ..menu(7, small) },
        Pane { kind: "#32768", ..menu(6, small) },
        Pane { kind: "Unknown", ..menu(5, small) },
        Pane { owner: 1, ..menu(4, small) },
        Pane::new(3, "Another page", WIDE),
        Pane { owner: 1, ..Pane::new(2, "Sure?", (0, 0, 90, 90)) },
        Pane::new(1, "Page", WIDE),
    ]);
    assert_eq!(ids(&on(&made).menus_of(Window(1))), [4, 6], "back to front, and nothing of other windows");
}

#[test]
fn the_dialog_a_window_waits_for() {
    let dialog = |id, title| Pane { owner: 1, ..Pane::new(id, title, (0, 0, 90, 90)) };
    let made = desk([dialog(3, "Sure?"), dialog(2, "Tools"), Pane::new(1, "Page", WIDE)]);
    let all = [3, 2, 1].map(Window);
    assert_eq!(on(&made).dialog_of(Window(1), &all, &[Window(3)]), Window(3));
    let none = on(&made).dialog_of(Window(1), &all, &[]);
    assert_eq!(none, Window::NONE, "tools that were open before stay beside it");
    made.change(1, |page| page.disabled = true);
    made.change(2, |tools| tools.disabled = true);
    let waits_for = on(&made).dialog_of(Window(1), &all, &[]);
    assert_eq!(waits_for, Window(3), "the page takes nothing until that is answered");
}

#[test]
fn the_app_an_ai_lives_in() {
    let made = desk([]);
    let one = |id, parent, name: &str| (id, parent, name.to_owned());
    made.with(|desk| {
        desk.programs = vec![
            one(4, 0, "System"),
            one(10, 4, "Explorer.EXE"),
            one(20, 10, "Claude.exe"),
            one(21, 20, "claude.exe"),
            one(22, 21, "lightsuit-mcp.exe"),
            one(30, 31, "a.exe"), // Windows gives numbers again, so two can seem to have started each other
            one(31, 30, "b.exe"),
        ]
    });
    assert_eq!(on(&made).family_of(22), HashSet::from([20, 21, 22]));
    assert_eq!(on(&made).family_of(30), HashSet::from([30, 31]));
    assert_eq!(on(&made).family_of(99), HashSet::new());
}

// --- full screen ---------------------------------------------------------------------------

#[test]
fn a_game_counts_and_a_large_window_does_not() {
    let game = Pane { program: 4, ..Pane::new(4, "Game", WIDE) };
    let made = desk([game, Pane::new(1, "Page", (100, 60, 400, 260))]);
    let full = |but: &[u32]| on(&made).in_full_screen(&but.iter().copied().collect());
    made.with(|desk| desk.notices = 2);
    assert!(full(&[]));
    assert!(!full(&[4]), "the app the AI lives in");
    made.with(|desk| desk.notices = 5); // Windows would show notices, so it is only a large window
    assert!(!full(&[]));
    made.with(|desk| desk.notices = 2);
    made.with(|desk| desk.front = 1); // they went to another window
    assert!(!full(&[]));
}

#[test]
fn a_locked_computer() {
    let made = desk([]);
    assert!(!on(&made).is_locked());
    made.with(|desk| desk.notices = 1);
    assert!(on(&made).is_locked());
}

// --- to the front --------------------------------------------------------------------------

fn console_in_front() -> Arc<Made> {
    let console = Pane { program: 4, kind: "ConsoleWindowClass", ..Pane::new(4, "Console", WIDE) };
    let clock = Pane { program: 5, on_top: true, ..Pane::new(5, "Clock", (0, 0, 80, 40)) };
    let made = desk([clock, console, Pane::new(1, "Page", (100, 60, 400, 260))]);
    made.with(|desk| desk.front = 4);
    made
}

#[test]
fn windows_wants_an_input_from_lightsuit_first() {
    let made = console_in_front();
    made.change(1, |page| page.minimized = true);
    on(&made).raise_window(Window(1));
    assert_eq!((made.front(), made.order(), made.pane(1).minimized), (1, vec![5, 1, 4], false));
    assert_eq!(made.with(|desk| desk.nothings.clone()), [4], "before that, and once");
    on(&made).raise_window(Window(1));
    assert_eq!(made.with(|desk| desk.nothings.clone()), [4], "it is in front already");
}

#[test]
fn over_an_app_of_the_administrator_it_can_at_least_be_clicked() {
    let made = console_in_front();
    made.with(|desk| desk.is_closed_off = true);
    on(&made).raise_window(Window(1));
    assert_eq!((made.front(), made.order()), (4, vec![5, 1, 4]));
    assert!(!made.pane(1).on_top, "it does not stay above everything");
    on(&made).raise_window(Window(5));
    assert!(made.pane(5).on_top, "and what the person wants on top stays there");
}

#[test]
fn a_window_can_come_back_behind_another_one() {
    let made = console_in_front();
    made.change(1, |page| page.minimized = true);
    on(&made).show_window(Window(1), Window(4));
    assert_eq!((made.front(), made.order(), made.pane(1).minimized), (4, vec![5, 4, 1], false));
}

// --- areas ---------------------------------------------------------------------------------

#[test]
fn what_is_left_of_an_area() {
    let (area, screen) = (Area::new(10, 10, 30, 30), Area::new(0, 0, 100, 100));
    let solid: [(&[Area], i64); 5] = [
        (&[], 400),
        (&[Area::new(0, 0, 20, 100)], 200),
        (&[Area::new(15, 15, 25, 25)], 300),
        (&[Area::new(0, 0, 20, 100), Area::new(20, 0, 100, 100)], 0),
        (&[Area::new(0, 0, 20, 100), Area::new(15, 5, 40, 28)], 20),
    ];
    for (solid, left) in solid {
        assert_eq!(uncovered(area, screen, solid), left);
    }
    assert_eq!(uncovered(area, Area::new(0, 0, 12, 100), &[]), 40, "only what is on the screen");
    assert_eq!(uncovered(area, Area::new(50, 0, 100, 100), &[]), 0);
}

// --- the tool of the voice assistant -------------------------------------------------------

fn some_apps() -> Arc<Made> {
    desk([
        Pane { program: 2, app: "winword", ..Pane::new(2, "Letter - Word", (0, 0, 300, 200)) },
        Pane { program: 3, app: "chrome", ..Pane::new(3, "News - Chrome", WIDE) },
        Pane { program: 4, app: "chrome", minimized: true, ..Pane::new(4, "Mail - Chrome", WIDE) },
        Pane { program: 5, app: "windowsterminal", ..Pane::new(5, "Work", WIDE) },
    ])
}

#[test]
fn a_window_is_found_by_its_title_or_its_program() {
    let made = some_apps();
    let rect = json!({"x": 0, "y": 0, "w": 300, "h": 200});
    let done = json!({"ok": true, "action": "minimize", "window": "Letter - Word", "app": "winword", "rect": rect});
    assert_eq!(on(&made).window_control(" Minimize ", None), done, "the one in front");
    assert!(made.pane(2).minimized);
    on(&made).window_control("focus", Some("mail"));
    assert_eq!((made.front(), made.pane(4).minimized), (4, false));
    on(&made).window_control("minimize", Some("chrome"));
    assert!(made.pane(4).minimized, "the first one that shows");
    on(&made).window_control("close", Some("CHROME"));
    assert_eq!(made.order(), [4, 2, 5], "again the one that shows");
}

#[test]
fn what_is_not_possible_is_told() {
    let made = some_apps();
    let said = |action, title| on(&made).window_control(action, title);
    let error = |text: &str| json!({"ok": false, "error": text});
    assert_eq!(said("focus", Some("it's")), error("No matching window found (title=\"it's\")."));
    assert_eq!(said("shake", None), error("Unknown window action: shake"));
    assert_eq!(said("focus", Some("work")), json!({"ok": false, "denied": true}), "that is a terminal");
    assert_eq!(said("minimize", Some("work"))["ok"], true);
    assert_eq!(said("minimize_all", None), json!({"ok": true, "action": "minimize_all", "minimized_count": 2}));
    assert_eq!(said("focus", None), error("No matching window found (title=None)."));
}
