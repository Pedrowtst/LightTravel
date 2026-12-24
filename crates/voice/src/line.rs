// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! One connection to Google. One thread reads from it and another one writes, so a slow line holds nobody up.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;

use lighttravel_web::{Socket, Trouble};

use crate::live;
use crate::lock;

const MOST: usize = 3000; // messages that wait on a line that hardly works. That is two minutes of talk

pub enum In {
    /// The model is there, and has heard what it is there for.
    Ready,
    Message(Vec<u8>),
    /// The line is gone, and why.
    Gone(String),
}

pub trait Line: Send + Sync {
    fn send(&self, words: String);
    /// Nothing is heard from it after this.
    fn close(&self);
}

/// Opens a line with this first message. The function hears what comes of it, on another thread.
pub fn dial(address: &str, key: &str, setup: String, tell: Box<dyn Fn(In) + Send>) -> Arc<dyn Line> {
    let (address, key) = (format!("{address}{}", live::PATH), key.to_owned());
    let wire = Arc::new(Wire::default());
    let ours = wire.clone();
    thread::spawn(move || {
        let gone = ours.talk(&address, &key, &setup, &tell).unwrap_or_else(|trouble| match trouble {
            Trouble::TookTooLong => "it took too long".into(),
            Trouble::Broken(words) => words,
        });
        if !ours.over.load(Ordering::Acquire) {
            tell(In::Gone(gone));
        }
        ours.close();
    });
    wire
}

#[derive(Default)]
struct Wire {
    socket: Mutex<Option<Arc<Socket>>>,
    over: AtomicBool,
    out: Mutex<VecDeque<String>>,
    rang: Condvar,
}

impl Wire {
    fn talk(self: &Arc<Wire>, address: &str, key: &str, setup: &str, tell: &dyn Fn(In)) -> Result<String, Trouble> {
        let socket = Arc::new(Socket::open(address, &[("x-goog-api-key", key)])?);
        *lock(&self.socket) = Some(socket.clone());
        if self.over.load(Ordering::Acquire) {
            socket.close(); // whoever wanted it has gone before it was there
        }
        socket.send(setup)?;
        let mut first = true;
        while let Some(message) = socket.receive()? {
            if std::mem::take(&mut first) {
                let (wire, socket) = (self.clone(), socket.clone());
                thread::spawn(move || wire.write(&socket));
                tell(In::Ready);
            } else {
                tell(In::Message(message));
            }
        }
        let (code, reason) = socket.why();
        Ok(format!("{code} {reason}"))
    }

    fn write(&self, socket: &Socket) {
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
            if socket.send(&next).is_err() {
                return; // whoever reads notices it as well, and tells
            }
        }
    }
}

impl Line for Wire {
    /// It may also be told something before it is there.
    fn send(&self, words: String) {
        let mut out = lock(&self.out);
        if out.len() < MOST {
            out.push_back(words);
        }
        self.rang.notify_all();
    }

    /// The goodbye may take a second.
    fn close(&self) {
        self.over.store(true, Ordering::Release);
        drop(lock(&self.out)); // so that whoever is about to wait there sees it
        self.rang.notify_all();
        let socket = lock(&self.socket).take();
        if let Some(socket) = socket {
            socket.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use super::*;
    use crate::server::{Peer, Server};

    const PATIENCE: Duration = Duration::from_secs(20);

    fn at(talk: impl Fn(Peer) -> std::io::Result<()> + Send + Sync + 'static) -> Server {
        Server::new(move |request, line| {
            assert_eq!((request.path.as_str(), request.header("x-goog-api-key")), (live::PATH, Some("a-key")));
            talk(Peer::welcome(request, line)?).map(|_| false)
        })
    }

    #[test]
    fn what_is_said_before_the_line_is_there_is_not_lost() {
        let server = at(|mut peer| {
            let (_, setup) = peer.receive()?;
            assert_eq!(setup, b"who I am");
            peer.say("ready")?;
            for word in ["one", "two"] {
                assert_eq!(peer.receive()?.1, word.as_bytes());
            }
            peer.say("heard")?;
            peer.goodbye(1011, "enough")
        });
        let (tell, told) = channel();
        let line = dial(&server.at("ws"), "a-key", "who I am".into(), Box::new(move |what| drop(tell.send(what))));
        line.send("one".into());
        line.send("two".into());
        let next = || told.recv_timeout(PATIENCE).unwrap();
        assert!(matches!(next(), In::Ready));
        assert!(matches!(next(), In::Message(message) if message == b"heard"));
        let In::Gone(why) = next() else { panic!() };
        assert_eq!(why, "1011 enough");
    }

    #[test]
    fn a_line_that_nobody_wants_any_more_says_nothing() {
        let server = at(|mut peer| {
            peer.receive()?;
            peer.say("ready")?;
            while peer.receive().is_ok() {
                peer.say("still there")?;
            }
            Ok(())
        });
        let (tell, told) = channel();
        let line = dial(&server.at("ws"), "a-key", "hello".into(), Box::new(move |what| drop(tell.send(what))));
        assert!(matches!(told.recv_timeout(PATIENCE).unwrap(), In::Ready));
        line.close();
        assert!(told.recv_timeout(PATIENCE).is_err(), "it is over, so nobody is left who could tell");
    }
}
