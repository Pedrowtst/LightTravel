// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What goes over the web socket to Gemini Live and back, just as Google's own library for Python sends it.

use lightsuit_settings::Settings;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::dialogue::INSTRUCTIONS;
use crate::offers::offers;

pub const GOOGLE: &str = "wss://generativelanguage.googleapis.com";
pub const PATH: &str = "/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent";

/// The first message. The handle is that of the session that this one goes on with.
pub fn setup(settings: &Settings, handle: Option<&str>) -> String {
    let model = &settings.live_model;
    let whole_name = model.starts_with("models/") || model.starts_with("tunedModels/");
    let resolution = match settings.media_resolution.as_str() {
        known @ ("LOW" | "HIGH") => known,
        _ => "MEDIUM",
    };
    let mut how = json!({
        "responseModalities": ["AUDIO"],
        "mediaResolution": format!("MEDIA_RESOLUTION_{resolution}"),
    });
    if !settings.voice.is_empty() {
        how["speechConfig"] = json!({"voice_config": {"prebuilt_voice_config": {"voice_name": settings.voice}}});
    }
    if ["minimal", "low", "medium", "high"].contains(&settings.thinking.as_str()) {
        how["thinkingConfig"] = json!({"thinking_level": settings.thinking.to_uppercase()});
    }
    let mut setup = json!({
        "model": if whole_name { model.clone() } else { format!("models/{model}") },
        "generationConfig": how,
        "systemInstruction": {"parts": [{"text": INSTRUCTIONS}]},
        "tools": [{"functionDeclarations": offers(&settings.thinking)}],
        "sessionResumption": handle.map_or(json!({}), |handle| json!({"handle": handle})),
        "inputAudioTranscription": {},
        "outputAudioTranscription": {},
        "realtimeInputConfig": {
            "automatic_activity_detection": {
                "disabled": false,
                "start_of_speech_sensitivity": "START_SENSITIVITY_LOW",
                "end_of_speech_sensitivity": "END_SENSITIVITY_LOW",
                "prefix_padding_ms": 140,
                "silence_duration_ms": 320,
            },
            "activity_handling": "START_OF_ACTIVITY_INTERRUPTS",
            "turn_coverage": "TURN_INCLUDES_AUDIO_ACTIVITY_AND_ALL_VIDEO",
        },
        "contextWindowCompression": {"trigger_tokens": 28_000, "sliding_window": {"target_tokens": 12_000}},
    });
    if settings.proactive_video {
        setup["proactivity"] = json!({"proactive_video": true});
    }
    json!({"setup": setup}).to_string()
}

pub fn video(jpeg: &[u8]) -> String {
    media("video", jpeg, "image/jpeg")
}

pub fn audio(sound: &[u8]) -> String {
    media("audio", sound, "audio/pcm;rate=16000")
}

/// Put together by hand, because it is large and comes often.
fn media(name: &str, data: &[u8], kind: &str) -> String {
    format!(r#"{{"realtime_input": {{"{name}": {{"data": "{}", "mime_type": "{kind}"}}}}}}"#, base64(data))
}

pub fn audio_end() -> String {
    json!({"realtime_input": {"audioStreamEnd": true}}).to_string()
}

pub fn text(text: &str) -> String {
    json!({"realtime_input": {"text": text}}).to_string()
}

pub fn result(id: &str, name: &str, result: &Value) -> String {
    json!({"tool_response": {"functionResponses": [{"id": id, "name": name, "response": result}]}}).to_string()
}

/// What the model says. Everything can be missing.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Message {
    pub server_content: Option<Content>,
    pub tool_call: Option<Calls>,
    pub tool_call_cancellation: Option<Cancelled>,
    pub go_away: Option<GoAway>,
    pub session_resumption_update: Option<Resumption>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Content {
    pub model_turn: Option<Parts>,
    pub turn_complete: Option<bool>,
    pub interrupted: Option<bool>,
    pub input_transcription: Option<Transcription>,
    pub output_transcription: Option<Transcription>,
    pub interaction_status: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Parts {
    pub parts: Option<Vec<Part>>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Part {
    pub text: Option<String>,
    pub thought: Option<bool>,
    pub inline_data: Option<Blob>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Blob {
    pub data: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Transcription {
    pub text: Option<String>,
    pub finished: Option<bool>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Calls {
    pub function_calls: Option<Vec<Call>>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Call {
    pub id: Option<String>,
    pub name: Option<String>,
    pub args: Option<Value>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Cancelled {
    pub ids: Option<Vec<String>>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GoAway {
    pub time_left: Option<String>,
}

impl GoAway {
    pub fn seconds(&self) -> f64 {
        let text = self.time_left.as_deref().unwrap_or_default().trim_start_matches(|c: char| !c.is_ascii_digit());
        let number = text.split(|c: char| !c.is_ascii_digit() && c != '.').next().unwrap_or_default();
        number.trim_end_matches('.').parse().unwrap_or(15.0)
    }
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Resumption {
    pub new_handle: Option<String>,
    pub resumable: Option<bool>,
}

/// What Python makes of a message of a kind that Google's library does not know, because it trips over that.
pub const STRANGE: &str = "TypeError";

/// An error is the words that Google's library would have for it, because what happens next depends on them.
pub fn read(message: &[u8]) -> Result<Message, String> {
    const KNOWN: [&str; 9] = [
        "setupComplete",
        "serverContent",
        "toolCall",
        "toolCallCancellation",
        "usageMetadata",
        "goAway",
        "sessionResumptionUpdate",
        "voiceActivityDetectionSignal",
        "voiceActivity",
    ];
    let failed = |_| "Failed to parse response".to_owned();
    let said: Value = serde_json::from_slice(message).map_err(failed)?;
    let error = if said["error"].is_object() { &said["error"] } else { &said };
    if said != json!({}) && KNOWN.iter().all(|name| said[name].is_null()) {
        let (code, status) = (&error["code"], error["status"].as_str().unwrap_or("None"));
        let is_strange = code.is_null() && !said["error"].is_object();
        return Err(if is_strange { STRANGE.into() } else { format!("{code} {status}. {error}") });
    }
    serde_json::from_value(said).map_err(failed)
}

const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// In the letters that are also right in an address, as Google's library sends it.
pub fn base64(data: &[u8]) -> String {
    let mut text = String::with_capacity(data.len().div_ceil(3) * 4);
    for part in data.chunks(3) {
        let bits = part.iter().enumerate().fold(0, |bits, (i, byte)| bits | (*byte as usize) << (16 - 8 * i));
        text.extend((0..4).map(|i| if i <= part.len() { SIGNS[bits >> (18 - 6 * i) & 63] as char } else { '=' }));
    }
    text
}

/// The bytes in a text, in either kind of letters.
pub fn from_base64(text: &str) -> Vec<u8> {
    let (mut data, mut bits, mut count) = (Vec::with_capacity(text.len() / 4 * 3), 0u32, 0);
    for sign in text.bytes().map(|sign| {
        if sign == b'+' {
            b'-'
        } else if sign == b'/' {
            b'_'
        } else {
            sign
        }
    }) {
        let Some(value) = SIGNS.iter().position(|known| *known == sign) else { continue };
        (bits, count) = (bits << 6 | value as u32, count + 6);
        if count >= 8 {
            count -= 8;
            data.push((bits >> count) as u8);
        }
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_as_text_and_back() {
        for size in 0..50 {
            let data: Vec<u8> = (0..size).map(|i| (i * 37 + 200) as u8).collect();
            assert_eq!(from_base64(&base64(&data)), data);
        }
        assert_eq!(base64(b"\xff\xd8jpeg"), "_9hqcGVn");
        assert_eq!((base64(b"a"), base64(b"ab")), ("YQ==".into(), "YWI=".into()));
        assert_eq!(from_base64("/9hqcGVn"), from_base64("_9hqcGVn"));
    }

    #[test]
    fn how_long_is_left() {
        let seconds = |text: &str| GoAway { time_left: Some(text.to_owned()) }.seconds();
        assert_eq!((seconds("50s"), seconds("7.5s"), seconds("soon"), seconds("3.s")), (50.0, 7.5, 15.0, 3.0));
        assert_eq!(GoAway::default().seconds(), 15.0);
    }

    #[test]
    fn what_is_no_message_is_an_error_with_its_number() {
        let error = |text: &str| read(text.as_bytes()).map(|_| ()).unwrap_err();
        let busy = r#"{"code": 429, "message": "Slow down", "status": "RESOURCE_EXHAUSTED"}"#;
        assert!(error(busy).starts_with("429 RESOURCE_EXHAUSTED. {"), "{}", error(busy));
        assert_eq!(error(&format!("{{\"error\": {busy}}}")), error(busy));
        assert_eq!(error(r#"{"error": {"message": "Oh"}}"#), r#"null None. {"message":"Oh"}"#);
        assert_eq!(error(r#"{"somethingNew": {}}"#), STRANGE);
        assert_eq!(error("what?"), "Failed to parse response");
        assert!(read(b"{}").is_ok() && read(br#"{"usageMetadata": {"totalTokenCount": 5}}"#).is_ok());
    }
}
