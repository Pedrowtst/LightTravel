// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! WinHTTP itself. All unsafe code of this crate is here.
//!
//! Windows does the work on threads of its own and calls hear() when something is done. Only this way a handle may be
//! closed while somebody waits on it, and closing it is what ends a request in time, or a web socket while its next
//! message is awaited.

use std::cell::UnsafeCell;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use windows::Win32::Networking::WinHttp::*;
use windows::core::{Error, HSTRING, w};

use crate::Trouble;
use crate::address::Address;

const ROOM: usize = 1 << 16; // for what comes in at once
const FIRST_WORD: Duration = Duration::from_secs(1); // Windows begins with a request within a millisecond

/// What can be under way on one line at the same time.
#[derive(Clone, Copy)]
enum Work {
    Send,
    Receive,
    Close,
}

/// Which part of a message of a web socket it is.
pub type Kind = WINHTTP_WEB_SOCKET_BUFFER_TYPE;
/// What came of it: how many bytes, and their kind. Or the number of an error.
type Done = Result<(usize, Kind), u32>;

/// What Windows says about one handle, and the memory that it uses meanwhile. They live until Windows has let go of the
/// handle, however early we lose interest.
struct Ears {
    socket: bool,
    has_begun: AtomicBool, // something may have gone out for it
    is_new: AtomicBool,    // no line to that server was open already
    done: Mutex<[Option<Done>; 3]>,
    rang: Condvar,
    going: UnsafeCell<Vec<u8>>,  // only touched while nothing is being sent
    coming: UnsafeCell<Vec<u8>>, // only touched while nothing is being received
}

// SAFETY: done is locked, and Line lets one thread at a time at each of the other two.
unsafe impl Send for Ears {}
unsafe impl Sync for Ears {}

/// Also after a panic of somebody else.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Windows calls this for everything that happens on a handle.
unsafe extern "system" fn hear(_: *mut c_void, ears: usize, what: u32, about: *mut c_void, size: u32) {
    if ears == 0 {
        return; // a web socket that has just come out of its request, and that attend() has not seen yet
    }
    let (ears, nothing) = (ears as *const Ears, Default::default());
    if what == WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING {
        // SAFETY: attend() gave them away for this handle, and nothing is said about it after this.
        let ears = unsafe { Arc::from_raw(ears) };
        for done in lock(&ears.done).iter_mut() {
            done.get_or_insert(Err(ERROR_WINHTTP_OPERATION_CANCELLED)); // so nobody waits for ever
        }
        return ears.rang.notify_all();
    }
    // SAFETY: they live until the handle is closed, see above.
    let ears = unsafe { &*ears };
    let (work, done) = match what {
        WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE | WINHTTP_CALLBACK_STATUS_WRITE_COMPLETE => {
            (Work::Send, Ok(nothing))
        }
        WINHTTP_CALLBACK_STATUS_RESOLVING_NAME | WINHTTP_CALLBACK_STATUS_CONNECTING_TO_SERVER => {
            ears.is_new.store(true, Ordering::Release);
            return ears.has_begun.store(true, Ordering::Release);
        }
        WINHTTP_CALLBACK_STATUS_SENDING_REQUEST => return ears.has_begun.store(true, Ordering::Release),
        WINHTTP_CALLBACK_STATUS_HEADERS_AVAILABLE => (Work::Receive, Ok(nothing)),
        WINHTTP_CALLBACK_STATUS_CLOSE_COMPLETE => (Work::Close, Ok(nothing)),
        // SAFETY: that is what Windows sends along with this.
        WINHTTP_CALLBACK_STATUS_DATA_AVAILABLE => {
            (Work::Receive, Ok((unsafe { *about.cast::<u32>() } as usize, Kind::default())))
        }
        WINHTTP_CALLBACK_STATUS_READ_COMPLETE if ears.socket => {
            // SAFETY: that is what Windows sends along for a web socket.
            let came = unsafe { &*about.cast::<WINHTTP_WEB_SOCKET_STATUS>() };
            (Work::Receive, Ok((came.dwBytesTransferred as usize, came.eBufferType)))
        }
        WINHTTP_CALLBACK_STATUS_READ_COMPLETE => (Work::Receive, Ok((size as usize, Kind::default()))),
        WINHTTP_CALLBACK_STATUS_REQUEST_ERROR if ears.socket => {
            // SAFETY: as above.
            let no = unsafe { &*about.cast::<WINHTTP_WEB_SOCKET_ASYNC_RESULT>() };
            let work = match no.Operation {
                WINHTTP_WEB_SOCKET_SEND_OPERATION => Work::Send,
                WINHTTP_WEB_SOCKET_RECEIVE_OPERATION => Work::Receive,
                _ => Work::Close,
            };
            (work, Err(no.AsyncResult.dwError))
        }
        WINHTTP_CALLBACK_STATUS_REQUEST_ERROR => {
            // SAFETY: for a request it is this.
            let no = unsafe { &*about.cast::<WINHTTP_ASYNC_RESULT>() };
            (if no.dwResult == API_SEND_REQUEST as usize { Work::Send } else { Work::Receive }, Err(no.dwError))
        }
        _ => return,
    };
    lock(&ears.done)[work as usize] = Some(done);
    ears.rang.notify_all();
}

/// A handle of WinHTTP, which is closed when nobody needs it any more.
struct Handle(*mut c_void);

// SAFETY: WinHTTP takes its handles from any thread.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Handle {
    fn new(raw: *mut c_void) -> Result<Handle, u32> {
        if raw.is_null() { Err(number(Error::from_thread())) } else { Ok(Handle(raw)) }
    }

    fn set(&self, option: u32, value: Option<&[u8]>) -> Result<(), u32> {
        // SAFETY: the handle is open, and Windows copies the value.
        unsafe { WinHttpSetOption(Some(self.0), option, value) }.map_err(number)
    }

    /// From now on, these ears hear what happens on this handle. The number stands for them.
    fn attend(&self, ears: &Arc<Ears>) -> Result<usize, u32> {
        let theirs = Arc::into_raw(ears.clone()) as usize;
        if let Err(no) = self.set(WINHTTP_OPTION_CONTEXT_VALUE, Some(&theirs.to_ne_bytes())) {
            // SAFETY: Windows did not take them.
            drop(unsafe { Arc::from_raw(theirs as *const Ears) });
            return Err(no);
        }
        // SAFETY: hear() is there as long as this program runs.
        unsafe { WinHttpSetStatusCallback(self.0, Some(hear), WINHTTP_CALLBACK_FLAG_ALL_NOTIFICATIONS, 0) };
        Ok(theirs)
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: it is ours and still open, and nobody has it after this. What is under way ends with an error.
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn number(no: Error) -> u32 {
    no.code().0 as u32 & 0xFFFF
}

/// For the functions that return the number of an error themselves.
fn fine(number: u32) -> Result<(), u32> {
    if number == 0 { Ok(()) } else { Err(number) }
}

/// For the log. Never with an address or a header, because a key may be in there.
fn trouble(number: u32) -> Trouble {
    let words = match number {
        ERROR_WINHTTP_TIMEOUT => return Trouble::TookTooLong,
        ERROR_WINHTTP_NAME_NOT_RESOLVED => "there is no internet, or no such server",
        ERROR_WINHTTP_CANNOT_CONNECT => "the server cannot be reached",
        ERROR_WINHTTP_CONNECTION_ERROR => "the connection broke off",
        ERROR_WINHTTP_INVALID_SERVER_RESPONSE => "the answer makes no sense",
        ERROR_WINHTTP_SECURE_FAILURE => "the connection is not safe",
        ERROR_WINHTTP_OPERATION_CANCELLED => "the connection is closed",
        _ => "it did not work",
    };
    Trouble::Broken(format!("{words} (error {number})"))
}

/// What the requests of one client share: the lines that are open, and the proxy of the person. No proxy stands before
/// this computer itself.
pub struct Session {
    handle: Handle,
    was_used: AtomicBool, // so a line may rest in it
}

impl Session {
    pub fn open(to: &Address) -> Result<Session, Trouble> {
        let proxy = if to.here { WINHTTP_ACCESS_TYPE_NO_PROXY } else { WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY };
        let open = || {
            // SAFETY: the name is a constant.
            let session = Handle::new(unsafe { WinHttpOpen(w!("lightsuit"), proxy, None, None, WINHTTP_FLAG_ASYNC) })?;
            // Only our own clock counts.
            // SAFETY: the handle is open.
            unsafe { WinHttpSetTimeouts(session.0, 0, 0, 0, 0) }.map_err(number)?;
            session.set(WINHTTP_OPTION_RECEIVE_RESPONSE_TIMEOUT, Some(&u32::MAX.to_ne_bytes()))?;
            // Whoever is sent on goes there by themselves, see Client::ask().
            session.set(WINHTTP_OPTION_REDIRECT_POLICY, Some(&WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_ne_bytes()))?;
            // "localhost" is [::1] first. Where nobody listens there, Windows would try that for two seconds before it goes on
            // to 127.0.0.1. An older Windows does not know this option, and is only slower.
            let _ = session.set(WINHTTP_OPTION_IPV6_FAST_FALLBACK, Some(&1u32.to_ne_bytes()));
            Ok(Session { handle: session, was_used: AtomicBool::new(false) })
        };
        open().map_err(trouble)
    }
}

/// What to ask a server for.
#[derive(Default)]
pub struct Ask<'a> {
    pub verb: &'a str,
    /// Each with a line break after it.
    pub headers: &'a str,
    pub body: &'a str,
    pub socket: bool,
}

/// One request with its answer, or one web socket. One thread may send while another one receives.
pub struct Line {
    handle: Mutex<Option<Handle>>,
    ears: Arc<Ears>,
    sends: Mutex<()>,
    receives: Mutex<u64>, // how many bytes have come so far
    server: Handle,
}

impl Line {
    fn new(handle: Handle, server: Handle, socket: bool, body: &str) -> Result<(Line, usize), u32> {
        let (going, coming) = (body.as_bytes().to_vec().into(), vec![0; ROOM].into());
        let (has_begun, is_new, done, rang) = Default::default();
        let ears = Arc::new(Ears { socket, has_begun, is_new, done, rang, going, coming });
        let theirs = handle.attend(&ears)?;
        let (sends, receives) = Default::default();
        Ok((Line { handle: Mutex::new(Some(handle)), ears, sends, receives, server }, theirs))
    }

    /// Asks, and waits until the answer begins.
    pub fn ask(session: &Session, to: &Address, ask: &Ask, end: Option<Instant>) -> Result<Line, Trouble> {
        let headers: Vec<u16> = ask.headers.encode_utf16().collect();
        let headers = Some(&headers[..]).filter(|headers| !headers.is_empty());
        let mut again = 0..10; // several lines may rest, and all of them may close
        let mut may_be_forgotten = session.was_used.load(Ordering::Acquire);
        loop {
            let (line, ears) = Line::request(session, to, ask).map_err(trouble)?;
            // SAFETY: the body lies in the ears, so it stays as long as the handle, and nothing changes it any more.
            let begun = line.begin(Work::Send, |handle| unsafe {
                let body = &*line.ears.going.get();
                let (start, size) = ((!body.is_empty()).then_some(body.as_ptr().cast()), body.len() as u32);
                WinHttpSendRequest(handle, headers, start, size, size, ears).map_err(number)
            });
            if begun.is_ok() && may_be_forgotten && line.is_forgotten(end) {
                may_be_forgotten = false; // the next one gets all the time that it needs
                #[cfg(test)]
                lock(&tests::AGAIN).push(ask.verb.to_owned());
                continue;
            }
            let sent = begun.and_then(|()| line.finish(Work::Send, end));
            #[cfg(test)]
            if sent.is_ok() {
                let kind = usize::from(!line.ears.has_begun.load(Ordering::Acquire)) * 2 + usize::from(line.is_new());
                tests::WENT_OUT[kind].fetch_add(1, Ordering::Relaxed);
            }
            // Nobody has read what did not go out whole, unless we have cut it off ourselves, and a GET changes nothing.
            // Whatever else may have arrived is never sent twice.
            let is_harmless = ask.verb == "GET" || sent.is_err_and(|no| no != ERROR_WINHTTP_OPERATION_CANCELLED);
            // SAFETY: the handle is open.
            let wait = |handle| unsafe { WinHttpReceiveResponse(handle, null_mut()).map_err(number) };
            match sent.and_then(|_| line.run(Work::Receive, end, wait)) {
                Ok(_) => {
                    session.was_used.store(true, Ordering::Release);
                    return Ok(line);
                }
                // A server may close a resting line in the very moment when it is used again. Then it goes over a new one.
                Err(no) if is_harmless && !line.is_new() && no != ERROR_WINHTTP_TIMEOUT && again.next().is_some() => {}
                Err(no) => return Err(trouble(no)),
            }
        }
    }

    /// WinHTTP has a gap. When a server closes a resting line in the very moment when a request wants it, that waits for
    /// this line for ever: nothing goes out, and Windows never says a word about it. It happened to one in 25,000 of them.
    fn is_forgotten(&self, end: Option<Instant>) -> bool {
        let has_begun = || self.ears.has_begun.load(Ordering::Acquire);
        let soon = Instant::now() + FIRST_WORD;
        if self.wait(Work::Send, Some(end.map_or(soon, |end| end.min(soon)))).is_some() || has_begun() {
            return false;
        }
        #[cfg(test)]
        let start = Instant::now();
        self.let_go();
        // Once the handle is closed, nothing can go out any more. Had Windows begun after all, that shows by then.
        #[cfg(test)]
        {
            let closed = self.wait(Work::Close, Some(Instant::now() + FIRST_WORD)).is_some();
            lock(&tests::FORGOTTEN).push((start.elapsed(), closed, has_begun()));
        }
        self.wait(Work::Close, Some(Instant::now() + FIRST_WORD)).is_some() && !has_begun()
    }

    /// Whether a line had to be opened for this request.
    fn is_new(&self) -> bool {
        self.ears.is_new.load(Ordering::Acquire)
    }

    fn request(session: &Session, to: &Address, ask: &Ask) -> Result<(Line, usize), u32> {
        let (host, verb, path) = (HSTRING::from(&to.host), HSTRING::from(ask.verb), HSTRING::from(&to.path));
        let how = if to.safe { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS::default() };
        // SAFETY: both handles are open, and the texts live until the end of this function.
        let server = Handle::new(unsafe { WinHttpConnect(session.handle.0, &host, to.port, 0) })?;
        let request = Handle::new(unsafe { WinHttpOpenRequest(server.0, &verb, &path, None, None, null(), how) })?;
        // Nobody gets the person's Windows password, or learns that we have been there before.
        let never = WINHTTP_DISABLE_AUTHENTICATION | WINHTTP_DISABLE_COOKIES;
        request.set(WINHTTP_OPTION_DISABLE_FEATURE, Some(&never.to_ne_bytes()))?;
        if ask.socket {
            request.set(WINHTTP_OPTION_UPGRADE_TO_WEB_SOCKET, None)?;
        }
        Line::new(request, server, false, ask.body)
    }

    /// The web socket that this request has asked for.
    pub fn into_socket(self) -> Result<Line, Trouble> {
        let request = self.handle.into_inner().unwrap_or_else(PoisonError::into_inner);
        let request = request.ok_or(ERROR_WINHTTP_OPERATION_CANCELLED).map_err(trouble)?;
        // SAFETY: the request is open, and has its answer.
        let socket = Handle::new(unsafe { WinHttpWebSocketCompleteUpgrade(request.0, None) });
        socket.and_then(|socket| Ok(Line::new(socket, self.server, true, "")?.0)).map_err(trouble)
    }

    /// Begins something, and waits until Windows is done with it.
    fn run(&self, work: Work, end: Option<Instant>, begin: impl FnOnce(*mut c_void) -> Result<(), u32>) -> Done {
        self.begin(work, begin)?;
        self.finish(work, end)
    }

    fn begin(&self, work: Work, begin: impl FnOnce(*mut c_void) -> Result<(), u32>) -> Result<(), u32> {
        lock(&self.ears.done)[work as usize] = None;
        #[cfg(test)]
        if tests::FORGETS.take() {
            return Ok(());
        }
        match &*lock(&self.handle) {
            Some(handle) => begin(handle.0),
            None => Err(ERROR_WINHTTP_OPERATION_CANCELLED),
        }
    }

    fn finish(&self, work: Work, end: Option<Instant>) -> Done {
        self.wait(work, end).unwrap_or_else(|| {
            self.let_go(); // Windows still works on it, so nobody may begin anything else here
            Err(ERROR_WINHTTP_TIMEOUT)
        })
    }

    /// Nothing when it takes too long.
    fn wait(&self, work: Work, end: Option<Instant>) -> Option<Done> {
        let mut all = lock(&self.ears.done);
        while all[work as usize].is_none() {
            let left = end.map(|end| end.saturating_duration_since(Instant::now()));
            all = match left {
                None => self.ears.rang.wait(all).unwrap_or_else(PoisonError::into_inner),
                Some(left) if left.is_zero() => break,
                Some(left) => self.ears.rang.wait_timeout(all, left).unwrap_or_else(PoisonError::into_inner).0,
            };
        }
        all[work as usize]
    }

    fn let_go(&self) {
        let handle = lock(&self.handle).take();
        drop(handle);
    }

    fn header(&self, which: u32) -> Option<String> {
        let (mut text, handle) = (vec![0u16; 4096], lock(&self.handle));
        let mut size = 2 * text.len() as u32;
        // SAFETY: the handle is open, and Windows gets told how many bytes there are.
        unsafe {
            let room = Some(text.as_mut_ptr().cast());
            WinHttpQueryHeaders(handle.as_ref()?.0, which, None, room, &mut size, null_mut()).ok()?;
        }
        Some(String::from_utf16_lossy(&text[..size as usize / 2]))
    }

    pub fn status(&self) -> Result<u16, Trouble> {
        let status = self.header(WINHTTP_QUERY_STATUS_CODE).and_then(|status| status.parse().ok());
        status.ok_or(ERROR_WINHTTP_INVALID_SERVER_RESPONSE).map_err(trouble)
    }

    /// Where the answer sends us on to.
    pub fn onward(&self) -> Option<String> {
        self.header(WINHTTP_QUERY_LOCATION)
    }

    pub fn send(&self, text: &str) -> Result<(), Trouble> {
        let _turn = lock(&self.sends);
        // SAFETY: it is our turn, and what was sent before is through. So nobody uses this memory but us, and then
        // Windows. It stays as long as the handle.
        let sent = self.run(Work::Send, None, |handle| unsafe {
            let going = &mut *self.ears.going.get();
            going.clear();
            going.extend(text.as_bytes());
            fine(WinHttpWebSocketSend(handle, WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE, Some(going)))
        });
        sent.map(|_| ()).map_err(trouble)
    }

    /// The next part of what comes in. An answer ends with an empty one.
    pub fn next(&self, end: Option<Instant>) -> Result<(Vec<u8>, Kind), Trouble> {
        let (mut so_far, mut size) = (lock(&self.receives), ROOM);
        if !self.ears.socket {
            // Without this question it may wait until the room is full, and not only until something comes.
            // SAFETY: the handle is open.
            let ask = |handle| unsafe { WinHttpQueryDataAvailable(handle, null_mut()).map_err(number) };
            size = self.run(Work::Receive, end, ask).map_err(trouble)?.0.min(ROOM);
            if size == 0 {
                // For Windows it is over as well when the line broke off in the middle.
                let whole = self.header(WINHTTP_QUERY_CONTENT_LENGTH).and_then(|size| size.trim().parse().ok());
                return match whole {
                    Some(whole) if *so_far < whole => Err(trouble(ERROR_WINHTTP_CONNECTION_ERROR)),
                    _ => Ok(Default::default()),
                };
            }
        }
        // SAFETY: as in send().
        let came = self.run(Work::Receive, end, |handle| unsafe {
            let (room, size) = ((&mut *self.ears.coming.get()).as_mut_ptr().cast(), size as u32);
            if self.ears.socket {
                let (mut came, mut kind) = Default::default(); // hear() gets both once they are known
                fine(WinHttpWebSocketReceive(handle, room, size, &mut came, &mut kind))
            } else {
                WinHttpReadData(handle, room, size, null_mut()).map_err(number)
            }
        });
        let (size, kind) = came.map_err(trouble)?;
        *so_far += size as u64;
        // SAFETY: Windows is done with it, and it is still our turn.
        let came = unsafe { &*self.ears.coming.get() };
        Ok((came[..size].to_vec(), kind))
    }

    /// Why the other side has closed the web socket.
    pub fn why(&self) -> (u16, String) {
        let (mut code, mut words, mut size) = (0, [0u8; 128], 0);
        if let Some(handle) = &*lock(&self.handle) {
            // SAFETY: the handle is open, and Windows gets told how much room there is.
            unsafe {
                let room = Some(words.as_mut_ptr().cast());
                WinHttpWebSocketQueryCloseStatus(handle.0, &mut code, room, words.len() as u32, &mut size);
            }
        }
        (code, String::from_utf8_lossy(&words[..size as usize]).into_owned())
    }

    /// Says goodbye on a web socket, waits until then for the other side to do the same, and lets go of the line.
    pub fn close(&self, end: Instant) {
        let code = WINHTTP_WEB_SOCKET_SUCCESS_CLOSE_STATUS.0 as u16;
        // SAFETY: the handle is open, and there is no text.
        let _ =
            self.run(Work::Close, Some(end), |handle| unsafe { fine(WinHttpWebSocketClose(handle, code, None, 0)) });
        self.let_go();
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::sync::Weak;

    use super::*;
    use crate::Client;
    use crate::server::{Peer, Server, say};

    thread_local! {
        /// What this thread begins next is what Windows forgets.
        pub static FORGETS: Cell<bool> = const { Cell::new(false) };
    }

    /// How long it took to let go, whether that worked, and whether Windows had begun after all.
    pub static FORGOTTEN: Mutex<Vec<(Duration, bool, bool)>> = Mutex::new(vec![]);
    pub static AGAIN: Mutex<Vec<String>> = Mutex::new(vec![]);
    /// Requests that went out: over a resting line, over a new one, and the same without a word before.
    pub static WENT_OUT: [std::sync::atomic::AtomicUsize; 4] = [const { std::sync::atomic::AtomicUsize::new(0) }; 4];

    #[test]
    fn only_for_now_how_often_windows_forgets() {
        use std::sync::atomic::AtomicUsize;
        if std::env::var_os("CI").is_none_or(|ci| ci.is_empty()) {
            return;
        }
        let seconds = std::env::var("LOOK_FOR_S").ok().and_then(|s| s.parse().ok()).unwrap_or(120);
        let over = Instant::now() + Duration::from_secs(seconds);
        let [questions, moments, twice, posts] = [const { AtomicUsize::new(0) }; 4];
        let (wrong, longest) = (Mutex::new(vec![]), Mutex::new(Duration::ZERO));
        std::thread::scope(|scope| {
            for keeps_open in [false, false, true] {
                let (questions, moments, twice, posts, wrong, longest) =
                    (&questions, &moments, &twice, &posts, &wrong, &longest);
                scope.spawn(move || {
                    while Instant::now() < over {
                        let arrived = Arc::new(Mutex::new(std::collections::HashMap::<Vec<u8>, usize>::new()));
                        let theirs = arrived.clone();
                        let server = Server::new(move |request, to| {
                            *lock(&theirs).entry(request.body.clone()).or_default() += 1;
                            say(to, 200, "", &request.body).map(|_| keeps_open)
                        });
                        let client = Client::new(&server.at("http"), &[], Duration::from_secs(20));
                        for i in 0..2500 {
                            if Instant::now() > over {
                                break;
                            }
                            for is_get in [true, false] {
                                let start = Instant::now();
                                let answer = if is_get { client.get("/") } else { client.post("/", &i.to_string()) };
                                let took = start.elapsed();
                                questions.fetch_add(1, Ordering::Relaxed);
                                let mut most = lock(&longest);
                                *most = most.max(took);
                                match answer {
                                    Ok(_) => {}
                                    Err(Trouble::Broken(_)) if !is_get => _ = moments.fetch_add(1, Ordering::Relaxed),
                                    Err(no) => lock(&wrong)
                                        .push(format!("{} {no:?} after {took:?}", if is_get { "GET" } else { "POST" })),
                                }
                            }
                        }
                        let arrived = lock(&arrived);
                        let each = arrived.iter().filter(|(body, _)| !body.is_empty());
                        twice.fetch_add(each.clone().filter(|(_, times)| **times > 1).count(), Ordering::Relaxed);
                        posts.fetch_add(each.count(), Ordering::Relaxed);
                    }
                });
            }
        });
        let count = |what: &AtomicUsize| what.load(Ordering::Relaxed);
        let forgotten: Vec<_> = lock(&FORGOTTEN).iter().filter(|(took, ..)| *took > Duration::ZERO).cloned().collect();
        let said = format!(
            "{} questions, {} forgotten by Windows; the longest took {:?}; {} POSTs arrived, {} of them twice; {} POSTs met the moment; wrong: {:?}\nletting go: {:?}",
            count(&questions),
            forgotten.len(),
            lock(&longest),
            count(&posts),
            count(&twice),
            count(&moments),
            lock(&wrong),
            forgotten
        );
        let said = format!(
            "{said}\nsent again: {:?}\nwent out over a resting line, over a new one, and unannounced over either: {:?}",
            lock(&AGAIN),
            WENT_OUT
        );
        std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("\nONLY FOR NOW: {said}\n")).unwrap();
        assert!(lock(&wrong).is_empty() && count(&twice) == 0, "{said}");
        assert!(count(&WENT_OUT[2]) == 0 && count(&WENT_OUT[3]) == 0, "{said}");
    }

    /// See is_forgotten(). Windows does that too seldom to wait for it.
    #[test]
    fn a_question_that_windows_forgets_is_asked_again_and_arrives_once() {
        let arrived = Arc::new(Mutex::new(vec![]));
        let theirs = arrived.clone();
        let server = Server::new(move |request, to| {
            lock(&theirs).push(request.verb.clone());
            say(to, 200, "", b"here")
        });
        let client = Client::new(&server.at("http"), &[], Duration::from_secs(20));
        client.get("/").unwrap(); // since then, a line rests
        FORGETS.set(true);
        let start = Instant::now();
        assert_eq!(client.post("/", "{}").unwrap().body, b"here");
        assert!(start.elapsed() >= FIRST_WORD && !FORGETS.get());
        assert_eq!(*lock(&arrived), ["GET", "POST"]);
    }

    /// Whatever happens to a line, Windows gives back the memory that it got for it.
    #[test]
    fn nothing_is_left_behind() {
        let server = Server::new(|request, to| match request.path.as_str() {
            "/socket" => Peer::welcome(request, to)?.receive().map(|_| true),
            "/never" => {
                std::thread::sleep(Duration::from_secs(60));
                Ok(false)
            }
            _ => say(to, 200, "", b"hello"),
        });
        let (at, mut left) = (|path: &str| Address::of(&(server.at("http") + path)).unwrap(), vec![]);
        let session = Session::open(&at("/")).unwrap();
        for path in ["/", "/", "/never", "/socket", "/socket"] {
            let to = at(path);
            let ask = Ask { verb: "GET", socket: path == "/socket", ..Default::default() };
            let end = Duration::from_millis(if path == "/never" { 200 } else { 20_000 });
            let (line, _) = Line::request(&session, &to, &ask).unwrap();
            left.push(Arc::downgrade(&line.ears));
            drop(line); // before anything was asked
            if let Ok(line) = Line::ask(&session, &to, &ask, Some(Instant::now() + end)) {
                left.push(Arc::downgrade(&line.ears));
                if ask.socket {
                    let socket = line.into_socket().unwrap();
                    left.push(Arc::downgrade(&socket.ears));
                    std::thread::scope(|scope| {
                        scope.spawn(|| socket.next(None));
                        std::thread::sleep(Duration::from_millis(50));
                        socket.close(Instant::now() + Duration::from_millis(200));
                    });
                } else {
                    assert_eq!(line.next(None).unwrap().0, b"hello");
                }
            }
        }
        let (end, there) = (Instant::now() + Duration::from_secs(20), |ears: &Weak<Ears>| ears.strong_count() > 0);
        while left.iter().any(there) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(left.iter().map(there).collect::<Vec<_>>(), vec![false; left.len()]);
    }
}
