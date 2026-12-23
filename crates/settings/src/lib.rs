// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What a person can set, and where everything of Lightsuit lies. From config.py, place.py, about.py and the part of
//! guard.py about memory.

use std::path::PathBuf;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The names, the defaults and the limits are those of config.py, also the old names of the settings.
#[derive(Clone, Debug, Default)]
pub struct Settings {
    pub data: PathBuf,
    pub gemini_key: String,
    pub live_model: String,
    pub grounding_model: String,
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
    pub approval_mode: String,
    pub updates: bool,
    pub overlay: bool,
    pub text_only: bool,
    pub voice_start: bool,
    pub browser: Option<PathBuf>,
}

impl Settings {
    pub fn load() -> Settings {
        todo!()
    }
}

/// Where Lightsuit is, and where it keeps what belongs to the person.
pub mod place {
    use std::path::PathBuf;

    pub fn program() -> PathBuf {
        todo!()
    }
    pub fn is_installed() -> bool {
        todo!()
    }
    pub fn home() -> PathBuf {
        todo!()
    }
    pub fn data() -> PathBuf {
        todo!()
    }
    /// One of Lightsuit's own programs, under an address that stays right after an update. program() in Python.
    pub fn own(_name: &str) -> PathBuf {
        todo!()
    }
}

/// This computer in a few lines, for a report, without anything personal.
pub fn setup(_settings: &Settings) -> String {
    todo!()
}
pub fn feedback_page(_settings: &Settings) -> String {
    todo!()
}
/// Whatever asks for more than that fails, and not the whole computer. Apps that Lightsuit opens are free.
pub fn limit_memory() {
    todo!()
}
