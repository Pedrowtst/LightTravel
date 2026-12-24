// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What a person can set, where everything of LightTravel lies, and what this computer is like.

#[cfg(windows)]
mod about;
pub mod dotenv;
#[cfg(windows)]
pub mod keys;
pub mod log;
pub mod place;

use std::path::PathBuf;
use std::{env, fmt, fs, io};

#[cfg(windows)]
pub use about::{feedback_page, limit_memory, setup};
use dotenv::is_space;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const PAGE: &str = "https://github.com/Pedrowtst/LightTravel";

// Files, so that nobody finds them among the things that they may set.
const MAY_HEAR: &str = "microphone-allowed";
const TALKS: &str = "talks";

/// Everything that can be set. .env.example explains those that people may want to change.
#[derive(Clone, PartialEq)]
pub struct Settings {
    pub data: PathBuf,
    pub gemini_key: String,
    pub claude_key: String,
    /// What thinks for LightTravel's own assistant, what writes down what the person says to it, and what talks with them.
    pub brain_model: String,
    pub ears_model: String,
    pub talk_model: String,
    /// How long it thinks before it does something: minimal, low, medium or high.
    pub thinking: String,
    /// What thinks about requests that are too hard for a glance, and for how long: low, medium, high, or off for never. Without
    /// a name, it is the same model.
    pub deep_model: String,
    pub deep_thinking: String,
    /// Decides fast while a reflex runs. With an address, any OpenAI-style model works.
    pub quick_model: String,
    pub quick_url: String,
    pub quick_key: String,
    pub voice: String,
    pub echo_suppression: bool,
    /// Look once a day whether there is a newer version.
    pub updates: bool,
    pub overlay: bool,
    pub text_only: bool,
    pub voice_start: bool,
    /// Write down what they ask and what comes of it, so that somebody can find out what went wrong.
    pub record: bool,
    /// The person has allowed the microphone.
    pub may_hear: bool,
    /// It answers aloud. Otherwise it writes.
    pub talks: bool,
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
        let mut settings = Settings::read(&String::from_utf8_lossy(&file), outside);
        #[cfg(windows)]
        settings.take_kept_keys();
        let keys = [&settings.gemini_key, &settings.claude_key, &settings.quick_key];
        keys.into_iter().for_each(|key| log::keep_out(key));
        let is_there = |name: &str| settings.data.join(name).is_file();
        let (may_hear, talks) = (is_there(MAY_HEAR), is_there(TALKS));
        Settings { browser: browser(settings.browser), may_hear, talks, ..settings }
    }

    /// The keys that the person has given LightTravel itself. Whoever starts it with GEMINI_API_KEY set to nothing wants none
    /// at all.
    #[cfg(windows)]
    fn take_kept_keys(&mut self) {
        if env::var_os("GEMINI_API_KEY").is_some_and(|key| key.is_empty()) {
            return;
        }
        for (key, service) in [(&mut self.gemini_key, keys::GEMINI), (&mut self.claude_key, keys::CLAUDE)] {
            let kept = keys::read(service);
            if !kept.is_empty() {
                *key = kept;
            }
        }
    }

    /// Whether there is anything that can think for LightTravel's own assistant.
    pub fn has_a_key(&self) -> bool {
        !self.gemini_key.is_empty() || !self.claude_key.is_empty()
    }

    /// From now on, also after a new start. Only an answer of the person may lead here.
    pub fn allow_to_hear(&mut self) -> io::Result<()> {
        self.may_hear = true;
        fs::write(self.data.join(MAY_HEAR), "The person has allowed LightTravel to use the microphone.\r\n")
    }

    /// From now on it talks, or it writes, also after a new start.
    pub fn set_talks(&mut self, talks: bool) -> io::Result<()> {
        self.talks = talks;
        let file = self.data.join(TALKS);
        if talks {
            return fs::write(file, "LightTravel answers aloud. Without this file it writes.\r\n");
        }
        fs::remove_file(file).or_else(|why| if why.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(why) })
    }

    /// text: what the file .env says. outside: the environment, which counts more.
    pub fn read(text: &str, outside: impl Fn(&str) -> Option<String>) -> Settings {
        let file = dotenv::read(text, &outside);
        // Windows does not care about capitals in these names.
        let in_file = |name: &str| {
            file.iter().find_map(|(other, value)| value.clone().filter(|_| other.eq_ignore_ascii_case(name)))
        };
        let of = |name: &str| outside(name).or_else(|| in_file(name));
        // Files from before the product was called LightTravel still work.
        let set = |name: &str| {
            let begins = ["LIGHTTRAVEL", "LIGHTSUIT", "NOCA_LIVE", "NOCA"];
            begins.iter().find_map(|before| of(&format!("{before}_{name}")))
        };
        let word = |name: &str, default: &str| strip(&set(name).unwrap_or(default.into())).to_owned();
        let filled =
            |name: &str, default: &str| Some(word(name, default)).filter(|w| !w.is_empty()).unwrap_or(default.into());
        let yes = |name: &str, default: bool| match set(name) {
            Some(raw) if !raw.is_empty() => ["1", "true", "yes", "on"].contains(&strip(&raw).to_lowercase().as_str()),
            _ => default,
        };
        Settings {
            data: place::data(),
            gemini_key: strip(&of("GEMINI_API_KEY").unwrap_or_default()).into(),
            claude_key: word("CLAUDE_KEY", ""),
            brain_model: filled("BRAIN_MODEL", "claude-sonnet-5-6"),
            ears_model: filled("EARS_MODEL", "gemini-transcribe-live-1"),
            talk_model: filled("TALK_MODEL", "gemini-live-1"),
            thinking: word("THINKING_LEVEL", "minimal").to_lowercase(),
            deep_model: word("DEEP_MODEL", ""),
            deep_thinking: filled("DEEP_THINKING", "high").to_lowercase(),
            quick_model: filled("QUICK_MODEL", "gemini-decision-2"),
            quick_url: word("QUICK_URL", ""),
            quick_key: word("QUICK_KEY", ""),
            voice: filled("VOICE", "Aoede"),
            echo_suppression: yes("ECHO_SUPPRESSION", true),
            updates: yes("UPDATES", true),
            overlay: yes("OVERLAY", true),
            text_only: yes("TEXT_ONLY", false),
            voice_start: yes("VOICE_START", false),
            record: yes("RECORD", false),
            may_hear: false,
            talks: false,
            browser: Some(strip(&of("BROWSER_EXECUTABLE_PATH").unwrap_or_default()).into()),
        }
    }
}

fn strip(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// The one that somebody has chosen, or one that LightTravel knows.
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
            ("NOCA_LIVE_VOICE", "Oldest"),
            ("NOCA_QUICK_MODEL", "old-quick"),
            ("LIGHTSUIT_VOICE", "Old"),
            ("LIGHTSUIT_EARS_MODEL", "old-ears"),
            ("LIGHTTRAVEL_VOICE", "New"),
        ];
        let outside = |name: &str| set.iter().find(|(other, _)| *other == name).map(|(_, value)| value.to_string());
        let settings = Settings::read("", outside);
        let said = (&*settings.voice, &*settings.ears_model, &*settings.quick_model);
        assert_eq!(said, ("New", "old-ears", "old-quick"));
    }

    #[test]
    fn an_old_setting_does_not_keep_it_from_thinking() {
        let settings = Settings::read("NOCA_LIVE_THINKING_LEVEL=minimal\n", |_| None);
        assert_eq!((&*settings.thinking, &*settings.deep_thinking, &*settings.deep_model), ("minimal", "high", ""));
        let settings =
            Settings::read("LIGHTTRAVEL_DEEP_THINKING=Off\nLIGHTTRAVEL_DEEP_MODEL=claude-sonnet-5-6", |_| None);
        assert_eq!((&*settings.deep_thinking, &*settings.deep_model), ("off", "claude-sonnet-5-6"));
    }

    #[test]
    fn whether_it_talks_stays_that_way() {
        let data = env::temp_dir().join(format!("lighttravel-talks-{}", std::process::id()));
        fs::create_dir_all(&data).unwrap();
        let (mut settings, file) = (Settings { data: data.clone(), ..Settings::default() }, data.join(TALKS));
        for talks in [false, true, true, false, false] {
            settings.set_talks(talks).unwrap();
            assert_eq!((settings.talks, file.is_file()), (talks, talks));
        }
        fs::remove_dir_all(data).unwrap();
    }
}
