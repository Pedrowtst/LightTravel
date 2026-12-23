// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What this computer is like, for reports about what works and what does not.
//!
//! Lightsuit has been tried on very few computers, so every report helps. It says nothing about who the person is: no
//! names, no folders, no keys.

use std::fmt::Write;

use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::UI::HiDpi::*;
use windows::core::{BOOL, HSTRING, Result};

use crate::{PAGE, Settings, VERSION, log, place};

const WINDOWS: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
const CARDS: &str = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
const ROOM: usize = 4_000_000_000; // bytes. Lightsuit needs less than a tenth of that

/// connected: the names of the AI apps that start this copy of Lightsuit.
pub fn setup(settings: &Settings, connected: &[String]) -> String {
    let or = |text: String, other: &str| if text.is_empty() { other.to_owned() } else { text };
    let build = registered(WINDOWS, "CurrentBuildNumber").unwrap_or_default();
    let is_server = registered(WINDOWS, "InstallationType").is_some_and(|kind| kind.starts_with("Server"));
    let machine = registered(r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment", "PROCESSOR_ARCHITECTURE");
    let quick = match (&*settings.quick_url, &*settings.gemini_key) {
        ("", "") => "none yet".to_owned(),
        ("", _) => settings.quick_model.clone(),
        _ => format!("{}, at another address", settings.quick_model),
    };
    [
        format!("Lightsuit {VERSION}, {}", if place::is_installed() { "installed" } else { "from source" }),
        format!(
            "Windows {}, build {build}, {}, {}",
            release(&build, is_server),
            machine.unwrap_or_default(),
            language()
        ),
        format!("Screens: {}", screens().join(", ")),
        format!("Graphics: {}", or(cards().join(", "), "unknown")),
        format!("AI apps connected: {}", or(connected.join(", "), "none")),
        format!("Quick model: {quick}"),
    ]
    .join("\n")
}

/// A form on GitHub with these facts filled in. Nothing is posted before the person sends it.
pub fn feedback_page(settings: &Settings, connected: &[String]) -> String {
    let mut page = format!("{PAGE}/issues/new?template=tried-it.yml&setup=");
    for byte in setup(settings, connected).bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-' | b'~' => page.push(byte.into()),
            b' ' => page.push('+'),
            _ => _ = write!(page, "%{byte:02X}"),
        }
    }
    page
}

/// Whatever asks for more than that fails, and not the whole computer. Apps that Lightsuit opens are free.
pub fn limit_memory() {
    if let Err(why) = limit_memory_to(ROOM) {
        log::note(&format!("There is no limit for memory: {why}"));
    }
}

fn limit_memory_to(room: usize) -> Result<()> {
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION { ProcessMemoryLimit: room, ..Default::default() };
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK;
    let size = size_of_val(&limits) as u32;
    // SAFETY: Windows only reads the limits while it is called. The job stays open for as long as this process lives.
    unsafe {
        let job = CreateJobObjectW(None, None)?;
        SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const limits).cast(), size)?;
        AssignProcessToJobObject(job, GetCurrentProcess())
    }
}

/// How people call this Windows. platform.release() in Python.
fn release(build: &str, is_server: bool) -> &'static str {
    match (is_server, build.parse().unwrap_or(0)) {
        (false, 22000..) => "11",
        (false, _) => "10",
        (true, 26100..) => "2025Server",
        (true, 20348..) => "2022Server",
        (true, 17763..) => "2019Server",
        (true, _) => "2016Server",
    }
}

fn registered(key: &str, name: &str) -> Option<String> {
    let (key, name, mut text) = (HSTRING::from(key), HSTRING::from(name), [0u16; 512]);
    let mut size = size_of_val(&text) as u32;
    let room = text.as_mut_ptr().cast();
    // SAFETY: Windows writes no more than size says, and then says how much it was.
    unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, &key, &name, RRF_RT_REG_SZ, None, Some(room), Some(&mut size)) }
        .ok()
        .ok()?;
    Some(String::from_utf16_lossy(&text[..size as usize / 2]).trim_end_matches('\0').to_owned())
}

/// The graphics cards, with their drivers. Windows counts them in decimal numbers, and leaves out some.
fn cards() -> Vec<String> {
    let card = |i| {
        let key = format!(r"{CARDS}\{i:04}");
        Some(format!("{} {}", registered(&key, "DriverDesc")?, registered(&key, "DriverVersion")?))
    };
    (0..100).filter_map(card).collect()
}

fn language() -> String {
    let mut name = [0; 85];
    // SAFETY: a slice with its length.
    let length = unsafe { LCIDToLocaleName(GetUserDefaultUILanguage().into(), Some(&mut name), 0) };
    match length {
        2.. => String::from_utf16_lossy(&name[..length as usize - 1]).replace('-', "_"),
        _ => "another language".into(),
    }
}

fn screens() -> Vec<String> {
    unsafe extern "system" fn each(screen: HMONITOR, _: HDC, _: *mut RECT, said: LPARAM) -> BOOL {
        let mut about = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let (mut x, mut y) = (96, 96);
        // SAFETY: said is the list below, which nobody else uses meanwhile. All else are variables of this function.
        let said = unsafe {
            let _ = GetMonitorInfoW(screen, &mut about);
            let _ = GetDpiForMonitor(screen, MDT_EFFECTIVE_DPI, &mut x, &mut y);
            &mut *(said.0 as *mut Vec<String>)
        };
        let all = about.rcMonitor;
        said.push(format!("{} x {} at {} %", all.right - all.left, all.bottom - all.top, x * 100 / 96));
        true.into()
    }
    let mut said = Vec::<String>::new();
    // SAFETY: Windows calls each() only before this comes back. This thread then counts as it did before.
    unsafe {
        let before = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&raw mut said as isize));
        SetThreadDpiAwarenessContext(before);
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_says_nothing_about_the_person() {
        let settings = Settings {
            gemini_key: "made-up-for-this-test".into(),
            quick_url: "http://my-computer/v1".into(),
            ..Default::default()
        };
        let said = setup(&settings, &["Claude".into(), "Cursor".into()]);
        assert!(said.starts_with(&format!("Lightsuit {VERSION}, from source\nWindows ")), "{said}");
        let screens = said.lines().find_map(|line| line.strip_prefix("Screens: ")).unwrap();
        for screen in screens.split(", ") {
            let words: Vec<_> = screen.split(' ').collect();
            assert!(
                matches!(words[..], [wide, "x", high, "at", part, "%"] if [wide, high, part].iter().all(|n| n.parse::<u32>().is_ok())),
                "{said}"
            );
        }
        assert!(
            said.ends_with("\nAI apps connected: Claude, Cursor\nQuick model: gemini-decision-2, at another address"),
            "{said}"
        );
        for secret in [
            std::env::var("USERNAME"),
            std::env::var("COMPUTERNAME"),
            Ok("made-up".into()),
            Ok("my-computer".into()),
            Ok("\\".into()),
        ] {
            let Ok(secret) = secret else { continue };
            assert!(!said.to_lowercase().contains(&secret.to_lowercase()), "{secret} is in {said}");
        }
        assert!(!format!("{settings:?}").contains("made-up"), "and no log can say the key either");
        let page = feedback_page(&settings, &[]);
        assert!(
            page.starts_with(
                "https://github.com/Pedrowtst/lightsuit/issues/new?template=tried-it.yml&setup=Lightsuit+"
            ),
            "{page}"
        );
        assert!(
            page.ends_with("%0AAI+apps+connected%3A+none%0AQuick+model%3A+gemini-decision-2%2C+at+another+address"),
            "{page}"
        );
        let quick = |settings: Settings| setup(&settings, &[]).rsplit_once(": ").unwrap().1.to_owned();
        assert_eq!(quick(Settings::default()), "none yet");
        assert_eq!(quick(Settings { gemini_key: "k".into(), ..Default::default() }), "gemini-decision-2");
    }

    #[test]
    fn nothing_gets_more_memory_than_there_is_room_for() {
        limit_memory_to(1 << 30).unwrap();
        assert!(Vec::<u8>::new().try_reserve_exact(1 << 20).is_ok());
        assert!(Vec::<u8>::new().try_reserve_exact(3 << 29).is_err());
    }

    #[test]
    fn windows_goes_by_the_name_that_python_gives_it() {
        for (build, is_server, name) in [
            ("19045", false, "10"),
            ("26300", false, "11"),
            ("20348", true, "2022Server"),
            ("26100", true, "2025Server"),
        ] {
            assert_eq!(release(build, is_server), name);
        }
    }
}
