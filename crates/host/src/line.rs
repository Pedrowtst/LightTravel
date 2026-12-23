// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The private line between AI apps and Lightsuit. Both sides prove that they know the same key before anything else is
//! said, just as Python's multiprocessing.connection does it, because the connectors of versions before 0.6 use that, and
//! they go on running for days after an update. crates/connector/src/link.rs has the other end.

use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::Path;
use std::{env, io};

use windows::Win32::Foundation::{ERROR_BROKEN_PIPE, ERROR_FILE_NOT_FOUND};
use windows::core::Result;

use crate::sys::{Pipe, is, proof, random};

const CHALLENGE: &[u8] = b"#CHALLENGE#";
const WELCOME: &[u8] = b"#WELCOME#";
const FAILURE: &[u8] = b"#FAILURE#";
const HASH: &[u8] = b"{sha256}";
const SHORT: usize = 256; // bytes. No message of this conversation is longer

/// What the pipe is called. Tests give theirs a name of its own.
pub fn name() -> String {
    env::var("LIGHTSUIT_PIPE").unwrap_or_else(|_| r"\\.\pipe\lightsuit-desktop".into())
}

/// Whoever comes first makes the key. Only this user can read it.
pub fn host_key(data: &Path) -> io::Result<Vec<u8>> {
    let folder = data.join(".noca-creds");
    fs::create_dir_all(&folder)?;
    let file = folder.join("host-key");
    match File::create_new(&file) {
        Ok(mut new) => new.write_all(&random::<32>()?)?,
        Err(no) if no.kind() == ErrorKind::AlreadyExists => {}
        Err(no) => return Err(no),
    }
    fs::read(file)
}

/// The app at the other end proves that it knows the key. False when it does not.
pub fn ask(pipe: &Pipe, key: &[u8]) -> Result<bool> {
    let challenge = [HASH, &random::<40>()?].concat();
    pipe.send(&[CHALLENGE, &challenge].concat())?;
    let (said, wanted) = (pipe.receive(SHORT)?, [HASH, &proof(key, &challenge)?].concat());
    // It takes as long for a wrong one as for the right one, so that nobody can feel their way to it.
    let same = said.len() == wanted.len() && said.iter().zip(&wanted).fold(0, |all, (a, b)| all | (a ^ b)) == 0;
    pipe.send(if same { WELCOME } else { FAILURE })?;
    Ok(same)
}

/// And so do we, or anybody could take our place.
pub fn answer(pipe: &Pipe, key: &[u8]) -> Result<bool> {
    let message = pipe.receive(SHORT)?;
    let Some(challenge) = message.strip_prefix(CHALLENGE).filter(|c| c.starts_with(HASH)) else {
        return Ok(false);
    };
    pipe.send(&[HASH, &proof(key, challenge)?].concat())?;
    Ok(pipe.receive(SHORT)? == WELCOME)
}

/// Asks a small host to make room for the app. One that belongs to another copy of Lightsuit does not listen, but leaves
/// when it is idle.
pub fn ask_to_leave(name: &str, key: &[u8]) {
    let ask = || {
        let pipe = Pipe::open(name)?;
        if answer(&pipe, key)? && ask(&pipe, key)? {
            pipe.send(br#"{"leave": true}"#)?;
            let _ = pipe.receive(SHORT); // until it has read that and closes its end
        }
        Result::Ok(())
    };
    if let Err(no) = ask()
        && !is(&no, ERROR_FILE_NOT_FOUND)
        && !is(&no, ERROR_BROKEN_PIPE)
    {
        lightsuit_settings::log::note(&format!("The other host could not be asked to leave: {no}"));
    }
}

/// Some AIs send half a letter: \ud83d without the other part of its emoji. That would make the whole message unreadable
/// here, so such a half gets replaced.
pub fn with_whole_letters(message: &[u8]) -> Vec<u8> {
    let half = |at: usize| {
        let digits = message.get(at + 2..at + 6).filter(|_| message[at..].starts_with(b"\\u"))?;
        u16::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()
    };
    let (mut out, mut at) = (Vec::with_capacity(message.len()), 0);
    while at < message.len() {
        let (step, broken) = match (message[at], half(at), half(at + 6)) {
            (b'\\', Some(0xD800..=0xDBFF), Some(0xDC00..=0xDFFF)) => (12, false),
            (b'\\', Some(0xD800..=0xDFFF), _) => (6, true),
            (b'\\', Some(_), _) => (6, false),
            (b'\\', None, _) => (2, false),
            _ => (1, false),
        };
        let end = (at + step).min(message.len());
        out.extend_from_slice(if broken { b"\\ufffd" } else { &message[at..end] });
        at = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_a_letter_is_no_reason_to_hang_up() {
        for (said, wanted) in [
            (r#"{"a": "\ud83d\ude80 ok"}"#, "🚀 ok"),
            (r#"{"a": "\ud83d ok"}"#, "\u{fffd} ok"),
            (r#"{"a": "\ude80\ud83d"}"#, "\u{fffd}\u{fffd}"),
            (r#"{"a": "\ud83d\u0041"}"#, "\u{fffd}A"),
            (r#"{"a": "\\ud83d \" \u00e9 é"}"#, "\\ud83d \" é é"),
        ] {
            let read: serde_json::Value = serde_json::from_slice(&with_whole_letters(said.as_bytes())).unwrap();
            assert_eq!(read["a"], wanted, "{said}");
        }
        assert_eq!(with_whole_letters(br"\ud8"), br"\ud8");
        assert_eq!(with_whole_letters(br"\"), br"\");
    }
}
