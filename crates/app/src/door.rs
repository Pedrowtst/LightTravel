// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Only one Lightsuit is open at a time. It holds a door on this computer. Opening Lightsuit again shows the one there is,
//! unless this one is newer: then the older one closes and leaves its place. The words are those of the version in Python,
//! because each of the two may meet the other.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::time::{Duration, Instant};
use std::{env, io, thread};

use crate::update::order;

pub fn door() -> SocketAddr {
    let port = env::var("LIGHTSUIT_DOOR").ok().and_then(|port| port.parse().ok()).unwrap_or(47_891);
    (Ipv4Addr::LOCALHOST, port).into()
}

/// Tells the open Lightsuit which version wants to start. True when it closes for that one.
pub fn make_room(door: SocketAddr, version: &str) -> bool {
    let ask = || -> io::Result<bool> {
        let patience = Duration::from_millis(600);
        let mut caller = TcpStream::connect_timeout(&door, patience)?;
        caller.set_read_timeout(Some(patience))?;
        caller.write_all(format!("WAKE {version}\n").as_bytes())?;
        let mut said = [0; 16];
        let many = caller.read(&mut said)?;
        Ok(said[..many].starts_with(b"ROOM"))
    };
    ask().unwrap_or(false)
}

/// Nothing when another Lightsuit is open and stays.
pub fn hold(door: SocketAddr, version: &str) -> Option<TcpListener> {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        if let Ok(held) = TcpListener::bind(door) {
            return Some(held);
        }
        if !make_room(door, version) || Instant::now() > end {
            return None;
        }
        thread::sleep(Duration::from_millis(300));
    }
}

/// Listens until the program ends.
pub fn mind(
    door: TcpListener,
    version: &str,
    on_wake: impl Fn() + Send + 'static,
    on_newer: impl Fn() + Send + 'static,
) {
    let own = order(version);
    let answer = move |mut caller: TcpStream| -> io::Result<()> {
        caller.set_read_timeout(Some(Duration::from_secs(1)))?;
        let mut said = [0; 64];
        let many = caller.read(&mut said)?;
        let said = String::from_utf8_lossy(&said[..many]);
        let mut words = said.split_whitespace();
        if words.next() == Some("WAKE") {
            if words.next().is_some_and(|version| order(version) > own) {
                caller.write_all(b"ROOM")?;
                drop(caller);
                on_newer();
            } else {
                on_wake();
            }
        }
        Ok(())
    };
    thread::spawn(move || {
        for caller in door.incoming().flatten() {
            let _ = answer(caller);
        }
    });
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::mpsc::channel;

    use super::*;
    use crate::tests::until;

    #[test]
    fn an_older_one_makes_room_and_a_newer_one_stays() {
        let place = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap().local_addr().unwrap(); // a free one
        let first = hold(place, "1.0").unwrap();
        let (woken, (asked, came)) = (Arc::new(AtomicU32::new(0)), channel());
        let count = woken.clone();
        mind(first, "1.0", move || _ = count.fetch_add(1, Ordering::Relaxed), move || asked.send(()).unwrap());
        assert!(hold(place, "1.0").is_none(), "the same version again only wakes it");
        assert!(!make_room(place, "0.9"));
        until("it is woken twice", || woken.load(Ordering::Relaxed) == 2);
        assert!(came.try_recv().is_err());
        assert!(make_room(place, "1.1"));
        came.recv_timeout(Duration::from_secs(60)).unwrap();
        assert_eq!(woken.load(Ordering::Relaxed), 2);
        // Somebody who says something else, or nothing, does not matter.
        TcpStream::connect(place).unwrap().write_all(b"HELLO 9.9\n").unwrap();
        drop(TcpStream::connect(place).unwrap());
        assert!(make_room(place, "1.0.1"));
    }

    #[test]
    fn it_waits_for_the_older_one_to_leave() {
        let place = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap().local_addr().unwrap();
        let old = TcpListener::bind(place).unwrap();
        let leaves = thread::spawn(move || {
            for _ in 0..3 {
                let (mut caller, _) = old.accept().unwrap(); // an old one that takes its time
                let _ = caller.read(&mut [0; 64]);
                caller.write_all(b"ROOM").unwrap();
            }
        });
        assert!(hold(place, "1.1").is_some());
        leaves.join().unwrap();
    }
}
