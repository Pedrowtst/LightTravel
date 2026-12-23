// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Installing and updating, with small releases of our own from a server on this computer. This test is also each of those
//! releases: under the name of Lightsuit it is Lightsuit, in the version that the file beside it says.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write, stdin};
use std::net::TcpListener;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use std::{env, thread};

fn main() -> ExitCode {
    let own = env::current_exe().unwrap();
    match own.file_stem().unwrap().to_str() {
        Some("lightsuit" | "lightsuit-gui") => play_lightsuit(&own),
        Some("lightsuit-mcp") => play_the_connector(&own),
        _ => try_all(),
    }
}

fn try_all() -> ExitCode {
    let tests: [(&str, fn()); 10] = [
        ("an_update_leaves_the_running_version_alone", an_update_leaves_the_running_version_alone),
        ("a_bad_version_changes_nothing", a_bad_version_changes_nothing),
        ("installing_the_same_version_again_repairs_it", installing_the_same_version_again_repairs_it),
        ("the_version_in_python_goes_once_nobody_needs_it", the_version_in_python_goes_once_nobody_needs_it),
        (
            "a_double_click_on_the_program_in_the_download_installs_it",
            a_double_click_on_the_program_in_the_download_installs_it,
        ),
        ("only_one_update_at_a_time", only_one_update_at_a_time),
        ("what_it_says_when_nobody_answers", what_it_says_when_nobody_answers),
        ("it_opens_no_black_window", it_opens_no_black_window),
        ("the_finished_program_says_who_it_is", the_finished_program_says_who_it_is),
        ("removing_deletes_only_its_own_things", removing_deletes_only_its_own_things),
    ];
    let wanted: Vec<String> = env::args().skip(1).filter(|word| !word.starts_with('-')).collect();
    let mut failed = 0;
    for (name, test) in tests {
        if wanted.is_empty() || wanted.iter().any(|part| name.contains(part.as_str())) {
            let went_well = catch_unwind(AssertUnwindSafe(test)).is_ok();
            println!("test {name} ... {}", if went_well { "ok" } else { "FAILED" });
            failed += u8::from(!went_well);
        }
    }
    ExitCode::from(failed)
}

// --- the small releases -----------------------------------------------------------------------

/// The file that says which version it is: in a version that is laid out, or in a download.
fn about(own: &Path) -> String {
    let about = |folder: &Path| fs::read_to_string(folder.join("src/lightsuit/__init__.py")).ok();
    let folders = [own.ancestors().nth(3), own.parent()];
    folders.into_iter().flatten().find_map(about).unwrap()
}

fn version_of(own: &Path) -> String {
    about(own).split('"').nth(1).unwrap().to_string()
}

fn play_lightsuit(own: &Path) -> ExitCode {
    if about(own).contains("broken") && env::args().any(|word| word == "--try") {
        println!("cannot import name 'nowhere'");
        return ExitCode::FAILURE;
    }
    lightsuit::main(version_of(own).leak())
}

fn play_the_connector(own: &Path) -> ExitCode {
    for _ in stdin().lines() {
        println!(
            r#"{{"jsonrpc": "2.0", "id": 1, "result": {{"serverInfo": {{"name": "lightsuit", "version": "{}"}}}}}}"#,
            version_of(own)
        );
    }
    ExitCode::SUCCESS
}

fn init(version: &str) -> String {
    format!("__version__ = \"{version}\"\n")
}

/// A zip in which nothing is packed.
fn package(about: &str) -> Vec<u8> {
    let own = fs::read(env::current_exe().unwrap()).unwrap();
    let files: [(&str, &[u8]); 9] = [
        ("Lightsuit/lightsuit.exe", &own),
        ("Lightsuit/lightsuit-mcp.exe", &own),
        ("Lightsuit/pyproject.toml", b"[project]\nname = 'lightsuit'\n"),
        ("Lightsuit/src/lightsuit/__init__.py", about.as_bytes()),
        ("Lightsuit/assets/lightsuit.ico", b"a picture"),
        ("Lightsuit/LICENSE", b"free"),
        ("Lightsuit/NOTICE", b"by"),
        ("Lightsuit/README.md", b"read"),
        ("Lightsuit/THIRD-PARTY.md", b"others"),
    ];
    let (mut zip, mut list) = (vec![], vec![]);
    let number = |number: usize| (number as u32).to_le_bytes();
    for (name, data) in files {
        let (start, long) = (number(zip.len()), (name.len() as u16).to_le_bytes());
        let about = [&[0; 4][..], &number(data.len()), &number(data.len()), &long, &[0; 2]].concat();
        zip.extend([b"PK\x03\x04".as_slice(), &[0; 10], &about, name.as_bytes(), data].concat());
        list.extend([b"PK\x01\x02".as_slice(), &[0; 12], &about, &[0; 10], &start, name.as_bytes()].concat());
    }
    let (many, start) = ((files.len() as u16).to_le_bytes(), number(zip.len()));
    zip.extend_from_slice(&list);
    zip.extend([b"PK\x05\x06".as_slice(), &[0; 4], &many, &many, &number(list.len()), &start, &[0; 2]].concat());
    zip
}

// --- a computer with Lightsuit ------------------------------------------------------------------

type Files = Arc<Mutex<HashMap<String, Vec<u8>>>>;

/// One folder with everything that these tests touch, and a server.
struct Computer {
    root: PathBuf,
    home: PathBuf,
    site: Files,
    address: String,
}

impl Drop for Computer {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

impl Computer {
    fn new() -> Computer {
        let temp = fs::canonicalize(env::temp_dir()).unwrap(); // which may have a short name such as RUNNER~1
        let temp = PathBuf::from(temp.to_str().unwrap().trim_start_matches(r"\\?\"));
        let root = temp.join(format!("lightsuit update {} é", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("temp")).unwrap();
        let (server, site) = (TcpListener::bind("127.0.0.1:0").unwrap(), Files::default());
        let address = format!("http://{}", server.local_addr().unwrap());
        let files = site.clone();
        thread::spawn(move || {
            for mut caller in server.incoming().flatten() {
                let mut asked = String::new();
                let mut lines = BufReader::new(caller.try_clone().unwrap());
                let _ = lines.read_line(&mut asked);
                while lines.by_ref().lines().next().is_some_and(|line| line.is_ok_and(|line| !line.is_empty())) {}
                let file = files.lock().unwrap().get(asked.split(' ').nth(1).unwrap_or_default()).cloned();
                let (status, data) = file.map_or(("404 Not Found", vec![]), |data| ("200 OK", data));
                let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", data.len());
                let _ = caller.write_all(head.as_bytes()).and_then(|()| caller.write_all(&data));
            }
        });
        Computer { home: root.join("Lightsuit"), root, site, address }
    }

    fn publish(&self, version: &str, about: &str, damaged: bool) {
        let mut data = package(about);
        let sum = lightsuit::fingerprint(&data);
        data.truncate(data.len() - if damaged { 9 } else { 0 });
        let told = format!(r#"{{"version": "{version}", "url": "{}/l.zip", "sha256": "{sum}"}}"#, self.address);
        self.site.lock().unwrap().extend([("/l.zip".into(), data), ("/latest.json".into(), told.into())]);
    }

    /// Runs a program in these surroundings. How it ended, and what it said.
    fn run(&self, program: &Path, words: &[&str], input: &str) -> (i32, String) {
        let mut child = self.start(program, words);
        child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
        let done = child.wait_with_output().unwrap();
        (done.status.code().unwrap_or(-1), String::from_utf8(done.stdout).unwrap().trim().replace("\r\n", "\n"))
    }

    fn start(&self, program: &Path, words: &[&str]) -> Child {
        let mut command = Command::new(program);
        command.args(words).stdin(Stdio::piped()).stdout(Stdio::piped()).current_dir(&self.root);
        command.env("LIGHTSUIT_PORTABLE", "1").env("LIGHTSUIT_NEWEST", format!("{}/latest.json", self.address));
        command
            .env("LIGHTSUIT_FOLDER", &self.home)
            .env("TEMP", self.root.join("temp"))
            .env("TMP", self.root.join("temp"));
        command.spawn().unwrap()
    }

    /// Unpacks a download, as people do, and lets it install itself.
    fn install(&self, version: &str) -> (i32, String) {
        self.run(&self.unpack(version), &["update", "--install"], "")
    }

    /// The program in a new download.
    fn unpack(&self, version: &str) -> PathBuf {
        let folder = self.root.join("download");
        let _ = fs::remove_dir_all(&folder);
        for (name, data) in [
            ("lightsuit.exe", fs::read(env::current_exe().unwrap()).unwrap()),
            ("lightsuit-mcp.exe", fs::read(env::current_exe().unwrap()).unwrap()),
            ("src/lightsuit/__init__.py", init(version).into()),
            ("assets/lightsuit.ico", b"a picture".into()),
            ("LICENSE", vec![]),
            ("NOTICE", vec![]),
            ("README.md", vec![]),
            ("THIRD-PARTY.md", vec![]),
            ("Install Lightsuit.cmd", vec![]),
        ] {
            fs::create_dir_all(folder.join(name).parent().unwrap()).unwrap();
            fs::write(folder.join(name), data).unwrap();
        }
        folder.join("lightsuit.exe")
    }

    fn program(&self, name: &str) -> PathBuf {
        self.home.join("current/.venv/Scripts").join(name)
    }

    fn lightsuit(&self, words: &[&str]) -> (i32, String) {
        self.run(&self.program("lightsuit.exe"), words, "")
    }

    fn update(&self) -> (i32, String) {
        self.lightsuit(&["update"])
    }

    fn versions(&self) -> Vec<String> {
        let mut names = names(&self.home.join("versions"));
        names.sort();
        names
    }

    fn in_use(&self) -> String {
        let text = fs::read_to_string(self.home.join("current/src/lightsuit/__init__.py")).unwrap();
        text.split('"').nth(1).unwrap().into()
    }
}

fn names(folder: &Path) -> Vec<String> {
    fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect()
}

fn last(said: &(i32, String)) -> (i32, &str) {
    (said.0, said.1.lines().last().unwrap_or_default())
}

// --- the tests ----------------------------------------------------------------------------------

fn an_update_leaves_the_running_version_alone() {
    let pc = Computer::new();
    assert_eq!(pc.install("1.0"), (0, "Trying it out\nLightsuit 1.0 is ready. You find it in the Start menu.".into()));
    assert_eq!((pc.in_use(), pc.versions()), ("1.0".into(), vec!["1.0".to_string()]));
    fs::write(pc.home.join("data/.env"), "KEY=mine").unwrap();
    let shared = fs::read(pc.home.join("data/.noca-creds/host-key")).unwrap();
    assert_eq!(shared.len(), 32);
    let mut running = pc.start(&pc.program("lightsuit-mcp.exe"), &[]);

    pc.publish("1.1", &init("1.1"), false);
    assert_eq!(
        pc.lightsuit(&["update", "--check"]).1,
        format!("Lightsuit 1.1 is out, this is 1.0. {}", "https://github.com/Pedrowtst/lightsuit")
    );
    let said = pc.update();
    assert_eq!(
        said,
        (
            0,
            "Downloading Lightsuit 1.1\nGetting it ready. You can go on working.\nLightsuit 1.1 is ready. \
        Open it again to use it. AI apps use it after their next start."
                .into()
        )
    );
    assert_eq!((pc.in_use(), pc.versions()), ("1.1".into(), vec!["1.0".into(), "1.1".to_string()]));
    assert_eq!(pc.update(), (0, "Lightsuit 1.1 is the newest version.".into()));
    assert_eq!(pc.lightsuit(&["update", "--check"]), (0, "Lightsuit 1.1 is the newest version.".into()));

    pc.publish("1.10", &init("1.10"), false);
    assert_eq!(pc.update().0, 0);
    assert_eq!(pc.in_use(), "1.10");
    assert!(running.try_wait().unwrap().is_none());
    assert!(pc.versions().contains(&"1.0".into()), "it cannot go yet, a program in it still runs");
    drop(running.stdin.take());
    running.wait().unwrap();

    pc.publish("1.11", &init("1.11"), false);
    assert_eq!(pc.update().0, 0);
    assert_eq!(pc.versions(), ["1.10", "1.11"]);
    assert_eq!(fs::read_to_string(pc.home.join("data/.env")).unwrap(), "KEY=mine");
    assert_eq!(fs::read(pc.home.join("data/.noca-creds/host-key")).unwrap(), shared);
    assert_eq!(last(&pc.lightsuit(&["update", "--back"])).0, 0);
    assert_eq!(pc.in_use(), "1.10");
    assert_eq!(names(&pc.root.join("temp")), Vec::<String>::new(), "it leaves nothing behind");
}

fn a_bad_version_changes_nothing() {
    let pc = Computer::new();
    assert_eq!(pc.install("1.0").0, 0);
    let log = pc.home.join("data").join("logs").join("update.log");
    for (version, about, damaged, words) in [
        ("1.1", init("1.1"), true, "The download arrived damaged, so it was thrown away. Try again.".into()),
        ("1.1", init("1.2"), false, "The download is another version than promised, so it was not used.".into()),
        ("1.1", init("1.1") + "broken", false, format!("The new version does not start here. See {}.", log.display())),
    ] {
        pc.publish(version, &about, damaged);
        assert_eq!(last(&pc.update()), (1, words.as_str()));
        assert_eq!(pc.in_use(), "1.0");
    }
    assert!(fs::read_to_string(log).unwrap().contains("nowhere"));
    pc.publish("1.1", &init("1.1"), false); // and once it is right, it works
    assert_eq!(pc.update().0, 0);
    assert_eq!(pc.in_use(), "1.1");
}

fn installing_the_same_version_again_repairs_it() {
    let pc = Computer::new();
    assert_eq!(pc.install("1.0").0, 0);
    let icon = pc.home.join("current/assets/lightsuit.ico");
    fs::write(&icon, "broken").unwrap();
    // The programs, too, even while one of them runs.
    let mut running = pc.start(&pc.program("lightsuit-mcp.exe"), &[]);
    fs::remove_file(pc.program("lightsuit-gui.exe")).unwrap();
    let moved = pc.program("lightsuit.exe.moved");
    fs::rename(pc.program("lightsuit.exe"), &moved).unwrap();
    fs::write(pc.program("lightsuit.exe"), "broken").unwrap();
    assert_eq!(pc.install("1.0").0, 0);
    assert_eq!(fs::read(icon).unwrap(), b"a picture");
    assert!(running.try_wait().unwrap().is_none());
    let whole = fs::metadata(env::current_exe().unwrap()).unwrap().len();
    for name in ["lightsuit.exe", "lightsuit-gui.exe", "lightsuit-mcp.exe"] {
        assert_eq!(fs::metadata(pc.program(name)).unwrap().len(), whole, "{name}");
    }
    drop(running.stdin.take());
    running.wait().unwrap();
}

fn the_version_in_python_goes_once_nobody_needs_it() {
    let pc = Computer::new();
    assert_eq!(pc.install("0.5.0").0, 0);
    let python = pc.home.join("versions/0.5.0");
    for (file, text) in
        [("python/python.exe", ""), ("cache/x/y", ""), ("uv.exe", ""), ("versions/0.5.0/.venv/pyvenv.cfg", "")]
    {
        fs::create_dir_all(pc.home.join(file).parent().unwrap()).unwrap();
        fs::write(pc.home.join(file), text).unwrap();
    }
    // As the old updater does it: it runs the new version from where it has unpacked it.
    assert_eq!(pc.install("0.6.0").0, 0);
    assert!(python.is_dir() && pc.home.join("python").is_dir(), "one can still go back to it");
    assert!(!pc.home.join("uv.exe").exists() && !pc.home.join("cache").exists());
    assert_eq!(pc.lightsuit(&["update", "--back"]).0, 0);
    assert_eq!(pc.in_use(), "0.5.0");
    assert_eq!(pc.install("0.6.0").0, 0);
    assert_eq!(pc.install("0.6.1").0, 0);
    assert_eq!(pc.versions(), ["0.6.0", "0.6.1"]);
    assert!(!pc.home.join("python").exists());
}

fn a_double_click_on_the_program_in_the_download_installs_it() {
    let pc = Computer::new();
    assert_eq!(pc.run(&pc.unpack("1.0"), &[], ""), (0, String::new()));
    assert_eq!((pc.in_use(), pc.versions()), ("1.0".into(), vec!["1.0".to_string()]));
}

fn only_one_update_at_a_time() {
    let pc = Computer::new();
    fs::create_dir_all(&pc.home).unwrap();
    let lock = OpenOptions::new().read(true).append(true).create(true).open(pc.home.join("update.lock")).unwrap();
    File::try_lock(&lock).unwrap();
    assert_eq!(pc.install("1.0"), (1, "Another update of Lightsuit is already running.".into()));
    drop(lock);
    assert_eq!(pc.install("1.0").0, 0);
}

fn what_it_says_when_nobody_answers() {
    let pc = Computer::new();
    assert_eq!(pc.install("1.0").0, 0);
    assert_eq!(pc.update(), (1, "GitHub did not have an answer (404). Try again later.".into()));
    pc.site.lock().unwrap().insert("/latest.json".into(), "<html>".into());
    assert_eq!(pc.update(), (1, "Lightsuit could not reach GitHub to look for a new version.".into()));
    let odd = r#"{"version": "../../x", "url": "https://x", "sha256": "0"}"#;
    pc.site.lock().unwrap().insert("/latest.json".into(), odd.into());
    assert_eq!(pc.update(), (1, "GitHub's answer about the newest version makes no sense.".into()));
    pc.publish("1.1", &init("1.1"), false);
    pc.site.lock().unwrap().remove("/l.zip");
    assert_eq!(last(&pc.update()), (1, "The download broke off. Try again."));
    assert_eq!(pc.lightsuit(&["update", "--back"]), (1, "There is no earlier version to go back to.".into()));
    assert_eq!(pc.lightsuit(&["update", "--check", "--back"]).0, 2);
    assert_eq!(pc.in_use(), "1.0");
}

/// 2 is a program with windows, 3 is one for a console, which Windows opens for it.
fn it_opens_no_black_window() {
    let data = fs::read(env!("CARGO_BIN_EXE_lightsuit")).unwrap();
    assert_eq!(data[u32::from_le_bytes(data[0x3C..0x40].try_into().unwrap()) as usize + 92], 2);
}

fn the_finished_program_says_who_it_is() {
    let pc = Computer::new();
    let program = Path::new(env!("CARGO_BIN_EXE_lightsuit"));
    let own = env!("CARGO_PKG_VERSION");
    assert_eq!(pc.run(program, &["--version"], ""), (0, format!("Lightsuit {own}")));
    let (code, said) = pc.run(program, &["update"], "");
    assert!(code == 1 && said.contains("git pull"), "{said}");
}

fn removing_deletes_only_its_own_things() {
    let pc = Computer::new();
    assert_eq!(pc.install("1.0").0, 0);
    fs::write(pc.home.join("holiday.jpg"), "not ours").unwrap();
    assert_eq!(last(&pc.run(&pc.program("lightsuit.exe"), &["remove"], "n\n")), (1, "Nothing has changed."));
    let said = pc.run(&pc.program("lightsuit.exe"), &["remove"], "y\n");
    assert_eq!(last(&said), (0, "Lightsuit is gone. AI apps notice when they are opened again."));
    let end = Instant::now() + Duration::from_secs(60);
    while names(&pc.home).len() > 1 && Instant::now() < end {
        thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(names(&pc.home), ["holiday.jpg"]);
}
