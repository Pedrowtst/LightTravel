// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Gives the program its icon, its name and its version, as Windows shows them. Microsoft's linker takes them from a
//! resource file, which is simple enough to be written here.

use std::path::{Path, PathBuf};
use std::{env, fs};

#[path = "src/credit.rs"]
mod credit;

const ICON: &str = "../../assets/lighttravel.ico";
/// Buttons as everywhere in Windows, sharp letters on every screen, and paths of any length.
const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency><dependentAssembly>
    <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*"
      publicKeyToken="6595b64144ccf1df" language="*"/>
  </dependentAssembly></dependency>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges>
    <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
  </requestedPrivileges></security></trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application>
    <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
  </application></compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
    <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
  </windowsSettings></application>
</assembly>
"#;

fn main() {
    let (root, files) = (Path::new("../.."), include_str!("credit.txt"));
    if let Some(file) = credit::lost(root, files) {
        panic!("{} It is missing in {file}.", credit::GONE);
    }
    files.lines().for_each(|file| println!("cargo:rerun-if-changed=../../{file}"));
    println!("cargo:rerun-if-changed=credit.txt");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ICON}");
    let file = PathBuf::from(env::var("OUT_DIR").unwrap()).join("lighttravel.res");
    fs::write(&file, resources(&fs::read(ICON).unwrap(), &env::var("CARGO_PKG_VERSION").unwrap())).unwrap();
    if env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|kind| kind == "msvc") {
        println!("cargo:rustc-link-arg-bins={}", file.display());
    }
}

fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

fn fill(data: &mut Vec<u8>) {
    data.resize(data.len().next_multiple_of(4), 0);
}

/// One resource: its kind and its number, both in the form for numbers, and then what is in it.
fn add(all: &mut Vec<u8>, kind: u16, number: u16, data: &[u8]) {
    let words = [0xFFFF, kind, 0xFFFF, number].map(u16::to_le_bytes).concat();
    let language = [0, 0, 0x1030u16, 0x0409].map(u16::to_le_bytes).concat(); // as every compiler of them says it
    all.extend([&(data.len() as u32).to_le_bytes()[..], &32u32.to_le_bytes(), &words, &language, &[0; 8]].concat());
    all.extend(data);
    fill(all);
}

fn resources(icon: &[u8], version: &str) -> Vec<u8> {
    let mut all = vec![];
    add(&mut all, 0, 0, &[]); // how such a file begins
    // An icon file is a list of pictures. In a program each of them has a number, and the list names those.
    let many = u16::from_le_bytes([icon[4], icon[5]]);
    let mut list = icon[..6].to_vec();
    for n in 1..=many {
        let entry = &icon[6 + 16 * (usize::from(n) - 1)..][..16];
        let at = |from: usize| u32::from_le_bytes(entry[from..from + 4].try_into().unwrap()) as usize;
        add(&mut all, 3, n, &icon[at(12)..][..at(8)]);
        list.extend([&entry[..12], &n.to_le_bytes()].concat());
    }
    add(&mut all, 14, 1, &list);
    add(&mut all, 16, 1, &about(version));
    add(&mut all, 24, 1, MANIFEST.as_bytes());
    all
}

/// A part of what Windows knows about a version: its own length, that of its value, whether that is a text, its name, its
/// value and more such parts.
fn part(name: &str, (many, value): (usize, &[u8]), is_text: bool, more: &[Vec<u8>]) -> Vec<u8> {
    let mut data = [[0; 2], (many as u16).to_le_bytes(), u16::from(is_text).to_le_bytes()].concat();
    data.extend(wide(name));
    fill(&mut data);
    data.extend(value);
    for part in more {
        fill(&mut data);
        data.extend(part);
    }
    let long = data.len() as u16;
    data[..2].copy_from_slice(&long.to_le_bytes());
    data
}

fn about(version: &str) -> Vec<u8> {
    let numbers: Vec<u32> = version.split('.').map(|part| part.parse().unwrap_or(0)).chain([0; 4]).take(4).collect();
    let both = [numbers[0] << 16 | numbers[1], numbers[2] << 16 | numbers[3]];
    // A signature, the form of this, the version of the file and of the product, and that it is a program for Windows.
    let fixed = [0xFEEF_04BD, 0x1_0000, both[0], both[1], both[0], both[1], 0x3F, 0, 0x4_0004, 1, 0, 0, 0];
    let fixed = fixed.map(u32::to_le_bytes).concat();
    let texts = [
        ("CompanyName", "Pedrowtst"),
        ("FileDescription", "LightTravel"),
        ("FileVersion", version),
        ("InternalName", "lighttravel"),
        ("LegalCopyright", "Developed by Pedro. Apache License 2.0"),
        ("OriginalFilename", "lighttravel.exe"),
        ("ProductName", "LightTravel"),
        ("ProductVersion", version),
    ];
    let texts = texts.map(|(name, text)| part(name, (text.encode_utf16().count() + 1, &wide(text)), true, &[]));
    let texts = part("StringFileInfo", (0, &[]), true, &[part("040904B0", (0, &[]), true, &texts)]);
    let languages = [0x09, 0x04, 0xB0, 0x04]; // English, and texts in UTF-16
    let languages = part("VarFileInfo", (0, &[]), true, &[part("Translation", (4, &languages), false, &[])]);
    part("VS_VERSION_INFO", (fixed.len(), &fixed), false, &[texts, languages])
}
