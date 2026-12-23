// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Does with a finished download what people do with it: install it, open it, let an AI app use it, update to it, go back,
//! and remove it. In the end, nothing of it is left.
//!
//! This changes the computer it runs on and takes over its mouse, so it only runs on a test machine, where CI is set, and
//! only where there is no Lightsuit yet.

use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread::{self, sleep};
use std::time::{Duration, Instant};
use std::{env, fs, process};

use serde_json::{Value, json};

use crate::app::App;
use crate::computer::*;
use crate::patience::{Done, PATIENCE, locked, lost, until};
use crate::person::Person;
use crate::programs::{CONNECTOR, quietly};
use crate::server::{Answer, Server};
use crate::witness::{Witness, now};

const PACKAGE: &str = "Lightsuit-Windows.zip";
const LATEST: &str = "latest.json";
const RELEASE: &str = "https://github.com/Pedrowtst/lightsuit/releases/latest/download";
const TOOLS: [&str; 4] = ["look", "act", "react", "show"];
/// Lightsuit looks for a new version 25 seconds after it was opened, and then the person has to read what it says.
const LONG: Duration = Duration::from_secs(180);
/// Whatever hangs, the end of this is not to wait for. All of it usually takes three minutes.
const LIMIT: Duration = Duration::from_secs(15 * 60);

fn is_true(what: &str, is_so: bool) -> Done {
    if is_so { Ok(()) } else { lost(format!("NOT SO: {what}")) }
}

fn is_same<T: PartialEq + std::fmt::Debug>(what: &str, is: T, should_be: T) -> Done {
    if is == should_be { Ok(()) } else { lost(format!("{what} is {is:?}, and should be {should_be:?}")) }
}

/// Waits for it, and says how long that took.
fn comes(what: &str, patience: Duration, mut is_so: impl FnMut() -> bool) -> Done {
    let began = Instant::now();
    until(what, patience, || is_so().then_some(()))?;
    println!("  {what} ({:.1} s)", began.elapsed().as_secs_f64());
    Ok(())
}

fn indented(said: &str) -> String {
    said.lines().collect::<Vec<_>>().join("\n  ")
}

// --- versions -------------------------------------------------------------------------------------

/// Where the updater looks for it, too.
fn version_in(folder: &Path) -> Done<String> {
    let file = folder.join("version.txt");
    match fs::read_to_string(&file) {
        Ok(version) => Ok(version.trim().into()),
        Err(why) => lost(format!("{}: {why}", file.display())),
    }
}

fn current() -> Done<String> {
    version_in(&home().join("current"))
}

fn folder_of(version: &str) -> PathBuf {
    home().join("versions").join(version)
}

/// The same download with a lower number, wherever that stands in it. So there is something to update from.
///
/// A program has its number as a text, and where it only copies that text, in two parts: the first four letters, and then
/// the rest. So the older one differs in those four, and is as long: 0.6.1 becomes 0.0.1.
fn older(new: &Path, old: &Path, version: &str) -> Done<String> {
    let Some((four, rest)) = version.split_at_checked(4) else { return lost(format!("{version} is too short.")) };
    let lower = four.replace(|c: char| c.is_ascii_digit(), "0");
    is_true("the version has a lower one", lower != four)?;
    let wide = |text: &str| text.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
    copy(new, old, &|data| {
        swap(data, four.as_bytes(), lower.as_bytes());
        swap(data, &wide(version), &wide(&format!("{lower}{rest}")));
    })?;
    Ok(format!("{lower}{rest}"))
}

fn copy(from: &Path, to: &Path, change: &dyn Fn(&mut Vec<u8>)) -> Done {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let there = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy(&entry.path(), &there, change)?;
            continue;
        }
        let mut data = fs::read(entry.path())?;
        change(&mut data);
        fs::write(there, data)?;
    }
    Ok(())
}

/// Puts these bytes wherever the others are, which are as many.
fn swap(data: &mut [u8], old: &[u8], new: &[u8]) {
    let mut from = 0;
    while let Some(at) = data[from..].windows(old.len()).position(|part| part == old) {
        data[from + at..][..new.len()].copy_from_slice(new);
        from += at + old.len();
    }
}

// --- what people and AI apps do -------------------------------------------------------------------

/// An AI app with its connector, which it keeps open all day. It would show a black window if one opened.
fn app() -> Done<App> {
    App::open(quietly(program(CONNECTOR)), "claude-ai")
}

/// The AI looks at the whole desktop. In a few words, what came back.
fn look(app: &mut App) -> Done<String> {
    let began = Instant::now();
    let said = app.call("look", json!({}))?;
    is_true(&format!("an answer and no refusal: {said}"), !app.refused && !said.is_empty())?;
    let picture = if app.picture.is_empty() { "" } else { " and a picture" };
    Ok(format!("a text{picture} in {:.1} s", began.elapsed().as_secs_f64()))
}

/// As with "Extract All".
fn unpack(package: &Path, place: &Path) -> Done<PathBuf> {
    fs::create_dir_all(place)?;
    let tar = PathBuf::from(env::var_os("SystemRoot").unwrap_or_default()).join("System32").join("tar.exe");
    run(quietly(tar).arg("-xf").arg(package).arg("-C").arg(place), "", 0)?;
    Ok(place.join("Lightsuit"))
}

/// As with a double click on "Install Lightsuit".
fn install(download: &Path) -> Done<String> {
    let version = version_in(download)?;
    println!("Installing {version}");
    let began = Instant::now();
    let said = run(quietly("cmd").arg("/c").arg(download.join("Install Lightsuit.cmd")), "", 0)?;
    let took = began.elapsed().as_secs_f64();
    println!("  {} ({took:.1} s, {:.1} MB)", indented(&said), size_of_folder(&home()));
    Ok(version)
}

/// Whether this version is there, and does what it should.
fn check(download: &Path, version: &str, black: usize) -> Done {
    is_same("the version in use", current()?, version.into())?;
    for part in ["lightsuit.exe", CONNECTOR, "assets/lightsuit.ico", "LICENSE", "NOTICE", "README.md", "THIRD-PARTY.md"]
    {
        is_true(
            &format!("{part} is the one of the download"),
            fs::read(download.join(part))? == fs::read(program(part))?,
        )?;
    }
    is_same("what it calls itself", lightsuit(&["--version"])?, format!("Lightsuit {version}"))?;
    let mut app = app()?;
    is_same("what the connector calls itself", &*app.version, version)?;
    let tools = app.ask("tools/list", json!({}))?;
    let names: Vec<_> =
        tools["tools"].as_array().into_iter().flatten().filter_map(|tool| tool["name"].as_str()).collect();
    is_same("the list of tools", &names[..], &TOOLS[..])?;
    for name in ["lightsuit.exe", CONNECTOR] {
        is_true(&format!("{name} opens no black window"), !opens_a_console(&program(name))?)?;
    }
    is_same("the version in the list of apps", listed().as_deref(), Some(version))?;
    is_true("both shortcuts are there", shortcuts().len() == 2 && shortcuts().iter().all(|file| file.is_file()))?;
    comes("it is open", PATIENCE, is_open)?;
    photo(&format!("{version} is open"));
    println!("  an AI app looks: {}", look(&mut app)?);
    photo(&format!("{version} after a look"));
    is_same("the number of black windows", black_windows(), black)?;
    let said = in_a_console("--version")?;
    is_true(&format!("a console shows the version: {said}"), said.contains(&format!("Lightsuit {version}")))?;
    app.close()?;
    is_same("what Windows says about it", about(&program("lightsuit.exe"))?, format!("Lightsuit {version}"))?;
    println!("  {version} works: version, connector, tools, shortcuts, list of apps");
    Ok(())
}

/// It makes room for a newer one that wants to open.
fn close_it() -> Done {
    knock("WAKE 999\n");
    until("it closes", PATIENCE, || (running(&home(), "lightsuit.exe") == 0).then_some(()))
}

fn open_it() -> Command {
    let mut command = quietly(program("lightsuit.exe"));
    command.current_dir(home());
    command
}

/// An AI app needs the desktop, and Lightsuit is not open. A small host comes by itself, and leaves when it is opened.
fn without_it() -> Done {
    close_it()?;
    let mut app = app()?;
    println!("  while it is not open, an AI app looks: {}", look(&mut app)?);
    is_true("a small host came, and nothing else", !is_open() && running(&home(), "lightsuit.exe") == 1)?;
    // As with a double click on the desktop.
    let Some(shortcut) = shortcuts().into_iter().next() else { return lost("There is no shortcut.") };
    quietly("cmd").raw_arg(format!("/c start \"\" \"{}\"", shortcut.display())).status()?;
    comes("opened by its shortcut, it takes over", PATIENCE, || is_open() && running(&home(), "lightsuit.exe") == 1)?;
    println!("  and the AI app looks again: {}", look(&mut app)?);
    app.close()
}

/// Whether this version can get a newer one over the internet some day, which nobody could repair later. It asks the real
/// address, and downloads the real newest release, which it then has to refuse, because it is told another number.
fn ask_github(site: &Site) -> Done {
    println!("  the real address says: {}", lightsuit(&["update", "--check"])?);
    let curl = PathBuf::from(env::var_os("SystemRoot").unwrap_or_default()).join("System32").join("curl.exe");
    let real = run(quietly(curl).args(["-sSfL", "--retry", "5", &format!("{RELEASE}/{LATEST}")]), "", 0)?;
    let real: Value = serde_json::from_str(&real)?;
    let told = json!({"version": "99.0", "url": format!("{RELEASE}/{PACKAGE}"), "sha256": real["sha256"]});
    site.put("/real.json", told.to_string().into_bytes());
    let mut update = quietly(program("lightsuit.exe"));
    let said = run(update.arg("update").env("LIGHTSUIT_NEWEST", site.address("/real.json")), "", 1)?;
    let said = said.lines().last().unwrap_or_default();
    let refusals = [
        "The download is not a Lightsuit package.", // 0.5 was one in another form
        "The download is another version than promised, so it was not used.",
    ];
    is_true(&format!("it refuses the real download: {said}"), refusals.contains(&said))?;
    println!("  the real download arrives whole, and it says: {said}");
    Ok(())
}

/// How long it takes from opening it until its bar can be seen. The middle one of a few.
fn measure() -> Done {
    let mut times = vec![];
    for _ in 0..5 {
        close_it()?;
        sleep(Duration::from_secs(1));
        let began = Instant::now();
        open_it().env("LIGHTSUIT_TIMES", "1").spawn()?;
        while !can_be_seen() {
            is_true("its bar can be seen", began.elapsed() < PATIENCE)?;
            sleep(Duration::from_millis(2));
        }
        times.push(began.elapsed().as_millis());
        until("it is open", PATIENCE, || is_open().then_some(()))?;
    }
    let middle = |times: &mut Vec<u128>| {
        times.sort_unstable();
        times.get(times.len() / 2).copied()
    };
    println!(
        "  from opening it to the window of its bar, in ms: {times:?}, so typically {:?}",
        middle(&mut times.clone())
    );
    // The bar also says itself when it has drawn its first picture.
    let mut drawn: Vec<u128> = vec![];
    for (_, text) in logs() {
        let lines = text.lines().filter(|line| line.contains("first picture"));
        drawn.extend(
            lines.filter_map(|line| {
                Some(line.split(" ms").next()?.split(' ').next_back()?.parse::<f64>().ok()? as u128)
            }),
        );
    }
    if let Some(middle) = middle(&mut drawn.clone()) {
        println!("  from opening it to its first picture, in ms: {drawn:?}, so typically {middle}");
    }
    Ok(())
}

/// The one that is installed gets the new one, from a server on this computer.
fn update(dist: &Path, site: &Site, person: &Person) -> Done {
    let (old, mut told) = (current()?, serde_json::from_slice::<Value>(&fs::read(dist.join(LATEST))?)?);
    let new = told["version"].as_str().unwrap_or_default().to_owned();
    println!("Updating {old} to {new}");
    told["url"] = site.address("/l.zip").into();
    site.put("/l.zip", fs::read(dist.join(PACKAGE))?);
    site.put("/latest.json", told.to_string().into_bytes());
    let mut app = app()?; // it stays open through all of this
    println!("  the AI app looks: {}", look(&mut app)?);
    close_it()?;
    for name in ["update-looked", "update-seen"] {
        let _ = fs::remove_file(home().join("data").join(name));
    }
    // As on every computer: some time after it was opened, it offers the new one, and the person presses "Update".
    person.presses(&["Update", "Allow for this task", "Allow"]);
    open_it().env("LIGHTSUIT_NEWEST", site.address("/latest.json")).spawn()?;
    let is_new = || current().is_ok_and(|version| version == new);
    comes("the person has pressed Update, and the new one is laid out", LONG, is_new)?;
    let opens = || running(&folder_of(&new), "lightsuit.exe") > 0;
    comes("the new one has opened itself", PATIENCE, opens)?;
    let is_alone = || running(&folder_of(&old), "lightsuit.exe") == 0 && is_open();
    comes(&format!("{old} has made room for it"), PATIENCE, is_alone)?;
    sleep(Duration::from_secs(2));
    photo(&format!("{new} right after the update"));
    println!("  the AI app still has the connector of {old}, and looks: {}", look(&mut app)?);
    is_true("the connector of the app has gone on all the time", app.is_connected() && app.version == old)?;
    is_true("one can still go back", folder_of(&old).is_dir())?;
    app.close()?;
    println!("  with the version before: {:.1} MB", size_of_folder(&home()));
    Ok(())
}

/// To the version from before the update, and from there to this one again.
fn back_and_forth(old: &str, new: &str) -> Done {
    for version in [old, new] {
        lightsuit(&["update", "--back"])?;
        is_same("the version in use", &*current()?, version)?;
        is_same("what it calls itself", lightsuit(&["--version"])?, format!("Lightsuit {version}"))?;
        let mut app = app()?;
        is_same("what the connector calls itself", &*app.version, version)?;
        let tools = app.ask("tools/list", json!({}))?;
        is_same("the number of tools", tools["tools"].as_array().map(Vec::len), Some(TOOLS.len()))?;
        app.close()?;
    }
    println!("  back to {old} and to {new} again works");
    Ok(())
}

fn remove() -> Done {
    println!("Removing it");
    let said = run(quietly(program("lightsuit.exe")).arg("remove"), "y\n", 0)?;
    println!("  {}", indented(&said));
    comes("its folder is gone", LONG, || !home().exists())?;
    comes("it is closed", PATIENCE, || !is_open())?;
    is_same("its line in the list of apps", listed(), None)?;
    is_true("no shortcut is left", !shortcuts().iter().any(|file| file.exists()))
}

// --- what is on the site --------------------------------------------------------------------------

/// A server on this computer in the place of GitHub.
struct Site {
    server: Server,
    files: Arc<Mutex<HashMap<String, Vec<u8>>>>,
}

impl Site {
    fn open(witness: &Arc<Witness>) -> Done<Site> {
        let files = Arc::new(Mutex::new(HashMap::new()));
        let (own, witness) = (files.clone(), witness.clone());
        let server = Server::open(move |asked| {
            witness.note(format!("the server was asked for {}", asked.path));
            match locked(&own).get(&asked.path) {
                Some(file) => Answer(200, "application/octet-stream", Vec::clone(file)),
                None => Answer(404, "", vec![]),
            }
        })?;
        Ok(Site { server, files })
    }

    fn put(&self, name: &str, file: Vec<u8>) {
        locked(&self.files).insert(name.into(), file);
    }

    fn address(&self, name: &str) -> String {
        format!("{}{name}", self.server.address)
    }
}

// --- all of it --------------------------------------------------------------------------------------

/// The names of the logs, and what is in them.
fn logs() -> Vec<(String, String)> {
    let files = fs::read_dir(home().join("data").join("logs")).into_iter().flatten().flatten();
    let read = |entry: fs::DirEntry| {
        let text = String::from_utf8_lossy(&fs::read(entry.path()).unwrap_or_default()).into_owned();
        (entry.file_name().to_string_lossy().into_owned(), text)
    };
    files.map(read).filter(|(name, _)| name.ends_with(".log")).collect()
}

/// What there is to say when something went wrong.
fn explain(witness: &Witness) {
    photo("where it stopped");
    witness.tell(now() - 180.0);
    for (name, text) in logs() {
        let lines: Vec<&str> = text.lines().collect();
        println!("{name}:\n  {}", lines[lines.len().saturating_sub(25)..].join("\n  "));
    }
}

/// What Lightsuit has put into the folder for things that nobody needs for long.
fn left_overs() -> Vec<String> {
    let entries = fs::read_dir(env::temp_dir()).into_iter().flatten().flatten();
    let names = entries.map(|entry| entry.file_name().to_string_lossy().into_owned());
    names.filter(|name| name.starts_with("lightsuit")).collect()
}

fn try_all(dist: &Path, place: &Path, witness: &Arc<Witness>, person: &Person) -> Done {
    let (black, before) = (black_windows(), left_overs());
    let site = Site::open(witness)?;
    let new = unpack(&dist.join(PACKAGE), &place.join("new"))?;
    println!("A download of {:.1} MB", fs::metadata(dist.join(PACKAGE))?.len() as f64 / 1e6);
    let version = install(&new)?;
    check(&new, &version, black)?;
    ask_github(&site)?;
    without_it()?;
    measure()?;
    remove()?;

    let old = place.join("old").join("Lightsuit");
    let lower = older(&new, &old, &version)?;
    install(&old)?;
    check(&old, &lower, black)?;
    update(dist, &site, person)?;
    back_and_forth(&lower, &version)?;
    check(&new, &version, black)?;
    remove()?;
    is_same("what is left in the folder for passing things", left_overs(), before)
}

/// Whether everything went well.
pub fn run_all(words: &[String]) -> Done<bool> {
    let [dist] = words else { return lost(format!("Where are {PACKAGE} and {LATEST}?")) };
    let dist = std::path::absolute(dist)?; // what is started here works in another folder
    if home().exists() {
        return lost(format!("{} is already there.", home().display()));
    }
    let place = env::temp_dir().join(format!("try lightsuit {}", process::id()));
    let witness = Witness::come();
    let person = Person::sit_down(&witness);
    let own = witness.clone();
    thread::spawn(move || {
        sleep(LIMIT);
        println!("error: IT TAKES FAR TOO LONG");
        explain(&own);
        process::exit(1);
    });
    let done = try_all(&dist, &place, &witness, &person);
    match &done {
        Ok(()) => println!("The person has allowed something {} times.\nEverything worked.", person.answers()),
        Err(why) => {
            println!("error: {why}");
            explain(&witness);
        }
    }
    let _ = fs::remove_dir_all(place);
    Ok(done.is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_older_one_differs_only_in_its_number() {
        let place = env::temp_dir().join(format!("lightsuit-older-{}", process::id()));
        let (new, old) = (place.join("new"), place.join("old"));
        let wide = |text: &str| text.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
        let program =
            |text: &str, copied: &[u8]| [b"x", text.as_bytes(), b"y", copied, b"\xC6\x401", &wide(text), b"z"].concat();
        fs::create_dir_all(new.join("assets")).unwrap();
        fs::write(new.join("version.txt"), "0.6.1").unwrap();
        fs::write(new.join("assets").join("x.exe"), program("0.6.1", b"0.6.")).unwrap();
        assert_eq!(older(&new, &old, "0.6.1").unwrap(), "0.0.1");
        assert_eq!(version_in(&old).unwrap(), "0.0.1");
        assert_eq!(fs::read(old.join("assets").join("x.exe")).unwrap(), program("0.0.1", b"0.0."));
        assert!(older(&new, &old, "0.0.1").is_err() && older(&new, &old, "0.6").is_err());
        fs::remove_dir_all(place).unwrap();
    }
}
