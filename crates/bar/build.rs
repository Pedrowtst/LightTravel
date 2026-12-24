// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Does once, while building, what would take half a second at every start: Windows itself compiles the shader.

use std::path::PathBuf;
use std::{env, fs};

#[cfg(windows)]
#[path = "build/windows.rs"]
mod windows;

fn main() {
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    make(&out);
}

#[cfg(windows)]
fn make(out: &std::path::Path) {
    println!("cargo:rerun-if-changed=src/glass.hlsl");
    let shader = fs::read_to_string("src/glass.hlsl").unwrap();
    for (name, entry, target) in [("vs", c"vs", c"vs_4_0"), ("ps", c"ps", c"ps_4_0"), ("ps-plain", c"ps", c"ps_4_0")] {
        fs::write(out.join(name), windows::compile(&shader, entry, target, name == "ps-plain")).unwrap();
    }
}

/// Elsewhere it can only be checked and not run, so empty files stand in.
#[cfg(not(windows))]
fn make(out: &std::path::Path) {
    for name in ["vs", "ps", "ps-plain"] {
        fs::write(out.join(name), [0; 4]).unwrap();
    }
}
