// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! How long a program of an AI takes for a look, and from a new picture to the key that it presses. pace.py beside this
//! file measures the same in Python.
//!
//!     cargo run --release -p lightsuit-reflex --example pace
//!
//! The window is made up and always has a new picture. So this is what Lightsuit itself needs, without Windows and
//! without waiting for the display.

use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use lightsuit_eyes::{Part, Shot, Unseen};
use lightsuit_hands::{No, Step, Way};
use lightsuit_reflex::program::{Start, play};
use lightsuit_reflex::{Eye, Fingers, Scene};
use lightsuit_script::{Map, Script};
use lightsuit_sight::Image;
use lightsuit_windows::Window;

const SIZE: (usize, usize) = (1280, 800);
const SECONDS: f64 = 4.0;

/// Falling drops of two colours, and a bowl: the game from the documentation.
struct Game {
    pictures: Vec<Vec<u8>>,
    began: Instant,
    count: Cell<u64>,
    appeared: Cell<f64>,
    delays: RefCell<Vec<f64>>,
}

impl Game {
    fn new() -> Game {
        let picture = |n: usize| {
            let mut pixels = vec![[250u8, 245, 240, 255]; SIZE.0 * SIZE.1];
            let mut fill = |x: usize, y: usize, wide: usize, high: usize, [r, g, b]: [u8; 3]| {
                (y..(y + high).min(SIZE.1)).for_each(|y| pixels[y * SIZE.0 + x..][..wide].fill([b, g, r, 255]));
            };
            for drop in 0..12 {
                let color = if drop % 3 == 0 { [0x1f, 0x7a, 0xe0] } else { [0xe0, 0xa1, 0x1f] };
                fill(60 + 95 * drop, (n * 8 + 130 * drop) % 760, 40, 40, color);
            }
            fill(200 + n * 9 % 700, 750, 118, 22, [0x16, 0x20, 0x2e]);
            pixels.into_flattened()
        };
        Game {
            pictures: (0..60).map(picture).collect(),
            began: Instant::now(),
            count: Cell::new(0),
            appeared: Cell::new(0.0),
            delays: RefCell::default(),
        }
    }
}

impl Scene for Game {
    fn grab(&self) -> Result<Shot, Unseen> {
        let image = Arc::new(Image::new(self.pictures[0].clone(), SIZE.0, SIZE.1));
        Ok(Shot { image, left: 0, top: 0, number: 0, at: self.now() })
    }
    fn watch(&self, _: Part, _: u64) -> Result<Option<(Image, f64, u64)>, Unseen> {
        self.count.set(self.count.get() + 1);
        self.appeared.set(self.now());
        let picture = self.pictures[self.count.get() as usize % 60].clone();
        Ok(Some((Image::new(picture, SIZE.0, SIZE.1), self.appeared.get(), self.count.get())))
    }
    fn corner(&self) -> (i32, i32) {
        (0, 0)
    }
    fn now(&self) -> f64 {
        self.began.elapsed().as_secs_f64()
    }
}

impl Fingers for Game {
    fn hold(&self, _: Window, _: &[String]) -> Result<(), No> {
        self.delays.borrow_mut().push((self.now() - self.appeared.get()) * 1000.0);
        Ok(())
    }
    fn keep(&self) -> Result<(), No> {
        Ok(())
    }
    fn tap(&self, _: Window, _: &[String]) -> Result<Way, No> {
        Ok(Way::Message)
    }
    fn click(&self, _: Window, _: i32, _: i32, _: &str, _: u32) -> Result<Way, No> {
        Ok(Way::Message)
    }
    fn hold_button(&self, _: Window, _: i32, _: i32, _: f64) -> Result<Way, No> {
        Ok(Way::Message)
    }
    fn go(&self, _: Window, _: i32, _: i32) -> Result<Way, No> {
        Ok(Way::Message)
    }
    fn draw(&self, _: Window, _: &[Step], _: &mut dyn FnMut(i32, i32)) -> Result<Way, No> {
        Ok(Way::Message)
    }
    fn scroll(&self, _: Window, _: i32, _: i32, _: &str, _: i32) -> Result<Way, No> {
        Ok(Way::Message)
    }
    fn write(&self, _: Window, _: &str) -> Result<Way, No> {
        Ok(Way::Message)
    }
}

fn main() {
    let (game, stop) = (Game::new(), AtomicBool::new(false));
    let script = Script::new(include_str!("pace.txt")).unwrap();
    let played = play(
        &script,
        &mut Map::default(),
        Start {
            eye: Eye::new(&game, (0, 0, SIZE.0, SIZE.1), Box::new(|| Ok(false))).unwrap(),
            hands: &game,
            window: Window(1),
            last: Arc::new(Image::new(game.pictures[0].clone(), SIZE.0, SIZE.1)),
            scale: 1.0,
            origin: (0, 0),
            keys: vec!["left".into(), "right".into()],
            seconds: SECONDS,
            stop: &stop,
            judge: None,
            touch: &mut |_, _, _| {},
            part: None,
            shown: SIZE,
        },
    );
    let mut delays = game.delays.into_inner();
    delays.sort_by(f64::total_cmp);
    let looks = f64::from(played.looks) / played.run.seconds;
    println!(
        "{looks:.0} looks a second, {:.2} ms from a picture to the key {}",
        delays[delays.len() / 2],
        played.run.trouble
    );
}
