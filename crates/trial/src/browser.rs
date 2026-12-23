// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! A browser with a folder of its own, so it has nothing of the person's in it. All that belongs to it ends with it.

use std::ffi::c_void;
use std::os::windows::io::OwnedHandle;
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{env, fs, process};

use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNOACTIVATE;
use windows::core::{BOOL, HSTRING, PWSTR, Result};

use crate::desktop::{Window, beyond_the_edge, open_windows};
use crate::patience::{Done, lost, until};
use crate::programs::{installed, own, process, raw};

/// Straight to the page and nothing sent, as in the tests of its makers.
const FIREFOX: &str = r#"user_pref("browser.aboutwelcome.enabled", false);
user_pref("browser.preonboarding.enabled", false);
user_pref("browser.shell.checkDefaultBrowser", false);
user_pref("datareporting.policy.dataSubmissionEnabled", false);
user_pref("termsofuse.bypassNotification", true);
"#;

pub struct Browser {
    /// Everything that it has started is in there, too, and ends when this is closed.
    job: OwnedHandle,
    folder: PathBuf,
}

/// The one that a person most likely has.
pub fn usual_one() -> Done<String> {
    match ["chrome.exe", "msedge.exe"].into_iter().find_map(installed) {
        Some(program) => Ok(program),
        None => lost("The grid test needs Chrome or Edge."),
    }
}

impl Browser {
    /// With tabs it has its usual ones, of which the first one shows, and the page behind them. Else there is only the page.
    pub fn open(program: &str, tabs: &[String], page: &str, unseen: bool) -> Done<Browser> {
        let folder = env::temp_dir().join(format!("lightsuit-trial-{}-{}", process::id(), number()));
        fs::create_dir_all(&folder)?;
        let words = if program.to_lowercase().contains("firefox") {
            fs::write(folder.join("user.js"), FIREFOX)?;
            for_firefox(&folder, tabs, page)
        } else {
            for_chrome(&folder, tabs, page, unseen)
        };
        let line: Vec<String> = [program.to_owned()].into_iter().chain(words).map(|word| format!("\"{word}\"")).collect();
        match start(&line.join(" ")) {
            Ok(job) => Ok(Browser { job, folder }),
            Err(why) => {
                let _ = fs::remove_dir_all(folder);
                lost(format!("{program} does not start: {why}"))
            }
        }
    }

    pub fn is_there(&self) -> bool {
        let mut about = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        let size = size_of_val(&about) as u32;
        let (kind, room) = (JobObjectBasicAccountingInformation, (&raw mut about).cast::<c_void>());
        // SAFETY: Windows writes no more than the size that it is told.
        unsafe { QueryInformationJobObject(Some(raw(&self.job)), kind, room, size, None) }.is_ok()
            && about.ActiveProcesses > 0
    }

    fn has(&self, window: &Window) -> bool {
        let Some(process) = process(window.process()) else { return false };
        let mut is_in_it = BOOL(0);
        // SAFETY: both handles are open, and there is a place for the answer.
        unsafe { IsProcessInJob(raw(&process), Some(raw(&self.job)), &mut is_in_it) }.is_ok() && is_in_it.as_bool()
    }
}

/// As with the close button of each of its windows.
impl Drop for Browser {
    fn drop(&mut self) {
        let patience = Duration::from_secs(20);
        open_windows().into_iter().filter(|window| self.has(window)).for_each(Window::close);
        let _ = until("its end", patience, || (!self.is_there()).then_some(()));
        // SAFETY: the job is open. What is still in it ends now, so that it lets go of its files.
        let _ = unsafe { TerminateJobObject(raw(&self.job), 1) };
        let _ = until("its folder", patience, || fs::remove_dir_all(&self.folder).ok());
    }
}

fn number() -> u32 {
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
    static MANY: AtomicU32 = AtomicU32::new(1);
    MANY.fetch_add(1, Relaxed)
}

fn for_chrome(folder: &Path, tabs: &[String], page: &str, unseen: bool) -> Vec<String> {
    let mut words = vec![
        format!("--user-data-dir={}", folder.display()),
        "--no-first-run".into(),
        "--no-default-browser-check".into(),
        "--window-size=700,860".into(),
        format!("--window-position={},60", if unseen { beyond_the_edge() } else { 80 }),
    ];
    words.extend(tabs.iter().cloned());
    words.push(if tabs.is_empty() { format!("--app={page}") } else { page.into() });
    if unseen {
        words.push("--disable-features=CalculateNativeWinOcclusion".into()); // it stays awake there
    }
    words
}

fn for_firefox(folder: &Path, tabs: &[String], page: &str) -> Vec<String> {
    let folder = folder.display().to_string();
    let mut words: Vec<String> =
        ["-no-remote", "-profile", &folder, "-width", "820", "-height", "940"].map(String::from).into();
    words.extend(tabs.iter().cloned());
    words.extend(tabs.is_empty().then(|| "-new-window".into()));
    words.push(page.into());
    words
}

/// Shows it, but takes the keyboard from nobody. Everything that comes of it is in the job.
fn start(line: &str) -> Result<OwnedHandle> {
    let mut line: Vec<u16> = line.encode_utf16().chain([0]).collect();
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let how = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        dwFlags: STARTF_USESHOWWINDOW,
        wShowWindow: SW_SHOWNOACTIVATE.0 as u16,
        ..Default::default()
    };
    let mut made = PROCESS_INFORMATION::default();
    // SAFETY: everything that Windows gets a pointer to is a local variable here. The handles are new, and only ours.
    unsafe {
        let job = own(CreateJobObjectW(None, None::<&HSTRING>)?);
        let (kind, size) = (JobObjectExtendedLimitInformation, size_of_val(&limits) as u32);
        SetInformationJobObject(raw(&job), kind, (&raw const limits).cast(), size)?;
        let line = Some(PWSTR(line.as_mut_ptr()));
        let (none, still) = (None::<&HSTRING>, CREATE_SUSPENDED); // until the job has it
        CreateProcessW(none, line, None, None, false, still, None, none, &how, &mut made)?;
        let (process, thread) = (own(made.hProcess), own(made.hThread));
        if let Err(no) = AssignProcessToJobObject(raw(&job), raw(&process)) {
            let _ = TerminateProcess(raw(&process), 1);
            return Err(no);
        }
        ResumeThread(raw(&thread));
        Ok(job)
    }
}
