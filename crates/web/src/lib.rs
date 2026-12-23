// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Requests and web sockets, with what Windows has for them (WinHTTP), so that no library is needed. Windows checks the
//! certificates, and the proxy of the person counts.

use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    TookTooLong,
    /// No connection, or it broke off. The words are for the log.
    Broken(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    pub status: u16,
    pub body: Vec<u8>,
}

/// Keeps its line open between two requests, because opening one takes as long as an answer. From any thread.
pub struct Client {}

impl Client {
    /// The timeout is for the whole of a request.
    pub fn new(_base: &str, _headers: &[(&str, &str)], _timeout: Duration) -> Client {
        todo!()
    }
    pub fn get(&self, _path: &str) -> Result<Reply, Trouble> {
        todo!()
    }
    pub fn post(&self, _path: &str, _json: &str) -> Result<Reply, Trouble> {
        todo!()
    }
    /// A large file, in parts as they come. The function says false to end it.
    pub fn download(&self, _path: &str, _part: &mut dyn FnMut(&[u8]) -> bool) -> Result<u16, Trouble> {
        todo!()
    }
}

/// A web socket. One thread may send while another one waits for what comes.
pub struct Socket {}

impl Socket {
    pub fn open(_address: &str, _headers: &[(&str, &str)]) -> Result<Socket, Trouble> {
        todo!()
    }
    pub fn send(&self, _text: &str) -> Result<(), Trouble> {
        todo!()
    }
    /// The next whole message, or nothing once the other side has closed. Then why() has its reason.
    pub fn receive(&self) -> Result<Option<Vec<u8>>, Trouble> {
        todo!()
    }
    pub fn why(&self) -> (u16, String) {
        todo!()
    }
    pub fn close(&self) {
        todo!()
    }
}
