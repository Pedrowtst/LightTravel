// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What Windows does for the app: folders that lead to others, its list of apps, shortcuts and programs. All unsafe code of
//! this crate is here, behind functions that are safe to call.

use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, IntoRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs, io, thread};

use windows::Win32::Foundation::*;
use windows::Win32::Security::Cryptography::{
    BCRYPT_SHA256_ALG_HANDLE, BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom, BCryptHash,
};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Console::*;
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::FSCTL_SET_REPARSE_POINT;
use windows::Win32::System::ProcessStatus::EnumProcesses;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemServices::IO_REPARSE_TAG_MOUNT_POINT;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{GUID, HSTRING, Interface, PWSTR, Result, w};

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

fn own(handle: HANDLE) -> OwnedHandle {
    // SAFETY: Windows has just made it for us, and nobody else keeps it.
    unsafe { OwnedHandle::from_raw_handle(handle.0) }
}

// --- files -----------------------------------------------------------------------------------

/// Lets a folder lead to another one, which needs no special rights. If it led somewhere else before, it changes at once:
/// whoever goes through it at that moment never finds nothing.
pub fn lead(link: &Path, to: &Path) -> io::Result<()> {
    if fs::symlink_metadata(link).is_err() {
        fs::create_dir(link)?;
    }
    let shown: Vec<u16> = to.as_os_str().encode_wide().collect();
    let real: Vec<u16> = r"\??\".encode_utf16().chain(shown.iter().copied()).collect();
    let (real_bytes, shown_bytes) = (2 * real.len() as u16, 2 * shown.len() as u16);
    // A REPARSE_DATA_BUFFER: where each of the two names begins and how long it is, then both, each with a 0 behind it.
    let head = [0, real_bytes, real_bytes + 2, shown_bytes];
    let names = [&head[..], &real, &[0], &shown, &[0]].concat();
    let mut data = [&IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes()[..], &(2 * names.len() as u32).to_le_bytes()].concat();
    data.extend(names.iter().flat_map(|unit| unit.to_le_bytes()));
    let how = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT;
    let folder = fs::OpenOptions::new().write(true).custom_flags(how.0).open(link)?;
    let mut done = 0;
    // SAFETY: the data is a slice with its length, and the folder is open until the call has ended.
    unsafe {
        let (folder, data, size) = (HANDLE(folder.as_raw_handle()), data.as_ptr().cast(), data.len() as u32);
        DeviceIoControl(folder, FSCTL_SET_REPARSE_POINT, Some(data), size, None, 0, Some(&mut done), None)?;
    }
    Ok(())
}

/// SHA-256, as people write it.
pub fn fingerprint(data: &[u8]) -> io::Result<String> {
    let mut sum = [0; 32];
    // SAFETY: both are slices, and Windows gets their lengths.
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut sum) }.ok()?;
    Ok(sum.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Bytes that nobody can guess.
pub fn random<const N: usize>() -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    // SAFETY: a slice with its length.
    unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.ok()?;
    Ok(bytes)
}

// --- programs --------------------------------------------------------------------------------

/// A program that we wait for, without a black window.
pub fn quietly(program: &Path) -> Command {
    let mut command = Command::new(program);
    command.creation_flags(CREATE_NO_WINDOW.0);
    command
}

/// Starts a program that outlives this one. It gets none of our handles, or whoever waits for the end of our output would
/// wait for the end of that program, too.
pub fn start(words: &[&OsStr], folder: &Path, more: &[(&str, &OsStr)]) -> io::Result<()> {
    let mut line = vec![];
    for word in words {
        quote(word, &mut line);
    }
    line.push(0);
    let mut around: Vec<(OsString, OsString)> = env::vars_os().collect();
    around.retain(|(name, _)| more.iter().all(|(other, _)| !name.eq_ignore_ascii_case(other)));
    around.extend(more.iter().map(|(name, value)| ((*name).into(), (*value).into())));
    around.sort_by_key(|(name, _)| name.to_ascii_uppercase());
    let around: Vec<u16> = around
        .iter()
        .flat_map(|(name, value)| [name.encode_wide().collect(), vec![61], wide(value)].concat())
        .chain([0])
        .collect();
    let about = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    let mut made = PROCESS_INFORMATION::default();
    let how = CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT;
    // SAFETY: everything that Windows gets a pointer to is a local variable here, and outlives the call.
    unsafe {
        let (line, around) = (Some(PWSTR(line.as_mut_ptr())), Some(around.as_ptr().cast()));
        CreateProcessW(None, line, None, None, false, how, around, &HSTRING::from(folder), &about, &mut made)?;
    }
    drop((own(made.hThread), own(made.hProcess)));
    Ok(())
}

/// Adds a word to a command line, so that the program gets it as it is.
fn quote(word: &OsStr, line: &mut Vec<u16>) {
    const QUOTE: u16 = b'"' as u16;
    const SLASH: u16 = b'\\' as u16;
    if !line.is_empty() {
        line.push(b' '.into());
    }
    line.push(QUOTE);
    let mut slashes = 0; // right before this place. In front of a quote, each one has to be there twice
    for unit in word.encode_wide() {
        if unit == QUOTE {
            line.extend(std::iter::repeat_n(SLASH, slashes + 1));
        }
        slashes = if unit == SLASH { slashes + 1 } else { 0 };
        line.push(unit);
    }
    line.extend(std::iter::repeat_n(SLASH, slashes));
    line.push(QUOTE);
}

/// Does any program from this folder still run? An AI app keeps its connector open all day.
pub fn runs_in(folder: &Path) -> bool {
    let folder = plain(fs::canonicalize(folder).unwrap_or(folder.into()));
    let inside = format!("{}\\", folder.display()).to_lowercase();
    let (mut ids, mut size) = (vec![0u32; 16_384], 0);
    // SAFETY: the list lives as long as the call, and Windows gets its size.
    if unsafe { EnumProcesses(ids.as_mut_ptr(), size_of_val(&ids[..]) as u32, &mut size) }.is_err() {
        return true; // so whoever asks leaves it alone
    }
    ids.truncate(size as usize / size_of::<u32>());
    ids.into_iter().filter_map(program_of).any(|program| program.to_lowercase().starts_with(&inside))
}

/// Without the \\?\ in front, which Windows puts there and hardly any program understands.
pub fn plain(path: PathBuf) -> PathBuf {
    let Some(text) = path.to_str() else { return path };
    match (text.strip_prefix(r"\\?\UNC\"), text.strip_prefix(r"\\?\")) {
        (Some(share), _) => format!(r"\\{share}").into(),
        (_, Some(local)) => local.into(),
        _ => path,
    }
}

/// The file that this process was started from.
fn program_of(process: u32) -> Option<String> {
    let (mut name, mut long) = ([0; 1024], 1024);
    // SAFETY: the name has room for as many letters as we say.
    unsafe {
        let process = own(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?);
        QueryFullProcessImageNameW(
            HANDLE(process.as_raw_handle()),
            PROCESS_NAME_WIN32,
            PWSTR(name.as_mut_ptr()),
            &mut long,
        )
        .ok()?;
    }
    Some(String::from_utf16_lossy(&name[..long as usize]))
}

// --- what Windows knows about us --------------------------------------------------------------

/// Groups our windows under one icon, whichever version they belong to.
pub fn name_this_app() {
    // SAFETY: it only gets a text.
    let _ = unsafe { SetCurrentProcessExplicitAppUserModelID(w!("Lightsuit.Desktop")) };
}

/// Which Windows it is. 19041 is the one from May 2020.
pub fn build() -> u32 {
    let text = registered(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber");
    text.and_then(|text| text.parse().ok()).unwrap_or(0)
}

fn registered(root: HKEY, key: &str, name: &str) -> Option<String> {
    let (mut text, mut size) = ([0u16; 512], 1024);
    // SAFETY: Windows gets the size of the text in bytes, and says how many it has written.
    let done = unsafe {
        RegGetValueW(
            root,
            &HSTRING::from(key),
            &HSTRING::from(name),
            RRF_RT_REG_SZ,
            None,
            Some(text.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    done.is_ok().then(|| String::from_utf16_lossy(&text[..(size as usize / 2).saturating_sub(1)]))
}

/// Text, or a number when it is one.
pub fn note(key: &str, name: &str, value: &str) -> bool {
    let (text, number) = (wide(value.as_ref()), value.parse::<u32>());
    let (kind, data, size) = match &number {
        Ok(number) => (REG_DWORD, std::ptr::from_ref(number).cast(), 4),
        Err(_) => (REG_SZ, text.as_ptr().cast(), 2 * text.len()),
    };
    // SAFETY: the data lives as long as the call, and Windows gets its size.
    unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), kind.0, Some(data), size as u32)
    }
    .is_ok()
}

pub fn forget(key: &str) {
    // SAFETY: it only gets a text.
    let _ = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(key)) };
}

/// The person's desktop, and the programs in their Start menu, wherever they have moved them.
pub fn shortcut_folders() -> Vec<PathBuf> {
    let folder = |id: &GUID| {
        // SAFETY: Windows makes the text, and we give its memory back once we have a copy.
        unsafe {
            let path = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
            let copy = PathBuf::from(OsString::from_wide(path.as_wide()));
            CoTaskMemFree(Some(path.as_ptr().cast()));
            Some(copy)
        }
    };
    [&FOLDERID_Desktop, &FOLDERID_Programs].into_iter().filter_map(folder).collect()
}

pub struct Shortcut<'a> {
    pub program: &'a Path,
    pub folder: &'a Path,
    pub icon: &'a Path,
    pub about: &'a str,
}

/// Writes these shortcuts. On a thread of its own, because COM wants to know what kind of thread it is on.
pub fn write_shortcuts(files: &[PathBuf], what: &Shortcut) -> bool {
    let write = || -> Result<()> {
        // SAFETY: COM is started on this thread before anything uses it, and all texts live until their call has ended.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            for file in files {
                let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
                link.SetPath(&HSTRING::from(what.program))?;
                link.SetWorkingDirectory(&HSTRING::from(what.folder))?;
                link.SetIconLocation(&HSTRING::from(what.icon), 0)?;
                link.SetDescription(&HSTRING::from(what.about))?;
                link.cast::<IPersistFile>()?.Save(&HSTRING::from(file.as_path()), true)?;
            }
        }
        Ok(())
    };
    thread::scope(|all| all.spawn(write).join()).is_ok_and(|done| done.is_ok())
}

// --- the person ------------------------------------------------------------------------------

/// Where something that this program says or reads leads to, if that is anywhere.
fn leads_to(which: STD_HANDLE) -> Option<HANDLE> {
    // SAFETY: it only gets numbers, and asks about a handle that nobody closes.
    unsafe { GetStdHandle(which).ok().filter(|handle| GetFileType(*handle) != FILE_TYPE_UNKNOWN) }
}

/// This is a program with windows, so Windows gives it no console. When it was started from one, its words go there. What
/// leads somewhere else already stays as it is.
pub fn use_the_console() -> bool {
    let before = [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE].map(|which| (which, leads_to(which)));
    // SAFETY: it only gets a number, and handles that were there before.
    unsafe {
        let there_is_one = AttachConsole(ATTACH_PARENT_PROCESS).is_ok();
        for (which, handle) in before {
            let _ = handle.map(|handle| SetStdHandle(which, handle));
        }
        there_is_one
    }
}

/// From now on, everything that this program says goes into a file, unless somebody already listens to it.
pub fn speak_into(file: fs::File) {
    let handle = HANDLE(file.into_raw_handle()); // for as long as the program lives
    for which in [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        if leads_to(which).is_none() {
            // SAFETY: nobody closes the handle any more.
            let _ = unsafe { SetStdHandle(which, handle) };
        }
    }
}

/// For this program and all that it starts.
pub fn remember(name: &str, value: &str) {
    // SAFETY: on Windows, that is safe at any time. It says so where it is described.
    unsafe { env::set_var(name, value) };
}

/// Whether somebody has given us a file or another program to read from. A person at a console types to the console's own
/// program, which does not wait for one with windows.
pub fn has_input() -> bool {
    // SAFETY: it only gets a handle that nobody closes.
    leads_to(STD_INPUT_HANDLE)
        .is_some_and(|input| matches!(unsafe { GetFileType(input) }, FILE_TYPE_DISK | FILE_TYPE_PIPE))
}

/// Asks the person in a window. True for yes.
pub fn ask(question: &str) -> bool {
    message(question, MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES
}

pub fn warn(text: &str) {
    message(text, MB_ICONERROR);
}

fn message(text: &str, how: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    // SAFETY: both texts live until the person has answered.
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("Lightsuit"), how | MB_SETFOREGROUND | MB_TOPMOST) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_arrive_as_they_are() {
        let line = |words: &[&str]| {
            let mut line = vec![];
            words.iter().for_each(|word| quote(word.as_ref(), &mut line));
            String::from_utf16(&line).unwrap()
        };
        // As in Python's subprocess.list2cmdline, apart from quotes where they are not needed.
        assert_eq!(line(&["a b", "c"]), r#""a b" "c""#);
        assert_eq!(line(&[r"C:\a b\", r#"say "hi""#]), r#""C:\a b\\" "say \"hi\"""#);
        assert_eq!(line(&[r#"\\a\"b\\"#, ""]), r#""\\a\\\"b\\\\" """#);
    }

    #[test]
    fn a_fingerprint_is_the_one_that_everybody_makes() {
        let sum = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"; // of "abc", from FIPS 180
        assert_eq!(fingerprint(b"abc").unwrap(), sum);
        assert_ne!(random::<32>().unwrap(), random::<32>().unwrap());
    }

    #[test]
    fn a_folder_can_lead_to_another_one_and_then_to_the_next() {
        let home = env::temp_dir().join(format!("lightsuit lead {}", std::process::id()));
        for name in ["one", "two"] {
            fs::create_dir_all(home.join(name)).unwrap();
            fs::write(home.join(name).join("name"), name).unwrap();
        }
        let link = home.join("current");
        for name in ["one", "two", "one"] {
            lead(&link, &home.join(name)).unwrap();
            assert_eq!(fs::read_to_string(link.join("name")).unwrap(), name);
        }
        fs::remove_dir(&link).unwrap(); // takes away the pointer, never what it points to
        assert!(home.join("one").join("name").is_file());
        fs::create_dir(&link).unwrap();
        fs::write(link.join("mine"), "").unwrap();
        assert!(lead(&link, &home.join("one")).is_err(), "a folder with something in it");
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn windows_remembers_us_until_we_go() {
        let key = format!(r"Software\Lightsuit test {}", std::process::id());
        assert!(note(&key, "DisplayName", "Lightsuit é") && note(&key, "NoModify", "1"));
        assert_eq!(registered(HKEY_CURRENT_USER, &key, "DisplayName").as_deref(), Some("Lightsuit é"));
        assert_eq!(registered(HKEY_CURRENT_USER, &key, "NoModify"), None, "it is a number");
        forget(&key);
        assert_eq!(registered(HKEY_CURRENT_USER, &key, "DisplayName"), None);
        assert!(build() > 10_000);
    }

    #[test]
    fn shortcuts_are_written_where_the_person_has_their_folders() {
        assert!(shortcut_folders().iter().all(|folder| folder.is_dir()) && shortcut_folders().len() == 2);
        let file = env::temp_dir().join(format!("lightsuit é {}.lnk", std::process::id()));
        let own = env::current_exe().unwrap();
        let what = Shortcut { program: &own, folder: own.parent().unwrap(), icon: &own, about: "A test" };
        assert!(write_shortcuts(std::slice::from_ref(&file), &what));
        let data = fs::read(&file).unwrap();
        fs::remove_file(&file).unwrap();
        let name: Vec<u8> = own.file_name().unwrap().encode_wide().flat_map(u16::to_le_bytes).collect();
        assert!(data.windows(name.len()).any(|part| part == name), "it leads to this program");
        assert!(!write_shortcuts(&["Z:\\no\\such\\folder\\x.lnk".into()], &what));
    }

    #[test]
    fn programs_that_run_are_found() {
        let own = env::current_exe().unwrap();
        assert!(runs_in(own.parent().unwrap()));
        assert!(!runs_in(&own.parent().unwrap().join("nothing")));
    }
}
