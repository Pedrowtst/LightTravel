// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Where Lightsuit itself is, and where it keeps what belongs to the person. The same rules as in place.py.
//!
//! An installed Lightsuit has a folder for every version, so everything that has to outlive an update lies beside them, in
//! "data": the settings with the key, the connection key and the logs. In a checkout of the source, both are the same.

use std::path::{Path, PathBuf};
use std::{env, fs};

pub struct Place {
    /// The folder of this version.
    pub program: PathBuf,
    pub is_installed: bool,
    pub home: PathBuf,
    pub data: PathBuf,
}

pub fn here() -> Place {
    let path = env::current_exe().unwrap_or_default();
    of(&plain(fs::canonicalize(&path).unwrap_or(path))) // the way to it may lead through "current"
}

fn of(file: &Path) -> Place {
    // It lies two folders deep, in .venv\Scripts or in target\release.
    let program = file.ancestors().nth(3).unwrap_or(file).to_path_buf();
    let versions = program.parent().filter(|folder| folder.file_name().is_some_and(|name| name == "versions"));
    match versions.and_then(Path::parent).filter(|home| home.join("data").is_dir()) {
        Some(home) => Place { is_installed: true, home: home.into(), data: home.join("data"), program },
        None => Place { is_installed: false, home: program.clone(), data: program.clone(), program },
    }
}

/// One of Lightsuit's own programs, under an address that stays right after an update.
pub fn own(name: &str) -> PathBuf {
    let place = here();
    if place.is_installed {
        scripts(&place.home).join(name)
    } else {
        env::current_exe().unwrap_or_default().with_file_name(name)
    }
}

/// Where shortcuts and the settings of all AI apps look for the programs. It is called like that since the version in Python.
pub fn scripts(home: &Path) -> PathBuf {
    home.join("current").join(".venv").join("Scripts")
}

/// Without the \\?\ in front, which many programs do not understand.
pub fn plain(path: PathBuf) -> PathBuf {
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
    fn it_knows_where_everything_is() {
        let home = env::temp_dir().join(format!("lightsuit-app-place-{}", std::process::id()));
        let own = home.join("versions").join("0.6.0");
        let program = own.join(".venv").join("Scripts").join("lightsuit.exe");
        assert!(!of(&program).is_installed, "a folder that is only called like that");
        fs::create_dir_all(home.join("data")).unwrap();
        let place = of(&program);
        assert_eq!(
            (place.is_installed, place.program, place.home, place.data),
            (true, own, home.clone(), home.join("data"))
        );
        let place = of(&home.join("target").join("release").join("lightsuit.exe"));
        assert_eq!(
            (place.is_installed, place.program, place.home, place.data),
            (false, home.clone(), home.clone(), home.clone())
        );
        fs::remove_dir_all(&home).unwrap();
        assert_eq!(plain(r"\\?\UNC\server\share\a".into()), PathBuf::from(r"\\server\share\a"));
        assert_eq!(plain(r"\\?\C:\a b\c".into()), PathBuf::from(r"C:\a b\c"));
    }
}
