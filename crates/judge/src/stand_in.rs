// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! In place of lightsuit-web, for the tests in here, as long as others are still at work on that. It knows only plain
//! HTTP to this computer.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use lightsuit_web::{Reply, Trouble};

pub struct Client {
    host: String,
    path: String,
    headers: String,
}

impl Client {
    pub fn new(base: &str, headers: &[(&str, &str)], _timeout: Duration) -> Client {
        let (host, path) = base.split_once("://").and_then(|(_, rest)| rest.split_once('/')).unwrap_or(("", ""));
        let headers = headers.iter().map(|(name, value)| format!("{name}: {value}\r\n")).collect();
        Client { host: host.into(), path: format!("/{path}"), headers }
    }

    pub fn get(&self, path: &str) -> Result<Reply, Trouble> {
        self.send("GET", path, "")
    }

    pub fn post(&self, path: &str, json: &str) -> Result<Reply, Trouble> {
        self.send(
            "POST",
            path,
            &format!("Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{json}", json.len()),
        )
    }

    fn send(&self, how: &str, path: &str, rest: &str) -> Result<Reply, Trouble> {
        let rest = if rest.is_empty() { "\r\n" } else { rest };
        let whole = format!("{how} {}{path} HTTP/1.1\r\nHost: {}\r\n{}{rest}", self.path, self.host, self.headers);
        let talk = || {
            let mut line = TcpStream::connect(&self.host)?;
            line.write_all(whole.as_bytes())?;
            let (mut from, mut first, mut length) = (BufReader::new(line), String::new(), 0);
            from.read_line(&mut first)?;
            for header in from.by_ref().lines() {
                let header = header?;
                if header.is_empty() {
                    break;
                }
                length = header.strip_prefix("Content-Length: ").map_or(length, |n| n.parse().unwrap());
            }
            let mut body = vec![0; length];
            from.read_exact(&mut body)?;
            Ok(Reply { status: first.split(' ').nth(1).unwrap_or("0").parse().unwrap(), body })
        };
        talk().map_err(|why: std::io::Error| Trouble::Broken(why.to_string()))
    }
}
