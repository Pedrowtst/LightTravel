// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Where LightTravel itself is, and where it keeps what belongs to the person.
//!
//! A downloaded LightTravel has a folder for every version, so everything that has to outlive an update lies beside them, in
//! "data": the settings with the key, the connection key and the logs. In a checkout of the source, both are the same folder.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::{env, fs};

struct Place {
    program: PathBuf,
    /// With the versions in it, if it is installed.
    home: Option<PathBuf>,
    /// Where the programs lie.
    beside: PathBuf,
}

/// The way to this program may lead through "current", which is only a link to the folder of a version. After an update it
/// leads to another one, so it is followed only once.
static HERE: LazyLock<Place> = LazyLock::new(|| {
    let path = env::current_exe().unwrap_or_default();
    place_of(&plain(fs::canonicalize(&path).unwrap_or(path)))
});

/// The folder of this version.
pub fn program() -> PathBuf {
    HERE.program.clone()
}

pub fn is_installed() -> bool {
    HERE.home.is_some()
}

/// The folder with all versions in it.
pub fn home() -> PathBuf {
    HERE.home.clone().unwrap_or_else(program)
}

pub fn data() -> PathBuf {
    HERE.home.as_ref().map_or_else(program, |home| home.join("data"))
}

/// One of LightTravel's own programs, under an address that stays right after an update.
pub fn own(name: &str) -> PathBuf {
    match &HERE.home {
        Some(home) => home.join("current").join(name),
        None => HERE.beside.join(name),
    }
}

fn place_of(file: &Path) -> Place {
    let mut beside = file.parent().unwrap_or(file);
    let versions = beside.parent().filter(|folder| folder.ends_with("versions"));
    let home = versions.and_then(Path::parent).filter(|home| home.join("data").is_dir());
    if beside.ends_with("deps") || beside.ends_with("examples") {
        beside = beside.parent().unwrap_or(beside); // where cargo puts tests and examples
    }
    // Only cargo has a folder of its own for programs, below that of the source.
    let target = beside.ancestors().skip(1).take(2).find(|folder| folder.ends_with("target"));
    let program = target.and_then(Path::parent).unwrap_or(beside);
    Place { program: program.into(), home: home.map(Into::into), beside: beside.into() }
}

/// Without the \\?\ in front, with which no folder can be the one that a program works in.
fn plain(path: PathBuf) -> PathBuf {
    let Some(text) = path.to_str() else { return path };
    match (text.strip_prefix(r"\\?\UNC\"), text.strip_prefix(r"\\?\")) {
        (Some(share), _) => format!(r"\\{share}").into(),
        (_, Some(local)) => local.into(),
        _ => path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_belongs_to_the_person_lies_beside_the_versions() {
        let home = env::temp_dir().join(format!("lighttravel-settings-{}", std::process::id()));
        let own = home.join("versions").join("0.6.0");
        let program = own.join("lighttravel.exe");
        let place = place_of(&program);
        assert_eq!((&place.program, &place.home), (&own, &None), "a folder that is only called like that");
        fs::create_dir_all(home.join("data")).unwrap();
        let place = place_of(&program);
        assert_eq!((&place.program, &place.home), (&own, &Some(home.clone())));
        fs::remove_dir_all(&home).unwrap();
        let place = place_of(&home.join("Downloads").join("LightTravel").join("lighttravel.exe"));
        assert_eq!(
            (&place.program, &place.home),
            (&home.join("Downloads").join("LightTravel"), &None),
            "only unpacked"
        );
        for built in [
            "release/lighttravel.exe",
            "debug/deps/place-1234.exe",
            "debug/examples/host.exe",
            "x86_64-pc-windows-msvc/release/lighttravel.exe",
        ] {
            let place = place_of(&home.join("target").join(built));
            assert_eq!((&place.program, &place.home), (&home, &None), "{built}");
        }
    }

    #[test]
    fn paths_as_everybody_writes_them() {
        for (long, short) in
            [(r"\\?\C:\a b\c", r"C:\a b\c"), (r"\\?\UNC\server\share\a", r"\\server\share\a"), (r"D:\a", r"D:\a")]
        {
            assert_eq!(plain(long.into()), PathBuf::from(short));
        }
    }
}
