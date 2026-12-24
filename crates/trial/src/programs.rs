// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! LightTravel's programs as cargo has built them, and what Windows knows about those that run.

use std::ffi::OsStr;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::Duration;
use std::{env, thread};

use windows::Win32::Foundation::*;
use windows::Win32::System::Console::*;
use windows::Win32::System::Pipes::WaitNamedPipeW;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::core::{Error, HSTRING, PWSTR};

use crate::patience::{Done, lost};

/// What an AI app starts. It starts the host by itself, as on any computer.
pub const CONNECTOR: &str = "lighttravel-mcp.exe";
pub const BAR: &str = "lighttravel-bar.exe";
/// check, pairs and so on.
pub const COMMANDS: &str = "lighttravel.exe";

/// A host of its own, also while LightTravel is open.
const PIPE: &str = r"\\.\pipe\lighttravel-pairs-race";

/// LightTravel's programs, and what they get to know from this one.
pub struct Programs {
    folder: PathBuf,
    told: Vec<(&'static str, String)>,
}

impl Programs {
    /// Cargo puts all of them beside this one.
    pub fn built() -> Done<Programs> {
        let folder = env::current_exe()?.with_file_name("");
        if let Some(missing) = [CONNECTOR, BAR, COMMANDS].iter().find(|name| !folder.join(name).is_file()) {
            return lost(format!("{missing} is not there yet. Build it first: cargo build --release --bins"));
        }
        Ok(Programs { folder, told: vec![("LIGHTTRAVEL_PIPE", PIPE.into())] })
    }

    pub fn tell(&mut self, name: &'static str, value: String) {
        self.told.push((name, value));
    }

    pub fn command(&self, name: &str) -> Command {
        self.told_to(quietly(self.folder.join(name)))
    }

    /// This very program, once more.
    pub fn this_one(&self) -> Done<Command> {
        Ok(self.told_to(quietly(env::current_exe()?)))
    }

    fn told_to(&self, mut command: Command) -> Command {
        command.envs(self.told.iter().map(|(name, value)| (name, value)));
        command
    }
}

/// Whether the host of this trial is there. Nobody connects to it by that, or it would stay for longer.
pub fn host_is_there() -> bool {
    // SAFETY: it only gets a name. A pipe that is busy is there, too.
    unsafe { WaitNamedPipeW(&HSTRING::from(PIPE), 1) }.as_bool()
        || Error::from_thread().code() != ERROR_FILE_NOT_FOUND.to_hresult()
}

/// A program that gets nothing to read, whose words nobody needs, and which opens no black window.
pub fn quietly(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0);
    command
}

/// What this program starts must not keep its output open, or whoever reads that would wait for the end of all of them.
pub fn keep_the_output() {
    for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY: a handle of this program that nobody closes, and only what others get of it changes.
        unsafe {
            if let Ok(handle) = GetStdHandle(which) {
                let _ = SetHandleInformation(handle, HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0));
            }
        }
    }
}

/// Whether it has ended by itself within that time. Else it is made to.
pub fn ends(child: &mut Child, patience: Duration) -> bool {
    let end = std::time::Instant::now() + patience;
    while std::time::Instant::now() < end {
        if !matches!(child.try_wait(), Ok(None)) {
            return true;
        }
        thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}

pub fn own(handle: HANDLE) -> OwnedHandle {
    // SAFETY: Windows has just made it for us, and nobody else keeps it.
    unsafe { OwnedHandle::from_raw_handle(handle.0) }
}

pub fn raw(handle: &OwnedHandle) -> HANDLE {
    HANDLE(handle.as_raw_handle())
}

/// Only to ask for what everybody may know about it.
pub fn process(id: u32) -> Option<OwnedHandle> {
    // SAFETY: it only gets numbers.
    unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id) }.ok().map(own)
}

/// The file that a process was started from.
pub fn program_of(id: u32) -> Option<PathBuf> {
    let (process, mut name, mut long) = (process(id)?, [0; 1024], 1024);
    // SAFETY: the name has room for as many letters as we say.
    unsafe { QueryFullProcessImageNameW(raw(&process), PROCESS_NAME_WIN32, PWSTR(name.as_mut_ptr()), &mut long) }
        .ok()?;
    Some(String::from_utf16_lossy(&name[..long as usize]).into())
}

/// A text from the registry. Without a name, it is what the key itself says.
pub fn registered(root: HKEY, key: &str, name: &str) -> Option<String> {
    let (mut text, mut size) = ([0u16; 1024], 2048);
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    // SAFETY: Windows gets the size of the text in bytes, and says how many it has written.
    let done = unsafe {
        RegGetValueW(root, &key, &name, RRF_RT_REG_SZ, None, Some(text.as_mut_ptr().cast()), Some(&mut size))
    };
    done.is_ok().then(|| String::from_utf16_lossy(&text[..(size as usize / 2).saturating_sub(1)]))
}

/// Which Windows it is. 26100 is Windows 11 24H2, for example.
pub fn build_of_windows() -> u32 {
    let build = registered(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber");
    build.and_then(|build| build.parse().ok()).unwrap_or(0)
}

/// Where a browser is, for example, if this computer has it.
pub fn installed(name: &str) -> Option<String> {
    let key = format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{name}");
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
        .into_iter()
        .find_map(|root| registered(root, &key, ""))
        .map(|path| path.trim_matches('"').to_owned())
}
