// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! A small service on this computer, which gives the replies that it was given, and remembers what it was asked.

use std::collections::{BTreeMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;

use serde_json::{Value, json};

#[derive(Default)]
pub struct Talk {
    /// So many questions have to be there before one gets an answer.
    pub together: usize,
    pub replies: VecDeque<(u16, String)>,
    pub asked: Vec<Value>,
}

/// Its address, and what is said there.
pub fn service() -> (String, Arc<Mutex<Talk>>) {
    let (door, talk) = (TcpListener::bind("127.0.0.1:0").unwrap(), Arc::<Mutex<Talk>>::default());
    let (address, talks) = (door.local_addr().unwrap().to_string(), talk.clone());
    thread::spawn(move || {
        for line in door.incoming().flatten() {
            let talk = talks.clone();
            thread::spawn(move || while answer(&line, &talk).is_some() {});
        }
    });
    (address, talk)
}

fn answer(line: &TcpStream, talks: &Mutex<Talk>) -> Option<()> {
    let (mut from, mut first, mut headers) = (BufReader::new(line), String::new(), BTreeMap::new());
    from.read_line(&mut first).ok().filter(|size| *size > 0)?;
    for header in from.by_ref().lines() {
        let header = header.ok()?;
        let Some((name, value)) = header.split_once(": ") else { break };
        headers.insert(name.to_lowercase(), value.to_owned());
    }
    let mut body = vec![0; headers.get("content-length").map_or(0, |length| length.parse().unwrap())];
    from.read_exact(&mut body).ok()?;
    let told = ["x-goog-api-key", "x-api-key", "authorization", "content-type"];
    headers.retain(|name, _| told.contains(&name.as_str()));
    let (how, path) = first.split_once(' ')?;
    let body = without_pictures(&String::from_utf8(body).unwrap());
    let mut talk = talks.lock().unwrap();
    talk.asked.push(json!({"method": how, "path": path.split(' ').next(), "headers": headers, "body": body}));
    let reply = talk.replies.pop_front(); // before it waits, or whoever asks next could get it
    while talk.asked.len() < talk.together {
        drop(talk);
        thread::yield_now();
        talk = talks.lock().unwrap();
    }
    drop(talk);
    let (status, text) = reply.unwrap_or((599, "nobody expected this question".into()));
    let whole = format!("HTTP/1.1 {status} So\r\nContent-Length: {}\r\n\r\n{text}", text.len());
    (&*line).write_all(whole.as_bytes()).ok() // at once, or the network waits between its parts
}

/// When this was recorded, the files of pictures came from another encoder, and those for Google had another format.
pub fn without_pictures(body: &str) -> String {
    let mut body = body.replace("image/webp", "image/jpeg");
    for before in ["\"data\":\"", ";base64,"] {
        if let Some(at) = body.find(before).map(|at| at + before.len()) {
            let end = at + body[at..].find('"').unwrap();
            body.replace_range(at..end, "");
        }
    }
    body
}
