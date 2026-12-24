// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! A small web server on this computer: for pages and their reports, for what the stand-in of a model says, and for
//! downloads. Nobody else can reach it.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::thread;

pub struct Asked {
    /// What it wants to have, or to give when is_post.
    pub path: String,
    pub is_post: bool,
    pub body: Vec<u8>,
}

/// The status, what kind of thing it is, and the thing itself.
pub struct Answer(pub u16, pub &'static str, pub Vec<u8>);

pub struct Server {
    /// Such as http://127.0.0.1:50000, without a slash behind it.
    pub address: String,
    door: SocketAddr,
    over: Arc<AtomicBool>,
}

impl Server {
    pub fn open(answer: impl Fn(Asked) -> Answer + Send + Sync + 'static) -> io::Result<Server> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let (door, over, answer) = (listener.local_addr()?, Arc::new(AtomicBool::new(false)), Arc::new(answer));
        let is_over = over.clone();
        thread::spawn(move || {
            for line in listener.incoming() {
                if is_over.load(SeqCst) {
                    return;
                }
                let (Ok(line), answer) = (line, answer.clone()) else { continue };
                thread::spawn(move || serve(&line, &*answer)); // whoever goes in the middle of it does no harm
            }
        });
        Ok(Server { address: format!("http://{door}"), door, over })
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.over.store(true, SeqCst);
        let _ = TcpStream::connect(self.door); // so that it looks up once more
    }
}

/// One question after the other, until the other side has no more.
fn serve(mut line: &TcpStream, answer: &dyn Fn(Asked) -> Answer) -> io::Result<()> {
    line.set_nodelay(true)?;
    let mut from = BufReader::new(line);
    loop {
        let (mut first, mut size) = (String::new(), 0);
        if from.read_line(&mut first)? == 0 {
            return Ok(());
        }
        loop {
            let mut header = String::new();
            from.read_line(&mut header)?;
            let Some((name, value)) = header.split_once(':') else { break };
            if name.eq_ignore_ascii_case("content-length") {
                size = value.trim().parse().unwrap_or(0);
            }
        }
        let mut body = vec![];
        from.by_ref().take(size).read_to_end(&mut body)?;
        let path = first.split(' ').nth(1).unwrap_or_default().to_owned();
        let Answer(status, kind, said) = answer(Asked { path, is_post: first.starts_with("POST "), body });
        let status = match status {
            200 => "200 OK",
            204 => "204 No Content",
            400 => "400 Bad Request",
            _ => "404 Not Found",
        };
        let mut head = format!("HTTP/1.1 {status}\r\n");
        if !said.is_empty() {
            head += &format!("Content-Type: {kind}\r\nContent-Length: {}\r\n", said.len());
        } else if !status.starts_with("204") {
            head += "Content-Length: 0\r\n";
        }
        line.write_all(&[head.as_bytes(), b"\r\n", &said].concat())?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_answers_one_question_after_the_other() {
        let server = Server::open(|asked| match (asked.is_post, &*asked.path) {
            (true, _) => Answer(204, "", vec![]),
            (_, "/page") => Answer(200, "text/html", b"a page".into()),
            _ => Answer(404, "", vec![]),
        });
        let server = server.unwrap();
        let mut line = TcpStream::connect(server.door).unwrap();
        line.write_all(b"GET /page HTTP/1.1\r\nHost: x\r\n\r\nPOST / HTTP/1.1\r\nContent-Length: 2\r\n\r\nhiGET /no HTTP/1.1\r\n\r\n")
            .unwrap();
        line.shutdown(std::net::Shutdown::Write).unwrap();
        let mut said = String::new();
        line.read_to_string(&mut said).unwrap();
        assert_eq!(
            said,
            "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 6\r\n\r\na page\
             HTTP/1.1 204 No Content\r\n\r\nHTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n"
        );
    }
}
