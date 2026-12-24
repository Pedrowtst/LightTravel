// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Connects LightTravel to the AI apps on this computer, and disconnects it again.
//!
//! Each app keeps its own list of tools in a file. LightTravel adds one entry called "lighttravel", keeps a copy of the
//! file as it was, and changes nothing else in it.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use lighttravel_bar::talk::{self, Command, Event};
use lighttravel_settings::place;

use crate::json::{Json, quoted};
use crate::toml::{self, Table, Toml};
use crate::{Bar, Tell, Trouble, sys};

const NAME: &str = "lighttravel";
/// What a person can do as soon as an app is connected.
const THEN: &str = "Then say there: “Work with me through LightTravel.”";
/// Entries with these names are ours. The first one is from before this was called LightTravel.
const OURS: [&str; 2] = ["lightsuit", NAME];
/// What LightTravel itself says in its entry. All else there comes from the person, such as what an AI may always do.
const TOLD: &[&str] = &[
    "type",
    "command",
    "args",
    "env",
    "env_vars",
    "envFile",
    "cwd",
    "url",
    "serverUrl",
    "httpUrl",
    "headers",
    "http_headers",
    "enabled",
    "disabled",
    "startup_timeout_sec",
    "tool_timeout_sec",
];

/// Where apps keep their settings on this computer, and where LightTravel's part for them is.
#[derive(Clone, Debug)]
pub struct Places {
    pub home: PathBuf,
    pub roaming: PathBuf,
    pub local: PathBuf,
    pub codex: PathBuf,
    pub copilot: PathBuf,
    pub claude_code: PathBuf,
    /// Claude Code changes its own settings all the time, so this program has to make a change itself.
    pub claude: Option<PathBuf>,
    pub connector: PathBuf,
}

impl Places {
    pub fn here() -> Places {
        let home = env::home_dir().unwrap_or_default();
        let folder = |name: &str, usual: &str| {
            env::var_os(name).filter(|path| !path.is_empty()).map_or_else(|| home.join(usual), PathBuf::from)
        };
        Places {
            roaming: folder("APPDATA", ""),
            local: folder("LOCALAPPDATA", ""),
            codex: folder("CODEX_HOME", ".codex"),
            copilot: folder("COPILOT_HOME", ".copilot"),
            claude_code: folder("CLAUDE_CONFIG_DIR", ""),
            claude: which("claude"),
            connector: place::own("lighttravel-mcp.exe"),
            home,
        }
    }

    /// The program an app starts: small, and without a window of its own.
    pub fn command(&self) -> Result<String, Trouble> {
        if self.connector.is_file() {
            return Ok(self.connector.display().to_string());
        }
        Err(Trouble::new("LightTravel is not fully installed. Install it again to repair it."))
    }

    /// The AI apps on this computer that can use tools.
    pub fn apps(&self) -> Vec<App> {
        let mut found = vec![];
        let mut add = |key, name, file, under, typed, finish| {
            found.push(App { key, name, file, under, typed, finish, older: None, places: self.clone() });
        };
        let of_claude = "claude_desktop_config.json";
        let mut folders = folders_in(&self.local.join("Claude-Data"), "");
        let packages = folders_in(&self.local.join("Packages"), "Claude_").into_iter();
        folders.extend(packages.map(|package| package.join("LocalCache").join("Roaming").join("Claude")));
        folders.push(self.roaming.join("Claude"));
        folders.retain(|folder| folder.is_dir());
        if let Some(folder) = folders.iter().find(|folder| folder.join(of_claude).is_file()).or(folders.first()) {
            let restart = "Close Claude completely, also beside the clock, and open it again.";
            add("claude", "Claude", folder.join(of_claude), "mcpServers", false, restart);
        }
        if self.codex.is_dir() {
            let restart = "Close ChatGPT completely and open it again.";
            add("chatgpt", "ChatGPT and Codex", self.codex.join("config.toml"), "mcp_servers", false, restart);
        }
        let gemini = self.home.join(".gemini");
        if gemini.join("antigravity").is_dir() {
            let file = gemini.join("config").join("mcp_config.json");
            add("antigravity", "Antigravity", file, "mcpServers", false, "Restart Antigravity if it is open.");
        }
        let cursor = self.home.join(".cursor");
        if cursor.is_dir() {
            add("cursor", "Cursor", cursor.join("mcp.json"), "mcpServers", true, "Restart Cursor if it is open.");
        }
        let studio = self.home.join(".lmstudio").join("mcp.json");
        if studio.is_file() {
            add("lmstudio", "LM Studio", studio, "mcpServers", false, "Restart LM Studio if it is open.");
        }
        if self.claude.is_some() {
            let file = self.claude_code.join(".claude.json");
            add("claude-code", "Claude Code", file, "mcpServers", false, "New sessions have it.");
        }
        // Copilot has a list of its own now, which VS Code reads, too. Before, VS Code had one.
        let code = self.roaming.join("Code").join("User");
        if code.is_dir() || self.copilot.is_dir() {
            let file = self.copilot.join("mcp-config.json");
            add("vscode", "VS Code and Copilot", file, "mcpServers", true, "New chats have it.");
            found.last_mut().unwrap().older = Some((code.join("mcp.json"), "servers"));
        }
        found
    }
}

fn folders_in(folder: &Path, begins: &str) -> Vec<PathBuf> {
    let all = fs::read_dir(folder).into_iter().flatten().flatten();
    all.filter(|entry| entry.file_name().to_string_lossy().starts_with(begins)).map(|entry| entry.path()).collect()
}

/// Looks for a program as Windows does, but never in the folder that one happens to be in.
fn which(name: &str) -> Option<PathBuf> {
    let ends = env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
    let folders: Vec<PathBuf> = env::split_paths(&env::var_os("PATH")?).filter(|folder| folder.is_absolute()).collect();
    let files = folders.iter().flat_map(|folder| ends.split(';').map(move |end| folder.join(format!("{name}{end}"))));
    files.into_iter().find(|file| file.is_file())
}

#[derive(Clone, Debug)]
pub struct App {
    pub key: &'static str,
    pub name: &'static str,
    file: PathBuf,        // the list of tools this app reads
    under: &'static str,  // where in that file the list is
    typed: bool,          // this app wants to be told that the tool is a program
    finish: &'static str, // what is left for the person to do
    /// A list that this app had before, in which we may still be, and where in that one.
    older: Option<(PathBuf, &'static str)>,
    places: Places,
}

impl App {
    fn is_toml(&self) -> bool {
        self.file.extension().is_some_and(|end| end == "toml")
    }

    /// Nothing when there is no such file yet.
    fn text(&self) -> Result<String, Trouble> {
        match fs::read(&self.file).map(String::from_utf8) {
            Ok(Ok(text)) => Ok(text.strip_prefix('\u{feff}').map(str::to_string).unwrap_or(text)),
            Err(no) if no.kind() == ErrorKind::NotFound => Ok(String::new()),
            _ => Err(self.unreadable()),
        }
    }

    fn unreadable(&self) -> Trouble {
        Trouble(format!("LightTravel cannot read {}'s settings, so it changed nothing.", self.name))
    }

    fn read_toml(&self, text: &str) -> Result<Table, Trouble> {
        let all =
            toml::read(text).filter(|all| all.get(self.under).is_none_or(|tools| matches!(tools, Toml::Table(_))));
        all.ok_or_else(|| self.unreadable())
    }

    fn read_json<'a>(&self, text: &'a str) -> Result<Json<'a>, Trouble> {
        let all = Json::read(if text.is_empty() { b"{}" } else { text.as_bytes() });
        let all = all.filter(|all| all.is_object() && all.get(self.under).is_none_or(Json::is_object));
        all.ok_or_else(|| self.unreadable())
    }

    /// What this app starts for the entry with this name, or nothing when there is none.
    fn started(&self, name: &str) -> Result<Option<String>, Trouble> {
        let text = self.text()?;
        if self.is_toml() {
            let Some(Toml::Table(tools)) = self.read_toml(&text)?.remove(self.under) else { return Ok(None) };
            return Ok(match tools.get(name) {
                Some(Toml::Table(entry)) => match entry.get("command") {
                    Some(Toml::Text(command)) => Some(command.clone()),
                    _ => Some(String::new()),
                },
                _ => None,
            });
        }
        let entry = self.read_json(&text)?.get(self.under).and_then(|tools| tools.get(name));
        Ok(entry.map(|entry| entry.get("command").map(Json::text).unwrap_or_default()))
    }

    /// True when the app starts this copy of LightTravel.
    pub fn is_connected(&self) -> bool {
        matches!((self.started(NAME), self.places.command()), (Ok(Some(started)), Ok(command)) if started == command)
    }

    pub fn connect(&self) -> Result<(), Trouble> {
        self.change(Some(&self.places.command()?))
    }

    pub fn disconnect(&self) -> Result<(), Trouble> {
        self.change(None)
    }

    fn change(&self, command: Option<&str>) -> Result<(), Trouble> {
        if self.key == "claude-code" {
            for name in OURS {
                if self.started(name)?.is_some() {
                    self.ask_claude(&["remove", "--scope", "user", name])?;
                }
            }
            return command.map_or(Ok(()), |command| self.ask_claude(&["add", "--scope", "user", NAME, "--", command]));
        }
        if let Some((file, under)) = &self.older {
            let older = App { file: file.clone(), under, older: None, ..self.clone() };
            if older.text().is_ok_and(|text| OURS.iter().any(|name| text.contains(&quoted(name)))) {
                older.change(None)?;
            }
        }
        let text = self.text()?;
        let new = if self.is_toml() { self.new_toml(&text, command)? } else { self.new_json(&text, command)? };
        let used = |_| Trouble(format!("{} is using its settings right now. Close it and try again.", self.name));
        self.write(&new, !text.is_empty()).map_err(used)
    }

    fn new_toml(&self, text: &str, command: Option<&str>) -> Result<String, Trouble> {
        let mut wanted = self.read_toml(text)?;
        let mut new = without_ours(text);
        let Toml::Table(tools) = wanted.entry(self.under.into()).or_insert(Toml::Table(Table::new())) else {
            return Err(self.unreadable());
        };
        let mut entry = Table::new();
        for old in OURS.iter().filter_map(|name| tools.remove(*name)) {
            if let Toml::Table(old) = old {
                entry.extend(old.into_iter().filter(|(name, _)| !TOLD.contains(&name.as_str())));
            }
        }
        if let Some(command) = command {
            let end = if text.contains("\r\n") { "\r\n" } else { "\n" };
            new.truncate(new.trim_end().len());
            new += if new.is_empty() { "" } else { end };
            new += if new.is_empty() { "" } else { end };
            let told = [
                ("command", Toml::Text(command.into())),
                ("startup_timeout_sec", Toml::Word("20".into())),
                ("tool_timeout_sec", Toml::Word("600".into())), // listen waits for the person, see crates/host/src/partner.rs
            ];
            entry.extend(told.map(|(name, value)| (name.into(), value)));
            new += &toml::write(&format!("{}.{NAME}", self.under), &entry, end);
            tools.insert(NAME.into(), Toml::Table(entry));
        }
        // Only what says the same as before, apart from our entry, is written.
        let mut after = toml::read(&new).unwrap_or_default();
        after.entry(self.under.into()).or_insert(Toml::Table(Table::new()));
        if after == wanted {
            return Ok(new);
        }
        Err(Trouble(format!("{}'s settings are written in an unusual way, so LightTravel changed nothing.", self.name)))
    }

    fn new_json(&self, text: &str, command: Option<&str>) -> Result<String, Trouble> {
        let all = self.read_json(text)?;
        let list = all.get(self.under);
        let is_one_of = |name: &str, names: &[&str]| names.iter().any(|known| name == quoted(known));
        let mut tools = list.map(fields).unwrap_or_default();
        tools.retain(|(name, _)| !is_one_of(name, &OURS));
        if let Some(command) = command {
            let mut entry = vec![];
            if self.typed {
                put(&mut entry, quoted("type"), quoted("stdio"));
            }
            put(&mut entry, quoted("command"), quoted(command));
            put(&mut entry, quoted("args"), "[]".into());
            if self.key == "vscode" {
                put(&mut entry, quoted("tools"), "[\"*\"]".into()); // all of them
            }
            let ours = OURS.iter().filter_map(|name| list?.get(name)).filter(|old| old.is_object());
            for (name, value) in ours.flat_map(fields).filter(|(name, _)| !is_one_of(name, TOLD)) {
                put(&mut entry, name, value);
            }
            tools.push((quoted(NAME), object(&entry)));
        }
        let mut all = fields(all);
        put(&mut all, quoted(self.under), object(&tools));
        let mut new = String::new();
        pretty(Json::read(object(&all).as_bytes()).ok_or_else(|| self.unreadable())?, "\n", &mut new);
        Ok(new + "\n")
    }

    fn write(&self, text: &str, keep: bool) -> std::io::Result<()> {
        let file = fs::canonicalize(&self.file).unwrap_or_else(|_| self.file.clone()); // it may be a link to another one
        let beside = |end: &str| {
            let mut name = file.file_name().unwrap_or_default().to_owned();
            name.push(end);
            file.with_file_name(name)
        };
        let part = beside(".lighttravel-new");
        let write = || {
            file.parent().map_or(Ok(()), fs::create_dir_all)?;
            if keep {
                fs::copy(&file, beside(".before-lighttravel"))?;
            }
            fs::write(&part, text)?;
            fs::rename(&part, &file)
        };
        write().inspect_err(|_| {
            let _ = fs::remove_file(&part);
        })
    }

    fn ask_claude(&self, words: &[&str]) -> Result<(), Trouble> {
        let mut claude = sys::quietly(self.places.claude.as_deref().unwrap_or(Path::new("claude")));
        claude.arg("mcp").args(words).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        let said_yes = claude.spawn().is_ok_and(|mut child| {
            let end = Instant::now() + Duration::from_secs(40);
            loop {
                match child.try_wait() {
                    Ok(Some(status)) => return status.success(),
                    Ok(None) if Instant::now() < end => thread::sleep(Duration::from_millis(50)),
                    _ => {
                        let _ = child.kill();
                        return false;
                    }
                }
            }
        });
        if said_yes { Ok(()) } else { Err(Trouble::new("Claude Code did not accept the change.")) }
    }
}

/// Without our entry and everything that the app has put under it, up to the next header. Comments right above that one
/// belong to it, and those at the end of the file to nobody else but the person.
fn without_ours(text: &str) -> String {
    let (mut kept, mut comments, mut ours) = (String::new(), String::new(), false);
    for line in text.split_inclusive('\n') {
        let begin = line.trim_start_matches([' ', '\t']);
        if let Some(header) = begin.strip_prefix('[') {
            ours = is_ours(header);
            let above = std::mem::take(&mut comments);
            kept += if ours { "" } else { &above };
        }
        if !ours {
            kept += line;
        } else if begin.starts_with('#') || begin.trim_end().is_empty() && !comments.is_empty() {
            comments += line;
        } else {
            comments.clear(); // they were about something in our entry
        }
    }
    kept + &comments
}

/// The rest of a header: mcp_servers.lighttravel] or mcp_servers."lightsuit".tools]
fn is_ours(header: &str) -> bool {
    let name = |text: &str, name: &str| {
        let text = text.trim_start();
        let text = text.strip_prefix(['"', '\'']).unwrap_or(text).strip_prefix(name)?;
        Some(text.strip_prefix(['"', '\'']).unwrap_or(text).trim_start().to_string())
    };
    let rest = header.trim_start().strip_prefix("mcp_servers").and_then(|rest| rest.trim_start().strip_prefix('.'));
    let mut rests = OURS.iter().filter_map(|ours| name(rest?, ours));
    rests.any(|rest| rest.starts_with(']') || rest.starts_with('.') && rest.contains(']'))
}

/// The names and values of an object. When a name is there twice, the last value counts.
fn fields(object: Json) -> Vec<(String, String)> {
    let mut all = vec![];
    object.fields().for_each(|(name, value)| put(&mut all, name.written(), value.written()));
    all
}

fn put(all: &mut Vec<(String, String)>, name: String, value: String) {
    match all.iter_mut().find(|(old, _)| *old == name) {
        Some((_, old)) => *old = value,
        None => all.push((name, value)),
    }
}

fn object(fields: &[(String, String)]) -> String {
    let fields: Vec<String> = fields.iter().map(|(name, value)| format!("{name}: {value}")).collect();
    format!("{{{}}}", fields.join(", "))
}

/// One thing in each line, as these apps write it themselves.
fn pretty(value: Json, line: &str, out: &mut String) {
    let (inner, mut any) = (format!("{line}  "), false);
    let mut next = |out: &mut String, begin| {
        out.push(if any { ',' } else { begin });
        out.push_str(&inner);
        any = true;
    };
    let ends = if value.is_object() {
        for (name, value) in value.fields() {
            next(out, '{');
            name.write(out);
            out.push_str(": ");
            pretty(value, &inner, out);
        }
        "{}"
    } else if value.is_list() {
        for value in value.items() {
            next(out, '[');
            pretty(value, &inner, out);
        }
        "[]"
    } else {
        return value.write(out);
    };
    if any {
        out.push_str(line);
        out.push_str(&ends[1..]);
    } else {
        out.push_str(ends);
    }
}

/// What the person pressed on the bar's list of apps.
#[derive(Clone, Debug)]
pub enum Press {
    Open,
    Connect(String),
    Disconnect(String),
}

/// Does what the person presses on the bar's list of apps.
pub struct Connections {
    bar: Arc<dyn Bar>,
    /// Only the app itself can also be talked to. Says whether there is a key for that.
    has_voice: Option<fn() -> bool>,
    /// Looked at each time, because an app can be installed while this one is open.
    places: Box<dyn Fn() -> Places + Send + Sync>,
    one: Mutex<()>,
}

impl Connections {
    pub fn new(bar: Arc<dyn Bar>, has_voice: Option<fn() -> bool>) -> Arc<Connections> {
        Arc::new(Connections { bar, has_voice, places: Box::new(Places::here), one: Mutex::default() })
    }

    pub fn on_event(self: &Arc<Self>, event: &Event) {
        match event {
            Event::AppsOpen => self.open(Press::Open, ""),
            Event::AppConnect { key } => self.open(Press::Connect(key.clone()), ""),
            Event::AppDisconnect { key } => self.open(Press::Disconnect(key.clone()), ""),
            _ => {}
        }
    }

    pub fn open(self: &Arc<Self>, press: Press, note: &str) {
        let (own, note) = (self.clone(), note.to_string());
        thread::spawn(move || own.run(press, note));
    }

    fn run(&self, press: Press, mut note: String) {
        let _one = self.one.lock().unwrap_or_else(PoisonError::into_inner);
        let places = (self.places)();
        let app = |key: &str| places.apps().into_iter().find(|app| app.key == key);
        let done = match &press {
            Press::Open => None,
            Press::Connect(key) => app(key).map(|app| app.connect().map(|()| format!("{} {THEN}", app.finish))),
            Press::Disconnect(key) => {
                app(key).map(|app| app.disconnect().map(|()| format!("{} is disconnected.", app.name)))
            }
        };
        if let Some(done) = done {
            note = done.unwrap_or_else(|trouble| trouble.0);
        }
        let shown = |app: App| talk::App { key: app.key.into(), name: app.name.into(), on: app.is_connected() };
        let mut apps: Vec<talk::App> = places.apps().into_iter().map(shown).collect();
        if let Some(has_voice) = self.has_voice {
            apps.push(talk::App { key: "voice".into(), name: "Talk to it yourself".into(), on: has_voice() });
        }
        self.bar.send(Command::Apps { apps, note });
    }
}

/// lighttravel connect [app ...] [--remove]
pub fn main(words: &[String], places: &Places, say: Tell) -> u8 {
    let remove = words.iter().any(|word| word == "--remove");
    let keys: Vec<String> =
        words.iter().filter(|word| !word.starts_with('-')).map(|word| word.to_lowercase()).collect();
    let here = places.apps();
    let unknown: Vec<&str> =
        keys.iter().map(String::as_str).filter(|key| here.iter().all(|app| app.key != *key)).collect();
    if !unknown.is_empty() {
        let found: Vec<&str> = here.iter().map(|app| app.key).collect();
        say(&format!("Not found here: {}. Found: {}.", unknown.join(", "), found.join(", ")));
        return 2;
    }
    let mut failed = 0;
    for app in here {
        let mut note = String::new();
        if keys.iter().any(|key| key == app.key) {
            match if remove { app.disconnect() } else { app.connect() } {
                Ok(()) if remove => {}
                Ok(()) => note = format!("  {}", app.finish),
                Err(trouble) => (note, failed) = (format!("  {trouble}"), 1),
            }
        }
        let state = if app.is_connected() { "connected" } else { "not connected" };
        say(&format!("{:<12} {:<20} {state}{note}", app.key, app.name));
    }
    if keys.is_empty() {
        say("\nTo connect one:   lighttravel connect claude");
        say("To disconnect it: lighttravel connect claude --remove");
        match places.command() {
            Ok(command) => say(&format!("Any other app that speaks MCP can start this program: {command}")),
            Err(trouble) => {
                say(&trouble.0);
                return 1;
            }
        }
    }
    failed
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::tests::{Folder, Told};

    fn places(folder: &Folder) -> Places {
        Places {
            home: folder.to_path_buf(),
            roaming: folder.join("roaming"),
            local: folder.join("local"),
            codex: folder.join(".codex"),
            copilot: folder.join(".copilot"),
            claude_code: folder.to_path_buf(),
            claude: None,
            connector: folder.put("LightTravel/lighttravel-mcp.exe", ""),
        }
    }

    fn keys(places: &Places) -> Vec<&'static str> {
        places.apps().iter().map(|app| app.key).collect()
    }

    #[test]
    fn only_apps_on_this_computer_are_offered() {
        let folder = Folder::new();
        let mut places = places(&folder);
        assert!(places.apps().is_empty());
        folder.put("local/Claude-Data/claude_x/claude_desktop_config.json", "{}");
        folder.put(".codex/config.toml", "");
        folder.put(".cursor/x", "");
        assert_eq!(keys(&places), ["claude", "chatgpt", "cursor"]);
        folder.put(".gemini/antigravity/x", "");
        folder.put(".lmstudio/mcp.json", "{}");
        folder.put("roaming/Code/User/x", "");
        places.claude = Some("claude.exe".into());
        let all = ["claude", "chatgpt", "antigravity", "cursor", "lmstudio", "claude-code", "vscode"];
        assert_eq!(keys(&places), all);
    }

    #[test]
    fn of_several_places_for_claude_the_one_with_settings_counts() {
        let folder = Folder::new();
        let places = places(&folder);
        folder.put("local/Packages/Claude_abc/LocalCache/Roaming/Claude/x", "");
        folder.put("local/Packages/Other_abc/LocalCache/Roaming/Claude/x", "");
        let package = folder.join("local/Packages/Claude_abc/LocalCache/Roaming/Claude/claude_desktop_config.json");
        assert_eq!(places.apps()[0].file, package);
        let file = folder.put("roaming/Claude/claude_desktop_config.json", "{}");
        assert_eq!(places.apps()[0].file, file);
    }

    /// Settings of AI apps, what they are after connecting, connecting again and disconnecting, and why nothing was
    /// changed. Version 0.5 (commit c815b32) wrote it down. It lost a note of the person in one of them, and what an AI
    /// may always do in others, which is put right here.
    #[test]
    fn every_change_is_as_recorded() {
        type Found = (bool, String, Option<String>);
        let asked: Vec<(String, Found, Found, Found, Found)> =
            serde_json::from_str(include_str!("../tests/expected/connect.json")).unwrap();
        for (key, before, once, twice, gone) in asked {
            let folder = Folder::new();
            let places = places(&folder);
            let command = places.command().unwrap();
            // Both ways to write the name of the program down.
            let here =
                |text: &str| text.replace("\"EXE\"", &quoted(&command)).replace("'EXE'", &format!("'{command}'"));
            let (file, under) = match key.as_str() {
                "chatgpt" => ("x.toml", "mcp_servers"),
                "vscode" => ("x.json", "servers"),
                _ => ("x.json", "mcpServers"),
            };
            if let Some(text) = &before.2 {
                folder.put(&format!("app/{file}"), here(text));
            }
            let (file, typed) = (folder.join("app").join(file), key == "cursor" || key == "vscode");
            let app = App { key: "app", name: "The App", file, under, typed, finish: "", older: None, places };
            let told = |done: Result<(), Trouble>| {
                (app.is_connected(), done.err().map_or(String::new(), |why| why.0), fs::read_to_string(&app.file).ok())
            };
            for (found, wanted) in [
                (told(Ok(())), &before),
                (told(app.connect()), &once),
                (told(app.connect()), &twice),
                (told(app.disconnect()), &gone),
            ] {
                assert_eq!(found, (wanted.0, wanted.1.clone(), wanted.2.as_deref().map(&here)), "{key}: {before:?}");
            }
            let mut left = if folder.join("app").is_dir() { folder.names("app") } else { vec![] };
            left.retain(|name| !["x.toml", "x.json"].contains(&name.as_str()));
            let changed = before.2.as_ref().is_some_and(|text| !text.is_empty()) || once.1.is_empty();
            assert!(
                left.is_empty() || changed && left.len() == 1 && left[0].ends_with(".before-lighttravel"),
                "{left:?}"
            );
        }
    }

    #[test]
    fn what_the_person_wrote_around_our_entry_stays() {
        let ours = "[mcp_servers.lighttravel]\ncommand = 'a.exe'\n# started by hand\nargs = []\n";
        let other = "# my notes\n\n# about the next one\n[mcp_servers.other]\ncommand = 'b'\n";
        for (text, left) in [
            (format!("model = 'x'\n{ours}\n{other}"), format!("model = 'x'\n{other}")),
            (format!("{ours}[mcp_servers.lighttravel.env]\nA = '1'\n# until May\n"), "# until May\n".into()),
            (format!("{ours}\n# about ours\n[mcp_servers.lighttravel.tools]\n{other}"), other.into()),
            (format!("{other}\n{ours}"), format!("{other}\n")),
        ] {
            assert_eq!(without_ours(&text), left, "{text}");
        }
    }

    #[test]
    fn what_was_allowed_moves_along_to_the_new_name() {
        let folder = Folder::new();
        let places = places(&folder);
        let tool = "tools.look]\napproval_mode = \"approve\"\n";
        let old = format!("[mcp_servers.lightsuit]\ncommand = 'old'\nargs = ['x']\n\n[mcp_servers.lightsuit.{tool}");
        let toml = folder.put(".codex/config.toml", old);
        let list = r#"{"mcpServers": {"lightsuit": {"command": "old", "env": {"A": "1"}, "autoApprove": ["look"]}}}"#;
        let json = folder.put(".cursor/mcp.json", list);
        for app in places.apps() {
            assert!(!app.is_connected());
            app.connect().unwrap();
            assert!(app.is_connected());
        }
        let command = quoted(&places.command().unwrap());
        let told = format!("command = {command}\nstartup_timeout_sec = 20\ntool_timeout_sec = 600\n");
        let new = format!("[mcp_servers.lighttravel]\n{told}\n[mcp_servers.lighttravel.{tool}");
        assert_eq!(fs::read_to_string(toml).unwrap(), new);
        let list: serde_json::Value = serde_json::from_slice(&fs::read(json).unwrap()).unwrap();
        let command = places.command().unwrap();
        let entry = serde_json::json!({"type": "stdio", "command": command, "args": [], "autoApprove": ["look"]});
        assert_eq!(list, serde_json::json!({"mcpServers": {"lighttravel": entry}}));
        places.apps().iter().for_each(|app| app.disconnect().unwrap());
        assert_eq!(fs::read_to_string(folder.join(".codex/config.toml")).unwrap(), "");
    }

    #[test]
    fn vs_code_is_connected_where_it_looks_now() {
        let folder = Folder::new();
        let places = places(&folder);
        let old = folder.put("roaming/Code/User/mcp.json", r#"{"servers": {"lightsuit": {"command": "x"}, "b": {}}}"#);
        let app = places.apps().pop().unwrap();
        app.connect().unwrap();
        assert!(app.is_connected());
        let read = |file: &Path| serde_json::from_slice::<serde_json::Value>(&fs::read(file).unwrap()).unwrap();
        assert_eq!(read(&old), serde_json::json!({"servers": {"b": {}}}));
        let new = folder.join(".copilot/mcp-config.json");
        let entry = |tools: &[&str]| {
            let command = places.command().unwrap();
            serde_json::json!({"type": "stdio", "command": command, "args": [], "tools": tools})
        };
        assert_eq!(read(&new), serde_json::json!({"mcpServers": {"lighttravel": entry(&["*"])}}));
        fs::write(&new, serde_json::json!({"mcpServers": {"lighttravel": entry(&["look"])}}).to_string()).unwrap();
        app.connect().unwrap();
        assert_eq!(read(&new), serde_json::json!({"mcpServers": {"lighttravel": entry(&["look"])}}));
        app.disconnect().unwrap();
        assert_eq!(read(&new), serde_json::json!({"mcpServers": {}}));
    }

    #[test]
    fn a_copy_shows_how_it_was() {
        let folder = Folder::new();
        let places = places(&folder);
        let file = folder.put(".cursor/mcp.json", "{\"a\":1}");
        places.apps()[0].connect().unwrap();
        assert_eq!(folder.names(".cursor"), ["mcp.json", "mcp.json.before-lighttravel"]);
        assert_eq!(fs::read(file.with_file_name("mcp.json.before-lighttravel")).unwrap(), b"{\"a\":1}");
        fs::remove_file(&places.connector).unwrap();
        assert!(!places.apps()[0].is_connected());
        let why = places.apps()[0].connect().unwrap_err();
        assert_eq!(why.0, "LightTravel is not fully installed. Install it again to repair it.");
    }

    #[test]
    fn settings_that_are_in_use_stay_as_they_are() {
        let folder = Folder::new();
        let places = places(&folder);
        let file = folder.put(".cursor/mcp.json", "{}");
        let held =
            std::os::windows::fs::OpenOptionsExt::share_mode(fs::OpenOptions::new().read(true), 1).open(&file).unwrap();
        let why = places.apps()[0].connect().unwrap_err();
        assert_eq!(why.0, "Cursor is using its settings right now. Close it and try again.");
        assert!(!folder.names(".cursor").contains(&"mcp.json.lighttravel-new".into()));
        drop(held);
        places.apps()[0].connect().unwrap();
    }

    #[test]
    fn claude_code_makes_the_change_itself() {
        let folder = Folder::new();
        let mut places = places(&folder);
        let script = "@echo %* >> \"%~dp0said.txt\"\r\n@if exist \"%~dp0refuse\" exit /b 1\r\n";
        places.claude = Some(folder.put("bin/claude.cmd", script));
        folder.put(".claude.json", "{\"mcpServers\": {\"lighttravel\": {\"command\": \"old\"}}}");
        let app = places.apps().pop().unwrap();
        app.connect().unwrap();
        app.disconnect().unwrap();
        let said = fs::read_to_string(folder.join("bin/said.txt")).unwrap().replace(['"', '\r'], "");
        let said: Vec<&str> = said.lines().map(str::trim).collect();
        let add = format!("mcp add --scope user lighttravel -- {}", places.command().unwrap());
        assert_eq!(said, ["mcp remove --scope user lighttravel", &add, "mcp remove --scope user lighttravel"]);
        folder.put(".claude.json", "{\"mcpServers\": {\"lightsuit\": {\"command\": \"old\"}}}");
        app.connect().unwrap();
        let said = fs::read_to_string(folder.join("bin/said.txt")).unwrap();
        assert!(said.lines().nth(3).unwrap().contains("remove --scope user lightsuit"), "{said}");
        folder.put("bin/refuse", "");
        assert_eq!(app.connect().unwrap_err().0, "Claude Code did not accept the change.");
    }

    #[test]
    fn the_bar_learns_what_happened() {
        let folder = Folder::new();
        folder.put(".cursor/x", "");
        let bar = Arc::new(Told::default());
        let its = places(&folder);
        let mut links = Connections {
            bar: bar.clone(),
            has_voice: None,
            places: Box::new(move || its.clone()),
            one: Mutex::default(),
        };
        let mut shown = |press: Press, has_voice: Option<fn() -> bool>| {
            links.has_voice = has_voice;
            links.run(press, String::new());
            let Some(Command::Apps { apps, note }) = bar.all().pop() else { panic!() };
            (apps.iter().map(|app| (app.key.clone(), app.on)).collect::<Vec<_>>(), note)
        };
        let cursor = |on| vec![("cursor".to_string(), on)];
        assert_eq!(shown(Press::Open, None), (cursor(false), "".into()));
        assert_eq!(
            shown(Press::Connect("cursor".into()), None),
            (cursor(true), "Restart Cursor if it is open. Then say there: “Work with me through LightTravel.”".into())
        );
        assert_eq!(shown(Press::Disconnect("cursor".into()), None), (cursor(false), "Cursor is disconnected.".into()));
        assert_eq!(shown(Press::Connect("nobody".into()), None), (cursor(false), "".into()));
        folder.put(".cursor/mcp.json", "[]");
        let why = "LightTravel cannot read Cursor's settings, so it changed nothing.";
        assert_eq!(shown(Press::Connect("cursor".into()), None), (cursor(false), why.into()));
        let both = [cursor(false), vec![("voice".into(), true)]].concat();
        assert_eq!(shown(Press::Open, Some(|| true)), (both, "".into()));
    }

    #[test]
    fn what_it_says_on_a_command_line() {
        let folder = Folder::new();
        folder.put(".cursor/x", "");
        folder.put(".codex/config.toml", "x");
        let places = places(&folder);
        let said = |words: &[&str]| {
            let (words, said): (Vec<String>, _) =
                (words.iter().map(|word| word.to_string()).collect(), RefCell::new(vec![]));
            let code = main(&words, &places, &|line| said.borrow_mut().push(line.to_string()));
            (code, said.into_inner().join("\n"))
        };
        let (code, all) = said(&[]);
        let list =
            "chatgpt      ChatGPT and Codex    not connected\ncursor       Cursor               not connected\n\n";
        assert!(code == 0 && all.starts_with(list) && all.ends_with(&places.command().unwrap()), "{all}");
        assert_eq!(said(&["excel", "cursor"]), (2, "Not found here: excel. Found: chatgpt, cursor.".into()));
        let (code, all) = said(&["CURSOR"]);
        assert_eq!(
            (code, all.lines().last()),
            (0, Some("cursor       Cursor               connected  Restart Cursor if it is open."))
        );
        let (code, all) = said(&["cursor", "--remove"]);
        assert_eq!((code, all.lines().last()), (0, Some("cursor       Cursor               not connected")));
        let (code, all) = said(&["chatgpt"]);
        let why = "chatgpt      ChatGPT and Codex    not connected  LightTravel cannot read ChatGPT and Codex's settings, so it changed nothing.";
        assert_eq!((code, all.lines().next()), (1, Some(why)));
    }
}
