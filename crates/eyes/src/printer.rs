// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Prints a window into memory, for what Windows does not record.
//!
//! Many versions of Windows record only windows that have a button in the taskbar. A dialog such as "Save as" has none,
//! and older versions also leave out the menus and lists that a window has open. Any window can be asked to print
//! itself, though. That takes some milliseconds instead of none. It also works while other windows cover it, and nothing
//! but this window can get into the picture.

use lighttravel_sight::{Image, Picture, Pixel};
use lighttravel_windows::{Area, Window, frame_of, menus_of, outline_of};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromWindow};
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{IsHungAppWindow, PW_RENDERFULLCONTENT};

use crate::paper::Paper;
use crate::scale::{Way, copy_of, pixels_of, resized};
use crate::win::{count_in_pixels, handle};

/// How much Windows enlarges it. A program that knows nothing of scaling prints itself small.
fn enlarged(window: Window) -> f64 {
    let (mut across, mut down) = (0, 0);
    // Safe: these calls only look things up.
    let own = unsafe {
        let monitor = MonitorFromWindow(handle(window), MONITOR_DEFAULTTONEAREST);
        _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut across, &mut down);
        GetDpiForWindow(handle(window))
    };
    let or_usual = |dpi: u32| f64::from(if dpi == 0 { 96 } else { dpi });
    or_usual(across) / or_usual(own)
}

/// What can be seen of a window, and where that is.
fn printed(window: Window) -> Option<(Image, Area)> {
    count_in_pixels();
    // Without the invisible border around it, and both at the same moment, because it may be moving.
    let (whole, seen) = (outline_of(window), frame_of(window));
    let (width, height) = (whole.width(), whole.height());
    if width.min(height) <= 0 || unsafe { IsHungAppWindow(handle(window)) }.as_bool() {
        return None;
    }
    let (width, height) = (width as usize, height as usize);
    let mut paper = Paper::new(width, height)?;
    let with_gpu_content = PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT); // otherwise the picture of a browser stays empty
    let done = unsafe { PrintWindow(handle(window), paper.page(), with_gpu_content) }.as_bool();
    if !done || paper.pixels().iter().all(|[b, g, r, _]| b | g | r == 0) {
        return None; // it has not drawn anything yet, or does not want to be seen
    }
    let page = Picture::new(paper.pixels().as_flattened(), width, height);
    let scale = enlarged(window);
    let large;
    let page = if scale == 1.0 {
        page
    } else {
        let small = |side: usize| (side as f64 / scale).round_ties_even() as usize;
        large = resized(page.part(0, 0, small(width), small(height)), width, height, Way::Soft);
        large.view()
    };
    let [left, top] = [seen.left - whole.left, seen.top - whole.top].map(|side| side.max(0) as usize);
    let part = page.part(left, top, left + seen.width().max(0) as usize, top + seen.height().max(0) as usize);
    Some((copy_of(part), seen))
}

/// Lays the menus and lists that a window has open over its picture. Says how many.
pub fn print_parts(window: Window, picture: &mut [Pixel], place: Area) -> usize {
    lay_over(menus_of(window).into_iter().filter_map(printed), picture, place)
}

fn lay_over(parts: impl Iterator<Item = (Image, Area)>, picture: &mut [Pixel], place: Area) -> usize {
    let mut count = 0;
    for (part, there) in parts {
        let (left, top) = (there.left.max(place.left), there.top.max(place.top));
        let (right, bottom) = (there.right.min(place.right), there.bottom.min(place.bottom));
        if left >= right || top >= bottom {
            continue;
        }
        let [from, to, first, last] =
            [left - there.left, right - there.left, top - there.top, bottom - there.top].map(|side| side as usize);
        let (x, y) = ((left - place.left) as usize, (top - place.top) as usize);
        let rows = picture.chunks_exact_mut(place.width() as usize).skip(y);
        for (row, new) in rows.zip(part.view().part(from, first, to, last).rows()) {
            row[x..x + new.len()].copy_from_slice(new);
        }
        count += 1;
    }
    count
}

/// So many windows until now.
#[cfg(test)]
pub static PRINTED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A window with its open menus and lists, or nothing when there is nothing to see.
pub fn print_window(window: Window) -> Option<Image> {
    #[cfg(test)]
    PRINTED.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let (image, place) = printed(window)?;
    let mut pixels = pixels_of(image.view());
    let place = Area { right: place.left + image.width as i32, bottom: place.top + image.height as i32, ..place };
    print_parts(window, &mut pixels, place);
    Some(Image::new(pixels.into_flattened(), image.width, image.height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_open_menu_lies_over_the_picture() {
        let mut picture = vec![[0; 4]; 80 * 100];
        let part = |shade: u8, left, top, right, bottom| {
            let place = Area { left, top, right, bottom };
            let (width, height) = (place.width() as usize, place.height() as usize);
            (Image::new(vec![shade; width * height * 4], width, height), place)
        };
        let (menu, tip) = (part(200, 90, 70, 150, 120), part(90, 500, 500, 510, 510));
        let count = lay_over([menu, tip].into_iter(), &mut picture, Area { left: 10, top: 10, right: 110, bottom: 90 });
        assert_eq!(count, 1, "the other one is outside");
        let lit = |n: &usize| picture[*n] == [200; 4];
        assert!((0..80 * 100).filter(lit).all(|n| n % 100 >= 80 && n / 100 >= 60), "it ends where the window ends");
        assert_eq!((0..80 * 100).filter(lit).count(), 20 * 20);
    }
}
