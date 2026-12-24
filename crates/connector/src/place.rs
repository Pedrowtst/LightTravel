// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Where this program is, and where LightTravel keeps what belongs to the person.

use std::path::{Path, PathBuf};
use std::{env, fs};

/// The real path of this program. The way to it may lead through "current", which is only a link to the
/// folder of a version.
fn here() -> PathBuf {
    let path = env::current_exe().unwrap_or_default();
    plain(fs::canonicalize(&path).unwrap_or(path))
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

pub fn beside(name: &str) -> PathBuf {
    here().with_file_name(name)
}

/// The settings, the key and the logs. They outlive an update, so an installed LightTravel has them beside its versions.
pub fn data() -> PathBuf {
    data_of(&here())
}

fn data_of(program: &Path) -> PathBuf {
    let own = program.parent().unwrap_or(program);
    let versions = own.parent().filter(|folder| folder.ends_with("versions"));
    if let Some(data) = versions.map(|versions| versions.with_file_name("data")).filter(|data| data.is_dir()) {
        return data;
    }
    // Only cargo has a folder of its own for programs, below that of the source.
    let target = own.ancestors().skip(1).take(2).find(|folder| folder.ends_with("target"));
    target.and_then(Path::parent).unwrap_or(own).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_belongs_to_the_person_lies_beside_the_versions() {
        let home = env::temp_dir().join(format!("lighttravel-place-{}", std::process::id()));
        let own = home.join("versions").join("0.6.0");
        let program = own.join("lighttravel-mcp.exe");
        assert_eq!(data_of(&program), own, "a folder that is only called like that");
        fs::create_dir_all(home.join("data")).unwrap();
        assert_eq!(data_of(&program), home.join("data"));
        assert_eq!(data_of(&home.join("target").join("release").join("lighttravel-mcp.exe")), home);
        fs::remove_dir(home.join("data")).unwrap();
        fs::remove_dir(&home).unwrap();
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
