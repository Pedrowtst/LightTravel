// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Which AI did what kind of step, when, and whether it worked. It stays on this computer. The same database as in Python.
//!
//! Never what was typed, clicked or seen: only the names of the fields are kept.

use std::path::Path;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use lightsuit_settings::{Settings, log};
use serde_json::{Value, json};

use crate::locked;
use crate::sqlite::{Database, Of};
use crate::sys::random;

const TABLES: [&str; 4] = [
    "PRAGMA journal_mode=WAL",
    "PRAGMA synchronous=NORMAL",
    "CREATE TABLE IF NOT EXISTS sessions (
                    session_id TEXT PRIMARY KEY,
                    started_at REAL NOT NULL,
                    ended_at REAL,
                    status TEXT NOT NULL,
                    live_model TEXT,
                    grounding_model TEXT
                )",
    "CREATE TABLE IF NOT EXISTS actions (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    session_id TEXT NOT NULL,
                    started_at REAL NOT NULL,
                    duration_ms REAL,
                    service TEXT NOT NULL,
                    tool_name TEXT NOT NULL,
                    arguments_json TEXT,
                    approved INTEGER NOT NULL DEFAULT 1,
                    status TEXT NOT NULL,
                    error TEXT,
                    FOREIGN KEY (session_id) REFERENCES sessions(session_id)
                )",
];

pub struct Audit(Mutex<Option<Database>>);

impl Audit {
    pub fn open(settings: &Settings) -> Audit {
        Audit::at(&settings.data.join("lightsuit_audit.sqlite3"))
    }

    /// Without a database, start() says so each time, and then nothing is done.
    pub(crate) fn at(path: &Path) -> Audit {
        let opened = Database::open(&path.to_string_lossy()).and_then(|db| {
            TABLES.iter().try_for_each(|sentence| db.run(sentence, &[]).map(drop))?;
            Ok(db)
        });
        Audit(Mutex::new(opened.inspect_err(|why| trouble(why)).ok()))
    }

    #[cfg(test)]
    pub fn lose(&self) {
        *locked(&self.0) = None;
    }

    fn run(&self, sentence: &str, values: &[Of]) -> Option<i64> {
        locked(&self.0).as_ref()?.run(sentence, values).inspect_err(|why| trouble(why)).ok()
    }

    /// Its name comes back.
    pub fn session(&self, live_model: &str, grounding_model: &str) -> String {
        let name: String = random::<6>().unwrap_or_default().iter().map(|byte| format!("{byte:02x}")).collect();
        let name = format!("live-{name}");
        self.run(
            "INSERT INTO sessions (session_id, started_at, status, live_model, grounding_model) VALUES (?, ?, ?, ?, ?)",
            &[Of::Text(&name), now(), Of::Text("running"), Of::Text(live_model), Of::Text(grounding_model)],
        );
        name
    }

    pub fn end(&self, session: &str, status: &str) {
        self.run(
            "UPDATE sessions SET ended_at = ?, status = ? WHERE session_id = ?",
            &[now(), Of::Text(status), Of::Text(session)],
        );
    }

    /// The number of what begins now, for finish(). 0 when it could not be written down.
    pub fn start(&self, session: &str, service: &str, tool: &str, args: &Value) -> i64 {
        let names: Vec<_> = args.as_object().into_iter().flat_map(|args| args.keys()).collect(); // they are sorted already
        // With a space, as Python writes it.
        let fields = format!(
            "{{\"fields\": [{}]}}",
            names.iter().map(|name| json!(name).to_string()).collect::<Vec<_>>().join(", ")
        );
        let added = self.run(
            "INSERT INTO actions (session_id, started_at, service, tool_name, arguments_json, approved, status) \
             VALUES (?, ?, ?, ?, ?, 1, 'running')",
            &[Of::Text(session), now(), Of::Text(service), Of::Text(tool), Of::Text(&fields)],
        );
        added.unwrap_or_default()
    }

    pub fn finish(&self, action: i64, milliseconds: f64, status: &str, approved: bool, error: Option<&str>) {
        self.run(
            "UPDATE actions SET duration_ms = ?, approved = ?, status = ?, error = ? WHERE id = ?",
            &[
                Of::Number(milliseconds),
                Of::Whole(approved.into()),
                Of::Text(status),
                error.map_or(Of::Nothing, Of::Text),
                Of::Whole(action),
            ],
        );
    }
}

fn trouble(why: &str) {
    log::note(&format!("The audit could not be written: {why}"));
}

/// Seconds since 1970, as Python counts them.
fn now() -> Of<'static> {
    Of::Number(SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only the SQLite that Windows has can say whether this is right. Elsewhere something may stand in for it.
    #[test]
    fn it_says_who_did_what_and_never_what_it_was() {
        let folder = std::env::temp_dir().join(format!("lightsuit-audit-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let settings = Settings { data: folder.clone(), ..Settings::default() };
        let audit = Audit::open(&settings);
        let session = audit.session("shared-desktop", "local");
        let first = audit.start(&session, "Claude", "step:type", &json!({"text": "a secret", "do": "type"}));
        let second = audit.start(&session, "Ação", "react", &json!({}));
        audit.finish(first, 12.5, "succeeded", true, None);
        audit.finish(second, 3.0, "failed", false, Some("it was late"));
        audit.end(&session, "completed");
        assert!(session.starts_with("live-") && session.len() == 17, "{session}");
        assert_eq!(second, first + 1);
        let rows = |question: &str| locked(&audit.0).as_ref().unwrap().rows(question);
        let steps = "SELECT session_id, service, tool_name, arguments_json, duration_ms, approved, status, error, started_at > 1.7e9 FROM actions";
        let row = |texts: [&str; 7]| {
            [&[session.as_str()], &texts[..], &["1"]].concat().iter().map(|t| t.to_string()).collect::<Vec<_>>()
        };
        assert_eq!(
            rows(steps),
            [
                row(["Claude", "step:type", "{\"fields\": [\"do\", \"text\"]}", "12.5", "1", "succeeded", ""]),
                row(["Ação", "react", "{\"fields\": []}", "3.0", "0", "failed", "it was late"]),
            ]
        );
        assert_eq!(
            rows("SELECT status, live_model, grounding_model, ended_at >= started_at FROM sessions"),
            [["completed", "shared-desktop", "local", "1"]]
        );
        assert_eq!(rows("PRAGMA journal_mode"), [["wal"]]);
        // Another Lightsuit goes on in the same file, with the next number.
        assert_eq!(Audit::open(&settings).start(&session, "Cursor", "step:click", &json!({})), second + 1);
        drop(audit);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn without_a_database_it_says_so() {
        let audit = Audit::at(Path::new("Z:/no/such/folder/a.sqlite3"));
        assert_eq!(audit.start("s", "Claude", "step:click", &json!({})), 0);
    }
}
