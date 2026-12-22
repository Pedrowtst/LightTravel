// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The bar as a program of its own: it reads commands and writes events, each a line of JSON.
#![windows_subsystem = "windows"]

use std::io::{ErrorKind, Write, stdin, stdout};
use std::process::ExitCode;

use lightsuit_bar::talk::{Command, Event};
use lightsuit_bar::{Options, desktop, run, times};
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::core::w;

fn main() -> ExitCode {
    times::done("main begins");
    let _ = unsafe { SetCurrentProcessExplicitAppUserModelID(w!("Lightsuit.Desktop")) };
    let has = |name: &str| std::env::args().any(|argument| argument == name);
    let options = Options {
        guest: has("--guest"),
        calm: has("--calm"),
        // How the tests of the Python version ask for no window.
        unseen: std::env::var("QT_QPA_PLATFORM").is_ok_and(|platform| platform == "offscreen"),
        undrawn: has("--undrawn"),
    };
    match run(options, commands(), say) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("The bar has ended: {why}");
            ExitCode::FAILURE
        }
    }
}

/// Lines that nobody understands are left out.
fn commands() -> impl Iterator<Item = Command> + Send {
    let mut line = String::new();
    std::iter::from_fn(move || {
        loop {
            line.clear();
            match stdin().read_line(&mut line) {
                Ok(1..) => {
                    if let Ok(command) = serde_json::from_str(&line) {
                        return Some(command);
                    }
                }
                Err(why) if why.kind() == ErrorKind::InvalidData => {}
                _ => {
                    desktop::rescue(); // Lightsuit itself has ended, perhaps without a goodbye
                    return None;
                }
            }
        }
    })
}

fn say(event: Event) {
    if let Ok(line) = serde_json::to_string(&event) {
        let mut out = stdout().lock();
        let _ = writeln!(out, "{line}").and_then(|()| out.flush());
    }
}
