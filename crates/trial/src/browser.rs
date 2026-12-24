// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! A browser with a folder of its own, so it has nothing of the person's in it. All that belongs to it ends with it.

use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{env, fs, process};

use crate::desktop::{Window, beyond_the_edge, open_windows};
use crate::job::Job;
use crate::patience::{Done, lost, until};
use crate::programs::{self, installed};

/// Straight to the page and nothing sent, as in the tests of its makers.
const FIREFOX: &str = r#"user_pref("browser.aboutwelcome.enabled", false);
user_pref("browser.preonboarding.enabled", false);
user_pref("browser.shell.checkDefaultBrowser", false);
user_pref("datareporting.policy.dataSubmissionEnabled", false);
user_pref("termsofuse.bypassNotification", true);
"#;

/// How their folders are called, among those that nobody needs for long. Behind it stands whose they are.
const NAME: &str = "lighttravel-trial-";

pub struct Browser {
    job: Job,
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
        forget_the_lost_ones();
        let folder = env::temp_dir().join(format!("{NAME}{}-{}", process::id(), number()));
        fs::create_dir_all(&folder)?;
        let words = if program.to_lowercase().contains("firefox") {
            fs::write(folder.join("user.js"), FIREFOX)?;
            for_firefox(&folder, tabs, page)
        } else {
            for_chrome(&folder, tabs, page, unseen)
        };
        let line: Vec<String> =
            [program.to_owned()].into_iter().chain(words).map(|word| format!("\"{word}\"")).collect();
        match Job::start(&line.join(" "), Default::default()) {
            Ok(job) => Ok(Browser { job, folder }),
            Err(why) => {
                let _ = fs::remove_dir_all(folder);
                lost(format!("{program} does not start: {why}"))
            }
        }
    }

    pub fn is_there(&self) -> bool {
        self.job.is_there()
    }
}

/// As with the close button of each of its windows.
impl Drop for Browser {
    fn drop(&mut self) {
        let patience = Duration::from_secs(20);
        open_windows().into_iter().filter(|window| self.job.has(window)).for_each(Window::close);
        let _ = until("its end", patience, || (!self.is_there()).then_some(()));
        self.job.end(); // what is still there, so that it lets go of its files
        let _ = until("its folder", patience, || fs::remove_dir_all(&self.folder).ok());
    }
}

/// The folders of trials that were stopped in the middle.
fn forget_the_lost_ones() {
    for entry in fs::read_dir(env::temp_dir()).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let whose = name.strip_prefix(NAME).and_then(|rest| rest.split('-').next()?.parse().ok());
        if whose.is_some_and(|id| programs::process(id).is_none()) {
            let _ = fs::remove_dir_all(entry.path());
        }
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
