// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What went wrong and when, for whoever looks for the reason later. It lies in "logs" and stays on this computer. Nothing
//! that somebody has typed, clicked or seen belongs in there, and no key.

use std::fs::{self, File};
#[cfg(windows)]
use std::io::IsTerminal;
use std::io::Write;
use std::panic;
use std::sync::{Mutex, MutexGuard};

use crate::Settings;

struct Log {
    file: File,
    /// What an error could repeat, and nobody shall find in here.
    keys: Vec<String>,
}

static LOG: Mutex<Option<Log>> = Mutex::new(None);

/// From now on, everything goes into this file. Also what a panic says, or a part of Lightsuit on stderr, which nobody
/// would see else. Whoever starts Lightsuit does this first of all.
pub fn begin(settings: &Settings, name: &str) {
    let logs = settings.data.join("logs");
    let _ = fs::create_dir_all(&logs);
    let file = File::options().append(true).create(true).open(logs.join(name)).ok();
    #[cfg(windows)]
    if let Some(log) = file.as_ref().and_then(|file| file.try_clone().ok()) {
        take_stderr(log);
    }
    let keys = [&settings.gemini_key, &settings.quick_key].into_iter().filter(|key| !key.is_empty()).cloned().collect();
    *log() = file.map(|file| Log { file, keys });
    panic::set_hook(Box::new(|why| note(&why.to_string())));
}

/// Unless somebody reads it: in a console, in a file, or another program.
#[cfg(windows)]
fn take_stderr(log: File) {
    use std::os::windows::io::{AsRawHandle, IntoRawHandle};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{FILE_TYPE_DISK, FILE_TYPE_PIPE, GetFileType};
    use windows::Win32::System::Console::{STD_ERROR_HANDLE, SetStdHandle};

    let now = std::io::stderr();
    // SAFETY: a question about a handle that is there or not, and one that nobody closes any more.
    unsafe {
        let kind = GetFileType(HANDLE(now.as_raw_handle()));
        if !now.is_terminal() && kind != FILE_TYPE_DISK && kind != FILE_TYPE_PIPE {
            let _ = SetStdHandle(STD_ERROR_HANDLE, HANDLE(log.into_raw_handle()));
        }
    }
}

/// One line. It gets lost when there is no file.
pub fn note(text: &str) {
    if let Some(log) = &mut *log() {
        let text = log.keys.iter().fold(text.to_owned(), |text, key| text.replace(key, "(the key)"));
        let _ = log.file.write_all(format!("{} {text}\n", now()).as_bytes());
    }
}

fn log() -> MutexGuard<'static, Option<Log>> {
    LOG.lock().unwrap_or_else(|broken| broken.into_inner())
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
        let keys = |name: &str| {
            ["GEMINI_API_KEY", "LIGHTSUIT_QUICK_KEY"].contains(&name).then(|| format!("made up {}", name.len()))
        };
        begin(&Settings { data: data.clone(), ..Settings::read("", keys) }, "test.log");
        note("The first, ação, with made up 14 and made up 19.");
        assert!(std::thread::spawn(|| panic!("On purpose.")).join().is_err());
        *log() = None;
        let _ = panic::take_hook();
        let said = fs::read_to_string(data.join("logs").join("test.log")).unwrap();
        fs::remove_dir_all(data).unwrap();
        let lines: Vec<_> = said.lines().collect();
        assert!(lines[0].ends_with(" The first, ação, with (the key) and (the key)."), "{said}");
        assert!(lines[1].contains("log.rs") && lines[2] == "On purpose.", "{said}");
    }

    #[cfg(windows)]
    fn beside() -> std::path::PathBuf {
        std::env::temp_dir().join("lightsuit-log-stderr")
    }

    #[test]
    #[cfg(windows)]
    #[ignore = "what_the_bar_says_on_stderr_is_not_lost() starts this one, as a program without a stderr"]
    fn a_word_on_stderr() {
        begin(&Settings { data: beside(), ..Settings::default() }, "bar.log");
        eprintln!("Lightsuit cannot draw.");
    }

    #[test]
    #[cfg(windows)]
    fn what_the_bar_says_on_stderr_is_not_lost() {
        let mut other = std::process::Command::new(std::env::current_exe().unwrap());
        other.args(["--ignored", "--exact", "--nocapture", "log::tests::a_word_on_stderr"]);
        assert!(other.stderr(std::process::Stdio::null()).output().unwrap().status.success());
        let said = fs::read_to_string(beside().join("logs").join("bar.log")).unwrap();
        fs::remove_dir_all(beside()).unwrap();
        assert!(said.contains("Lightsuit cannot draw."), "{said}");
    }
}
