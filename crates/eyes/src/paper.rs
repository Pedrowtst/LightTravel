// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! A picture in memory that Windows can draw on: other windows, the screen, and letters.

use std::{ptr, slice};

use lightsuit_sight::{Image, Picture, Pixel};
use windows::Win32::Foundation::COLORREF;
use windows::Win32::Graphics::Gdi::*;
use windows::core::{HSTRING, w};

use crate::scale::{copy_of, pixels_of};

pub struct Paper {
    page: HDC,
    sheet: HBITMAP,
    before: HGDIOBJ,
    points: *mut Pixel,
    pub width: usize,
    pub height: usize,
}

impl Paper {
    /// It is black at first. Nothing when there is no memory for it.
    pub fn new(width: usize, height: usize) -> Option<Paper> {
        let from_the_top = -(height as i32);
        let how = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: from_the_top,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut points = ptr::null_mut();
        // Safe: whatever is made here is let go of in drop().
        unsafe {
            let sheet = CreateDIBSection(None, &how, DIB_RGB_COLORS, &mut points, None, 0).ok()?;
            let page = CreateCompatibleDC(None);
            let before = SelectObject(page, sheet.into());
            Some(Paper { page, sheet, before, points: points.cast(), width, height })
        }
    }

    /// Where Windows draws.
    pub fn page(&self) -> HDC {
        self.page
    }

    /// Row by row, from the top.
    pub fn pixels(&mut self) -> &mut [Pixel] {
        // Safe: there is room for that many, and Windows is done with drawing once it has flushed.
        unsafe {
            _ = GdiFlush();
            slice::from_raw_parts_mut(self.points, self.width * self.height)
        }
    }

    pub fn image(&mut self) -> Image {
        Image::new(self.pixels().as_flattened().to_vec(), self.width, self.height)
    }
}

impl Drop for Paper {
    fn drop(&mut self) {
        // Safe: nobody else has any of these.
        unsafe {
            SelectObject(self.page, self.before);
            _ = DeleteObject(self.sheet.into());
            _ = DeleteDC(self.page);
        }
    }
}

/// The picture with small black letters and numbers on it, each around its place.
pub fn with_texts(picture: Picture, texts: &[(f64, f64, &str)]) -> Image {
    const HIGH: i32 = 11; // pixels, as in judge.py. A capital letter has 8 of them
    let Some(mut paper) = Paper::new(picture.width, picture.height) else { return copy_of(picture) };
    paper.pixels().copy_from_slice(&pixels_of(picture));
    // Safe: the letters are only used until they are let go of.
    unsafe {
        let letters = CreateFontW(
            -HIGH,
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            0,
            w!("Segoe UI"),
        );
        let before = SelectObject(paper.page, letters.into());
        SetBkMode(paper.page, TRANSPARENT);
        SetTextColor(paper.page, COLORREF(0));
        SetTextAlign(paper.page, TA_CENTER | TA_BASELINE);
        for (x, y, text) in texts {
            _ = TextOutW(paper.page, x.round() as i32, (y + 4.0).round() as i32, &HSTRING::from(*text));
        }
        SelectObject(paper.page, before);
        _ = DeleteObject(letters.into());
    }
    paper.image()
}
