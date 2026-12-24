// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The races as a person runs them on their own computer.
//!
//! LightTravel asks the person at the computer, as it does for every AI app: once whether this test may use the computer,
//! and once for each kind of round whether it may click on its own. They go on working meanwhile. It uses neither their
//! mouse nor their keyboard, and in the end it says how much they used them. With --unseen, Pairs lies behind the window
//! that they work in, and the page beyond the edge of the screen. Two of its pixels show in a corner then, because a
//! browser that nobody sees falls asleep.
//!
//! What the model gets to see is said in race.rs. Between rounds there is a minute's rest, because the model's free plan
//! counts what it reads per minute. With --no-rest there is none, for a model that nobody counts.

use std::sync::Arc;
use std::thread::sleep;
use std::time::Duration;

use crate::app::App;
use crate::patience::{Done, Trouble, lost};
use crate::programs::{CONNECTOR, Programs};
use crate::race::{MODES, Rounds};

const REST: Duration = Duration::from_secs(60);
const BREATH: Duration = Duration::from_secs(3);

/// Such as look:60.
fn round(word: &str) -> Done<(&str, f64)> {
    let round = word.split_once(':').and_then(|(mode, seconds)| Some((mode, seconds.parse().ok()?)));
    match round.filter(|(mode, seconds)| MODES.contains(mode) && *seconds > 0.0) {
        Some(round) => Ok(round),
        None => {
            lost(format!("A round is one of {}, and its seconds, such as look:60. “{word}” is none.", MODES.join(", ")))
        }
    }
}

pub fn run(words: &[String]) -> Done {
    let (options, words): (Vec<&str>, Vec<&str>) =
        words.iter().map(String::as_str).partition(|word| ["--unseen", "--no-rest"].contains(word));
    let (unseen, rest) = (options.contains(&"--unseen"), if options.contains(&"--no-rest") { BREATH } else { REST });
    let mut rounds = words.into_iter().map(round).collect::<Done<Vec<_>>>()?;
    if rounds.is_empty() {
        rounds = vec![("look", 60.0), ("one", 30.0)];
    }
    let programs = Arc::new(Programs::built()?);
    let takes = rounds.iter().map(|(_, seconds)| seconds + 6.0).sum::<f64>();
    let minutes = (takes + rest.as_secs_f64() * (rounds.len() - 1) as f64) / 60.0;
    println!(
        "LightTravel asks at the top of your screen whether “The clicking test” may use this computer, and then whether\n\
         it may click on its own. With “Allow all like this”, it asks only once for each kind of round.\n\
         It takes about {:.0} minutes. Keep using your mouse, it has its own. It sees only the test's\n\
         own window. Hold Esc to pause it.",
        minutes.max(1.0)
    );
    let mut app = App::open(programs.command(CONNECTOR), "The clicking test")?;
    let play = Rounds::new(&programs, unseen);
    for (i, (mode, seconds)) in rounds.into_iter().enumerate() {
        sleep(if i > 0 { rest } else { Duration::ZERO });
        println!("--- {mode}, {seconds} s");
        match play.play(&mut app, mode, seconds) {
            Ok(score) => println!("The test says:    {score}"),
            Err(Trouble::Lost(why)) => println!("Round lost: {why}"),
            Err(Trouble::No(why)) => {
                println!("That was all. {why}");
                break;
            }
        }
    }
    app.close()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_round_is_a_word_and_a_number() {
        assert_eq!((round("look:60").unwrap(), round("one:2.5").unwrap()), (("look", 60.0), ("one", 2.5)));
        for wrong in ["look", "look:", "look:x", "luck:60", "board:-1", ""] {
            assert!(round(wrong).is_err(), "{wrong}");
        }
    }
}
