// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! How the connector reaches the host. Both sides prove that they know the same key before anything else is said.
//! crates/host/src/line.rs says why it is done in this way, and has the other end.

use std::io::Write;
use std::time::{Duration, Instant};
use std::{env, fmt, fs, io, thread};

use windows::Win32::Foundation::{ERROR_BROKEN_PIPE, ERROR_FILE_NOT_FOUND};
use windows::core::Error;

use crate::json::quoted;
use crate::place;
use crate::sys::{self, Pipe, Process, proof, random};

/// A slow computer gets time to start the host, but less than the minute after which AI apps give up.
const PATIENCE: Duration = Duration::from_secs(50);
const CHALLENGE: &[u8] = b"#CHALLENGE#";
const WELCOME: &[u8] = b"#WELCOME#";
const FAILURE: &[u8] = b"#FAILURE#";
const HASH: &[u8] = b"{sha256}";

/// Why there is no connection, in the words that the AI gets.
pub enum Problem {
    Said(&'static str),
    Windows(Error),
    /// The host has closed its end.
    Left,
}

impl From<Error> for Problem {
    fn from(no: Error) -> Self {
        if sys::is(&no, ERROR_BROKEN_PIPE) { Problem::Left } else { Problem::Windows(no) }
    }
}

impl From<io::Error> for Problem {
    fn from(no: io::Error) -> Self {
        Problem::Windows(no.into())
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Problem::Said(why) => out.write_str(why),
            Problem::Windows(no) => write!(out, "[WinError {}] {}", sys::number(no), no.message().trim_end_matches(['.', ' ', '\r', '\n'])),
            Problem::Left => Ok(()),
        }
    }
}

/// A connection to the host, starting it first when it is not running.
pub fn connect(who: &str) -> Result<Pipe, Problem> {
    let name = env::var("LIGHTSUIT_PIPE").unwrap_or_else(|_| r"\\.\pipe\lightsuit-desktop".into());
    reach(|| greet(&name, who), launch, PATIENCE)
}

type Try<T> = Result<T, Problem>;

fn reach(greet: impl Fn() -> Try<Pipe>, launch: impl Fn() -> Try<Process>, patience: Duration) -> Try<Pipe> {
    let (end, mut host) = (Instant::now() + patience, None::<Process>);
    loop {
        match greet() {
            Err(Problem::Windows(no)) if sys::is(&no, ERROR_FILE_NOT_FOUND) => {}
            other => return other,
        }
        if host.as_ref().is_none_or(|h| h.ended() == Some(0)) {
            host = Some(launch()?); // or again: another host was there, and has just left
        }
        if host.as_ref().is_some_and(|h| h.ended().is_some_and(|code| code != 0)) || Instant::now() > end {
            return Err(Problem::Said("it did not start. See logs/host.log."));
        }
        thread::sleep(Duration::from_millis(100));
    }
}

fn greet(name: &str, who: &str) -> Result<Pipe, Problem> {
    let (key, pipe) = (host_key()?, Pipe::open(name)?);
    if !answer(&pipe, &key)? || !ask(&pipe, &key)? {
        return Err(Problem::Said("another copy of it is open. Quit that one, or connect this app from its list."));
    }
    pipe.send(format!("{{\"who\": {}}}", quoted(who)).as_bytes())?;
    Ok(pipe)
}

/// We prove that we know the key.
fn answer(pipe: &Pipe, key: &[u8]) -> Result<bool, Problem> {
    let mut message = Vec::new();
    pipe.receive(&mut message)?;
    let Some(challenge) = message.strip_prefix(CHALLENGE).filter(|c| c.starts_with(HASH)) else {
        return Ok(false);
    };
    pipe.send(&[HASH, &proof(key, challenge)?].concat())?;
    pipe.receive(&mut message)?;
    Ok(message == WELCOME)
}

/// And so does the host, or anybody could take its place.
fn ask(pipe: &Pipe, key: &[u8]) -> Result<bool, Problem> {
    let challenge = [HASH, &random::<40>()?].concat();
    pipe.send(&[CHALLENGE, &challenge].concat())?;
    let (mut message, wanted) = (Vec::new(), [HASH, &proof(key, &challenge)?].concat());
    pipe.receive(&mut message)?;
    // It takes as long for a wrong one as for the right one, so that nobody can feel their way to it.
    let same = message.len() == wanted.len() && message.iter().zip(&wanted).fold(0, |all, (a, b)| all | (a ^ b)) == 0;
    pipe.send(if same { WELCOME } else { FAILURE })?;
    Ok(same)
}

/// Whoever comes first makes the key.
fn host_key() -> Result<Vec<u8>, Problem> {
    let folder = place::data().join(".noca-creds");
    fs::create_dir_all(&folder)?;
    let file = folder.join("host-key");
    match fs::File::create_new(&file) {
        Ok(mut new) => new.write_all(&random::<32>()?)?,
        Err(no) if no.kind() == io::ErrorKind::AlreadyExists => {}
        Err(no) => return Err(no.into()),
    }
    Ok(fs::read(file)?)
}

/// The small host. It is the same program that people open, which lies beside this one.
fn launch() -> Result<Process, Problem> {
    let command = env::var_os("LIGHTSUIT_HOST");
    let command = command.unwrap_or_else(|| format!("\"{}\" host", place::beside("lightsuit.exe").display()).into());
    Ok(Process::start(&command, &place::data())?)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::ffi::OsStr;
    use std::path::Path;

    use super::*;

    const _: () = assert!(PATIENCE.as_secs() < 60, "AI apps give up after a minute");

    #[test]
    fn it_gives_up_before_the_ai_app_does() {
        let (starts, began) = (Cell::new(0), Instant::now());
        let nobody = || Err(Problem::Windows(ERROR_FILE_NOT_FOUND.into()));
        let hangs = || {
            starts.set(starts.get() + 1);
            Ok(Process::start(OsStr::new("ping -n 9 127.0.0.1"), Path::new("C:\\"))?)
        };
        let why = reach(nobody, hangs, Duration::from_secs(1)).err().unwrap();
        assert_eq!((why.to_string().as_str(), starts.get()), ("it did not start. See logs/host.log.", 1));
        assert!(began.elapsed() < Duration::from_secs(5), "{:?}", began.elapsed());
    }
}
