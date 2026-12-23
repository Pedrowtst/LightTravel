// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What Lightsuit does, depending on the words that it is started with.

use std::env;
use std::io::{IsTerminal, Write, stdout};
use std::process::ExitCode;

use crate::connect::{self, Places};
use crate::{sys, update};

const HELP: &str = "usage: lightsuit [--version] [command]

A body for any AI on your Windows desktop: it sees, points, clicks and types while you watch

  connect             show or change which AI apps can use this computer
  update              get the newest version, or only --check for it
  remove              take an installed Lightsuit off this computer";

/// Started by whatever has just been said, with the version of this program.
pub fn main(version: &str) -> ExitCode {
    let words: Vec<String> = env::args_os().skip(1).map(|word| word.to_string_lossy().into_owned()).collect();
    if sys::use_the_console() && stdout().is_terminal() {
        say(""); // the console has already asked for its next command
    }
    let rest = words.get(1..).unwrap_or_default();
    ExitCode::from(match words.first().map_or("", String::as_str) {
        "connect" => connect::main(rest, &Places::here(), &say),
        "update" => update::main(rest, version, &say),
        "remove" => update::main(&["--remove".into()], version, &say),
        "--version" => {
            say(&format!("Lightsuit {version}"));
            0
        }
        "-h" | "--help" => {
            say(HELP);
            0
        }
        _ => {
            say(HELP);
            2
        }
    })
}

/// Whoever reads may have gone, which is no reason to stop.
fn say(text: &str) {
    let mut out = stdout().lock();
    let _ = writeln!(out, "{text}").and_then(|()| out.flush());
}
