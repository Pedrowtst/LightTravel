// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Against a small server on this computer, which is as slow, wrong and unfriendly as any on the internet.

mod server;

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::thread::{scope, sleep};
use std::time::{Duration, Instant};

use lighttravel_web::{Client, Reply, Socket, Trouble};
use server::{BINARY, CLOSE, PING, PONG, Peer, Server, TEXT, say};

const PATIENCE: Duration = Duration::from_secs(20); // with a computer that is busy
const KEY: &str = "a-key-that-nobody-may-see";
const MOVED: [u16; 2] = [302, 307];

fn client(server: &Server) -> Client {
    Client::new(&server.at("http"), &[], PATIENCE)
}

fn broken<T: std::fmt::Debug>(answer: Result<T, Trouble>) -> String {
    match answer {
        Err(Trouble::Broken(words)) => words,
        other => panic!("{other:?}"),
    }
}

#[test]
fn it_sends_and_brings_everything() {
    let server = Server::new(|request, to| {
        let heads = ["user-agent", "x-goog-api-key", "content-type"].map(|name| request.header(name).unwrap_or("-"));
        let body = String::from_utf8(request.body.clone()).unwrap();
        say(to, 200, "", format!("{} {} {heads:?} {body}", request.verb, request.path).as_bytes())
    });
    let client = Client::new(&(server.at("http") + "/v1"), &[("x-goog-api-key", KEY)], PATIENCE);
    let text = |reply: Result<Reply, Trouble>| String::from_utf8(reply.unwrap().body).unwrap();
    let said = text(client.get("/models/a:b?c=d%20e"));
    assert_eq!(said, format!(r#"GET /v1/models/a:b?c=d%20e ["lighttravel", "{KEY}", "-"] "#));
    let said = text(client.post("/ask", "{\"é\": \"日本\"}"));
    assert_eq!(said, format!("POST /v1/ask [\"lighttravel\", \"{KEY}\", \"application/json\"] {{\"é\": \"日本\"}}"));
}

#[test]
fn an_answer_is_heard_while_it_still_comes() {
    let (heard, hears) = channel();
    let hears = Mutex::new(hears);
    let server = Server::new(move |request, to| {
        if request.body == b"no" {
            return say(to, 429, "", b"Too much");
        }
        write!(to, "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n")?;
        for word in ["one ", "two ", "three"] {
            write!(to, "{:x}\r\n{word}\r\n", word.len())?;
            // The next one goes out only when this one has arrived.
            let arrived = hears.lock().unwrap().recv_timeout(PATIENCE);
            if arrived != Ok(word.to_owned()) {
                return Ok(false);
            }
        }
        write!(to, "0\r\n\r\n")?;
        Ok(true)
    });
    let client = client(&server);
    let mut tell = |part: &[u8]| heard.send(String::from_utf8(part.to_vec()).unwrap()).is_ok();
    assert_eq!(client.stream("/", "yes", &mut tell), Ok(Reply { status: 200, body: vec![] }));
    assert_eq!(client.stream("/", "no", &mut tell), Ok(Reply { status: 429, body: b"Too much".to_vec() }));
    let mut parts = 0;
    let mut enough = |_: &[u8]| {
        parts += 1;
        false
    };
    assert_eq!(client.stream("/", "yes", &mut enough).map(|reply| reply.status), Ok(200));
    assert_eq!(parts, 1);
}

#[test]
fn the_line_stays_open() {
    let server = Server::new(|request, to| say(to, 200, "", &request.body));
    let client = client(&server);
    for i in 0..20 {
        assert_eq!(client.post("/", &i.to_string()).unwrap().body, i.to_string().as_bytes());
    }
    assert_eq!(server.lines.load(Ordering::SeqCst), 1);
}

/// The server promises to keep the line open, and closes it right after the answer. What comes of that depends on the
/// moment, so this happens two thousand times.
#[test]
fn a_line_that_the_server_has_closed_meanwhile_is_opened_again() {
    let arrived = Arc::new(Mutex::new(HashMap::<Vec<u8>, usize>::new()));
    let theirs = arrived.clone();
    let server = Server::new(move |request, to| {
        *theirs.lock().unwrap().entry(request.body.clone()).or_default() += 1;
        say(to, 200, "", &request.body).map(|_| false)
    });
    let client = client(&server);
    for i in 0..2000 {
        assert_eq!(client.get("/").map(|reply| reply.status), Ok(200), "{i}");
        // This could change something, so it may fail in that moment. But it never arrives twice.
        let answer = client.post("/", &i.to_string());
        let times = arrived.lock().unwrap().get(i.to_string().as_bytes()).copied().unwrap_or(0);
        match answer {
            Ok(reply) => assert_eq!((String::from_utf8(reply.body).unwrap(), times), (i.to_string(), 1)),
            Err(why) => assert!(matches!(why, Trouble::Broken(_)) && times <= 1, "{i}: {why:?}, {times}"),
        }
    }
    sleep(Duration::from_secs(1)); // by then Windows has noticed that nobody is there any more
    assert_eq!(client.post("/", "hello").unwrap().body, b"hello");
}

/// The same moment, but certain: a server that takes a question over a line that it has used before, and hangs up.
#[test]
fn only_what_changes_nothing_is_asked_again() {
    let (used, posts) = (Mutex::new(HashSet::new()), Arc::new(AtomicUsize::new(0)));
    let count = posts.clone();
    let server = Server::new(move |request, to| {
        count.fetch_add(usize::from(request.verb == "POST"), Ordering::SeqCst);
        let is_new = used.lock().unwrap().insert(to.peer_addr()?);
        if is_new { say(to, 200, "", b"here") } else { Ok(false) }
    });
    let client = client(&server);
    for _ in 0..10 {
        assert_eq!(client.get("/").unwrap().body, b"here");
    }
    broken(client.post("/", "{}"));
    assert_eq!(posts.load(Ordering::SeqCst), 1, "it has arrived, so it is not sent again");
    assert_eq!(client.post("/", "{}").unwrap().body, b"here", "and the next one goes over a new line");
}

/// A server that hangs up as soon as something more comes over a line. A large question has not gone out whole then, so
/// nobody can have acted on it.
#[test]
fn what_did_not_get_through_is_sent_again() {
    let sizes = Arc::new(Mutex::new(vec![]));
    let theirs = sizes.clone();
    let server = Server::new(move |request, to| {
        theirs.lock().unwrap().push(request.body.len());
        say(to, 200, "", b"here")?;
        to.peek(&mut [0])?;
        Ok(false)
    });
    let (client, large) = (client(&server), "x".repeat(20_000_000));
    for _ in 0..5 {
        assert_eq!(client.get("/").unwrap().body, b"here");
        assert_eq!(client.post("/", &large).unwrap().body, b"here");
    }
    assert_eq!(*sizes.lock().unwrap(), [0, large.len()].repeat(5));
}

/// When a new line breaks off, the server has seen the question.
#[test]
fn a_question_that_ends_a_server_is_asked_once() {
    let count = Arc::new(AtomicUsize::new(0));
    let asked = count.clone();
    let server = Server::new(move |_, _| {
        asked.fetch_add(1, Ordering::SeqCst);
        Ok(false)
    });
    assert!(client(&server).post("/", "{}").is_err());
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[test]
fn from_many_threads_at_once() {
    let server = Server::new(|request, to| say(to, 200, "", &request.body));
    let client = client(&server);
    scope(|scope| {
        for a in 0..8 {
            let client = &client;
            scope.spawn(move || {
                for b in 0..20 {
                    let text = format!("{a} {b}");
                    assert_eq!(client.post("/", &text).unwrap().body, text.as_bytes());
                }
            });
        }
    });
}

#[test]
fn a_slow_answer_is_waited_for_and_one_that_takes_too_long_is_not() {
    let server = Server::new(|request, to| {
        match request.path.as_str() {
            "/slow" => sleep(Duration::from_millis(1500)),
            "/never" => sleep(PATIENCE * 10),
            _ => {
                // Something always comes, but it never ends. So only the time for all of it counts.
                write!(to, "HTTP/1.1 200 So\r\nContent-Length: 100000\r\n\r\n")?;
                for _ in 0..100_000 {
                    to.write_all(b".")?;
                    sleep(Duration::from_millis(20));
                }
            }
        }
        say(to, 200, "", b"at last")
    });
    assert_eq!(client(&server).get("/slow").unwrap().body, b"at last");
    for path in ["/never", "/endless"] {
        let (hasty, start) = (Client::new(&server.at("http"), &[], Duration::from_millis(600)), Instant::now());
        assert_eq!(hasty.get(path), Err(Trouble::TookTooLong));
        let took = start.elapsed();
        assert!(Duration::from_millis(500) < took && took < PATIENCE / 2, "{path} {took:?}");
    }
    // A large file may take as long as it wants, as long as it comes.
    let (hasty, mut size) = (Client::new(&server.at("http"), &[], Duration::from_millis(600)), 0);
    let status = hasty.download("/endless", &mut |part| {
        size += part.len();
        size < 60
    });
    assert_eq!(status, Ok(200));
    assert_eq!(hasty.download("/never", &mut |_| true), Err(Trouble::TookTooLong));
}

#[test]
fn a_line_that_breaks_off() {
    let server = Server::new(|request, to| {
        match request.path.as_str() {
            "/half" => write!(to, "HTTP/1.1 200 So\r\nContent-Length: 100\r\n\r\nonly this")?,
            "/chunks" => write!(to, "HTTP/1.1 200 So\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nonly\r\n")?,
            "/nonsense" => write!(to, "What do you want?\r\n\r\n")?,
            _ => {}
        }
        Ok(false)
    });
    let mut answers =
        ["/half", "/chunks", "/nonsense", "/nothing"].map(|path| (path, client(&server).get(path))).to_vec();
    answers.retain(|(_, answer)| !matches!(answer, Err(Trouble::Broken(_))));
    assert_eq!(answers, [], "these were taken for whole answers");
    assert!(client(&server).download("/half", &mut |_| true).is_err());
    let nobody = Client::new("http://127.0.0.1:9", &[], PATIENCE);
    assert!(matches!(nobody.get("/"), Err(Trouble::Broken(_))));
}

#[test]
fn large_answers() {
    let server = Server::new(|request, to| {
        let size: usize = request.path[1..].parse().unwrap();
        say(to, 200, "", &(0..size).map(|i| (i % 251) as u8).collect::<Vec<u8>>())
    });
    let client = client(&server);
    let body = client.get("/20000000").unwrap().body;
    assert_eq!(body.len(), 20_000_000);
    assert!(body.iter().enumerate().all(|(i, byte)| *byte == (i % 251) as u8));
    let (mut size, mut largest) = (0, 0);
    let status = client.download("/90000000", &mut |part| {
        assert!(part.iter().enumerate().all(|(i, byte)| *byte == ((size + i) % 251) as u8));
        (size, largest) = (size + part.len(), largest.max(part.len()));
        true
    });
    assert_eq!((status, size), (Ok(200), 90_000_000));
    assert!(largest <= 1 << 16, "it comes in parts, and is never in the memory as a whole");
    let mut parts = 0;
    let status = client.download("/90000000", &mut |_| {
        parts += 1;
        parts < 3
    });
    assert_eq!((status, parts), (Ok(200), 3));
    assert!(broken(client.get("/90000000")).contains("too large"));
}

#[test]
fn an_answer_that_says_no_is_an_answer() {
    let server = Server::new(|request, to| match request.path.as_str() {
        "/busy" => say(to, 429, "", b"Please retry in 1.5s."),
        _ => say(to, 404, "", b"not here"),
    });
    let reply = Reply { status: 429, body: b"Please retry in 1.5s.".to_vec() };
    assert_eq!(client(&server).post("/busy", "{}"), Ok(reply));
    let mut heard = false;
    assert_eq!(client(&server).download("/file", &mut |_| std::mem::replace(&mut heard, true)), Ok(404));
    assert!(!heard, "the page about an error is not the file");
}

#[test]
fn it_goes_where_it_is_sent_but_never_with_a_key() {
    let server = Server::new(|request, to| match request.path.as_str() {
        "/latest" => say(to, 302, "Location: /v2/file\r\n", b"over there"),
        "/v2/file" => say(to, 200, "", b"the file"),
        "/away" => say(to, 302, "Location: http://example.com/\r\n", b""),
        "/round" => say(to, 301, "Location: /round\r\n", b""),
        _ => say(to, 302, "", b""),
    });
    assert_eq!(client(&server).get("/latest").unwrap().body, b"the file");
    let mut file = vec![];
    let whole = Client::new("", &[], PATIENCE);
    let status = whole.download(&(server.at("http") + "/latest"), &mut |part| {
        file.extend(part);
        true
    });
    assert_eq!((status, file), (Ok(200), b"the file".to_vec()));
    let with_key = Client::new(&server.at("http"), &[("x-goog-api-key", KEY)], PATIENCE);
    assert_eq!(with_key.get("/latest").unwrap().status, 302);
    assert_eq!(client(&server).post("/latest", "{}").unwrap().status, 302);
    assert!(broken(client(&server).get("/away")).contains("safe connections"));
    assert!(broken(client(&server).get("/nowhere")).contains("safe connections"));
    assert!(broken(client(&server).get("/round")).contains("in circles"));
}

fn is_on_github() -> bool {
    std::env::var_os("CI").is_some_and(|ci| !ci.is_empty())
}

/// By its number, by its name, whichever of its two numbers a server listens at, and by the longer one.
#[test]
fn this_computer_has_three_names() {
    for (listens, name) in
        [("127.0.0.1", "127.0.0.1"), ("127.0.0.1", "localhost"), ("[::1]", "localhost"), ("[::1]", "[::1]")]
    {
        let server = Server::on(listens, |request, to| {
            let host = request.header("host").unwrap_or("-").to_owned();
            if request.header("upgrade").is_some() {
                Peer::welcome(request, to)?.say(&host)?;
            }
            say(to, 200, "", host.as_bytes())
        });
        let Ok(server) = server else {
            assert!(!is_on_github(), "every Windows has [::1]");
            continue;
        };
        let place = format!("{name}:{}", server.port);
        let ask = |_| {
            let start = Instant::now();
            let reply = Client::new(&format!("http://{place}"), &[], PATIENCE).get("/").unwrap();
            assert_eq!(String::from_utf8(reply.body).unwrap(), place);
            start.elapsed()
        };
        let fastest = (0..3).map(ask).min().unwrap();
        assert!(fastest < Duration::from_millis(1500), "{listens} as {name}: {fastest:?}");
        assert_eq!(text(&Socket::open(&format!("ws://{place}/"), &[]).unwrap()), place);
    }
}

/// Such as a model on another computer in the same house. A server that others can reach makes Windows ask the person
/// whether it may, so this is only for GitHub's machine.
#[test]
fn an_address_that_the_person_has_chosen() {
    if !is_on_github() {
        return;
    }
    // Nothing is sent there. It only shows which address this computer has for others.
    let way = std::net::UdpSocket::bind("0.0.0.0:0").unwrap();
    way.connect("192.0.2.1:9").unwrap();
    let own = way.local_addr().unwrap().ip().to_string();
    let server = Server::on(&own, |request, to| match request.path.as_str() {
        "/v1/away" => say(to, 302, "Location: https://example.com/\r\n", b""),
        "/v1/round" => say(to, 307, "Location: /v1/chat\r\n", b""),
        _ => say(to, 200, "", request.header("authorization").unwrap_or("-").as_bytes()),
    });
    let base = server.unwrap().at("http") + "/v1";
    assert!(broken(Client::new(&base, &[], PATIENCE).get("/chat")).contains("safe connections"));
    let answer = |client: Client, path: &str| client.post(path, "{}").map(|reply| (reply.status, reply.body)).unwrap();
    assert_eq!(answer(Client::chosen(&base, &[], PATIENCE), "/chat"), (200, b"-".to_vec()));
    assert_eq!(answer(Client::chosen(&base, &[("Authorization", KEY)], PATIENCE), "/chat"), (200, KEY.into()));
    for path in ["/away", "/round"] {
        assert!(MOVED.contains(&answer(Client::chosen(&base, &[], PATIENCE), path).0), "nobody has chosen that one");
    }
    assert!(broken(Client::chosen("somewhere", &[], PATIENCE).get("/")).contains("no address"));
}

#[test]
fn no_error_tells_a_key() {
    let server = Server::new(|_, _| Ok(false));
    let headers = [("Authorization", KEY)];
    let line_break = format!("{KEY}\r\nHost: elsewhere");
    let path = format!("/?key={KEY}");
    let mut said = vec![];
    for base in [server.at("http"), "http://127.0.0.1:9".into(), "http://example.com".into(), server.at("https")] {
        for headers in [&headers, &[("Authorization", line_break.as_str())]] {
            let client = Client::new(&base, headers, PATIENCE);
            said.push(broken(client.get(&path)));
            said.push(broken(client.post(&path, KEY)));
            said.push(broken(client.download(&path, &mut |_| true)));
        }
        let socket = Socket::open(&format!("{}{path}", base.replacen("http", "ws", 1)), &headers).map(|_| ());
        said.push(broken(socket));
    }
    assert!(said.iter().all(|words| !words.is_empty() && !words.contains(KEY)), "{said:?}");
}

/// Once on GitHub's machine, because the certificates and the way to the internet are not ours.
#[test]
fn a_safe_connection_to_a_real_server() {
    if !is_on_github() {
        return;
    }
    let client = Client::new("https://api.github.com", &[], PATIENCE);
    let reply = client.get("/").unwrap();
    // Without a login, GitHub answers only so many questions from one address.
    assert!([200, 403, 429].contains(&reply.status), "{}", reply.status);
    let said: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    assert!(said.get("current_user_url").or(said.get("message")).is_some(), "{said}");
    assert!(matches!(Client::new("https://nobody.invalid", &[], PATIENCE).get("/"), Err(Trouble::Broken(_))));
}

// --- web sockets ----------------------------------------------------------------------------

/// A server that does this with every web socket.
fn sockets(talk: impl Fn(Peer) -> std::io::Result<()> + Send + Sync + 'static) -> Server {
    Server::new(move |request, line| talk(Peer::welcome(request, line)?).map(|_| false))
}

fn open(server: &Server) -> Socket {
    Socket::open(&(server.at("ws") + "/ws/live"), &[("x-goog-api-key", KEY)]).unwrap()
}

fn text(socket: &Socket) -> String {
    String::from_utf8(socket.receive().unwrap().expect("it is still open")).unwrap()
}

#[test]
fn a_web_socket_speaks_both_ways() {
    let server = Server::new(|request, line| {
        let mut peer = Peer::welcome(request, line)?;
        peer.say(&format!("{} {}", request.path, request.header("x-goog-api-key").unwrap()))?;
        loop {
            let (kind, what) = peer.receive()?;
            if kind == CLOSE {
                peer.send(CLOSE, true, &what)?;
                return Ok(false);
            }
            peer.send(kind, true, &what)?;
        }
    });
    let socket = open(&server);
    assert_eq!(text(&socket), format!("/ws/live {KEY}"));
    for words in ["hello", "ação, 日本, 🎉", &"x".repeat(125), &"y".repeat(70_000), &"z".repeat(3_000_000)] {
        socket.send(words).unwrap();
        assert!(text(&socket) == words, "{}", words.len());
    }
    socket.close();
    assert_eq!(socket.receive(), Ok(None));
    assert_eq!(socket.why(), (1000, String::new()));
    assert!(socket.send("too late").is_err());
}

#[test]
fn messages_in_pieces_and_binary_ones_and_a_ping_between_them() {
    let (heard, hears) = channel();
    let server = sockets(move |mut peer| {
        peer.send(TEXT, false, b"in ")?;
        peer.send(PING, true, b"still there?")?;
        peer.send(0, false, b"three ")?;
        peer.send(0, true, b"pieces")?;
        peer.send(BINARY, true, br#"{"setupComplete": {}}"#)?;
        peer.send(BINARY, true, &vec![7; 200_000])?;
        heard.send(peer.receive()?).unwrap();
        peer.receive().map(|_| ())
    });
    let socket = open(&server);
    assert_eq!(text(&socket), "in three pieces");
    assert_eq!(text(&socket), r#"{"setupComplete": {}}"#);
    assert_eq!(socket.receive().unwrap().unwrap(), vec![7; 200_000]);
    assert_eq!(hears.recv_timeout(PATIENCE).unwrap(), (PONG, b"still there?".to_vec()));
}

#[test]
fn one_thread_sends_while_another_one_waits() {
    let server = sockets(|mut peer| {
        for _ in 0..200 {
            peer.receive()?;
        }
        peer.say("I have heard all of it")?;
        peer.receive().map(|_| ())
    });
    let socket = open(&server);
    scope(|scope| {
        let waits = scope.spawn(|| text(&socket));
        for _ in 0..4 {
            scope.spawn(|| (0..50).for_each(|_| socket.send(&"sound ".repeat(300)).unwrap()));
        }
        assert_eq!(waits.join().unwrap(), "I have heard all of it");
    });
}

#[test]
fn when_the_other_side_closes_it_says_why() {
    let (heard, hears) = channel();
    let server = sockets(move |mut peer| {
        peer.say("last words")?;
        peer.goodbye(1008, "policy: the session is too old")?;
        heard.send(peer.receive()?).unwrap();
        Ok(())
    });
    let socket = open(&server);
    assert_eq!(text(&socket), "last words");
    assert_eq!(socket.receive(), Ok(None));
    assert_eq!(socket.why(), (1008, "policy: the session is too old".into()));
    assert_eq!(socket.receive(), Ok(None));
    assert_eq!(hears.recv_timeout(PATIENCE).unwrap().0, CLOSE, "and it gets a goodbye, too");
}

#[test]
fn when_it_breaks_off_that_is_an_error() {
    let server = sockets(|mut peer| peer.say("and then"));
    let socket = open(&server);
    assert_eq!(text(&socket), "and then");
    broken(socket.receive());
    assert_eq!(socket.why().0, 1006);
}

#[test]
fn closing_ends_the_wait_even_when_nobody_answers() {
    let server = sockets(|mut peer| {
        while peer.receive()?.0 != CLOSE {}
        sleep(PATIENCE * 10);
        Ok(())
    });
    let (socket, start) = (open(&server), Instant::now());
    scope(|scope| {
        let waits = scope.spawn(|| socket.receive());
        sleep(Duration::from_millis(100));
        socket.close();
        assert_eq!(waits.join().unwrap(), Ok(None));
    });
    assert!(start.elapsed() < PATIENCE / 2, "{:?}", start.elapsed());
}

#[test]
fn a_server_that_wants_no_web_socket() {
    let server = Server::new(|_, to| say(to, 403, "", b"no"));
    let no = Socket::open(&server.at("ws"), &[]).map(|_| ());
    assert_eq!(broken(no), "server rejected WebSocket connection: HTTP 403");
    let elsewhere = Server::new(|_, to| say(to, 302, "Location: /there\r\n", b""));
    assert!(broken(Socket::open(&elsewhere.at("ws"), &[]).map(|_| ())).ends_with("HTTP 302"));
    assert!(broken(Socket::open("ws://example.com", &[]).map(|_| ())).contains("safe connections"));
}
