// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! A small server for tests. It says exactly what a test wants, also nonsense. Only this computer can reach it, as long as a
//! test does not ask for more.
#![allow(dead_code)] // not every test needs all of it

use std::io::{BufRead, BufReader, Read, Result, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Once};
use std::thread;
use std::time::Duration;

/// What somebody has asked for.
pub struct Request {
    pub verb: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(known, _)| known.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }

    fn read(from: &mut impl BufRead) -> Result<Option<Request>> {
        let mut lines = vec![];
        loop {
            let mut line = String::new();
            if from.read_line(&mut line)? == 0 {
                return Ok(None);
            }
            match line.trim_end() {
                "" => break,
                line => lines.push(line.to_owned()),
            }
        }
        let mut first = lines[0].split(' ').map(str::to_owned);
        let headers = lines[1..].iter().filter_map(|line| line.split_once(": "));
        let headers = headers.map(|(name, value)| (name.to_owned(), value.to_owned())).collect();
        let (verb, path) = (first.next().unwrap(), first.next().unwrap());
        let mut request = Request { verb, path, headers, body: vec![] };
        let size = request.header("content-length").map_or(0, |size| size.parse().unwrap());
        request.body = vec![0; size];
        from.read_exact(&mut request.body)?;
        Ok(Some(request))
    }
}

pub struct Server {
    pub host: String,
    pub port: u16,
    pub lines: Arc<AtomicUsize>,
}

impl Server {
    /// The function gets every request with the line it came over, and says whether that line stays open.
    pub fn new(answer: impl Fn(&Request, &mut TcpStream) -> Result<bool> + Send + Sync + 'static) -> Server {
        Server::on("127.0.0.1", answer).unwrap()
    }

    /// At another address of this computer, if it has that.
    pub fn on(
        host: &str,
        answer: impl Fn(&Request, &mut TcpStream) -> Result<bool> + Send + Sync + 'static,
    ) -> Result<Server> {
        static WATCH: Once = Once::new();
        WATCH.call_once(|| {
            thread::spawn(|| {
                thread::sleep(Duration::from_secs(240));
                eprintln!("Something hangs. The test that has not ended is the one.");
                std::process::exit(1);
            });
        });
        let door = TcpListener::bind((host.trim_matches(['[', ']']), 0))?;
        let (port, lines, answer) =
            (door.local_addr().unwrap().port(), Arc::new(AtomicUsize::new(0)), Arc::new(answer));
        let count = lines.clone();
        thread::spawn(move || {
            for line in door.incoming().flatten() {
                count.fetch_add(1, Ordering::SeqCst);
                let answer = answer.clone();
                thread::spawn(move || {
                    let (mut from, mut to) = (BufReader::new(line.try_clone().unwrap()), line);
                    while let Ok(Some(request)) = Request::read(&mut from) {
                        if !answer(&request, &mut to).unwrap_or(false) {
                            break;
                        }
                    }
                    let _ = to.shutdown(std::net::Shutdown::Both);
                });
            }
        });
        Ok(Server { host: host.to_owned(), port, lines })
    }

    pub fn at(&self, kind: &str) -> String {
        format!("{kind}://{}:{}", self.host, self.port)
    }
}

pub fn say(to: &mut TcpStream, status: u16, headers: &str, body: &[u8]) -> Result<bool> {
    write!(to, "HTTP/1.1 {status} So\r\nContent-Length: {}\r\n{headers}\r\n", body.len())?;
    to.write_all(body)?;
    Ok(true)
}

// --- web sockets ----------------------------------------------------------------------------

pub const TEXT: u8 = 1;
pub const BINARY: u8 = 2;
pub const CLOSE: u8 = 8;
pub const PING: u8 = 9;
pub const PONG: u8 = 10;

/// The side of the server, after the first request.
pub struct Peer {
    line: TcpStream,
}

impl Peer {
    pub fn welcome(request: &Request, line: &TcpStream) -> Result<Peer> {
        let mut line = line.try_clone()?;
        let key = format!("{}258EAFA5-E914-47DA-95CA-C5AB0DC85B11", request.header("sec-websocket-key").unwrap());
        let proof = base64(&sha1(key.as_bytes()));
        write!(
            line,
            "HTTP/1.1 101 So\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {proof}\r\n\r\n"
        )?;
        Ok(Peer { line })
    }

    pub fn other(&self) -> Peer {
        Peer { line: self.line.try_clone().unwrap() }
    }

    /// Breaks off, without a goodbye.
    pub fn hang_up(self) {
        let _ = self.line.shutdown(std::net::Shutdown::Both);
    }

    /// One frame. The last one of a message says so.
    pub fn send(&mut self, kind: u8, last: bool, what: &[u8]) -> Result<()> {
        let mut head = vec![kind | (last as u8) << 7];
        match what.len() {
            size @ 0..=125 => head.push(size as u8),
            size @ 126..=0xFFFF => head.extend([&[126], &(size as u16).to_be_bytes()[..]].concat()),
            size => head.extend([&[127], &(size as u64).to_be_bytes()[..]].concat()),
        }
        self.line.write_all(&head)?;
        self.line.write_all(what)
    }

    pub fn say(&mut self, text: &str) -> Result<()> {
        self.send(TEXT, true, text.as_bytes())
    }

    pub fn goodbye(&mut self, code: u16, why: &str) -> Result<()> {
        self.send(CLOSE, true, &[&code.to_be_bytes()[..], why.as_bytes()].concat())
    }

    fn frame(&mut self) -> Result<(u8, bool, Vec<u8>)> {
        let mut head = [0; 2];
        self.line.read_exact(&mut head)?;
        let size = match head[1] & 127 {
            126 => {
                let mut size = [0; 2];
                self.line.read_exact(&mut size)?;
                u16::from_be_bytes(size) as usize
            }
            127 => {
                let mut size = [0; 8];
                self.line.read_exact(&mut size)?;
                u64::from_be_bytes(size) as usize
            }
            size => size as usize,
        };
        assert!(head[1] & 128 != 0, "a client has to mask what it says");
        let (mut mask, mut what) = ([0; 4], vec![0; size]);
        self.line.read_exact(&mut mask)?;
        self.line.read_exact(&mut what)?;
        what.iter_mut().enumerate().for_each(|(i, byte)| *byte ^= mask[i % 4]);
        Ok((head[0] & 15, head[0] & 128 != 0, what))
    }

    /// The next whole message, or ping, pong or goodbye.
    pub fn receive(&mut self) -> Result<(u8, Vec<u8>)> {
        let (kind, mut last, mut what) = self.frame()?;
        while !last {
            let (_, end, more) = self.frame()?;
            what.extend(more);
            last = end;
        }
        Ok((kind, what))
    }
}

pub fn base64(data: &[u8]) -> String {
    const SIGNS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for part in data.chunks(3) {
        let n = part.iter().enumerate().fold(0, |n, (i, byte)| n | (*byte as usize) << (16 - 8 * i));
        for i in 0..4 {
            text.push(if i <= part.len() { SIGNS[n >> (18 - 6 * i) & 63] as char } else { '=' });
        }
    }
    text
}

fn sha1(data: &[u8]) -> [u8; 20] {
    let mut data = [data, &[128]].concat();
    let bits = 8 * (data.len() as u64 - 1);
    data.resize((data.len() + 8).next_multiple_of(64) - 8, 0);
    data.extend(bits.to_be_bytes());
    let mut sum = [0x67452301u32, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    for block in data.chunks(64) {
        let mut w: Vec<u32> = block.chunks(4).map(|four| u32::from_be_bytes(four.try_into().unwrap())).collect();
        (16..80).for_each(|i| w.push((w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1)));
        let [mut a, mut b, mut c, mut d, mut e] = sum;
        for (i, word) in w.iter().enumerate() {
            let (f, k) = match i / 20 {
                0 => (b & c | !b & d, 0x5A827999),
                1 => (b ^ c ^ d, 0x6ED9EBA1),
                2 => (b & c | b & d | c & d, 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let next = [a.rotate_left(5), f, e, k, *word].iter().fold(0, |sum: u32, n| sum.wrapping_add(*n));
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, next);
        }
        for (sum, more) in sum.iter_mut().zip([a, b, c, d, e]) {
            *sum = sum.wrapping_add(more);
        }
    }
    sum.map(u32::to_be_bytes).concat().try_into().unwrap()
}
