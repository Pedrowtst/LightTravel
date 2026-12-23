// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The whole main screen, for when an AI starts or asks for it. From screen.py.
//!
//! The bar has the one quick recording of the screen that Windows allows each program. So this copies the screen in the
//! old way, which takes some milliseconds more. Lightsuit's own windows are not in it, because they ask Windows for that
//! themselves (WDA_EXCLUDEFROMCAPTURE), and that counts for every way to take a picture.

use std::sync::{Mutex, PoisonError};

use windows::Win32::Graphics::Gdi::{BitBlt, GetDC, ReleaseDC, SRCCOPY};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

use crate::paper::Paper;
use crate::shot::{Looks, Shot};
use crate::win::count_in_pixels;
use crate::{Unseen, now};

/// From any thread.
#[derive(Default)]
pub struct Screen {
    last: Mutex<Option<Shot>>,
}

impl Screen {
    pub fn new() -> Screen {
        Screen::default()
    }

    pub fn grab(&self) -> Result<Shot, Unseen> {
        count_in_pixels();
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        let locked = || Unseen { text: "Windows does not show the screen right now.".into(), hint: String::new() };
        let image = copied().ok_or_else(locked)?;
        let shot = match last.take() {
            Some(last) if last.same_pixels(&image) => Shot { at: now(), ..last },
            _ => Shot::new(image, 0, 0),
        };
        Ok(last.insert(shot).clone())
    }
}

/// The main screen begins at zero.
fn copied() -> Option<lightsuit_sight::Image> {
    // Safe: these calls only look things up.
    let (width, height) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    let mut paper = Paper::new(width.max(1) as usize, height.max(1) as usize)?;
    // Safe: the screen is given back right away.
    unsafe {
        let screen = GetDC(None);
        let done = BitBlt(paper.page(), 0, 0, width, height, Some(screen), 0, 0, SRCCOPY);
        ReleaseDC(None, screen);
        done.ok()?;
    }
    Some(paper.image())
}

impl Looks for Screen {
    fn grab(&self) -> Result<Shot, Unseen> {
        self.grab()
    }
}
