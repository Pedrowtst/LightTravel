// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Other systems have none of this. It is here so that whatever needs no Windows can be tested on them, in this crate and
//! in those that build on it.

use std::time::Duration;

use lighttravel_sight::{Image, Picture};
use lighttravel_windows::Window;

use crate::{Control, Label, Looks, Part, Shot, Unseen};

const NO: &str = "There is no Windows here.";

pub fn prepare() {}

pub fn jpeg(_: Picture, _: u8) -> Vec<u8> {
    Vec::new()
}

pub fn png(_: Picture) -> Vec<u8> {
    Vec::new()
}

pub fn with_texts(picture: Picture, _: &[(f64, f64, &str)]) -> Image {
    crate::copy_of(picture)
}

pub fn read_labels(_: Picture) -> Result<Vec<Vec<Label>>, String> {
    Err(NO.into())
}

pub struct WindowScreen(Window);

impl WindowScreen {
    pub fn new(_: Window) -> Result<WindowScreen, Unseen> {
        Err(Unseen::new(NO))
    }
    pub fn window(&self) -> Window {
        self.0
    }
    pub fn title(&self) -> String {
        String::new()
    }
    pub fn grab(&self) -> Result<Shot, Unseen> {
        Err(Unseen::new(NO))
    }
    pub fn watch(&self, _: Part, _: u64) -> Result<Option<(Image, f64, u64)>, Unseen> {
        Err(Unseen::new(NO))
    }
    pub fn wake(&self, action: &mut dyn FnMut() -> bool) -> bool {
        action()
    }
    pub fn close(&self) {}
}

impl Looks for WindowScreen {
    fn grab(&self) -> Result<Shot, Unseen> {
        self.grab()
    }
}

#[derive(Default)]
pub struct Screen;

impl Screen {
    pub fn new() -> Screen {
        Screen
    }
    pub fn grab(&self) -> Result<Shot, Unseen> {
        Err(Unseen::new(NO))
    }
}

impl Looks for Screen {
    fn grab(&self) -> Result<Shot, Unseen> {
        self.grab()
    }
}

#[derive(Default)]
pub struct Reader;

impl Reader {
    pub fn new() -> Reader {
        Reader
    }
    pub fn controls(&self, _: Window, _: Duration) -> Vec<Control> {
        Vec::new()
    }
    pub fn press(&self, _: Window, _: i32, _: i32, _: bool, _: bool) -> Result<String, String> {
        Err(NO.into())
    }
    pub fn tabs(&self, _: Window) -> Result<Vec<String>, String> {
        Err(NO.into())
    }
    pub fn choose(&self, _: Window, _: &str) -> Result<String, String> {
        Err(NO.into())
    }
    pub fn write(&self, _: Window, _: i32, _: i32, _: &str) -> Result<bool, String> {
        Err(NO.into())
    }
}
