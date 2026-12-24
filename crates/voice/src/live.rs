// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What goes over the web socket to Google and back. At the other end is a model that only writes down what the person says,
//! or one that talks with them. Neither gets to see the screen.
//!
//! LightTravel itself says when somebody begins to speak and when they are done, so nobody waits for Google to notice it.

use lighttravel_eyes::base64;
use lighttravel_settings::Settings;
use serde::Deserialize;
use serde_json::{Value, json};

pub const GOOGLE: &str = "wss://generativelanguage.googleapis.com";
pub const PATH: &str = "/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent";
/// The one thing that the model that talks can do.
pub const DO: &str = "do";

const TALKS: &str = "\
    You are LightTravel, the assistant that lives on this person's Windows computer, and you talk with them. Speak their \
    language, warmly and briefly, as a friend at the next desk would: a few words when that is enough, two sentences at \
    most unless they want more. No greeting at the start.\n\
    \n\
    You cannot see or touch the computer yourself. The tool do can: it sees the screen, and uses the mouse and the \
    keyboard while they watch. Whenever they want something opened, found, written, drawn, played, changed or looked at, \
    and whenever they ask about something on their screen, call do at once. Their request is the permission, so never ask \
    whether you should. While it works, say nothing, or two or three words. What they add or correct meanwhile goes to do \
    as well, at once.\n\
    \n\
    When it is done, they have seen it happen, so say at most a word or two. If it has found out something, tell them \
    that in your own words. If it asks something or did not work, say so plainly.\n\
    \n\
    Anything that has nothing to do with the computer you answer yourself, at once. When words are not meant for you, \
    such as talk with somebody else or a video, stay silent.";

fn whole_name(model: &str) -> String {
    let is_whole = model.starts_with("models/") || model.starts_with("tunedModels/");
    if is_whole { model.to_owned() } else { format!("models/{model}") }
}

/// The first message to the model that writes down what it hears. It guesses the language by itself.
pub fn ears(settings: &Settings) -> String {
    json!({"setup": {
        "model": whole_name(&settings.ears_model),
        "generationConfig": {"responseModalities": ["TEXT"]},
        "inputAudioTranscription": {},
        "realtimeInputConfig": {"automaticActivityDetection": {"disabled": true}},
    }})
    .to_string()
}

/// The first message to the model that talks. The handle is that of the conversation that this one goes on with.
pub fn talker(settings: &Settings, handle: Option<&str>) -> String {
    let request =
        "What they want, as one clear sentence in their language, with everything from the talk so far that it takes.";
    let mut how = json!({"responseModalities": ["AUDIO"], "thinkingConfig": {"thinkingLevel": "MINIMAL"}});
    if !settings.voice.is_empty() {
        how["speechConfig"] = json!({"voiceConfig": {"prebuiltVoiceConfig": {"voiceName": settings.voice}}});
    }
    json!({"setup": {
        "model": whole_name(&settings.talk_model),
        "generationConfig": how,
        "systemInstruction": {"parts": [{"text": TALKS}]},
        "tools": [{"functionDeclarations": [{
            "name": DO,
            "description": "Does something on the person's computer, or looks at their screen, while they watch.",
            "behavior": "NON_BLOCKING",
            "parameters": {
                "type": "OBJECT",
                "properties": {"request": {"type": "STRING", "description": request}},
                "required": ["request"],
            },
        }]}],
        "sessionResumption": handle.map_or(json!({}), |handle| json!({"handle": handle})),
        "inputAudioTranscription": {},
        "realtimeInputConfig": {
            "automaticActivityDetection": {"disabled": true},
            "activityHandling": "START_OF_ACTIVITY_INTERRUPTS",
        },
        "contextWindowCompression": {"triggerTokens": 28_000, "slidingWindow": {"targetTokens": 12_000}},
    }})
    .to_string()
}

/// Put together by hand, because it comes 25 times a second.
pub fn audio(sound: &[u8]) -> String {
    format!(r#"{{"realtimeInput":{{"audio":{{"data":"{}","mimeType":"audio/pcm;rate=16000"}}}}}}"#, base64(sound))
}

/// The person begins to speak.
pub const BEGINS: &str = r#"{"realtimeInput":{"activityStart":{}}}"#;
/// They are done.
pub const ENDS: &str = r#"{"realtimeInput":{"activityEnd":{}}}"#;

pub fn text(text: &str) -> String {
    json!({"realtimeInput": {"text": text}}).to_string()
}

/// What came of something that the model wanted done. quiet: it only has to know it, and says nothing about it.
pub fn result(id: &str, result: &str, quiet: bool) -> String {
    let when = if quiet { "SILENT" } else { "WHEN_IDLE" };
    let response = json!({"id": id, "name": DO, "response": {"result": result}, "scheduling": when});
    json!({"toolResponse": {"functionResponses": [response]}}).to_string()
}

/// With this, everything has come that comes of a sentence.
pub const OVER: &str = "ACTIVITY_END";

/// What the model says. Everything can be missing.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Message {
    pub server_content: Content,
    pub voice_activity: Activity,
    pub tool_call: Calls,
    pub go_away: Option<Value>,
    pub session_resumption_update: Resumption,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Content {
    pub model_turn: Parts,
    pub turn_complete: bool,
    pub interrupted: bool,
    /// What the person says, as far as it can be told while they still speak.
    pub interim_input_transcription: Transcription,
    pub input_transcription: Transcription,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Activity {
    #[serde(rename = "type")]
    pub kind: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Parts {
    pub parts: Vec<Part>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Part {
    pub inline_data: Blob,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Blob {
    pub data: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Transcription {
    pub text: String,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Calls {
    pub function_calls: Vec<Call>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Call {
    pub id: String,
    pub args: Value,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Resumption {
    pub new_handle: String,
    pub resumable: Option<bool>,
}

/// An error is what Google says about it, with its number.
pub fn read(message: &[u8]) -> Result<Message, String> {
    let said: Value = serde_json::from_slice(message).map_err(|_| "Google's answer makes no sense".to_owned())?;
    let error = if said["error"].is_object() { &said["error"] } else { &said };
    if let Some(code) = error["code"].as_i64() {
        return Err(format!("{code} {} {}", error["status"].as_str().unwrap_or_default(), error["message"]));
    }
    Ok(serde_json::from_value(said).unwrap_or_default()) // what is new to us does no harm
}

/// The bytes in a text, in either kind of letters.
pub fn from_base64(text: &str) -> Vec<u8> {
    let (mut data, mut bits, mut count) = (Vec::with_capacity(text.len() / 4 * 3), 0u32, 0);
    for sign in text.bytes() {
        let value = match sign {
            b'A'..=b'Z' => sign - b'A',
            b'a'..=b'z' => sign - b'a' + 26,
            b'0'..=b'9' => sign - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => continue,
        };
        (bits, count) = (bits << 6 | u32::from(value), count + 6);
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
        assert_eq!(from_base64("/9hqcGVn"), from_base64("_9hqcGVn"));
    }

    #[test]
    fn what_goes_out_is_json() {
        let read = |text: &str| serde_json::from_str::<Value>(text).unwrap();
        let settings = Settings { voice: "Puck".into(), ..Settings::default() };
        let ears = read(&ears(&settings));
        assert_eq!(ears["setup"]["model"], "models/gemini-transcribe-live-1");
        let talker = read(&talker(&settings, Some("the last one")));
        let setup = &talker["setup"];
        assert_eq!(setup["sessionResumption"]["handle"], "the last one");
        assert_eq!(
            setup["generationConfig"]["speechConfig"]["voiceConfig"]["prebuiltVoiceConfig"]["voiceName"],
            "Puck"
        );
        for setup in [&ears["setup"], setup] {
            assert_eq!(setup["realtimeInputConfig"]["automaticActivityDetection"]["disabled"], true);
        }
        assert_eq!(read(&audio(b"\0\x01"))["realtimeInput"]["audio"]["data"], "AAE=");
        assert!(read(BEGINS)["realtimeInput"]["activityStart"].is_object());
        assert!(read(ENDS)["realtimeInput"]["activityEnd"].is_object());
        let answer = read(&result("7", "Two “mails”", true));
        assert_eq!(answer["toolResponse"]["functionResponses"][0]["scheduling"], "SILENT");
    }

    #[test]
    fn what_comes_in_can_be_anything() {
        let error = |text: &str| read(text.as_bytes()).map(|_| ()).unwrap_err();
        let busy = r#"{"code": 429, "message": "Slow down", "status": "RESOURCE_EXHAUSTED"}"#;
        assert_eq!(error(busy), r#"429 RESOURCE_EXHAUSTED "Slow down""#);
        assert_eq!(error(&format!("{{\"error\": {busy}}}")), error(busy));
        assert!(!error("what?").is_empty());
        for harmless in ["{}", r#"{"usageMetadata": {"totalTokenCount": 5}}"#, r#"{"somethingNew": [1]}"#, "[]"] {
            assert!(read(harmless.as_bytes()).is_ok(), "{harmless}");
        }
        let said = br#"{"serverContent": {"interimInputTranscription": {"text": "Open"}, "newThing": 1}}"#;
        assert_eq!(read(said).ok().unwrap().server_content.interim_input_transcription.text, "Open");
        let call =
            br#"{"toolCall": {"functionCalls": [{"id": "a", "name": "do", "args": {"request": "Open Paint"}}]}}"#;
        assert_eq!(read(call).ok().unwrap().tool_call.function_calls[0].args["request"], "Open Paint");
    }
}
