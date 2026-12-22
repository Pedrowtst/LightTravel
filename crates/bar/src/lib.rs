// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Everything of Lightsuit that a person sees: the bar, the glass, the notes and the light.
//!
//! It runs on one thread, which owns two windows and sleeps while nothing happens. A second one
//! watches the desktop behind the glass, and a third one has the icon beside the clock. Nothing here
//! needs to be a program of its own.

pub mod access;
pub mod area;
pub mod bar;
pub mod color;
pub mod desktop;
pub mod field;
pub mod glass;
pub mod ink;
pub mod motion;
pub mod paint;
pub mod pen;
pub mod picture;
pub mod screen;
pub mod show;
pub mod stage;
pub mod surface;
pub mod talk;
pub mod text;
pub mod times;
pub mod tray;
pub mod window;

use std::rc::Rc;
use std::thread;
use std::time::Instant;

use windows::Win32::Foundation::E_ACCESSDENIED;
use windows::core::{Error, Result};

use crate::screen::{Card, Screen, count_in_pixels};
use crate::show::{Mail, Show, Word};
use crate::surface::Studio;
use crate::talk::{Command, Event};

#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// It only shows other AIs at work, and is hidden else.
    pub guest: bool,
    /// The person is in the middle of something, so leave them the keyboard at the start.
    pub calm: bool,
    /// For tests: no windows, only pictures of what would be in them.
    pub unseen: bool,
    /// For tests of everything else: the windows, but no pictures in them, so no graphics card is opened.
    /// Only on a desktop that nobody sees, because nobody shall press what cannot be seen.
    pub undrawn: bool,
}

/// Shows the bar until somebody says Quit, or until there are no more commands.
pub fn run(
    options: Options,
    commands: impl Iterator<Item = Command> + Send + 'static,
    say: impl Fn(Event),
) -> Result<()> {
    if options.unseen {
        return run_unseen(options, commands, say);
    }
    if options.undrawn && desktop::in_sight() {
        return Err(Error::new(E_ACCESSDENIED, "Without pictures it only runs where nobody looks"));
    }
    count_in_pixels();
    let mail = Mail::new()?;
    let show = Show::new(options, mail.clone(), &say)?;
    thread::Builder::new().name("lightsuit-commands".into()).spawn(move || {
        for command in commands {
            mail.send(Word::Hear(command));
        }
        mail.send(Word::Hear(Command::Quit));
    })?;
    show.run()
}

fn run_unseen(options: Options, commands: impl Iterator<Item = Command>, say: impl Fn(Event)) -> Result<()> {
    let screen = Screen { width: 800, height: 800, scale: 1.0, hertz: 60 };
    let (fonts, start) = (Rc::new(text::Fonts::new()?), Instant::now());
    let mut bar = bar::Bar::new(fonts.clone(), screen.units(), screen.scale, !options.guest);
    let mut ink = ink::Ink::new(fonts, screen.units());
    ink.on_glass = false;
    let mut studio = None;
    say(Event::Ready { screen_w: screen.width, screen_h: screen.height, dpr: screen.scale });
    for command in commands {
        let now = start.elapsed().as_secs_f64();
        (bar.now, ink.now) = (now, now);
        bar.tick();
        ink.tick(&mut bar.stage);
        match command {
            Command::Quit => break,
            Command::Snapshot { path, target } => {
                if studio.is_none() {
                    studio = Some(Studio::new(Card::drawn_by_the_processor()?, screen)?);
                }
                show::snapshot(studio.as_ref().unwrap(), &bar, &ink, &target, &path)?;
            }
            command => show::hear(command, &mut bar, &mut ink),
        }
        for wish in std::mem::take(&mut bar.wishes) {
            if let bar::Wish::Say(event) = wish {
                say(event);
            }
        }
    }
    Ok(())
}
