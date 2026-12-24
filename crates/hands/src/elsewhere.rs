// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! In place of sys.rs where there is no Windows. Nothing works there, but whatever uses this crate can be built and tested.

use std::sync::Arc;
use std::sync::mpsc::Sender;

use crate::computer::Computer;
use crate::open::Shell;
use crate::watch::Input;

pub fn this_computer() -> Arc<dyn Computer> {
    unimplemented!("only Windows has this")
}

pub fn listen(_ready: Sender<u32>, _hears: impl FnMut(Option<Input>) -> Option<Option<f64>>) {
    unimplemented!("only Windows has this")
}

pub fn end_thread(_thread: u32) {}

pub fn let_go() {}

pub fn beside<T: Send + 'static>(_does: impl FnOnce(&dyn Shell) -> T + Send + 'static) -> T {
    unimplemented!("only Windows has this")
}
