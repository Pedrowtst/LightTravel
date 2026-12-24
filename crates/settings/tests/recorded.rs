// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Files with settings, and what comes of each. Version 0.5 (commit c815b32) wrote it down. What only its assistant could
//! be told is left out.

use lighttravel_settings::{Settings, dotenv};
use serde_json::{Value, json};

fn cases() -> Vec<Value> {
    serde_json::from_str(include_str!("expected/settings.json")).unwrap()
}

#[test]
fn a_file_says_the_same() {
    let outside = |name: &str| match name {
        "A" => Some("from outside".to_owned()),
        "EMPTY" => Some(String::new()),
        _ => None,
    };
    for case in cases().iter().filter(|case| case["says"].is_array()) {
        assert_eq!(json!(dotenv::read(case["text"].as_str().unwrap(), outside)), case["says"], "{case}");
    }
}

#[test]
fn the_settings_are_the_same() {
    for case in cases().iter().filter(|case| case["are"].is_object()) {
        let outside = |name: &str| case["outside"][name].as_str().map(str::to_owned);
        let settings = Settings::read(case["text"].as_str().unwrap(), outside);
        let (mut all, plain) = (as_json(&settings), as_json(&Settings::default()));
        let (all, plain) = (all.as_object_mut().unwrap(), plain.as_object().unwrap());
        all.retain(|name, value| plain[name] != *value);
        assert_eq!(json!(all), case["are"], "{case}");
    }
}

fn as_json(s: &Settings) -> Value {
    json!({
        "quick_model": s.quick_model, "quick_url": s.quick_url, "quick_key": s.quick_key, "gemini_key": s.gemini_key,
        "voice": s.voice, "thinking": s.thinking, "echo_suppression": s.echo_suppression, "updates": s.updates,
        "overlay": s.overlay, "text_only": s.text_only, "voice_start": s.voice_start,
    })
}
