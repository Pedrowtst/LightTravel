// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What went wrong and when, for whoever looks for the reason later. It lies in "logs" and stays on this computer. Nothing
//! that somebody has typed, clicked or seen belongs in there, and no key.

use std::fs::{self, File};
#[cfg(windows)]
use std::io::IsTerminal;
use std::io::Write;
use std::panic;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

const LONGEST: u64 = 4 << 20; // bytes of what somebody has asked. Then it begins anew

static FILE: Mutex<Option<File>> = Mutex::new(None);
/// What an error could repeat, and nobody shall find in here.
static KEYS: Mutex<Vec<String>> = Mutex::new(vec![]);

/// From now on, everything goes into this file. Also what a panic says, or a part of LightTravel on stderr, which nobody
/// would see else. Whoever starts LightTravel does this first of all.
pub fn begin(data: &Path, name: &str) {
    let logs = data.join("logs");
    let _ = fs::create_dir_all(&logs);
    let file = File::options().append(true).create(true).open(logs.join(name)).ok();
    #[cfg(windows)]
    if let Some(log) = file.as_ref().and_then(|file| file.try_clone().ok()) {
        take_stderr(log);
    }
    *open(&FILE) = file;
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
    let text = without_keys(text);
    if let Some(file) = &mut *open(&FILE) {
        let _ = file.write_all(format!("{} {text}\n", now()).as_bytes());
    }
}

/// What somebody asks for and what comes of it, in a file of its own. Only for whoever has switched that on in the settings.
pub fn record(data: &Path, text: &str) {
    let file = data.join("logs").join("requests.log");
    let is_long = fs::metadata(&file).is_ok_and(|about| about.len() > LONGEST);
    let mut how = File::options();
    let how = if is_long { how.write(true).truncate(true) } else { how.append(true) };
    if let Ok(mut file) = how.create(true).open(file) {
        let _ = file.write_all(format!("{} {}\n", now(), without_keys(text)).as_bytes());
    }
}

fn without_keys(text: &str) -> String {
    open(&KEYS).iter().fold(text.to_owned(), |text, key| text.replace(key, "(the key)"))
}

/// From now on, "(the key)" stands there instead. Settings::load() says so for the keys in the settings.
pub fn keep_out(key: &str) {
    let mut keys = open(&KEYS);
    if !key.is_empty() && !keys.iter().any(|known| known == key) {
        keys.push(key.into());
    }
}

fn open<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|broken| broken.into_inner())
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

/// What day and time it is here, and in the time that is the same everywhere, for a model that has no clock.
#[cfg(windows)]
pub fn today() -> String {
    use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
    const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    // SAFETY: they only give back the time.
    let [here, there] = unsafe { [GetLocalTime(), GetSystemTime()] }.map(|t| {
        let day = DAYS[usize::from(t.wDayOfWeek) % 7];
        format!("{day} {}-{:02}-{:02} {:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute)
    });
    format!("Here it is {here}. UTC is {there}.")
}

#[cfg(not(windows))]
pub fn today() -> String {
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_end_of_the_file_says_what_happened_last() {
        note("Nobody hears this.");
        let data = std::env::temp_dir().join(format!("lighttravel-log-{}", std::process::id()));
        begin(&data, "test.log");
        ["made-up-1", "", "made-up-2"].into_iter().for_each(keep_out);
        note("The first, ação, with made-up-1 and made-up-2.");
        assert!(std::thread::spawn(|| panic!("On purpose.")).join().is_err());
        *open(&FILE) = None;
        let _ = panic::take_hook();
        let said = fs::read_to_string(data.join("logs").join("test.log")).unwrap();
        fs::remove_dir_all(data).unwrap();
        let lines: Vec<_> = said.lines().collect();
        assert!(lines[0].ends_with(" The first, ação, with (the key) and (the key)."), "{said}");
        assert!(lines[1].contains("log.rs") && lines[2] == "On purpose.", "{said}");
    }

    #[cfg(windows)]
    fn beside() -> std::path::PathBuf {
        std::env::temp_dir().join("lighttravel-log-stderr")
    }

    #[test]
    #[cfg(windows)]
    #[ignore = "what_the_bar_says_on_stderr_is_not_lost() starts this one, as a program without a stderr"]
    fn a_word_on_stderr() {
        begin(&beside(), "bar.log");
        eprintln!("LightTravel cannot draw.");
    }

    #[test]
    #[cfg(windows)]
    fn what_the_bar_says_on_stderr_is_not_lost() {
        let mut other = std::process::Command::new(std::env::current_exe().unwrap());
        other.args(["--ignored", "--exact", "--nocapture", "log::tests::a_word_on_stderr"]);
        assert!(other.stderr(std::process::Stdio::null()).output().unwrap().status.success());
        let said = fs::read_to_string(beside().join("logs").join("bar.log")).unwrap();
        fs::remove_dir_all(beside()).unwrap();
        assert!(said.contains("LightTravel cannot draw."), "{said}");
    }
}
