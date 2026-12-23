// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! One picture of a screen or a window, what an AI gets of it, and waiting until it stands still. From screen.py.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::sleep;
use std::time::Duration;

use lightsuit_sight::{Image, Picture, Settling};

use crate::scale::{Way, copy_of, resized};
use crate::{Unseen, now};

/// One full picture of a screen or a window. Equal numbers mean equal pixels.
#[derive(Clone)]
pub struct Shot {
    pub image: Arc<Image>,
    pub left: i32,
    pub top: i32,
    pub number: u64,
    /// When it was known to be right, on now()'s clock.
    pub at: f64,
}

impl Shot {
    /// A new picture that is right now.
    pub fn new(image: Image, left: i32, top: i32) -> Shot {
        Shot::of(Arc::new(image), left, top)
    }

    pub(crate) fn of(image: Arc<Image>, left: i32, top: i32) -> Shot {
        static LAST: AtomicU64 = AtomicU64::new(0); // one count for all windows and screens
        Shot { image, left, top, number: LAST.fetch_add(1, Ordering::Relaxed) + 1, at: now() }
    }

    pub fn width(&self) -> usize {
        self.image.width
    }

    pub fn height(&self) -> usize {
        self.image.height
    }

    pub fn view(&self) -> Picture<'_> {
        self.image.view()
    }

    /// Whether another picture is of the same size and has the same pixels.
    pub fn same_pixels(&self, other: &Image) -> bool {
        self.width() == other.width && self.view().rows().eq(other.view().rows())
    }

    /// image() in Python: made smaller, never larger.
    pub fn small(&self, most_wide: usize) -> Image {
        small(self.view(), most_wide)
    }

    /// At the top left of a grey square, and made smaller if it has to be. So a pixel is a thousandth in both directions.
    pub fn in_square(&self, side: usize) -> Image {
        let (wide, high) = (self.width() as f64, self.height() as f64);
        let scale = (wide / side as f64).max(high / side as f64).max(1.0);
        on_ground(&[self.small((wide / scale).round_ties_even() as usize)], side, side, 0, 128)
    }
}

/// At most that wide.
pub fn small(picture: Picture, most_wide: usize) -> Image {
    if picture.width <= most_wide {
        return copy_of(picture);
    }
    let high = (picture.height as f64 * (most_wide as f64 / picture.width as f64)) as usize;
    resized(picture, most_wide, high.max(1), Way::Soft)
}

/// Several pictures of the same size in one row, each at most this wide.
pub fn side_by_side(pictures: &[Picture], width: usize, gap: usize) -> Image {
    let small: Vec<Image> = pictures.iter().map(|picture| small(*picture, width)).collect();
    let Some(first) = small.first() else { return Image::new(Vec::new(), 0, 0) };
    on_ground(&small, small.len() * (first.width + gap) - gap, first.height, first.width + gap, 255)
}

/// Pictures on a ground that is as light as shade says, each so many pixels right of the last one.
fn on_ground(pictures: &[Image], wide: usize, high: usize, apart: usize, shade: u8) -> Image {
    let mut ground = vec![[shade, shade, shade, 255]; wide * high];
    for (n, picture) in pictures.iter().enumerate() {
        for (y, row) in picture.view().part(0, 0, wide - n * apart, high).rows().enumerate() {
            ground[y * wide + n * apart..][..row.len()].copy_from_slice(row);
        }
    }
    Image::new(ground.into_flattened(), wide, high)
}

/// What can be looked at again and again: a window, or the whole screen.
pub trait Looks {
    fn grab(&self) -> Result<Shot, Unseen>;
}

/// The picture once it has reacted to an action and stopped moving, and the app answers again.
pub fn settled(eye: &dyn Looks, since: &Shot, limit: f64, answers: &dyn Fn() -> bool) -> Result<Shot, Unseen> {
    settled_by(eye, since, limit, answers, &now, &|seconds| sleep(Duration::from_secs_f64(seconds)))
}

/// The same with a clock of its own.
fn settled_by(
    eye: &dyn Looks,
    since: &Shot,
    limit: f64,
    answers: &dyn Fn() -> bool,
    now: &dyn Fn() -> f64,
    sleep: &dyn Fn(f64),
) -> Result<Shot, Unseen> {
    let mut settling = Settling::new(since.view(), since.number, limit, now());
    loop {
        sleep(0.03);
        let asked = now();
        settling.answered(answers(), asked, now());
        let shot = eye.grab()?;
        if settling.saw(shot.view(), shot.number, now()) {
            return Ok(shot);
        }
    }
}

#[cfg(test)]
mod tests {
    //! Which picture an AI gets after it did something, and how long that takes. On a clock of its own.

    use std::cell::Cell;

    use super::*;

    const START: f64 = 50.0;

    struct App<'a>(&'a dyn Fn() -> Shot);

    impl Looks for App<'_> {
        fn grab(&self) -> Result<Shot, Unseen> {
            Ok((self.0)())
        }
    }

    fn picture(shade: u8) -> Shot {
        let image = Arc::new(Image::new([shade; 96 * 54 * 4].to_vec(), 96, 54));
        Shot { image, left: 0, top: 0, number: 1 + u64::from(shade), at: 0.0 }
    }

    /// An app shows something new after some seconds. Until then it is busy, or it just takes a while.
    fn wait(done: f64, busy: bool, before: u8) -> (bool, f64) {
        let clock = Cell::new(START);
        let answers = || {
            if busy {
                clock.set(clock.get().max((clock.get() + 0.1).min(START + done)));
            }
            !busy || clock.get() >= START + done
        };
        let app = App(&|| picture(if clock.get() >= START + done { 200 } else { 0 }));
        let sleep = |seconds| clock.set(clock.get() + seconds);
        let shot = settled_by(&app, &picture(before), 1.6, &answers, &|| clock.get(), &sleep).unwrap();
        (shot.view().color(0, 0) == (200, 200, 200), ((clock.get() - START) * 100.0).round() / 100.0)
    }

    #[test]
    fn an_app_that_saves_stands_still_as_well() {
        for before in [0, 90] {
            // 90: until now it was another window, a dialog for example
            for done in [0.05, 0.2, 0.6, 3.0] {
                let (new, took) = wait(done, true, before);
                assert!(new, "before {before}, done after {done}");
                assert!(took < done + 0.25, "and no longer than it has to: {took} instead of {done}");
            }
        }
    }

    #[test]
    fn an_app_that_never_answers() {
        let (new, took) = wait(60.0, true, 90);
        assert!(!new && (took - 5.0).abs() < 0.2, "{took}");
    }

    #[test]
    fn an_app_that_answers_but_shows_nothing_new() {
        assert_eq!(wait(60.0, false, 0), (false, 0.36));
        assert_eq!(wait(60.0, false, 90), (false, 0.18));
        assert!(wait(0.3, false, 0).0, "it had a moment to react");
    }

    #[test]
    fn something_always_moves() {
        let (clock, number) = (Cell::new(START), Cell::new(0u8));
        let film = || {
            number.set(number.get() + 1);
            Shot { number: u64::from(number.get()), ..picture(number.get().wrapping_mul(40)) }
        };
        let sleep = |seconds| clock.set(clock.get() + seconds);
        settled_by(&App(&film), &film(), 1.6, &|| true, &|| clock.get(), &sleep).unwrap();
        assert!((clock.get() - START - 1.6).abs() < 0.05, "{}", clock.get());
    }
}
