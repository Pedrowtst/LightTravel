// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! One connection to Gemini Live. One thread reads from it and another one writes, so a slow line holds nobody up.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;

use lightsuit_web::{Socket, Trouble};

use crate::around::Eyes;
use crate::leash::lock;
use crate::live;
use crate::marks::Frame;

const TOO_OLD_S: f64 = 1.0; // a picture that has waited for longer shows what is no longer there
const PICTURES: usize = 2; // so many wait on a slow line, and then the oldest one is left out
const SOUNDS: usize = 64; // each of them is 40 ms

pub enum Out {
    Picture(Arc<Frame>),
    Sound(Vec<u8>),
    /// It has to arrive, whatever happens.
    Words(String),
}

pub enum In {
    /// The model is there, and has heard who it is.
    Ready,
    Message(Vec<u8>),
    /// The line is gone. The words are those that Python has for it.
    Gone(String),
}

#[derive(Default)]
pub struct Line {
    socket: Mutex<Option<Arc<Socket>>>,
    over: AtomicBool,
    out: Mutex<VecDeque<Out>>,
    rang: Condvar,
}

impl Line {
    /// The function hears what comes of it, on another thread.
    pub fn open(
        address: &str,
        key: &str,
        setup: String,
        eyes: Arc<dyn Eyes>,
        tell: impl Fn(In) + Send + 'static,
    ) -> Arc<Line> {
        let (line, address, key) = (Arc::new(Line::default()), format!("{address}{}", live::PATH), key.to_owned());
        let ours = line.clone();
        thread::spawn(move || {
            let gone = ours.talk(&address, &key, &setup, eyes, &tell).unwrap_or_else(|trouble| match trouble {
                Trouble::TookTooLong => String::new(),
                Trouble::Broken(words) => words,
            });
            if !ours.over.load(Ordering::Acquire) {
                tell(In::Gone(gone));
            }
            ours.close();
        });
        line
    }

    fn talk(
        self: &Arc<Line>,
        address: &str,
        key: &str,
        setup: &str,
        eyes: Arc<dyn Eyes>,
        tell: &impl Fn(In),
    ) -> Result<String, Trouble> {
        let socket = Arc::new(Socket::open(address, &[("x-goog-api-key", key)])?);
        *lock(&self.socket) = Some(socket.clone());
        if self.over.load(Ordering::Acquire) {
            socket.close(); // whoever wanted it has gone before it was there
        }
        socket.send(setup)?;
        let mut first = true;
        while let Some(message) = socket.receive()? {
            if std::mem::take(&mut first) {
                let (line, socket, eyes) = (self.clone(), socket.clone(), eyes.clone());
                thread::spawn(move || line.write(&socket, eyes.as_ref()));
                tell(In::Ready);
            } else {
                tell(In::Message(message));
            }
        }
        let (code, reason) = socket.why();
        Ok(format!("{code} None. {reason}"))
    }

    fn write(&self, socket: &Socket, eyes: &dyn Eyes) {
        loop {
            let mut out = lock(&self.out);
            let next = loop {
                if self.over.load(Ordering::Acquire) {
                    return;
                }
                match out.pop_front() {
                    Some(next) => break next,
                    None => out = self.rang.wait(out).unwrap_or_else(PoisonError::into_inner),
                }
            };
            drop(out);
            let message = match next {
                Out::Picture(frame) if eyes.now() - frame.at > TOO_OLD_S => continue,
                Out::Picture(frame) => live::video(&frame.jpeg),
                Out::Sound(sound) => live::audio(&sound),
                Out::Words(words) => words,
            };
            if socket.send(&message).is_err() {
                return; // whoever reads notices it as well, and tells
            }
        }
    }

    pub fn send(&self, what: Out) {
        let mut out = lock(&self.out);
        let (same, most): (fn(&Out) -> bool, _) = match what {
            Out::Picture(_) => (|out| matches!(out, Out::Picture(_)), PICTURES),
            Out::Sound(_) => (|out| matches!(out, Out::Sound(_)), SOUNDS),
            Out::Words(_) => (|_| false, usize::MAX),
        };
        if out.iter().filter(|out| same(out)).count() >= most
            && let Some(oldest) = out.iter().position(same)
        {
            out.remove(oldest);
        }
        out.push_back(what);
        self.rang.notify_all();
    }

    /// Nothing is heard from it after this. The goodbye may take a second.
    pub fn close(&self) {
        self.over.store(true, Ordering::Release);
        drop(lock(&self.out)); // so that whoever is about to wait there sees it
        self.rang.notify_all();
        let socket = lock(&self.socket).take();
        if let Some(socket) = socket {
            socket.close();
        }
    }
}
