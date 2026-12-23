// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What went wrong and when, for whoever looks for the reason later. It lies in "logs" and stays on this computer. Nothing
//! that somebody has typed, clicked or seen belongs in there, and no key.

use std::fs::{self, File};
use std::io::Write;
use std::sync::Mutex;
use std::{panic, path::Path};

static FILE: Mutex<Option<File>> = Mutex::new(None);

/// From now on, everything goes into this file. Also what a panic says, which nobody would see else.
pub fn begin(data: &Path, name: &str) {
    let logs = data.join("logs");
    let _ = fs::create_dir_all(&logs);
    *file() = File::options().append(true).create(true).open(logs.join(name)).ok();
    panic::set_hook(Box::new(|why| note(&why.to_string())));
}

/// One line. It gets lost when there is no file.
pub fn note(text: &str) {
    if let Some(file) = &mut *file() {
        let _ = file.write_all(format!("{} {text}\n", now()).as_bytes());
    }
}

fn file() -> std::sync::MutexGuard<'static, Option<File>> {
    FILE.lock().unwrap_or_else(|broken| broken.into_inner())
}

#[cfg(windows)]
fn now() -> String {
    // SAFETY: it only gives back the time.
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{}-{:02}-{:02} {:02}:{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// Only for the tests that need no Windows.
#[cfg(not(windows))]
fn now() -> String {
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_end_of_the_file_says_what_happened_last() {
        note("Nobody hears this.");
        let data = std::env::temp_dir().join(format!("lightsuit-log-{}", std::process::id()));
        begin(&data, "test.log");
        note("The first, ação.");
        assert!(std::thread::spawn(|| panic!("On purpose.")).join().is_err());
        *file() = None;
        let _ = panic::take_hook();
        let said = fs::read_to_string(data.join("logs").join("test.log")).unwrap();
        fs::remove_dir_all(data).unwrap();
        let lines: Vec<_> = said.lines().collect();
        assert!(lines[0].ends_with(" The first, ação."), "{said}");
        assert!(lines[1].contains("log.rs") && lines[2] == "On purpose.", "{said}");
    }
}
