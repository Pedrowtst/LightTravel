// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What LightTravel and its bar say to each other. As a program of its own, each is a line of JSON.

use serde::{Deserialize, Serialize};

/// What the rest of LightTravel tells the bar.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    Status {
        #[serde(default = "listening")]
        state: String,
        #[serde(default)]
        detail: String,
    },
    MicState {
        #[serde(default)]
        active: bool,
    },
    /// Whether the assistant answers aloud, or writes.
    Talks {
        on: bool,
    },
    AudioLevel {
        #[serde(default)]
        level: f64,
    },
    /// The person wants to type now, so take the keyboard.
    Focus,
    AssistantChunk {
        #[serde(default)]
        text: String,
    },
    AssistantDone,
    ClearAnswer,
    ApprovalRequest {
        id: String,
        #[serde(default)]
        summary: String,
        #[serde(default)]
        detail: String,
    },
    ApprovalClear {
        #[serde(default)]
        id: String,
    },
    /// Show an action where it happens, in physical pixels.
    Act {
        kind: Kind,
        x: Option<f64>,
        y: Option<f64>,
        w: f64,
        h: f64,
        press: bool,
        glide: f64,
    },
    /// Nothing to touch any more: the light flows back into the bar.
    Rest,
    Drive(Drive),
    Apps {
        apps: Vec<App>,
        note: String,
    },
    News {
        state: News,
        version: String,
        note: String,
    },
    /// From a bar that only shows other AIs at work to one that the person can talk to.
    Assistant,
    /// This AI app waits for what the person says next. Without a name, nobody does.
    Listens {
        #[serde(default)]
        who: String,
    },
    Draw {
        items: Vec<Item>,
        seconds: f64,
        replace: bool,
    },
    ClearAnnotations,
    /// How full the screen is, in 96 by 54 cells, so that notes find free room.
    Density {
        map: String,
    },
    Quit,
}

fn listening() -> String {
    "LISTENING".to_owned()
}

/// What an action looks like.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Point,
    Type,
    Up,
    Down,
}

/// What an AI is doing with the computer right now.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Drive {
    pub who: String,
    pub title: String, // what it is about, in a few words. Without one, the name stands there
    pub state: State,
    pub steps: Vec<String>,
    pub at: usize,
    pub question: String,
    pub detail: String,
    pub id: String,
    pub hidden: bool,       // the person cannot see the window it works in
    pub programs: Vec<u32>, // may have the bar over them in full screen
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum State {
    #[default]
    #[serde(rename = "")]
    Nobody,
    Working,
    Ask,
    Review,
    Paused,
    Done,
}

/// One AI app in the list of them.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct App {
    pub key: String,
    pub name: String,
    pub on: bool,
}

/// What there can be to say about updates.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum News {
    New,
    Source,
    Busy,
    Wait,
    Done,
    #[default]
    Same,
    Trouble,
}

/// Something to draw on the screen, which is 1000 wide and 1000 high here.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub struct Item {
    pub shape: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub points: Vec<Point>,
    pub text: String,
    pub color: String,
}

impl Default for Item {
    fn default() -> Item {
        let (shape, text, color) = ("text".to_owned(), String::new(), String::new());
        Item { shape, x: 500.0, y: 500.0, w: 65.0, h: 50.0, points: vec![], text, color }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// What the bar tells the rest of LightTravel, most of it because the person pressed something.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    Ready {
        screen_w: i32,
        screen_h: i32,
        dpr: f64,
    },
    ToggleMic,
    /// From writing to talking, or back.
    ToggleTalk,
    UserText {
        text: String,
    },
    StopAction,
    ApprovalResponse {
        id: String,
        approved: bool,
    },
    DriveAnswer {
        id: String,
        answer: Answer,
    },
    DriveStop,
    DriveResume,
    DriveShow,
    AppsOpen,
    AppConnect {
        key: String,
    },
    AppDisconnect {
        key: String,
    },
    Key {
        value: String,
    },
    KeyPage,
    UpdateLook,
    UpdateNow,
    UpdatePage,
    FeedbackPage,
    /// The person has closed the bar while an AI app waited for them there.
    Away,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Allow,
    Always,
    Deny,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> Command {
        serde_json::from_str(line).unwrap()
    }

    #[test]
    fn it_reads_commands() {
        assert_eq!(
            read(r#"{"cmd": "status", "state": "READY", "detail": ""}"#),
            Command::Status { state: "READY".into(), detail: "".into() }
        );
        assert_eq!(read(r#"{"cmd": "status"}"#), Command::Status { state: "LISTENING".into(), detail: "".into() });
        let act =
            r#"{"cmd": "act", "kind": "type", "press": false, "glide": 0.12, "x": null, "y": null, "w": 0.0, "h": 0}"#;
        assert_eq!(
            read(act),
            Command::Act { kind: Kind::Type, x: None, y: None, w: 0.0, h: 0.0, press: false, glide: 0.12 }
        );
        let over = r#"{"cmd": "drive", "who": "", "state": "", "steps": [], "at": 0, "question": "", "detail": "", "id": "", "hidden": false, "programs": []}"#;
        assert_eq!(read(over), Command::Drive(Drive::default()));
        let Command::Draw { items, .. } = read(
            r#"{"cmd": "draw", "items": [{"shape": "circle", "x": 3, "y": 5.5, "target": "Save"}], "seconds": 14, "replace": true}"#,
        ) else {
            panic!()
        };
        assert_eq!((items[0].w, items[0].h, items[0].y), (65.0, 50.0, 5.5));
        assert!(serde_json::from_str::<Command>(r#"{"cmd": "dance"}"#).is_err());
    }

    #[test]
    fn it_writes_events() {
        let line = |event: &Event| serde_json::to_string(event).unwrap();
        assert_eq!(
            line(&Event::Ready { screen_w: 1536, screen_h: 864, dpr: 1.25 }),
            r#"{"event":"ready","screen_w":1536,"screen_h":864,"dpr":1.25}"#
        );
        assert_eq!(
            line(&Event::DriveAnswer { id: "7".into(), answer: Answer::Always }),
            r#"{"event":"drive_answer","id":"7","answer":"always"}"#
        );
        assert_eq!(
            line(&Event::UserText { text: "Olá “ação”".into() }),
            r#"{"event":"user_text","text":"Olá “ação”"}"#
        );
        assert_eq!(line(&Event::Close), r#"{"event":"close"}"#);
    }
}
