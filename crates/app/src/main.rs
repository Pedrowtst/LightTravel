// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! LightTravel. It has windows, so Windows never opens a black one for it.
#![windows_subsystem = "windows"]

fn main() -> std::process::ExitCode {
    lighttravel::main(env!("CARGO_PKG_VERSION"))
}
