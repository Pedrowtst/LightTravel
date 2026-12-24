// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What the tests of several parts need.

use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use std::{env, fs, mem, thread};

use lighttravel_bar::talk::Command;

use crate::Bar;

/// An empty folder, which goes with the test. There is a space in its name, as in the names of many people.
pub struct Folder(PathBuf);

impl Folder {
    pub fn new() -> Folder {
        static MANY: AtomicU32 = AtomicU32::new(0);
        let name = format!("lighttravel test {} {}", std::process::id(), MANY.fetch_add(1, Ordering::Relaxed));
        let folder = env::temp_dir().join(name);
        fs::create_dir_all(&folder).unwrap();
        Folder(crate::sys::plain(fs::canonicalize(folder).unwrap()))
    }

    pub fn put(&self, path: &str, data: impl AsRef<[u8]>) -> PathBuf {
        let file = self.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, data).unwrap();
        file
    }

    pub fn names(&self, path: &str) -> Vec<String> {
        let all = fs::read_dir(self.join(path)).unwrap().flatten();
        let mut names: Vec<String> = all.map(|entry| entry.file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }
}

impl Deref for Folder {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A bar that only writes down what it is told.
#[derive(Default)]
pub struct Told(Mutex<Vec<Command>>);

impl Told {
    pub fn all(&self) -> Vec<Command> {
        mem::take(&mut self.0.lock().unwrap())
    }
}

impl Bar for Told {
    fn send(&self, command: Command) {
        self.0.lock().unwrap().push(command);
    }
}

/// Waits for something that happens on another thread or in another program.
pub fn until(what: &str, mut is_so: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(60);
    while !is_so() {
        assert!(Instant::now() < end, "not within a minute: {what}");
        thread::sleep(Duration::from_millis(20));
    }
}
