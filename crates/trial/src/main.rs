// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Tries LightTravel from the outside: in real programs, in races, and as a finished download. It is no part of LightTravel and
//! of no download, and it uses nothing of LightTravel to find out whether LightTravel is right.

mod app;
mod bar;
mod browser;
mod clicks;
mod computer;
mod controls;
mod desktop;
mod job;
mod model;
mod package;
mod page;
mod pages;
mod patience;
mod person;
mod picture;
mod programs;
mod race;
mod real;
mod server;
mod witness;

use std::env;
use std::process::ExitCode;

const HELP: &str = "usage: lighttravel-trial clicks [--unseen] [--no-rest] [look:60] [color:60] [one:30] [board:11]
       lighttravel-trial real FOLDER [parts]
       lighttravel-trial package FOLDER

clicks  How many clicks a minute, the way another AI app would make them. The number is how many seconds a round takes.
          look   the grid test, as OpenAI shows it for Skydive: the quick model sees each new square and says where it is
          color  the same page, but LightTravel is told the colour once and no model looks again
          one    Pairs, a card at a time: every click needs a thought
          board  Pairs, everything on the table at once
        LightTravel asks you whether this test may use your computer, and once more for each kind of round. Then you can go
        on working: it uses neither your mouse nor your keyboard, and in the end it says how much you used them. With
        --unseen, Pairs lies behind the window that you work in, and the page beyond the edge of your screen.
        No model gets to see anything but the race.
        It needs LightTravel's own programs beside it: cargo build --release --bins

real    Works in Notepad, Settings, Explorer, Paint and browsers, and puts the pictures into that folder. With names behind
        it, only in these, such as Paint chrome.exe. It takes over mouse and keyboard, so it only runs where CI is set.

package Installs the download in that folder, opens it, lets an AI app use it, updates an older copy to it, goes back, and
        removes it. This changes the computer, so it only runs where CI is set, too.";

fn main() -> ExitCode {
    let words: Vec<String> = env::args_os().skip(1).map(|word| word.to_string_lossy().into_owned()).collect();
    let (what, rest) = words.split_first().map_or(("", &[][..]), |(what, rest)| (what.as_str(), rest));
    let is_help = rest.iter().any(|word| ["-h", "--help"].contains(&word.as_str()));
    if is_help || !["clicks", "real", "package"].contains(&what) {
        println!("{HELP}");
        return ExitCode::from(if is_help || ["-h", "--help"].contains(&what) { 0 } else { 2 });
    }
    if what != "clicks" && env::var_os("CI").is_none() {
        println!("This opens windows, clicks and types, so it only runs on a test machine.");
        return ExitCode::FAILURE;
    }
    programs::keep_the_output();
    desktop::count_in_pixels();
    let ready = controls::share_with_all_threads().map_err(patience::Trouble::from);
    let done = ready.and_then(|()| match what {
        "clicks" => clicks::run(rest).map(|()| true),
        "package" => package::run_all(rest),
        _ => real::run(rest),
    });
    match done {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(why) => {
            println!("{why}");
            ExitCode::FAILURE
        }
    }
}
