// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Requests and web sockets, with what Windows has for them (WinHTTP), so that no library is needed. Windows checks the
//! certificates, and the proxy of the person counts. Only https and this computer itself can be reached, and any other
//! address only when the person has chosen it by hand. Nothing in here ever writes a key into an error.

mod address;
mod line;
#[cfg(test)]
#[path = "../tests/server/mod.rs"]
mod server;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Networking::WinHttp::{
    WINHTTP_WEB_SOCKET_BINARY_MESSAGE_BUFFER_TYPE, WINHTTP_WEB_SOCKET_CLOSE_BUFFER_TYPE,
    WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE,
};

use address::Address;
use line::{Ask, Line, Session, lock};

const LARGEST: usize = 64 << 20; // more than that is no answer, and would fill the memory
const OPENING: Duration = Duration::from_secs(20);
const GOODBYE: Duration = Duration::from_secs(1);
const MOVED: [u16; 5] = [301, 302, 303, 307, 308];

#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    TookTooLong,
    /// No connection, or it broke off. The words are for the log.
    Broken(String),
}

impl Trouble {
    fn say(words: &str) -> Trouble {
        Trouble::Broken(words.to_owned())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    pub status: u16,
    pub body: Vec<u8>,
}

/// Keeps its line open between two requests, because opening one takes as long as an answer. From any thread.
pub struct Client {
    base: String,
    chosen: bool,
    headers: Result<String, Trouble>,
    timeout: Duration,
    /// One for everybody else, and one for this computer itself.
    sessions: [OnceLock<Result<Session, Trouble>>; 2],
}

impl Client {
    /// Every path is put behind the base, so without a base it has to be a whole address. The timeout is for the whole of
    /// a request, and in a download for each part of it.
    pub fn new(base: &str, headers: &[(&str, &str)], timeout: Duration) -> Client {
        let (base, headers, sessions) = (base.to_owned(), lines(headers), Default::default());
        Client { base, chosen: false, headers, timeout, sessions }
    }

    /// For an address that the person has chosen by hand, such as a model on another computer of theirs. It need not be a
    /// safe one. They have chosen only this one, so no answer ever leads to another.
    pub fn chosen(base: &str, headers: &[(&str, &str)], timeout: Duration) -> Client {
        Client { chosen: true, ..Client::new(base, headers, timeout) }
    }

    pub fn get(&self, path: &str) -> Result<Reply, Trouble> {
        self.whole("GET", path, "")
    }

    /// It never arrives twice. So it can fail when the server closes a resting line in the very moment that this uses it,
    /// where get() asks once more.
    pub fn post(&self, path: &str, json: &str) -> Result<Reply, Trouble> {
        self.whole("POST", path, json)
    }

    /// Like post(), for an answer that comes in parts, such as the words of a model that still thinks. The function says
    /// false to end it, and hears nothing of an answer that says no: that one is in the reply. The timeout is for each part.
    pub fn stream(&self, path: &str, json: &str, part: &mut dyn FnMut(&[u8]) -> bool) -> Result<Reply, Trouble> {
        let line = self.ask("POST", path, json, self.end())?;
        let mut reply = Reply { status: line.status()?, body: vec![] };
        let is_told = (200..300).contains(&reply.status);
        while reply.body.len() <= LARGEST {
            let (came, _) = line.next(self.end())?;
            if came.is_empty() || (is_told && !part(&came)) {
                return Ok(reply);
            }
            if !is_told {
                reply.body.extend(came);
            }
        }
        Err(Trouble::say("the answer is far too large"))
    }

    /// A large file, in parts as they come. The function says false to end it, and hears nothing of an answer that is
    /// not the file, such as 404.
    pub fn download(&self, path: &str, part: &mut dyn FnMut(&[u8]) -> bool) -> Result<u16, Trouble> {
        let line = self.ask("GET", path, "", self.end())?;
        let status = line.status()?;
        while (200..300).contains(&status) {
            let (came, _) = line.next(self.end())?;
            if came.is_empty() || !part(&came) {
                break;
            }
        }
        Ok(status)
    }

    /// Nothing for a timeout that no clock can hold.
    fn end(&self) -> Option<Instant> {
        Instant::now().checked_add(self.timeout)
    }

    fn whole(&self, verb: &str, path: &str, body: &str) -> Result<Reply, Trouble> {
        let end = self.end();
        let line = self.ask(verb, path, body, end)?;
        let mut reply = Reply { status: line.status()?, body: vec![] };
        while reply.body.len() <= LARGEST {
            let (came, _) = line.next(end)?;
            if came.is_empty() {
                return Ok(reply);
            }
            reply.body.extend(came);
        }
        Err(Trouble::say("the answer is far too large"))
    }

    /// Goes where an answer sends it. But with headers it never does, because a key may be in them.
    fn ask(&self, verb: &str, path: &str, body: &str, end: Option<Instant>) -> Result<Line, Trouble> {
        let kind = if body.is_empty() { "" } else { "Content-Type: application/json\r\n" };
        let headers = self.headers.clone()? + kind;
        let whole = format!("{}{path}", self.base);
        let mut to = if self.chosen {
            Address::chosen(&whole).ok_or_else(|| Trouble::say("that is no address"))?
        } else {
            allowed(Address::of(&whole))?
        };
        for _ in 0..10 {
            let session = self.sessions[usize::from(to.here)].get_or_init(|| Session::open(&to));
            let line = Line::ask(
                session.as_ref().map_err(Clone::clone)?,
                &to,
                &Ask { verb, headers: &headers, body, socket: false },
                end,
            )?;
            if self.chosen || !headers.is_empty() || !MOVED.contains(&line.status()?) {
                return Ok(line);
            }
            to = allowed(line.onward().and_then(|onward| to.onward(&onward)))?;
        }
        Err(Trouble::say("it is sent round in circles"))
    }
}

fn allowed(address: Option<Address>) -> Result<Address, Trouble> {
    address.ok_or_else(|| Trouble::say("LightTravel only uses safe connections, or servers on this computer"))
}

fn lines(headers: &[(&str, &str)]) -> Result<String, Trouble> {
    let headers: Vec<String> = headers.iter().map(|(name, value)| format!("{name}: {value}")).collect();
    if headers.iter().any(|header| header.contains(char::is_control)) {
        return Err(Trouble::say("a header has a line break in it"));
    }
    Ok(headers.iter().map(|header| format!("{header}\r\n")).collect())
}

/// A web socket. One thread may send while another one waits for what comes.
pub struct Socket {
    line: Line,
    over: AtomicBool,
    why: Mutex<(u16, String)>,
    _session: Session,
}

impl Socket {
    pub fn open(address: &str, headers: &[(&str, &str)]) -> Result<Socket, Trouble> {
        let (to, headers) = (allowed(Address::of(address))?, lines(headers)?);
        let session = Session::open(&to)?;
        let ask = Ask { verb: "GET", headers: &headers, body: "", socket: true };
        let line = Line::ask(&session, &to, &ask, Some(Instant::now() + OPENING))?;
        match line.status()? {
            101 => {}
            other => return Err(Trouble::Broken(format!("server rejected WebSocket connection: HTTP {other}"))),
        }
        let why = Mutex::new((1006, String::new())); // the number for a line that broke off
        Ok(Socket { line: line.into_socket()?, over: AtomicBool::new(false), why, _session: session })
    }

    pub fn send(&self, text: &str) -> Result<(), Trouble> {
        self.line.send(text)
    }

    /// The next whole message, or nothing once one side has closed. Then why() has its reason.
    pub fn receive(&self) -> Result<Option<Vec<u8>>, Trouble> {
        let mut message = vec![];
        while message.len() <= LARGEST {
            let (part, kind) = match self.line.next(None) {
                Err(_) if self.over.load(Ordering::Acquire) => return Ok(None),
                other => other?,
            };
            message.extend(part);
            match kind {
                WINHTTP_WEB_SOCKET_CLOSE_BUFFER_TYPE => {
                    let why = self.line.why();
                    self.end(why);
                    return Ok(None);
                }
                WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE | WINHTTP_WEB_SOCKET_BINARY_MESSAGE_BUFFER_TYPE => {
                    return Ok(Some(message));
                }
                _ => {}
            }
        }
        self.close();
        Err(Trouble::say("a message is far too large"))
    }

    /// The number and the words with which it was closed.
    pub fn why(&self) -> (u16, String) {
        lock(&self.why).clone()
    }

    /// Says goodbye and waits a moment for the answer. Whoever waits in receive() gets nothing then.
    pub fn close(&self) {
        self.end((1000, String::new()));
    }

    fn end(&self, why: (u16, String)) {
        if !self.over.swap(true, Ordering::AcqRel) {
            *lock(&self.why) = why;
            self.line.close(Instant::now() + GOODBYE);
        }
    }
}
