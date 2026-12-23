// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What Lightsuit does, depending on the words that it is started with.

use std::cell::RefCell;
use std::io::{IsTerminal, Write, stdout};
use std::process::ExitCode;
use std::str::FromStr;
use std::time::Duration;
use std::{env, process};

use lightsuit_settings::{Settings, place, setup};
use lightsuit_web::Client;
use serde_json::Value;

use crate::connect::{self, Places};
use crate::{Tell, credit, demo, open, pairs, sys, update};

const HELP: &str = "usage: lightsuit [--version] [command]

A body for any AI on your Windows desktop: it sees, points, clicks and types while you watch

  run       open Lightsuit (default)
              --voice           start with microphone and voice playback already on
              --text-only       no microphone and no speaker, only writing and live video
              --approval KIND   smart, all or auto
              --fps NUMBER      how many pictures a second the assistant gets while things move
              --thinking LEVEL  minimal, low, medium or high
  pairs     race Lightsuit, another AI or yourself at matching words
  connect   show or change which AI apps can use this computer
  update    get the newest version, or only --check for it
  remove    take an installed Lightsuit off this computer
  mcp       let an AI app use this computer (the app starts this)
  demo-hud  preview the glass bar without an API key (--seconds NUMBER)
  check     describe this computer for a report, without anything personal
  voices    list the voices that the assistant can have";

/// Started by whatever has just been said, with the version of this program.
pub fn main(version: &'static str) -> ExitCode {
    if !credit::is_there() {
        sys::warn(credit::GONE);
        return ExitCode::FAILURE;
    }
    let words: Vec<String> = env::args_os().skip(1).map(|word| word.to_string_lossy().into_owned()).collect();
    let (word, rest) = words.split_first().map_or(("", &[][..]), |(word, rest)| (word.as_str(), rest));
    // Only these three open windows or serve AI apps. For all others, somebody waits for words.
    if !["", "--updated", "host"].contains(&word) && sys::use_the_console() && stdout().is_terminal() {
        say(""); // the console has already asked for its next command
    }
    ExitCode::from(match word {
        "" if env::current_exe().is_ok_and(|own| own.with_file_name("Install Lightsuit.cmd").is_file()) => {
            install(version)
        }
        "" => open::open(version, Settings::load(), false),
        "--updated" => open::open(version, Settings::load(), true),
        "run" => match options(rest, Settings::load()) {
            Ok(settings) => open::open(version, settings, false),
            Err(why) => misunderstood(&why),
        },
        "host" => open::serve(version),
        "mcp" => mcp(),
        "pairs" => pairs::main(rest, &say),
        "connect" => connect::main(rest, &Places::here(), &say),
        "update" => update::main(rest, version, &say),
        "remove" => update::main(&["--remove".into()], version, &say),
        "check" => {
            let settings = Settings::load();
            say(&setup(&settings, &open::connected())); // nothing personal, so it can go into a report as it is
            say(&format!("\nSettings and logs are in {}", place::data().display()));
            0
        }
        "demo-hud" => match value(rest, "--seconds", 20.0) {
            Ok(seconds) => demo::show(seconds).map_or_else(|why| failed(&why), |()| 0),
            Err(why) => misunderstood(&why),
        },
        "voices" => voices(&Settings::load(), &say).map_or_else(|why| failed(&why), |()| 0),
        "--version" => {
            say(&format!("Lightsuit {version}"));
            0
        }
        "-h" | "--help" => {
            say(HELP);
            0
        }
        other => misunderstood(&format!("not known: {other}")),
    })
}

/// Somebody has opened the program in the download itself. Nobody sees what it says, unless something goes wrong.
fn install(version: &str) -> u8 {
    let last = RefCell::new(String::new());
    let code = update::main(&["--install".into()], version, &|text| last.replace(text.into()).clear());
    if code != 0 {
        sys::warn(&last.borrow());
    }
    code
}

/// Whoever reads may have gone, which is no reason to stop.
fn say(text: &str) {
    let mut out = stdout().lock();
    let _ = writeln!(out, "{text}").and_then(|()| out.flush());
}

fn failed(why: &str) -> u8 {
    say(why);
    1
}

fn misunderstood(why: &str) -> u8 {
    say(&format!("{HELP}\n\nlightsuit: error: {why}"));
    2
}

/// The word behind another one, such as 20 behind --seconds.
fn value<T: FromStr>(words: &[String], name: &str, usual: T) -> Result<T, String> {
    match words.iter().position(|word| word == name) {
        None if words.is_empty() => Ok(usual),
        Some(0) if words.len() == 2 => words[1].parse().map_err(|_| format!("{name} needs a number, not {}", words[1])),
        _ => Err(format!("only {name} and a number can stand here")),
    }
}

/// lightsuit run: what counts this time, whatever the settings say.
#[allow(clippy::manual_clamp)] // clamp() would keep what is not a number
fn options(words: &[String], mut settings: Settings) -> Result<Settings, String> {
    let mut words = words.iter();
    while let Some(word) = words.next() {
        let mut one_of = |all: &[&str]| {
            let value = words.next().filter(|value| all.is_empty() || all.contains(&value.as_str())).cloned();
            value.ok_or_else(|| {
                format!("{word} needs {}", if all.is_empty() { "a number".into() } else { all.join(", ") })
            })
        };
        match word.as_str() {
            "--voice" => settings.voice_start = !settings.text_only,
            "--text-only" => (settings.text_only, settings.voice_start) = (true, false),
            "--approval" => settings.approval_mode = one_of(&["smart", "all", "auto"])?,
            "--thinking" => settings.thinking = one_of(&["minimal", "low", "medium", "high"])?,
            "--fps" => {
                let number: f64 = one_of(&[])?.parse().map_err(|_| "--fps needs a number")?;
                settings.active_fps = number.min(3.0).max(0.2);
            }
            other => return Err(format!("not known: {other}")),
        }
    }
    Ok(settings)
}

/// What AI apps start is a program of its own, which is as small as it can be. This one only passes everything on.
fn mcp() -> u8 {
    let done = process::Command::new(place::own("lightsuit-mcp.exe")).status();
    done.ok().and_then(|status| status.code()).map_or(1, |code| code as u8)
}

fn voices(settings: &Settings, say: Tell) -> Result<(), String> {
    if settings.gemini_key.is_empty() {
        return Err("Set GEMINI_API_KEY in .env first.".into());
    }
    let key = [("x-goog-api-key", settings.gemini_key.as_str())];
    let google = Client::new("https://generativelanguage.googleapis.com/", &key, Duration::from_secs(30));
    let said = google.get("v1beta/voices?type=prebuilt&page_size=1000").map_err(|why| format!("No answer: {why:?}"))?;
    if said.status != 200 {
        return Err(format!("Google says no ({}).", said.status));
    }
    let said: Value = serde_json::from_slice(&said.body).map_err(|_| "Google's answer makes no sense.")?;
    let names = names_in(&said);
    say(&format!("Found {} prebuilt voices (showing first 30):", names.len()));
    names.iter().take(30).for_each(|name| say(&format!("  - {name}")));
    Ok(())
}

fn names_in(said: &Value) -> Vec<&str> {
    let voices = said["voices"].as_array().into_iter().flatten();
    voices
        .filter_map(|voice| ["id", "display_name", "displayName"].iter().find_map(|name| voice[*name].as_str()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn what_can_be_different_this_time() {
        let run = |text| options(&words(text), Settings::default());
        let set = run("--voice --approval all --fps 9 --thinking high").unwrap();
        assert_eq!((set.voice_start, &*set.approval_mode, set.active_fps, &*set.thinking), (true, "all", 3.0, "high"));
        let set = run("--voice --text-only").unwrap();
        assert_eq!((set.voice_start, set.text_only), (false, true));
        let set = run("--text-only --voice").unwrap();
        assert_eq!((set.voice_start, set.text_only), (false, true));
        assert_eq!(run("--approval maybe").err().unwrap(), "--approval needs smart, all, auto");
        assert_eq!(run("--fps").err().unwrap(), "--fps needs a number");
        assert_eq!(run("--keep-controllers").err().unwrap(), "not known: --keep-controllers");
    }

    #[test]
    fn a_number_behind_a_word() {
        assert_eq!(value(&words(""), "--seconds", 20.0), Ok(20.0));
        assert_eq!(value(&words("--seconds 3.5"), "--seconds", 20.0), Ok(3.5));
        for wrong in ["--seconds", "--seconds x", "3", "--seconds 3 4"] {
            assert!(value(&words(wrong), "--seconds", 20.0).is_err(), "{wrong}");
        }
    }

    #[test]
    fn voices_have_names() {
        let said =
            json!({"voices": [{"id": "Puck", "display_name": "x"}, {"type": "prebuilt"}, {"displayName": "Aoede"}]});
        assert_eq!(names_in(&said), ["Puck", "Aoede"]);
        assert!(names_in(&json!([])).is_empty() && names_in(&json!({"voices": 1})).is_empty());
    }
}
