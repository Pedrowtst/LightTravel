// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Who developed LightTravel. That stays in every copy of it.
//!
//! The licence allows almost everything: use it, change it, share it, sell it. In return it asks (section 4) that the
//! lines with the developer's name stay in the files. So whoever builds LightTravel has the build look for them first, and
//! the finished program looks once more each time it starts. A copy that has lost them says so and goes no further.
//!
//! Only the files listed in credit.txt are looked at. What others add to a version of their own carries their own names.

use std::fs;
use std::path::Path;

pub const LINE: &str = "LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.";
pub const GONE: &str = "This copy of LightTravel no longer says who developed it. Its licence does not allow that, so it goes no \
                        further.\n\nLightTravel was developed by Pedro. The original: https://github.com/Pedrowtst/LightTravel";
const SEAL: u64 = 0xBD35_5621_3774_14C1;

const fn seal_of(text: &str) -> u64 {
    let (bytes, mut seal, mut i) = (text.as_bytes(), 0xCBF2_9CE4_8422_2325, 0);
    while i < bytes.len() {
        seal = (seal ^ bytes[i] as u64).wrapping_mul(0x100_0000_01B3);
        i += 1;
    }
    seal
}

const _: () = assert!(seal_of(LINE) == SEAL, "This copy of LightTravel no longer says who developed it.");

/// Whether this program still says so itself.
#[allow(dead_code)] // the build script does not need it
pub fn is_there() -> bool {
    seal_of(std::hint::black_box(LINE)) == SEAL
}

/// The first of LightTravel's files that no longer names its developer. A version of somebody else may do without some.
#[allow(dead_code)] // the finished program has none of them any more
pub fn lost<'a>(root: &Path, files: &'a str) -> Option<&'a str> {
    let names_nobody = |file: &&str| {
        fs::read_to_string(root.join(file)).is_ok_and(|text| text.lines().take(2).all(|line| !line.contains(LINE)))
    };
    files.lines().find(names_nobody)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::Folder;

    const FILES: &str = include_str!("../credit.txt");

    fn root() -> &'static Path {
        Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap()
    }

    /// All files of these kinds below a folder, with the way to them from the root.
    fn files(folder: &Path, kinds: &[&str], found: &mut Vec<String>) {
        for entry in fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().path()) {
            if entry.is_dir() {
                files(&entry, kinds, found);
            } else if entry.extension().is_some_and(|end| kinds.iter().any(|kind| end == *kind)) {
                found.push(entry.strip_prefix(root()).unwrap().to_str().unwrap().replace('\\', "/"));
            }
        }
    }

    #[test]
    fn every_file_of_the_code_names_its_developer() {
        let mut found = vec![];
        files(&root().join("crates"), &["rs", "toml", "hlsl"], &mut found);
        assert!(found.len() > 150, "{}", found.len());
        assert_eq!(lost(root(), &found.join("\n")), None);
        // Those that only test or measure are not in any program.
        let of_programs =
            |name: &String| !["/tests/", "/examples/", "/tests.rs"].iter().any(|part| name.contains(part));
        found.retain(of_programs);
        found.sort();
        assert_eq!(FILES.lines().collect::<Vec<_>>(), found, "add a new file to crates/app/credit.txt");
    }

    #[test]
    fn so_do_the_tools_the_trials_and_the_pages() {
        let mut found = vec!["Cargo.toml".to_owned(), "Install LightTravel.cmd".to_owned()];
        for folder in ["assets", "docs", "tests", "tools", ".github/workflows"] {
            files(&root().join(folder), &["ps1", "sh", "html", "yml"], &mut found);
        }
        assert!(found.len() > 8, "{found:?}");
        assert_eq!(lost(root(), &found.join("\n")), None);
    }

    #[test]
    fn so_do_the_readme_the_licence_and_the_download() {
        let read = |name: &str| fs::read_to_string(root().join(name)).unwrap().replace("\r\n", "\n");
        let readme = read("README.md");
        assert!(readme[..900].contains(r#"Developed by <a href="https://github.com/Pedrowtst"><b>Pedro</b></a>"#));
        assert!(readme.split("## Licence").nth(1).unwrap().contains("LightTravel was developed by [Pedro]"));
        assert!(read("NOTICE").starts_with(LINE));
        assert!(read("LICENSE")[..200].contains("Version 2.0, January 2004"));
        assert!(["'LICENSE'", "'NOTICE'"].iter().all(|name| read("tools/pack.ps1").contains(name)));
    }

    #[test]
    fn a_copy_that_has_lost_it_is_noticed_and_an_honest_one_is_not() {
        let copy = Folder::new();
        copy.put("a.rs", &format!("// {LINE}\nfn a() {{}}\n"));
        copy.put("b.toml", &format!("# other\n# {LINE}\n"));
        assert_eq!(lost(&copy, "a.rs\nb.toml\ntheir_version_does_without_it.rs"), None);
        copy.put("mine.rs", "// Copyright (c) 2027 Somebody\n");
        assert_eq!(lost(&copy, "a.rs\nb.toml"), None, "what others add carries their own names");
        copy.put("b.toml", "[package]\n");
        assert_eq!(lost(&copy, "a.rs\nb.toml"), Some("b.toml"));
        assert!(is_there() && seal_of(&LINE.replace("Pedro", "Somebody")) != SEAL);
    }
}
