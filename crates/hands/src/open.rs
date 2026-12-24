// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Opens apps, games, shortcuts, folders and web pages, and never a terminal.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use lighttravel_windows::{names_terminal, quoted};

/// What came of opening an app, a file or a page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Opened {
    pub ok: bool,
    pub denied: bool,
    pub opened: String,
    pub method: String,
    pub error: String,
}

/// What only Windows can do here.
pub trait Shell {
    /// Like a double click on it. False when Windows does not know how.
    fn start(&self, target: &str) -> bool;
    fn run(&self, program: &Path, arguments: &[&str]) -> bool;
    /// How the person's browser is called to open a page.
    fn browser(&self) -> String;
    /// What a shortcut leads to, and what it adds to that.
    fn shortcut(&self, file: &Path) -> Option<(String, String)>;
    /// Letters and their accents, one after the other. This is NFKD.
    fn apart(&self, text: &str) -> String;
    fn variable(&self, name: &str) -> Option<String>;
    fn home(&self) -> PathBuf;
}

const APPS: [(&str, &[&str]); 25] = [
    ("notepad", &["notepad.exe"]),
    ("bloco de notas", &["notepad.exe"]),
    ("calculator", &["calc.exe"]),
    ("calc", &["calc.exe"]),
    ("calculadora", &["calc.exe"]),
    ("explorer", &["explorer.exe"]),
    ("file explorer", &["explorer.exe"]),
    ("explorador", &["explorer.exe"]),
    ("arquivos", &["explorer.exe"]),
    ("files", &["explorer.exe"]),
    ("settings", &["ms-settings:"]),
    ("configuracoes", &["ms-settings:"]),
    ("paint", &["mspaint.exe"]),
    ("task manager", &["taskmgr.exe"]),
    ("gerenciador de tarefas", &["taskmgr.exe"]),
    (
        "chrome",
        &[
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
            "chrome.exe",
        ],
    ),
    (
        "google chrome",
        &[
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
        ],
    ),
    (
        "edge",
        &[
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
            r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
        ],
    ),
    // What is called "code" there is a script. So these are only opened through the Start menu.
    ("vscode", &[]),
    ("vs code", &[]),
    ("visual studio code", &[]),
    ("spotify", &["spotify:"]),
    ("discord", &["discord:"]),
    ("steam", &["steam://open/main"]),
    ("", &[]),
];

const SITES: [(&str, &str); 10] = [
    ("youtube", "https://www.youtube.com"),
    ("gmail", "https://mail.google.com"),
    ("google", "https://www.google.com"),
    ("github", "https://github.com"),
    ("chatgpt", "https://chatgpt.com"),
    ("whatsapp", "https://web.whatsapp.com"),
    ("twitch", "https://www.twitch.tv"),
    ("reddit", "https://www.reddit.com"),
    ("x", "https://x.com"),
    ("twitter", "https://x.com"),
];

const SHORT: [(&str, &str); 19] = [
    ("cs", "counter-strike 2"),
    ("cs2", "counter-strike 2"),
    ("cs 2", "counter-strike 2"),
    ("csgo", "counter-strike 2"),
    ("counter strike", "counter-strike 2"),
    ("poe", "path of exile 2"),
    ("poe2", "path of exile 2"),
    ("poe 2", "path of exile 2"),
    ("opera", "opera gx browser"),
    ("opera gx", "opera gx browser"),
    ("navegador", "opera gx browser"),
    ("blender", "blender"),
    ("docker", "docker desktop"),
    ("obsidian", "obsidian"),
    ("roblox", "roblox player"),
    ("wemod", "wand"),
    ("vscode", "visual studio code"),
    ("vs code", "visual studio code"),
    ("", ""),
];

/// What makes each browser open a page in a window of its own. Opera's is called launcher.
const NEW_WINDOW: [(&str, &str); 10] = [
    ("chrome", "--new-window"),
    ("msedge", "--new-window"),
    ("brave", "--new-window"),
    ("vivaldi", "--new-window"),
    ("chromium", "--new-window"),
    ("opera", "--new-window"),
    ("launcher", "--new-window"),
    ("firefox", "-new-window"),
    ("librewolf", "-new-window"),
    ("waterfox", "-new-window"),
];

/// What the browsers are called in the Start menu.
const BROWSERS: [(&str, &str); 8] = [
    ("chrome", "Google Chrome"),
    ("msedge", "Microsoft Edge"),
    ("brave", "Brave"),
    ("vivaldi", "Vivaldi"),
    ("opera", "Opera"),
    ("launcher", "Opera"),
    ("firefox", "Firefox"),
    ("librewolf", "LibreWolf"),
];

/// How the address of a page can end that somebody names without https.
#[rustfmt::skip]
const ENDS: [&str; 28] = [
    "com", "org", "net", "io", "dev", "ai", "app", "co", "gg", "tv", "me", "info", "edu", "gov", "xyz", "br", "pt", "uk",
    "us", "ca", "de", "fr", "es", "it", "nl", "jp", "eu", "ch",
];

const FILES: [&str; 10] = ["pdf", "txt", "png", "jpg", "docx", "xlsx", "pptx", "jpeg", "mp3", "mp4"];

/// The whole name of what somebody calls by a short one.
pub fn full_name(query: &str) -> String {
    let name = query.trim();
    look_up(&SHORT, &name.to_lowercase()).filter(|whole| !whole.is_empty()).unwrap_or(name).to_owned()
}

/// The address of a page as a person types it. Nothing for all else, also for a file such as notes.txt.
pub fn address(query: &str) -> Option<String> {
    let query = query.trim();
    if is_page(query) {
        let (_, rest) = query.split_once("://")?;
        return Some(rest.trim_end_matches('/').to_owned()).filter(|rest| !rest.is_empty());
    }
    let host = query.split(['/', '?', '#']).next()?;
    let (name, end) = host.rsplit_once('.')?;
    let fits = |c: char| c.is_alphanumeric() || "-.".contains(c);
    let is_host = !name.is_empty() && host.chars().all(fits) && ENDS.contains(&end.to_lowercase().as_str());
    is_host.then(|| query.to_owned())
}

fn look_up<T: Copy>(table: &[(&str, T)], name: &str) -> Option<T> {
    table.iter().find(|(other, _)| *other == name && !name.is_empty()).map(|(_, value)| *value)
}

fn small(name: Option<&std::ffi::OsStr>) -> String {
    name.map_or(String::new(), |name| name.to_string_lossy().to_lowercase())
}

/// Steam starts a game like this, and nothing else.
fn is_game(address: &str) -> bool {
    let address = address.to_ascii_lowercase();
    let game = ["steam://rungameid/", "steam://run/"].iter().find_map(|begins| address.strip_prefix(begins));
    let game = game.map(|game| game.strip_suffix('/').unwrap_or(game));
    game.is_some_and(|game| !game.is_empty() && game.chars().all(|c| c.is_ascii_digit()))
}

fn is_page(address: &str) -> bool {
    let address = address.to_ascii_lowercase();
    address.starts_with("http://") || address.starts_with("https://")
}

/// Whether a program has windows of its own, and is not one for a console.
fn is_for_windows(program: &Path) -> bool {
    let Ok(data) = read_beginning(program) else { return false };
    let number = |at: usize, size: usize| {
        data.get(at..at + size).map(|bytes| bytes.iter().rev().fold(0usize, |all, byte| all << 8 | *byte as usize))
    };
    let Some(header) = number(60, 4) else { return false };
    data.starts_with(b"MZ")
        && data.get(header..header.saturating_add(4)) == Some(b"PE\0\0")
        && number(header.saturating_add(24 + 68), 2) == Some(2)
}

fn read_beginning(file: &Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut data = vec![];
    fs::File::open(file)?.take(1 << 16).read_to_end(&mut data)?;
    Ok(data)
}

/// The address in a file that leads to a web page. Nothing if there is any doubt which one Windows would take.
fn address_in(file: &Path) -> Option<String> {
    let text = String::from_utf8(fs::read(file).ok()?).ok()?;
    let (mut section, mut found) = ("", vec![]);
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|line| line.split(']').next()) {
            section = name;
        } else if section.eq_ignore_ascii_case("InternetShortcut")
            && let Some((name, value)) = line.split_once(['=', ':'])
            && name.trim().eq_ignore_ascii_case("url")
        {
            found.push(value.trim().to_owned());
        }
    }
    if found.len() == 1 { found.pop() } else { None }
}

struct Shortcut {
    name: String,
    norm: String,
    file: PathBuf,
}

impl dyn Shell + '_ {
    /// How two names are compared: without accents, capitals and signs.
    fn norm(&self, text: &str) -> String {
        let is_accent = |c: char| {
            matches!(c, '\u{300}'..='\u{34e}' | '\u{350}'..='\u{36f}' | '\u{1ab0}'..='\u{1aff}' | '\u{1dc0}'..='\u{1dff}'
                | '\u{20d0}'..='\u{20f0}' | '\u{fe20}'..='\u{fe2f}')
        };
        let plain: String = self.apart(text).chars().filter(|c| !is_accent(*c)).collect();
        let plain = plain.to_lowercase();
        let words = plain.split(|c: char| !c.is_ascii_alphanumeric()).filter(|word| !word.is_empty());
        words.collect::<Vec<_>>().join(" ")
    }

    fn folders(&self) -> HashMap<String, PathBuf> {
        let home = self.home();
        let names = [
            ("desktop", "Desktop"),
            ("area de trabalho", "Desktop"),
            ("downloads", "Downloads"),
            ("documents", "Documents"),
            ("documentos", "Documents"),
            ("pictures", "Pictures"),
            ("imagens", "Pictures"),
            ("videos", "Videos"),
            ("music", "Music"),
            ("musicas", "Music"),
        ];
        let mut folders: HashMap<String, PathBuf> =
            names.into_iter().map(|(name, folder)| (name.into(), home.join(folder))).collect();
        for entry in fs::read_dir(home.join("Desktop")).into_iter().flatten().map_while(|entry| entry.ok()) {
            let (folder, name) = (entry.path(), entry.file_name().to_string_lossy().into_owned());
            if !folder.is_dir() || name.starts_with('.') {
                continue;
            }
            let name = self.norm(&name);
            if !name.is_empty() {
                folders.insert(name.clone(), folder.clone());
            }
            // People number the folders on their desktop, such as "00_Projetos".
            let plain = name.trim_start_matches(|c: char| c.is_ascii_digit());
            let plain = if plain.starts_with(' ') { plain.trim() } else { &name };
            if !plain.is_empty() {
                folders.entry(plain.into()).or_insert(folder);
            }
        }
        folders
    }

    /// The shortcuts on the desktop and in the Start menu. Of two with one name, the first one counts.
    fn shortcuts(&self) -> Vec<Shortcut> {
        let programs = |variable: &str, otherwise: &str| {
            let folder = PathBuf::from(self.variable(variable).unwrap_or(otherwise.into()));
            folder.join("Microsoft").join("Windows").join("Start Menu").join("Programs")
        };
        let public = PathBuf::from(self.variable("PUBLIC").unwrap_or(r"C:\Users\Public".into()));
        let mut files = vec![];
        list(&self.home().join("Desktop"), false, &mut files);
        list(&public.join("Desktop"), false, &mut files);
        list(&programs("APPDATA", ""), true, &mut files);
        list(&programs("PROGRAMDATA", r"C:\ProgramData"), true, &mut files);
        let (mut seen, mut found) = (HashSet::new(), vec![]);
        for file in files {
            let kind = small(file.extension());
            let name = file.file_stem().map_or(String::new(), |name| name.to_string_lossy().trim().to_owned());
            let low = name.to_lowercase();
            if !["lnk", "url"].contains(&kind.as_str())
                || name.is_empty()
                || low.starts_with("lighttravel")
                || low.contains("uninstall")
            {
                continue;
            }
            let norm = self.norm(&name);
            if seen.insert((norm.clone(), kind)) {
                found.push(Shortcut { name, norm, file });
            }
        }
        found
    }

    /// Looks only at what a shortcut leads to. Interpreters, consoles and scripts are out.
    fn is_harmless(&self, file: &Path) -> bool {
        if names_terminal(&small(file.file_stem())) {
            return false;
        }
        if small(file.extension()) == "url" {
            return address_in(file).is_some_and(|address| is_page(&address) || is_game(&address));
        }
        let Some((target, arguments)) = self.shortcut(file).filter(|(target, _)| !target.is_empty()) else {
            return false;
        };
        let target = PathBuf::from(self.with_variables(&target));
        let name = small(target.file_stem());
        if ["python", "pythonw", "node"].contains(&name.as_str()) || names_terminal(&name) || names_terminal(&arguments)
        {
            return false;
        }
        target.is_dir() || (small(target.extension()) == "exe" && is_for_windows(&target))
    }

    /// Puts in what stands between two % signs.
    fn with_variables(&self, text: &str) -> String {
        let mut parts = text.split('%');
        let mut out = parts.next().unwrap_or("").to_owned();
        while let Some(name) = parts.next() {
            match (self.variable(name).filter(|_| !name.is_empty()), parts.next()) {
                (Some(value), Some(rest)) => out.extend([value.as_str(), rest]),
                (None, Some(rest)) => out.extend(["%", name, "%", rest]),
                (_, None) => out.extend(["%", name]),
            }
        }
        out
    }

    /// With own_window, not as a tab in the window the person is reading in.
    pub fn open_page(&self, address: &str, own_window: bool) -> bool {
        if own_window {
            let program = PathBuf::from(program_in(&self.browser()));
            if let Some(option) = look_up(&NEW_WINDOW, &small(program.file_stem()))
                && program.is_file()
                && self.run(&program, &[option, address])
            {
                return true;
            }
        }
        self.start(address)
    }

    /// The page of something that most people use in their browser, unless it is installed here.
    pub fn site(&self, name: &str) -> Option<String> {
        let name = self.norm(name);
        let address = look_up(&SITES, &name)?;
        let is_here = self.shortcuts().iter().any(|one| one.norm == name);
        (!is_here).then(|| address.trim_start_matches("https://").to_owned())
    }

    pub fn browser_name(&self) -> String {
        let program = PathBuf::from(program_in(&self.browser()));
        look_up(&BROWSERS, &small(program.file_stem())).unwrap_or_default().to_owned()
    }

    pub fn open(&self, query: &str, own_window: bool) -> Opened {
        let raw = query.trim();
        if names_terminal(raw) || raw.contains(['\r', '\n', '\0']) {
            return Opened { denied: true, ..Default::default() };
        }
        if raw.is_empty() {
            return Opened { error: "Empty app/target name.".into(), ..Default::default() };
        }
        // An empty error stands for: it was not found on this computer.
        let done = |ok: bool, opened: &str, method: &str| Opened {
            ok,
            opened: if ok { opened.into() } else { String::new() },
            method: method.into(),
            ..Default::default()
        };

        let low = raw.to_lowercase();
        if is_page(&low) {
            return done(self.open_page(raw, own_window), "", "website");
        }
        if ["spotify:", "discord:", "ms-settings:"].iter().any(|kind| low.starts_with(kind)) || is_game(&low) {
            return done(self.start(raw), raw, "uri");
        }

        let path = match raw.strip_prefix('~') {
            Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
                self.home().join(rest.trim_start_matches(['/', '\\']))
            }
            _ => PathBuf::from(raw),
        };
        let path: PathBuf = path.components().collect(); // without what is there twice
        if path.is_dir() || (path.is_file() && FILES.contains(&small(path.extension()).as_str())) {
            let path = path.to_string_lossy();
            return done(self.start(&path), &path, "path");
        }

        let mut name = self.norm(raw);
        if let Some(whole) = look_up(&SHORT, &name) {
            name = self.norm(whole);
        }
        if let Some(folder) = self.folders().remove(&name).filter(|folder| folder.is_dir()) {
            let its_name = folder.file_name().map_or(String::new(), |name| name.to_string_lossy().into_owned());
            return done(self.start(&folder.to_string_lossy()), &its_name, "folder");
        }

        // Best for games and everything that people have installed.
        let (app, site) = (look_up(&APPS, &name), look_up(&SITES, &name));
        let all = self.shortcuts();
        let mut fits: Vec<&Shortcut> = all.iter().filter(|one| one.norm == name).collect();
        if fits.is_empty() && name.len() >= 4 && app.is_none() && site.is_none() {
            let begins = format!("{name} ");
            fits = all.iter().filter(|one| one.norm.starts_with(&begins)).collect();
        }
        if let [one] = fits[..]
            && self.is_harmless(&one.file)
        {
            return done(self.start(&one.file.to_string_lossy()), &one.name, "shortcut");
        }

        for target in app.unwrap_or_default() {
            let file = Path::new(target);
            if target.ends_with(':') || target.contains("://") {
                if self.start(target) {
                    return done(true, &name, "protocol");
                }
            } else if file.is_absolute() && file.is_file() {
                if self.run(file, &[]) {
                    return done(true, &name, "exe");
                }
            } else if self.start(target) {
                return done(true, &name, "shell");
            }
        }
        if let Some(address) = site {
            return done(self.open_page(address, own_window), address, "website");
        }
        let error = format!("No unique GUI app or shortcut matched {}.", quoted(raw));
        Opened { error, ..Default::default() }
    }
}

/// The files of a folder, and then those of the folders in it.
fn list(folder: &Path, deep: bool, files: &mut Vec<PathBuf>) {
    let all: Vec<PathBuf> =
        fs::read_dir(folder).into_iter().flatten().map_while(|entry| entry.ok()).map(|entry| entry.path()).collect();
    files.extend(all.iter().filter(|path| path.is_file()).cloned());
    if deep {
        all.iter().filter(|path| path.is_dir() && !path.is_symlink()).for_each(|folder| list(folder, true, files));
    }
}

/// The program at the beginning of a command, with or without quotes around it.
fn program_in(command: &str) -> &str {
    let command = command.trim_start();
    let end = |text: &str| text.to_ascii_lowercase().rfind(".exe").map(|at| at + 4);
    if let Some((name, _)) = command.strip_prefix('"').and_then(|rest| rest.split_once('"'))
        && end(name) == Some(name.len())
    {
        return name;
    }
    let word = command.split(char::is_whitespace).next().unwrap_or("");
    end(word).map_or("", |end| &word[..end])
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use serde_json::{Value, json};

    use super::*;

    /// A folder in place of a computer. Its shortcuts are files with their target and their arguments.
    struct Made {
        root: PathBuf,
        browser: PathBuf,
        letters: Value,
        done: RefCell<Vec<Value>>,
    }

    impl Made {
        fn new(name: &str, expected: &Value) -> Made {
            let root = std::env::temp_dir().join(format!("lighttravel-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            for (file, what) in expected["files"].as_object().unwrap() {
                write(&root.join(file), what);
            }
            Made { root, browser: PathBuf::new(), letters: expected["letters"].clone(), done: RefCell::default() }
        }

        /// The same on every computer.
        fn plain(&self, text: &str) -> String {
            text.replace(&*self.root.to_string_lossy(), "{}").replace('\\', "/")
        }

        fn did(&self) -> Value {
            json!(self.done.take())
        }
    }

    impl Drop for Made {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn write(file: &Path, what: &Value) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        let data = match what {
            Value::Number(kind) => {
                let mut data = vec![0; 128 + 24 + 68 + 2];
                data[..2].copy_from_slice(b"MZ");
                data[60] = 128;
                data[128..132].copy_from_slice(b"PE\0\0");
                data[128 + 24 + 68] = kind.as_u64().unwrap() as u8;
                data
            }
            Value::String(text) => text.clone().into_bytes(),
            link => link.to_string().into_bytes(),
        };
        fs::write(file, data).unwrap();
    }

    impl Shell for Made {
        fn start(&self, target: &str) -> bool {
            self.done.borrow_mut().push(json!(["start", self.plain(target)]));
            true
        }
        fn run(&self, program: &Path, arguments: &[&str]) -> bool {
            let program = self.plain(&program.to_string_lossy());
            self.done.borrow_mut().push(json!([&["run", &program], arguments].concat()));
            true
        }
        fn browser(&self) -> String {
            format!("\"{}\" %1", self.browser.display())
        }
        fn shortcut(&self, file: &Path) -> Option<(String, String)> {
            let link: [String; 2] = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
            let [target, arguments] = link;
            Some((target.replace("{}", &self.root.to_string_lossy()), arguments))
        }
        fn apart(&self, text: &str) -> String {
            let one = |c: char| self.letters[c.to_string()].as_str().map_or(c.to_string(), str::to_owned);
            text.chars().map(one).collect()
        }
        fn variable(&self, name: &str) -> Option<String> {
            let folder = match name {
                "PUBLIC" => "public",
                "APPDATA" => "appdata",
                "PROGRAMDATA" => "programdata",
                "ROOT" => "",
                _ => return None,
            };
            Some(self.root.join(folder).to_string_lossy().trim_end_matches(['/', '\\']).to_owned())
        }
        fn home(&self) -> PathBuf {
            self.root.join("home")
        }
    }

    fn expected() -> Value {
        serde_json::from_str(include_str!("../tests/expected/openings.json")).unwrap()
    }

    #[test]
    fn the_same_things_open_as_ever() {
        let expected = expected();
        let made = Made::new("openings", &expected);
        let shell: &dyn Shell = &made;
        for one in expected["said"].as_array().unwrap() {
            let (query, answer) = (one["query"].as_str().unwrap(), &one["answer"]);
            if cfg!(windows) && one["done"].to_string().contains("Program Files") {
                continue; // this computer may really have that program
            }
            let opened = shell.open(query, false);
            let text = |key: &str| answer[key].as_str().unwrap_or("").replace('\\', "/");
            let theirs = Opened {
                ok: answer["ok"].as_bool().unwrap(),
                denied: answer["denied"].as_bool().unwrap_or(false),
                opened: text("opened"),
                method: text("method"),
                error: text("error"),
            };
            assert_eq!(Opened { opened: made.plain(&opened.opened), ..opened }, theirs, "{query:?}");
            let did = serde_json::from_str::<Value>(&one["done"].to_string().replace("\\\\", "/")).unwrap();
            assert_eq!(made.did(), did, "{query:?}");
        }
    }

    #[test]
    fn an_address_is_told_from_an_app_and_from_a_file() {
        for (query, typed) in [
            ("https://excalidraw.com/", "excalidraw.com"),
            ("http://localhost:3000/a?b=c", "localhost:3000/a?b=c"),
            ("youtube.com", "youtube.com"),
            (" www.gov.br/pt-br ", "www.gov.br/pt-br"),
        ] {
            assert_eq!(address(query).as_deref(), Some(typed), "{query}");
        }
        for query in ["Paint", "notes.txt", "setup.exe", "Paint 3.5", "https://", "a b.com", ".com", "", "paint.net 5"]
        {
            assert_eq!(address(query), None, "{query}");
        }
        assert_eq!((full_name(" VS Code "), full_name("Paint")), ("visual studio code".into(), "Paint".into()));
    }

    #[test]
    fn visual_studio_code_opens_by_its_short_names_too() {
        let made = Made::new("short", &expected());
        let shell: &dyn Shell = &made;
        for name in ["Visual Studio Code", "vscode", "VS Code"] {
            assert!(shell.open(name, false).ok, "{name}");
        }
        let did = made.did();
        assert!(did[0].to_string().contains("Visual Studio Code.lnk"), "{did}");
        assert!(did[0] == did[1] && did[1] == did[2], "{did}");
    }

    #[test]
    fn pages_open_in_a_window_of_their_own() {
        let expected = expected();
        let mut made = Made::new("pages", &expected);
        for one in expected["pages"].as_array().unwrap() {
            made.browser = made.root.join(format!("programs/{}.exe", one["browser"].as_str().unwrap()));
            let _ = fs::remove_file(&made.browser);
            if one["there"] == true {
                write(&made.browser, &json!(2));
            }
            let shell: &dyn Shell = &made;
            for own_window in [false, true] {
                assert!(shell.open_page("https://a.example/b", own_window));
            }
            assert_eq!(made.did(), one["done"], "{one}");
        }
        for (command, program) in expected["commands"].as_object().unwrap() {
            assert_eq!(program_in(command), program.as_str().unwrap(), "{command}");
        }
    }

    /// Whichever way it is asked for, nothing opens a terminal.
    #[test]
    fn no_shell_routes() {
        let made = Made::new("routes", &expected());
        let shell: &dyn Shell = &made;
        for name in ["cmd.exe", "Windows Terminal", "PowerShell"] {
            assert!(shell.open(name, true).denied, "{name}");
        }
        assert_eq!(made.did(), json!([]));
    }
}
