// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What a person can set, where everything of Lightsuit lies, and what this computer is like.

#[cfg(windows)]
mod about;
pub mod dotenv;
pub mod log;
pub mod place;

use std::path::PathBuf;
use std::str::FromStr;
use std::{env, fmt, fs, io};

#[cfg(windows)]
pub use about::{feedback_page, limit_memory, setup};
use dotenv::is_space;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const PAGE: &str = "https://github.com/Pedrowtst/lightsuit";

const MAY_HEAR: &str = "microphone-allowed"; // a file, so that nobody finds it among the things that they may set

/// Everything that can be set. .env.example explains those that people may want to change.
#[derive(Clone, PartialEq)]
pub struct Settings {
    pub data: PathBuf,
    pub gemini_key: String,
    pub live_model: String,
    pub grounding_model: String,
    /// Decides fast while a reflex runs. With an address, any OpenAI-style model works.
    pub quick_model: String,
    pub quick_url: String,
    pub quick_key: String,
    pub voice: String,
    pub active_fps: f64,
    pub idle_fps: f64,
    pub frame_diff: f64,
    pub stream_width: usize,
    pub jpeg_quality: u8,
    pub media_resolution: String,
    pub proactive_video: bool,
    pub thinking: String,
    pub echo_suppression: bool,
    pub standby_s: f64,
    /// Only for Lightsuit's own assistant: smart, all or auto. AI apps always need the person's OK.
    pub approval_mode: String,
    /// Look once a day whether there is a newer version.
    pub updates: bool,
    pub overlay: bool,
    pub text_only: bool,
    pub voice_start: bool,
    /// The person has allowed the microphone.
    pub may_hear: bool,
    pub browser: Option<PathBuf>,
}

impl Default for Settings {
    /// As if nobody had ever set anything.
    fn default() -> Settings {
        Settings::read("", |_| None)
    }
}

impl fmt::Debug for Settings {
    /// Without the keys, or one of them would end up in a log some day.
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.debug_struct("Settings").field("data", &self.data).finish_non_exhaustive()
    }
}

impl Settings {
    pub fn load() -> Settings {
        let file = fs::read(place::data().join(".env")).unwrap_or_default();
        let outside = |name: &str| Some(env::var_os(name)?.to_string_lossy().into_owned());
        let settings = Settings::read(&String::from_utf8_lossy(&file), outside);
        [&settings.gemini_key, &settings.quick_key].into_iter().for_each(|key| log::keep_out(key));
        let may_hear = settings.data.join(MAY_HEAR).is_file();
        Settings { browser: browser(settings.browser), may_hear, ..settings }
    }

    /// From now on, also after a new start. Only an answer of the person may lead here.
    pub fn allow_to_hear(&mut self) -> io::Result<()> {
        self.may_hear = true;
        fs::write(self.data.join(MAY_HEAR), "The person has allowed Lightsuit to use the microphone.\r\n")
    }

    /// text: what the file .env says. outside: the environment, which counts more.
    #[allow(clippy::manual_clamp)] // clamp() would keep what is not a number
    pub fn read(text: &str, outside: impl Fn(&str) -> Option<String>) -> Settings {
        let file = dotenv::read(text, &outside);
        // Windows does not care about capitals in these names.
        let in_file = |name: &str| {
            file.iter().find_map(|(other, value)| value.clone().filter(|_| other.eq_ignore_ascii_case(name)))
        };
        let of = |name: &str| outside(name).or_else(|| in_file(name));
        // Files from before the product was called Lightsuit still work.
        let set =
            |name: &str| ["LIGHTSUIT", "NOCA_LIVE", "NOCA"].iter().find_map(|before| of(&format!("{before}_{name}")));
        let word = |name: &str, default: &str| strip(&set(name).unwrap_or(default.into())).to_owned();
        let filled =
            |name: &str, default: &str| Some(word(name, default)).filter(|w| !w.is_empty()).unwrap_or(default.into());
        let yes = |name: &str, default: bool| match set(name) {
            Some(raw) if !raw.is_empty() => ["1", "true", "yes", "on"].contains(&strip(&raw).to_lowercase().as_str()),
            _ => default,
        };
        let whole = |name: &str, default: i64| number(set(name)).unwrap_or(default);
        let number = |name: &str, default: f64| number(set(name)).unwrap_or(default);
        Settings {
            data: place::data(),
            gemini_key: strip(&of("GEMINI_API_KEY").unwrap_or_default()).into(),
            live_model: filled("LIVE_MODEL", "gemini-4-live"),
            grounding_model: filled("GROUNDING_MODEL", "gemini-3.5-flash-lite"),
            quick_model: filled("QUICK_MODEL", "gemini-decision-2"),
            quick_url: word("QUICK_URL", ""),
            quick_key: word("QUICK_KEY", ""),
            voice: filled("VOICE", "Aoede"),
            active_fps: number("ACTIVE_FPS", 1.0).min(3.0).max(0.2),
            idle_fps: number("IDLE_FPS", 0.25).min(1.0).max(0.05),
            frame_diff: number("DIFF_THRESHOLD", 0.015),
            stream_width: whole("MAX_WIDTH", 1280).max(1) as usize,
            jpeg_quality: whole("JPEG_QUALITY", 76).clamp(1, 100) as u8,
            media_resolution: word("MEDIA_RESOLUTION", "MEDIUM").to_uppercase(),
            proactive_video: yes("PROACTIVE_VIDEO", false),
            thinking: word("THINKING_LEVEL", "minimal").to_lowercase(),
            echo_suppression: yes("ECHO_SUPPRESSION", true),
            standby_s: number("STANDBY_SECONDS", 32.0).min(110.0).max(30.0),
            approval_mode: word("APPROVAL_MODE", "smart").to_lowercase(),
            updates: yes("UPDATES", true),
            overlay: yes("OVERLAY", true),
            text_only: yes("TEXT_ONLY", false),
            voice_start: yes("VOICE_START", false),
            may_hear: false,
            browser: Some(strip(&of("BROWSER_EXECUTABLE_PATH").unwrap_or_default()).into()),
        }
    }
}

fn strip(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// When it is no number, it is as if nobody had set it.
fn number<T: FromStr>(said: Option<String>) -> Option<T> {
    strip(&said?).parse().ok()
}

/// The one that somebody has chosen, or one that Lightsuit knows.
fn browser(chosen: Option<PathBuf>) -> Option<PathBuf> {
    let folder = |name: &str| env::var_os(name).map(PathBuf::from);
    let programs = folder("ProgramFiles").unwrap_or(r"C:\Program Files".into());
    let older = folder("ProgramFiles(x86)").unwrap_or(r"C:\Program Files (x86)".into());
    let chrome = [Some(&programs), Some(&older), folder("LOCALAPPDATA").as_ref()]
        .map(|folder| Some(folder?.join(r"Google\Chrome\Application\chrome.exe")));
    let edge = [older, programs].map(|folder| Some(folder.join(r"Microsoft\Edge\Application\msedge.exe")));
    [chosen].into_iter().chain(chrome).chain(edge).flatten().find(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_from_before_the_name_still_work() {
        let set = [
            ("NOCA_LIVE_VOICE", "Old"),
            ("NOCA_LIVE_MODEL", "old-live"),
            ("NOCA_QUICK_MODEL", "old-quick"),
            ("LIGHTSUIT_VOICE", "New"),
        ];
        let outside = |name: &str| set.iter().find(|(other, _)| *other == name).map(|(_, value)| value.to_string());
        let settings = Settings::read("", outside);
        assert_eq!((&*settings.voice, &*settings.live_model, &*settings.quick_model), ("New", "old-live", "old-quick"));
    }
}
