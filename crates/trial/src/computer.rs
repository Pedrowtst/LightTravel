// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What an installed LightTravel has done to this computer: its folder, its programs that run, their windows, its shortcuts,
//! and its line in the list of apps.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use std::{env, fs};

use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Console::*;
use windows::Win32::System::ProcessStatus::EnumProcesses;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::CREATE_NEW_CONSOLE;
use windows::core::w;

use crate::desktop::top_windows;
use crate::job::Job;
use crate::patience::{Done, PATIENCE, lost, until};
use crate::programs::{own, program_of, quietly, raw, registered};

const LISTED: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\LightTravel";
const FOLDERS: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders";
/// The one that is open holds this door on the computer.
const DOOR: u16 = 47_891;

/// Where LightTravel lies when it is installed.
pub fn home() -> PathBuf {
    PathBuf::from(env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Programs").join("LightTravel")
}

/// One of its programs, where shortcuts and AI apps look for it.
pub fn program(name: &str) -> PathBuf {
    home().join("current").join(name)
}

/// Runs a program until it ends. What it said, if that is the end that it should have.
pub fn run(command: &mut Command, input: &str, code: i32) -> Done<String> {
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).current_dir(env::temp_dir());
    let mut child = command.spawn()?;
    if let Some(mut to) = child.stdin.take() {
        let _ = to.write_all(input.as_bytes()); // some do not listen
    }
    let done = child.wait_with_output()?;
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim().replace("\r\n", "\n");
    let said = text(&done.stdout);
    if done.status.code() == Some(code) {
        return Ok(said);
    }
    lost(format!("{command:?} ended with {}:\n{said}\n{}", done.status, text(&done.stderr)))
}

/// The same with the installed LightTravel.
pub fn lighttravel(words: &[&str]) -> Done<String> {
    run(quietly(program("lighttravel.exe")).args(words), "", 0)
}

/// Whether a LightTravel is open, and says something to it.
pub fn knock(words: &str) -> bool {
    let door = SocketAddr::from((Ipv4Addr::LOCALHOST, DOOR));
    let Ok(mut line) = TcpStream::connect_timeout(&door, Duration::from_secs(1)) else { return false };
    if !words.is_empty() {
        let _ = line.set_read_timeout(Some(Duration::from_secs(1)));
        // Or it would not be sure that somebody has asked.
        let _ = line.write_all(words.as_bytes()).and_then(|()| line.read(&mut [0; 16]));
    }
    true
}

pub fn is_open() -> bool {
    knock("")
}

fn is_inside(file: &Path, folder: &Path) -> bool {
    let small = |path: &Path| path.display().to_string().to_lowercase();
    small(file).starts_with(&format!("{}\\", small(folder)))
}

/// How many programs with this name run from this folder.
pub fn running(folder: &Path, name: &str) -> usize {
    let (mut ids, mut size) = (vec![0u32; 16_384], 0);
    // SAFETY: the list lives as long as the call, and Windows gets its size.
    let _ = unsafe { EnumProcesses(ids.as_mut_ptr(), size_of_val(&ids[..]) as u32, &mut size) };
    ids.truncate(size as usize / size_of::<u32>());
    let programs = ids.into_iter().filter_map(program_of).filter(|file| is_inside(file, folder));
    programs.filter(|file| file.file_name().is_some_and(|own| own.eq_ignore_ascii_case(name))).count()
}

/// Whether anything of it can be seen on the screen.
pub fn can_be_seen() -> bool {
    let shown = top_windows().into_iter().filter(|window| window.shows());
    shown.filter_map(|window| program_of(window.process())).any(|file| is_inside(&file, &home()))
}

/// Those in which programs without windows say something.
pub fn black_windows() -> usize {
    let is_black = |kind: String| ["ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS"].contains(&&*kind);
    top_windows().into_iter().filter(|window| window.shows() && is_black(window.class())).count()
}

/// The version in Windows' own list of apps.
pub fn listed() -> Option<String> {
    registered(HKEY_CURRENT_USER, LISTED, "DisplayVersion")
}

/// On the desktop and in the Start menu.
pub fn shortcuts() -> Vec<PathBuf> {
    let folders = ["Desktop", "Programs"].into_iter().filter_map(|name| registered(HKEY_CURRENT_USER, FOLDERS, name));
    folders.map(|folder| PathBuf::from(folder).join("LightTravel.lnk")).collect()
}

/// What a folder takes on the disk, in MB. What only leads to another folder does not count.
pub fn size_of_folder(folder: &Path) -> f64 {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let size = |entry: fs::DirEntry| match entry.file_type() {
        Ok(kind) if kind.is_dir() => size_of_folder(&entry.path()),
        Ok(kind) if kind.is_file() => entry.metadata().map_or(0.0, |about| about.len() as f64 / 1e6),
        _ => 0.0,
    };
    entries.map(size).sum()
}

/// 2 is a program with windows, 3 is one for a console, which Windows opens for it.
pub fn opens_a_console(program: &Path) -> Done<bool> {
    let data = fs::read(program)?;
    let at = data.get(0x3C..0x40).and_then(|four| Some(u32::from_le_bytes(four.try_into().ok()?) as usize + 92));
    Ok(at.and_then(|at| data.get(at)) == Some(&3))
}

/// The name and the version that Windows shows for a program.
pub fn about(program: &Path) -> Done<String> {
    let ask = "(Get-Item -LiteralPath $env:TRIAL_ASKS).VersionInfo | ForEach-Object { $_.FileDescription + ' ' + $_.FileVersion }";
    let mut command = quietly("powershell");
    run(command.args(["-NoProfile", "-Command", ask]).env("TRIAL_ASKS", program), "", 0)
}

/// A picture of the screen, for whoever wants to see what it looked like.
pub fn photo(name: &str) {
    let Some(folder) = env::var_os("LIGHTTRAVEL_PICTURES") else { return };
    let take = "Add-Type -AssemblyName System.Windows.Forms, System.Drawing
        $all = [Windows.Forms.SystemInformation]::VirtualScreen
        $picture = New-Object Drawing.Bitmap $all.Width, $all.Height
        [Drawing.Graphics]::FromImage($picture).CopyFromScreen($all.Location, [Drawing.Point]::Empty, $all.Size)
        $picture.Save($env:TRIAL_WRITES)";
    let file = std::path::absolute(folder).map(|folder| folder.join(format!("{name}.png")));
    let Ok(file) = file.and_then(|file| fs::create_dir_all(file.with_file_name("")).map(|()| file)) else { return };
    let _ = quietly("powershell").args(["-NoProfile", "-Command", take]).env("TRIAL_WRITES", file).status();
}

/// What somebody reads who types this into a black window.
pub fn in_a_console(words: &str) -> Done<String> {
    let line = format!("cmd /k \"\"{}\" {words}\"", program("lighttravel.exe").display());
    let shell = Job::start(&line, CREATE_NEW_CONSOLE)?;
    until("a console shows what LightTravel says", PATIENCE, || {
        read_the_console_of(shell.id).filter(|text| text.contains("LightTravel "))
    })
}

/// This program goes into that console for a moment. Its own words still lead to where they led before.
fn read_the_console_of(process: u32) -> Option<String> {
    let own_ones = [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE];
    let (mut text, mut many) = ([0; 4000], 0);
    // SAFETY: these calls get numbers, handles that nobody closes meanwhile, and a text with its length.
    unsafe {
        let before = own_ones.map(|which| GetStdHandle(which).unwrap_or_default());
        let _ = FreeConsole();
        let read = AttachConsole(process).and_then(|()| {
            let (how, shared) = (GENERIC_READ.0 | GENERIC_WRITE.0, FILE_SHARE_READ | FILE_SHARE_WRITE);
            let usual = FILE_ATTRIBUTE_NORMAL;
            let screen = own(CreateFileW(w!("CONOUT$"), how, shared, None, OPEN_EXISTING, usual, None)?);
            ReadConsoleOutputCharacterW(raw(&screen), &mut text, COORD::default(), &mut many)
        });
        let _ = FreeConsole();
        for (which, handle) in own_ones.into_iter().zip(before) {
            let _ = SetStdHandle(which, handle);
        }
        read.ok()?;
    }
    let text = String::from_utf16_lossy(&text[..many as usize]);
    Some(text.split_whitespace().collect::<Vec<_>>().join(" "))
}
