// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Installs, updates and removes Lightsuit: `lightsuit update [--check | --back]` and `lightsuit remove`.
//!
//! Every version has a folder of its own under "versions". A new one is laid out and tries itself out beside the one in use.
//! Only then does "current", which every shortcut and every AI app goes through, lead to it. So an update never touches
//! what is running, and when something goes wrong the version that was there simply stays.
//!
//! The versions before 0.6 were made in Python. They get this one by their own updater, which cannot be changed any more.
//! So folders and files are called as they were there: the programs are in .venv\Scripts, and
//! src\lightsuit\__init__.py says which version it is.

use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Condvar, Mutex, PoisonError, TryLockError};
use std::time::{Duration, Instant, SystemTime};
use std::{env, io, thread};

use lightsuit_bar::talk::{Command, Event, News};
use lightsuit_settings::{PAGE, place};
use lightsuit_web::Client;
use serde::Deserialize;

use crate::connect::Places;
use crate::door::{door, make_room};
use crate::json::Json;
use crate::{Bar, Tell, Trouble, sys, zip};

const LISTED: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Lightsuit";
const OURS: [&str; 6] = ["versions", "python", "cache", "data", "uv.exe", "update.lock"]; // all that is ever deleted
const LARGEST: usize = 80_000_000;
/// The programs of a download, and what they are called in a version. The last two names are in shortcuts and in the
/// settings of AI apps, so they never change.
const PROGRAMS: [(&str, &str); 3] = [
    ("lightsuit.exe", "lightsuit.exe"),
    ("lightsuit.exe", "lightsuit-gui.exe"),
    ("lightsuit-mcp.exe", "lightsuit-mcp.exe"),
];
const REST: [&str; 6] =
    ["LICENSE", "NOTICE", "README.md", "THIRD-PARTY.md", "assets/lightsuit.ico", "src/lightsuit/__init__.py"];

#[derive(Clone, Debug, Deserialize)]
pub struct Release {
    pub version: String,
    pub url: String,
    pub sha256: String,
    #[serde(default = "page")]
    pub page: String,
}

fn page() -> String {
    PAGE.into()
}

/// Where shortcuts and the settings of all AI apps look for the programs.
fn scripts(home: &Path) -> PathBuf {
    home.join("current").join(".venv").join("Scripts")
}

/// 1.10 is newer than 1.9.
pub fn order(version: &str) -> Vec<u64> {
    let parts = version.split(|c: char| !c.is_ascii_digit()).filter(|part| !part.is_empty());
    parts.map(|part| part.parse().unwrap_or(u64::MAX)).collect()
}

fn is_version(text: &str) -> bool {
    text.contains('.') && text.split('.').all(|part| !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit()))
}

/// The version of the program in this folder.
pub fn version_in(folder: &Path) -> Result<String, Trouble> {
    let text = fs::read_to_string(folder.join("src").join("lightsuit").join("__init__.py")).unwrap_or_default();
    let version =
        text.split_once("__version__ = \"").and_then(|(_, rest)| rest.split_once('"')).map(|(version, _)| version);
    let version = version.filter(|version| is_version(version)).map(str::to_string);
    version.ok_or_else(|| Trouble(format!("There is no Lightsuit in {}.", folder.display())))
}

// --- what is new ----------------------------------------------------------------------------

/// Nothing when it broke off. Of something larger than that comes a little more than that.
fn get(url: &str, seconds: u64, most: usize) -> Result<Option<(u16, Vec<u8>)>, Trouble> {
    if !(url.starts_with("https://") || url.starts_with("http://127.0.0.1:")) {
        return Err(Trouble::new("Lightsuit only downloads over a safe connection."));
    }
    let mut came = vec![];
    let done = Client::new("", &[], Duration::from_secs(seconds)).download(url, &mut |part| {
        came.extend_from_slice(part);
        came.len() <= most
    });
    Ok(done.ok().map(|status| (status, came)))
}

fn is_there(status: u16) -> bool {
    (200..300).contains(&status)
}

/// The newest version there is. GitHub is asked for one small file and told nothing.
pub fn newest() -> Result<Release, Trouble> {
    let address =
        env::var("LIGHTSUIT_NEWEST").unwrap_or_else(|_| format!("{PAGE}/releases/latest/download/latest.json"));
    let out_of_reach = Trouble::new("Lightsuit could not reach GitHub to look for a new version.");
    let (status, said) = get(&address, 15, 20_000)?.ok_or(out_of_reach.clone())?;
    if !is_there(status) {
        return Err(Trouble(format!("GitHub did not have an answer ({status}). Try again later.")));
    }
    let mut release: Release = serde_json::from_slice(&said).map_err(|_| out_of_reach)?;
    release.sha256.make_ascii_lowercase();
    if is_version(&release.version)
        && release.sha256.len() == 64
        && release.sha256.bytes().all(|c| c.is_ascii_hexdigit())
    {
        return Ok(release);
    }
    Err(Trouble::new("GitHub's answer about the newest version makes no sense."))
}

/// The unpacked new version. A download that is not what was promised is never opened.
fn fetch(release: &Release, into: &Path, tell: Tell) -> Result<PathBuf, Trouble> {
    tell(&format!("Downloading Lightsuit {}", release.version));
    let came = get(&release.url, 60, LARGEST)?.filter(|(status, _)| is_there(*status));
    let (_, data) = came.ok_or(Trouble::new("The download broke off. Try again."))?;
    if data.len() > LARGEST {
        return Err(Trouble::new("The download is far too large to be Lightsuit."));
    }
    if !sys::fingerprint(&data).is_ok_and(|sum| sum == release.sha256) {
        return Err(Trouble::new("The download arrived damaged, so it was thrown away. Try again."));
    }
    let new = into.join("new");
    let mut folders = vec![];
    if zip::unpack(&data, &new).is_ok() {
        folders = fs::read_dir(new).into_iter().flatten().flatten().map(|entry| entry.path()).collect();
        folders.retain(|folder| folder.join("lightsuit.exe").is_file());
    }
    folders.pop().filter(|_| folders.is_empty()).ok_or(Trouble::new("The download is not a Lightsuit package."))
}

// --- getting it ready -----------------------------------------------------------------------

/// Two updates at once would get in each other's way. Ends by itself with this process, or when the file is dropped.
fn alone(home: &Path) -> Result<File, Trouble> {
    let open = || {
        fs::create_dir_all(home)?;
        OpenOptions::new().read(true).append(true).create(true).open(home.join("update.lock"))
    };
    let lock = open().map_err(|why| Trouble(format!("Lightsuit cannot be set up in {}: {why}", home.display())))?;
    lock.try_lock().map_err(|_| Trouble::new("Another update of Lightsuit is already running."))?;
    Ok(lock)
}

/// Runs one of our own programs until it ends. What it says goes into a file.
fn run(program: &Path, words: &[&OsStr], folder: &Path, says: &Path, seconds: u64) -> io::Result<(bool, String)> {
    says.parent().map_or(Ok(()), fs::create_dir_all)?;
    let out = File::create(says)?;
    let mut command = sys::quietly(program);
    command.args(words).current_dir(folder).stdin(Stdio::null()).stdout(out.try_clone()?).stderr(out);
    let done = command.spawn().and_then(|mut child| {
        let end = Instant::now() + Duration::from_secs(seconds);
        loop {
            match child.try_wait()? {
                Some(status) => return Ok(status.success()),
                None if Instant::now() < end => thread::sleep(Duration::from_millis(20)),
                None => {
                    let _ = child.kill();
                    return Err(io::ErrorKind::TimedOut.into());
                }
            }
        }
    });
    drop(command); // it still holds the file
    if let Err(why) = &done {
        writeln!(OpenOptions::new().append(true).open(says)?, "{}: {why}", program.display())?;
    }
    Ok((done.unwrap_or(false), String::from_utf8_lossy(&fs::read(says)?).trim().into()))
}

/// Writes a file, also when a program runs from the one that is there: that one gets another name, which Windows allows.
fn lay(file: &Path, data: &[u8]) -> io::Result<()> {
    if fs::read(file).is_ok_and(|old| old == data) {
        return Ok(());
    }
    file.parent().map_or(Ok(()), fs::create_dir_all)?;
    let beside = |end: &str| file.with_file_name(format!("{}{end}", file.file_name().unwrap_or_default().display()));
    let new = beside(".new");
    fs::write(&new, data)?;
    fs::rename(&new, file).or_else(|_| {
        let old =
            (0..99).map(|n| beside(&format!(".old{n}"))).find(|old| !old.exists() || fs::remove_file(old).is_ok());
        fs::rename(file, old.unwrap_or(beside(".old")))?;
        fs::rename(&new, file)
    })
}

/// Copies the parts of a download to where they belong. Only what is in them: Windows would remember beside each file that it
/// came from the internet, and then warn at every start.
fn lay_out(source: &Path, folder: &Path) -> io::Result<()> {
    let programs = folder.join(".venv").join("Scripts");
    for (part, name) in PROGRAMS {
        let (data, file) = (fs::read(source.join(part))?, programs.join(name));
        // Two names for one file take the space of one, where the drive can do that.
        if part != name && !file.exists() && fs::hard_link(programs.join(part), &file).is_ok() {
            continue;
        }
        lay(&file, &data)?;
    }
    REST.iter().try_for_each(|name| lay(&folder.join(name), &fs::read(source.join(name))?))
}

/// Runs inside a new version before anybody uses it: is every part of it there, and does it start?
fn try_out() -> Result<(), Trouble> {
    if !place::program().join("assets").join("lightsuit.ico").is_file() {
        return Err(Trouble::new("The pictures are missing."));
    }
    // It is there before any AI app looks for it, because some see only a private copy of what they add.
    host_key(&place::data()).map_err(|why| Trouble(format!("The key for AI apps cannot be written: {why}")))?;
    let connector = env::current_exe().unwrap_or_default().with_file_name("lightsuit-mcp.exe");
    let hello = br#"{"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"clientInfo": {"name": "try"}}}"#;
    let ask = || -> io::Result<Vec<u8>> {
        let mut child = sys::quietly(&connector).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
        if let Some(mut input) = child.stdin.take() {
            input.write_all(&[hello, &b"\n"[..]].concat())?;
        }
        Ok(child.wait_with_output()?.stdout)
    };
    let said = ask().map_err(|why| Trouble(format!("The part for AI apps does not start: {why}")))?;
    let name = Json::read(&said).and_then(|said| said.get("result")?.get("serverInfo")?.get("name")).map(Json::text);
    if name.as_deref() == Some("lightsuit") {
        return Ok(());
    }
    Err(Trouble(format!("The part for AI apps makes no sense: {}", String::from_utf8_lossy(&said))))
}

/// Whoever comes first makes the key by which the host and the connectors know each other.
fn host_key(data: &Path) -> io::Result<()> {
    let folder = data.join(".noca-creds");
    fs::create_dir_all(&folder)?;
    match File::create_new(folder.join("host-key")) {
        Ok(mut new) => new.write_all(&sys::random::<32>()?),
        Err(no) if no.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(no) => Err(no),
    }
}

/// Makes the version in this folder the one in use.
fn put(source: &Path, home: &Path, tell: Tell) -> Result<String, Trouble> {
    let version = version_in(source)?;
    let _alone = alone(home)?;
    let folder = home.join("versions").join(&version);
    if in_use(home) != version && folder.exists() && !clear(&folder) {
        return Err(Trouble::new(
            "That version still runs. Quit Lightsuit and the AI apps that use it, and try again.",
        ));
    }
    let log = home.join("data").join("logs").join("update.log");
    let laid_out = fs::create_dir_all(home.join("data")).and_then(|()| lay_out(source, &folder));
    laid_out.map_err(|why| {
        let _ = log.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| fs::write(&log, why.to_string()));
        Trouble(format!("The new version could not be prepared. See {}.", log.display()))
    })?;
    tell("Trying it out");
    let program = folder.join(".venv").join("Scripts").join("lightsuit.exe");
    let tried = run(&program, &["update".as_ref(), "--try".as_ref()], home, &log, 240);
    if !tried.is_ok_and(|(went_well, said)| went_well && said == version) {
        return Err(Trouble(format!("The new version does not start here. See {}.", log.display())));
    }
    lead_to(home, &version)?;
    list(home, &version);
    tidy(home);
    Ok(version)
}

/// What "Install Lightsuit" does.
fn install(source: &Path, tell: Tell) -> Result<(), Trouble> {
    if sys::build() < 19_041 {
        return Err(Trouble::new("Lightsuit needs Windows 10 from May 2020 or newer."));
    }
    let folder = env::var_os("LIGHTSUIT_FOLDER").filter(|folder| !folder.is_empty()).map(PathBuf::from);
    let home = folder.unwrap_or_else(|| Places::here().local.join("Programs").join("Lightsuit"));
    let home = std::path::absolute(&home).unwrap_or(home);
    let before = in_use(&home);
    let version = put(source, &home, tell)?;
    if !is_portable() {
        let what = sys::Shortcut {
            program: &scripts(&home).join("lightsuit-gui.exe"),
            folder: &home,
            icon: &home.join("current").join("assets").join("lightsuit.ico"),
            about: "Any AI puts it on and works on your computer while you watch",
        };
        sys::write_shortcuts(&shortcuts(), &what);
        start(&home, !before.is_empty());
    }
    tell(&format!("Lightsuit {version} is ready. You find it in the Start menu."));
    Ok(())
}

/// Everything stays inside one folder, so nothing outside knows of it.
fn is_portable() -> bool {
    env::var("LIGHTSUIT_PORTABLE").is_ok_and(|text| !text.is_empty())
}

/// The version that "current" leads to.
pub fn in_use(home: &Path) -> String {
    version_in(&home.join("current")).unwrap_or_default()
}

fn before(home: &Path) -> String {
    fs::read_to_string(home.join("data").join("before")).unwrap_or_default()
}

fn lead_to(home: &Path, version: &str) -> Result<(), Trouble> {
    let before = in_use(home);
    sys::lead(&home.join("current"), &home.join("versions").join(version)).map_err(|_| {
        let place = home.display();
        Trouble(format!("Lightsuit cannot be set up in {place}. Choose a folder on this computer's own drive."))
    })?;
    if !before.is_empty() && before != version {
        let _ = fs::write(home.join("data").join("before"), before);
    }
    Ok(())
}

/// Returns to the version from before the last update.
fn back(home: &Path) -> Result<String, Trouble> {
    let version = before(home);
    if !is_version(&version) || !home.join("versions").join(&version).join(".venv").is_dir() {
        return Err(Trouble::new("There is no earlier version to go back to."));
    }
    lead_to(home, &version)?;
    list(home, &version);
    Ok(version)
}

/// Deletes a version, unless something in it still runs.
fn clear(folder: &Path) -> bool {
    if !sys::runs_in(folder) {
        let _ = fs::remove_dir_all(folder);
    }
    !folder.exists()
}

/// Only the version in use and the one before it are worth their space.
fn tidy(home: &Path) {
    let (now, before) = (in_use(home), before(home));
    if now.is_empty() {
        return; // nobody knows what is needed
    }
    let versions = fs::read_dir(home.join("versions")).into_iter().flatten().flatten();
    let mut versions: Vec<PathBuf> = versions.map(|version| version.path()).collect();
    let is_kept =
        |folder: &Path| folder.file_name().is_some_and(|name| name == now.as_str() || name == before.as_str());
    versions.retain(|folder| is_kept(folder) || !clear(folder));
    // All versions before 0.6 shared one Python, which was brought by uv. The connectors that AI apps have open still use it.
    let is_old = |folder: &PathBuf| folder.join(".venv").join("pyvenv.cfg").is_file();
    if !is_old(&home.join("current")) {
        let _ = fs::remove_file(home.join("uv.exe"));
        let _ = fs::remove_dir_all(home.join("cache"));
        if !versions.iter().any(is_old) {
            clear(&home.join("python"));
        }
    }
}

/// Gets the newest version. It knows best how to install itself, so it does. Nothing when there is no newer one.
fn update(home: &Path, tell: Tell) -> Result<Option<String>, Trouble> {
    let release = newest()?;
    if order(&release.version) <= order(&in_use(home)) {
        return Ok(None);
    }
    let place = Passing::new().ok_or(Trouble::new("The new version could not be installed."))?;
    let source = fetch(&release, &place.0, tell)?;
    if version_in(&source).ok().as_ref() != Some(&release.version) {
        return Err(Trouble::new("The download is another version than promised, so it was not used."));
    }
    tell("Getting it ready. You can go on working.");
    let words = ["update".as_ref(), "--put".as_ref(), source.as_os_str(), "--home".as_ref(), home.as_os_str()];
    let done = run(&source.join("lightsuit.exe"), &words, home, &place.0.join("said.txt"), 2400);
    match done {
        Ok((true, _)) => Ok(Some(release.version)),
        Ok((false, said)) if !said.is_empty() => Err(Trouble(said.lines().last().unwrap_or_default().into())),
        _ => Err(Trouble::new("The new version could not be installed.")),
    }
}

/// A folder of our own for a moment.
struct Passing(PathBuf);

impl Passing {
    fn new() -> Option<Passing> {
        let name: String = sys::random::<6>().ok()?.iter().map(|byte| format!("{byte:02x}")).collect();
        let folder = env::temp_dir().join(format!("lightsuit-{name}"));
        fs::create_dir(&folder).ok()?;
        Some(Passing(folder))
    }
}

impl Drop for Passing {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// --- Windows' own list of apps ----------------------------------------------------------------

/// Shows up under "Installed apps" in the Settings, where people look to remove something.
fn list(home: &Path, version: &str) {
    if is_portable() {
        return;
    }
    let icon = home.join("current").join("assets").join("lightsuit.ico");
    let remove = format!("\"{}\" remove", scripts(home).join("lightsuit.exe").display());
    for (name, value) in [
        ("DisplayName", "Lightsuit"),
        ("DisplayVersion", version),
        ("Publisher", "Pedrowtst"),
        ("DisplayIcon", &icon.display().to_string()),
        ("InstallLocation", &home.display().to_string()),
        ("URLInfoAbout", PAGE),
        ("UninstallString", &remove),
        ("NoModify", "1"),
        ("NoRepair", "1"),
    ] {
        sys::note(LISTED, name, value);
    }
}

fn shortcuts() -> Vec<PathBuf> {
    sys::shortcut_folders().into_iter().map(|folder| folder.join("Lightsuit.lnk")).collect()
}

/// Whether a file names this folder, in one of the ways in which Windows writes letters down.
fn names(file: &Path, folder: &Path) -> bool {
    let (data, folder) = (fs::read(file).unwrap_or_default(), folder.display().to_string().to_lowercase());
    let wide = |from: usize| -> String {
        let units: Vec<u16> =
            data[from.min(data.len())..].chunks_exact(2).map(|two| u16::from_le_bytes([two[0], two[1]])).collect();
        String::from_utf16_lossy(&units).to_lowercase()
    };
    let narrow: String = data.iter().map(|byte| char::from(*byte)).collect();
    [narrow.to_lowercase(), wide(0), wide(1)].iter().any(|text| text.contains(&folder))
}

/// Takes Lightsuit off this computer, with its settings and its entries in the AI apps.
///
/// Only what Lightsuit has made itself is deleted, and its folder only once that is empty.
fn remove(home: &Path, places: &Places, tell: Tell) -> Result<(), Trouble> {
    for app in places.apps().into_iter().filter(|app| app.is_connected()) {
        match app.disconnect() {
            Ok(()) => tell(&format!("Disconnected {}", app.name)),
            Err(why) => tell(&why.0),
        }
    }
    if !is_portable() {
        make_room(door(), "999");
        for file in shortcuts().iter().filter(|file| names(file, home)) {
            let _ = fs::remove_file(file);
        }
        sys::forget(LISTED);
    }
    let _ = fs::remove_dir(home.join("current"));
    // This very program runs from that folder, so Windows deletes it as soon as we are gone.
    let ours = OURS.map(|name| format!("'{name}'")).join(", ");
    let after = format!(
        "$ErrorActionPreference = 'SilentlyContinue'
        Wait-Process -Id $env:LS_ME
        for ($i = 0; $i -lt 60; $i++) {{
            Start-Sleep 1
            $left = {ours} | ForEach-Object {{ Join-Path $env:LS_HOME $_ }} | Where-Object {{ Test-Path -LiteralPath $_ }}
            if (-not $left) {{ break }}
            $left | ForEach-Object {{ Remove-Item -LiteralPath $_ -Recurse -Force }}
        }}
        [IO.Directory]::Delete($env:LS_HOME)"
    );
    let words = ["powershell", "-NoProfile", "-NonInteractive", "-Command", &after].map(OsStr::new);
    let own = std::process::id().to_string();
    let _ = sys::start(&words, &env::temp_dir(), &[("LS_ME", own.as_ref()), ("LS_HOME", home.as_os_str())]);
    tell("Lightsuit is gone. AI apps notice when they are opened again.");
    Ok(())
}

// --- the one that is open -------------------------------------------------------------------

/// What an update does to this computer. The tests have another one.
pub trait Way: Send + Sync {
    fn newest(&self) -> Result<Release, Trouble>;
    fn update(&self, tell: Tell) -> Result<Option<String>, Trouble>;
    fn start(&self);
    fn tidy(&self);
}

pub struct Installed(pub PathBuf);

impl Way for Installed {
    fn newest(&self) -> Result<Release, Trouble> {
        newest()
    }
    fn update(&self, tell: Tell) -> Result<Option<String>, Trouble> {
        update(&self.0, tell)
    }
    fn start(&self) {
        start(&self.0, true); // and that one asks this one to make room
    }
    fn tidy(&self) {
        if let Ok(_alone) = alone(&self.0) {
            tidy(&self.0);
        }
    }
}

/// Looks once a day, offers a new version once, and installs it when the person says so.
pub struct Updates {
    bar: Arc<dyn Bar>,
    way: Box<dyn Way>,
    data: PathBuf,
    version: String,
    is_installed: bool,
    /// Whether no AI is at work.
    idle: Box<dyn Fn() -> bool + Send + Sync>,
    busy: Mutex<()>,
    over: (Mutex<bool>, Condvar),
}

const FIRST: Duration = Duration::from_secs(25);
const EVERY: Duration = Duration::from_secs(24 * 3600);

impl Updates {
    pub fn new(
        bar: Arc<dyn Bar>,
        way: Box<dyn Way>,
        data: PathBuf,
        version: &str,
        is_installed: bool,
        idle: Box<dyn Fn() -> bool + Send + Sync>,
    ) -> Arc<Updates> {
        let (busy, over) = Default::default();
        Arc::new(Updates { bar, way, data, version: version.into(), is_installed, idle, busy, over })
    }

    /// Looks by itself from now on.
    pub fn watch(self: &Arc<Self>) {
        let own = self.clone();
        thread::spawn(move || own.keep_looking());
    }

    pub fn close(&self) {
        *self.over.0.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.over.1.notify_all();
    }

    /// True when it is over before that.
    fn wait(&self, time: Duration) -> bool {
        let over = self.over.0.lock().unwrap_or_else(PoisonError::into_inner);
        *self.over.1.wait_timeout_while(over, time, |over| !*over).unwrap_or_else(PoisonError::into_inner).0
    }

    /// With something that the person waits for.
    pub fn is_busy(&self) -> bool {
        matches!(self.busy.try_lock(), Err(TryLockError::WouldBlock))
    }

    pub fn on_event(self: &Arc<Self>, event: &Event) {
        let own = self.clone();
        match event {
            Event::UpdateLook => _ = thread::spawn(move || own.look(true)),
            Event::UpdateNow => _ = thread::spawn(move || own.install()),
            _ => {}
        }
    }

    fn show(&self, state: News, version: &str, note: &str) {
        self.bar.send(Command::News { state, version: version.into(), note: note.into() });
    }

    /// However often Lightsuit starts: when it has looked is written down.
    fn next(&self) -> Duration {
        let looked = fs::metadata(self.data.join("update-looked")).and_then(|file| file.modified());
        let ago = looked.map_or(EVERY, |looked| SystemTime::now().duration_since(looked).unwrap_or_default());
        FIRST.max(EVERY.saturating_sub(ago))
    }

    fn keep_looking(&self) {
        while !self.wait(self.next()) {
            let _ = fs::write(self.data.join("update-looked"), "");
            self.look(false);
            self.way.tidy(); // what the last update had to leave, because it was still in use
        }
    }

    /// Asked for, there is always an answer. By itself, it speaks up once for each version.
    fn look(&self, asked: bool) {
        let Ok(_busy) = self.busy.try_lock() else { return };
        match self.way.newest() {
            Ok(release) if order(&release.version) <= order(&self.version) => {
                if asked {
                    self.show(News::Same, &self.version, "");
                }
            }
            Ok(release) => {
                let seen = self.data.join("update-seen");
                if !asked && fs::read_to_string(&seen).is_ok_and(|seen| seen == release.version) {
                    return;
                }
                self.show(if self.is_installed { News::New } else { News::Source }, &release.version, "");
                let _ = fs::write(seen, release.version);
            }
            Err(why) if asked => self.show(News::Trouble, "", &why.0),
            Err(_) => {}
        }
    }

    fn install(&self) {
        let Ok(_busy) = self.busy.try_lock() else { return };
        match self.way.update(&|text| self.show(News::Busy, "", text)) {
            Ok(None) => self.show(News::Same, &self.version, ""),
            Ok(Some(version)) => {
                if !(self.idle)() {
                    self.show(News::Wait, &version, "");
                }
                while !(self.idle)() && !self.wait(Duration::from_secs(1)) {}
                if !self.wait(Duration::ZERO) {
                    self.way.start();
                }
            }
            Err(why) => self.show(News::Trouble, "", &why.0),
        }
    }
}

fn start(home: &Path, updated: bool) {
    let program = scripts(home).join("lightsuit-gui.exe");
    let words = [program.as_os_str(), OsStr::new("--updated")];
    let _ = sys::start(&words[..1 + usize::from(updated)], home, &[]);
}

// --- from a command line --------------------------------------------------------------------

const HELP: &str = "usage: lightsuit update [--check | --back]

Bring Lightsuit up to date.

  --check  only say whether there is a newer version
  --back   return to the version from before the last update";

/// lightsuit update [--check | --back], lightsuit remove
pub fn main(words: &[String], version: &str, say: Tell) -> u8 {
    let (mut what, mut source, mut home, mut rest) = ("", None, None, words.iter());
    while let Some(word) = rest.next() {
        match word.as_str() {
            "--home" => home = rest.next().map(PathBuf::from),
            "--put" if what.is_empty() => (what, source) = ("--put", rest.next().map(PathBuf::from)),
            "--check" | "--back" | "--install" | "--try" | "--remove" if what.is_empty() => what = word,
            "-h" | "--help" => {
                say(HELP);
                return 0;
            }
            _ => {
                say(&format!("{HELP}\n\nlightsuit update: error: not together, or not known: {word}"));
                return 2;
            }
        }
    }
    match go(what, source, home, version, say) {
        Ok(code) => code,
        Err(why) => {
            say(&why.0);
            1
        }
    }
}

fn go(what: &str, source: Option<PathBuf>, home: Option<PathBuf>, version: &str, say: Tell) -> Result<u8, Trouble> {
    match what {
        "--try" => {
            try_out()?;
            say(version);
        }
        "--put" => {
            // What an older version asks for.
            let (Some(source), Some(home)) = (source, home) else { return Ok(2) };
            say(&format!("Lightsuit {} is ready.", put(&source, &home, say)?));
        }
        "--install" => install(env::current_exe().unwrap_or_default().parent().unwrap_or(Path::new("")), say)?,
        "--check" => {
            let release = newest()?;
            if order(&release.version) > order(version) {
                say(&format!("Lightsuit {} is out, this is {version}. {}", release.version, release.page));
            } else {
                say(&format!("Lightsuit {version} is the newest version."));
            }
        }
        _ if !place::is_installed() => {
            say(&format!(
                "This Lightsuit runs from its source code. Bring it up to date with: git pull, then cargo build --release.\n\
                 The finished app, which updates itself: {PAGE}/releases/latest"
            ));
            return Ok(1);
        }
        "--remove" => {
            let what = format!("This removes Lightsuit, its settings and its logs from {}.", place::home().display());
            if !sure(&what, say) {
                say("Nothing has changed.");
                return Ok(1);
            }
            remove(&place::home(), &Places::here(), say)?;
        }
        _ => {
            let done = if what == "--back" { Some(back(&place::home())?) } else { update(&place::home(), say)? };
            match done {
                Some(done) => {
                    say(&format!(
                        "Lightsuit {done} is ready. Open it again to use it. AI apps use it after their next start."
                    ));
                }
                None => say(&format!("Lightsuit {version} is the newest version.")),
            }
        }
    }
    Ok(0)
}

/// Asks before something that cannot be undone: in a window, or whoever has started this if that is a program.
fn sure(what: &str, say: Tell) -> bool {
    if !sys::has_input() {
        return sys::ask(&format!("{what}\n\nGo on?"));
    }
    say(what);
    say("Go on? (y/n) ");
    let mut said = String::new();
    let _ = io::stdin().read_line(&mut said);
    ["y", "yes"].contains(&said.trim().to_lowercase().as_str())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;
    use crate::tests::{Folder, Told, until};

    /// Says what it is told to say, and counts how often it is asked to start the new version.
    #[derive(Clone, Default)]
    struct Made {
        newest: Arc<Mutex<Option<String>>>,
        update: Arc<Mutex<Option<String>>>,
        started: Arc<AtomicU32>,
        tidied: Arc<AtomicU32>,
    }

    impl Way for Made {
        fn newest(&self) -> Result<Release, Trouble> {
            let version = self.newest.lock().unwrap().clone().ok_or(Trouble::new("No internet."))?;
            Ok(Release { version, url: String::new(), sha256: String::new(), page: page() })
        }
        fn update(&self, tell: Tell) -> Result<Option<String>, Trouble> {
            tell("Downloading");
            self.update.lock().unwrap().clone().map(Some).ok_or(Trouble::new("No space."))
        }
        fn start(&self) {
            self.started.fetch_add(1, Ordering::Relaxed);
        }
        fn tidy(&self) {
            self.tidied.fetch_add(1, Ordering::Relaxed);
        }
    }

    struct Test {
        bar: Arc<Told>,
        way: Made,
        folder: Folder,
    }

    impl Test {
        fn new() -> Test {
            Test { bar: Arc::default(), way: Made::default(), folder: Folder::new() }
        }

        fn updates(&self, is_installed: bool, idle: impl Fn() -> bool + Send + Sync + 'static) -> Arc<Updates> {
            let data = self.folder.to_path_buf();
            Updates::new(self.bar.clone(), Box::new(self.way.clone()), data, "1.0", is_installed, Box::new(idle))
        }

        fn newest(&self, version: &str) {
            *self.way.newest.lock().unwrap() = Some(version.into()).filter(|version: &String| !version.is_empty());
        }

        /// What the bar was told since the last time.
        fn shown(&self) -> Vec<(News, String, String)> {
            let news = |command| match command {
                Command::News { state, version, note } => (state, version, note),
                other => panic!("{other:?}"),
            };
            self.bar.all().into_iter().map(news).collect()
        }
    }

    fn news(state: News, version: &str, note: &str) -> Vec<(News, String, String)> {
        vec![(state, version.into(), note.into())]
    }

    #[test]
    fn it_speaks_up_once_for_each_version() {
        let test = Test::new();
        let updates = test.updates(true, || true);
        test.newest("1.1");
        updates.look(false);
        updates.look(false);
        assert_eq!(test.shown(), news(News::New, "1.1", ""));
        updates.look(true);
        assert_eq!(test.shown(), news(News::New, "1.1", ""));
        test.newest("1.0");
        updates.look(false);
        assert_eq!(test.shown(), []);
        updates.look(true);
        assert_eq!(test.shown(), news(News::Same, "1.0", ""));
        test.newest("");
        updates.look(false);
        assert_eq!(test.shown(), []);
        updates.look(true);
        assert_eq!(test.shown(), news(News::Trouble, "", "No internet."));
        test.updates(true, || true).look(false); // it has forgotten nothing when it is opened again
        test.newest("1.1");
        test.updates(true, || true).look(false);
        assert_eq!(test.shown(), []);
    }

    #[test]
    fn it_looks_once_a_day_however_often_it_starts() {
        let test = Test::new();
        assert_eq!(test.updates(true, || true).next(), FIRST);
        let looked = test.folder.put("update-looked", "");
        let after = test.updates(true, || true).next();
        assert!(after <= EVERY && after > EVERY - Duration::from_secs(60));
        let set = |ago: u64| {
            let file = OpenOptions::new().write(true).open(&looked).unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(ago)).unwrap();
            test.updates(true, || true).next()
        };
        assert!(set(3600) < EVERY - Duration::from_secs(3590));
        assert_eq!(set(23 * 3600 + 3590), FIRST);
        assert_eq!(set(100 * 24 * 3600), FIRST);
    }

    #[test]
    fn it_stops_looking_when_lightsuit_closes() {
        let test = Test::new();
        let updates = test.updates(true, || true);
        updates.watch();
        updates.close();
        until("only the test has it", || Arc::strong_count(&updates) == 1);
        assert_eq!((test.shown(), test.way.tidied.load(Ordering::Relaxed)), (vec![], 0));
    }

    #[test]
    fn a_copy_of_the_source_is_only_told() {
        let test = Test::new();
        test.newest("1.1");
        test.updates(false, || true).look(true);
        assert_eq!(test.shown(), news(News::Source, "1.1", ""));
    }

    #[test]
    fn the_new_version_waits_until_the_ai_is_done() {
        let test = Test::new();
        let asked = AtomicU32::new(0);
        let updates = test.updates(true, move || asked.fetch_add(1, Ordering::Relaxed) >= 2);
        *test.way.update.lock().unwrap() = Some("1.1".into());
        updates.install();
        assert_eq!(test.shown(), [news(News::Busy, "", "Downloading"), news(News::Wait, "1.1", "")].concat());
        assert_eq!(test.way.started.load(Ordering::Relaxed), 1);
        *test.way.update.lock().unwrap() = None;
        updates.install();
        assert_eq!(test.shown(), [news(News::Busy, "", "Downloading"), news(News::Trouble, "", "No space.")].concat());
        assert_eq!(test.way.started.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn it_does_not_start_again_once_the_person_has_closed_it() {
        let test = Test::new();
        *test.way.update.lock().unwrap() = Some("1.1".into());
        let updates = test.updates(true, || false);
        let own = updates.clone();
        let installs = thread::spawn(move || own.install());
        until("it is at work", || updates.is_busy());
        updates.look(true); // one thing at a time
        updates.close();
        installs.join().unwrap();
        assert!(!updates.is_busy());
        assert_eq!(test.shown(), [news(News::Busy, "", "Downloading"), news(News::Wait, "1.1", "")].concat());
        assert_eq!(test.way.started.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn it_deletes_nothing_when_it_does_not_know_what_is_in_use() {
        let home = Folder::new();
        home.put("versions/1.0/x", "");
        home.put("versions/1.1/x", "");
        home.put("uv.exe", "");
        tidy(&home);
        assert_eq!(
            (home.names("versions"), home.names("")),
            (vec!["1.0".into(), "1.1".into()], vec!["uv.exe".into(), "versions".to_string()])
        );
        home.put("current/src/lightsuit/__init__.py", "__version__ = \"1.1\"");
        tidy(&home);
        assert_eq!(
            (home.names("versions"), home.names("")),
            (vec!["1.1".into()], vec!["current".into(), "versions".to_string()])
        );
    }

    #[test]
    fn what_it_downloads_from() {
        let why = Trouble::new("Lightsuit only downloads over a safe connection.");
        for address in
            ["http://example.com/latest.json", "ftp://127.0.0.1/x", "file:///C:/x", "http://127.0.0.1.example.com/"]
        {
            assert_eq!(get(address, 1, 1), Err(why.clone()));
        }
        assert!(order("1.9.2") < order("1.10") && order("1.0") < order("1.0.1"));
        assert!(
            ["1.0", "0.10.3"].into_iter().all(is_version)
                && !["", "1", "1.", ".1", "1..2", "1.x", "../1.0"].into_iter().any(is_version)
        );
    }

    #[test]
    fn it_finds_its_own_shortcuts() {
        let folder = Folder::new();
        let home = Path::new(r"C:\Users\José\AppData\Local\Programs\Lightsuit");
        let text = r"xC:\Users\JOSÉ\AppData\Local\Programs\Lightsuit\current\.venv";
        let wide = |text: &str| text.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        for (data, own) in [
            (wide(text), true),
            ([vec![1], wide(text)].concat(), true),
            (text.chars().map(|c| c as u8).collect(), true),
            (wide(r"C:\Program Files\Lightsuit"), false),
            (vec![], false),
        ] {
            assert_eq!(names(&folder.put("x.lnk", data), home), own);
        }
        assert!(!names(&folder.join("nothing.lnk"), home));
    }
}
