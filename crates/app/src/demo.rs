// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Shows the glass on the real desktop. Nothing is clicked, typed or sent.

use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use lighttravel_bar::screen::Screen;
use lighttravel_bar::talk::{Command, Drive, Event, Item, Kind, State};
use lighttravel_host::Overlay;

const PLAN: [&str; 4] = ["Open Notepad", "Click “File”", "Type “Hello”", "Click “Save”"];
const SPOTS: [((f64, f64), (f64, f64)); 4] = [
    ((0.24, 0.55), (150.0, 44.0)),
    ((0.7, 0.32), (96.0, 40.0)),
    ((0.5, 0.68), (420.0, 52.0)),
    ((0.78, 0.6), (110.0, 44.0)),
];

fn drive(state: State, at: usize) -> Drive {
    Drive { who: "Claude".into(), state, steps: PLAN.map(String::from).into(), at, ..Drive::default() }
}

pub fn show(seconds: f64) -> Result<(), String> {
    let (overlay, (stop, stopped)) = (Overlay::open(true, false)?, channel());
    let stop = std::sync::Mutex::new(stop);
    overlay.listen(Box::new(move |event| {
        if let (Event::Close | Event::DriveStop, Ok(stop)) = (event, stop.lock()) {
            let _ = stop.send(());
        }
    }));
    let screen = Screen::main();
    let (width, height) = (f64::from(screen.width), f64::from(screen.height));
    let act = |i: usize| {
        let ((x, y), size) = SPOTS[i];
        overlay.send(Command::Drive(drive(State::Working, i)));
        overlay.act(Some((x * width, y * height)), size, true, Kind::Point);
    };
    let review = Drive {
        question: "Send this email to Marina?".into(),
        detail: "Outlook".into(),
        id: "demo".into(),
        ..drive(State::Review, 3)
    };
    let note = Item {
        shape: "point".into(),
        x: 300.0,
        y: 520.0,
        w: 70.0,
        h: 50.0,
        text: "Answers appear beside the thing they are about.".into(),
        ..Item::default()
    };
    let end = Instant::now() + Duration::try_from_secs_f64(seconds).unwrap_or_default();
    'all: while Instant::now() < end {
        for scene in 0..10 {
            let pause = match scene {
                0 => {
                    overlay.send(Command::Status { state: "LISTENING".into(), detail: String::new() });
                    1.4
                }
                1..=4 => {
                    act(scene - 1);
                    0.95
                }
                5 => {
                    overlay.send(Command::Drive(review.clone()));
                    2.6
                }
                6 => {
                    overlay.send(Command::Drive(drive(State::Paused, 3)));
                    2.0
                }
                7 => {
                    overlay.send(Command::Drive(drive(State::Done, 4)));
                    1.5
                }
                8 => {
                    overlay.send(Command::Draw { items: vec![note.clone()], seconds: 14.0, replace: true });
                    3.4
                }
                _ => {
                    overlay.send(Command::ClearAnnotations);
                    0.6
                }
            };
            let left = end.saturating_duration_since(Instant::now());
            if stopped.recv_timeout(left.min(Duration::from_secs_f64(pause))).is_ok() {
                break 'all;
            }
        }
    }
    overlay.stop();
    Ok(())
}
