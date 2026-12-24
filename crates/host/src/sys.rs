// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What Windows does for the host: pipes, proofs, and who is at the other end. Apart from SQLite, all unsafe code of this
//! crate is here.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::*;
use windows::Win32::Security::Cryptography::*;
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::*;
use windows::Win32::System::Pipes::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::*;
use windows::core::{Error, HSTRING, PWSTR, Result};

use crate::locked;

const BUSY: Duration = Duration::from_secs(20); // while all places at another host are taken
const ROOM: usize = 1 << 16; // what the pipe holds

/// Which error of Windows it is.
pub fn is(no: &Error, which: WIN32_ERROR) -> bool {
    no.code() == which.to_hresult()
}

/// A handle that closes itself.
fn own(handle: HANDLE) -> OwnedHandle {
    // SAFETY: Windows has just made it for us, and nobody else keeps it.
    unsafe { OwnedHandle::from_raw_handle(handle.0) }
}

fn raw(handle: &OwnedHandle) -> HANDLE {
    HANDLE(handle.as_raw_handle())
}

fn event() -> Result<OwnedHandle> {
    // SAFETY: it has no name and no attributes, so there is nothing to point to.
    unsafe { CreateEventW(None, true, false, None) }.map(own)
}

/// One end of a pipe. One message of the pipe is one message.
pub struct Pipe {
    handle: OwnedHandle,
    read: Mutex<OwnedHandle>, // the event that ends a read
    sent: Mutex<OwnedHandle>,
    closed: AtomicBool,
}

impl Pipe {
    fn of(handle: OwnedHandle) -> Result<Pipe> {
        Ok(Pipe { handle, read: Mutex::new(event()?), sent: Mutex::new(event()?), closed: AtomicBool::new(false) })
    }

    /// The end of an app, for when this host has something to say to another one.
    pub fn open(name: &str) -> Result<Pipe> {
        let (name, end) = (HSTRING::from(name), Instant::now() + BUSY);
        // Whoever holds the pipe may ask who we are, but may not act as us.
        let how = FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION;
        let handle = loop {
            // SAFETY: the name lives as long as both calls.
            let opened = unsafe {
                WaitNamedPipeW(&name, 1000).ok().and_then(|()| {
                    let read_write = GENERIC_READ.0 | GENERIC_WRITE.0;
                    CreateFileW(&name, read_write, FILE_SHARE_NONE, None, OPEN_EXISTING, how, None)
                })
            };
            match opened {
                Err(no) if (is(&no, ERROR_SEM_TIMEOUT) || is(&no, ERROR_PIPE_BUSY)) && Instant::now() < end => {}
                other => break own(other?),
            }
        };
        // SAFETY: the handle is open, and the mode is only read.
        unsafe { SetNamedPipeHandleState(raw(&handle), Some(&PIPE_READMODE_MESSAGE), None, None) }?;
        Pipe::of(handle)
    }

    /// From any thread, one after the other.
    pub fn send(&self, message: &[u8]) -> Result<()> {
        let event = locked(&self.sent);
        // SAFETY: the message stays where it is until finish() has seen the end of the write.
        self.finish(&event, |state| unsafe { WriteFile(raw(&self.handle), Some(message), None, Some(state)) })?;
        Ok(())
    }

    /// Waits for the next message, which may be so long at most.
    pub fn receive(&self, most: usize) -> Result<Vec<u8>> {
        let (event, mut message) = (locked(&self.read), vec![]);
        loop {
            let had = message.len();
            message.resize(had + ROOM, 0);
            let free = &mut message[had..];
            // SAFETY: as in send().
            let read = |state| unsafe { ReadFile(raw(&self.handle), Some(free), None, Some(state)) };
            let (count, more) = self.finish(&event, read)?;
            message.truncate(had + count);
            if message.len() > most {
                return Err(ERROR_INVALID_DATA.into());
            }
            if !more {
                return Ok(message);
            }
        }
    }

    /// Waits until an app is at the other end.
    fn connect(&self) -> Result<()> {
        let event = locked(&self.read);
        // SAFETY: nothing but the state is given to Windows, and that stays until finish() has seen the end.
        match self.finish(&event, |state| unsafe { ConnectNamedPipe(raw(&self.handle), Some(state)) }) {
            // It was quicker than this, or has even gone already. Then the first read says so.
            Err(no) if is(&no, ERROR_PIPE_CONNECTED) || is(&no, ERROR_NO_DATA) => Ok(()),
            done => done.map(drop),
        }
    }

    /// Begins something and waits until Windows is done with it: how much it was, and whether the message goes on.
    fn finish(&self, event: &OwnedHandle, begin: impl FnOnce(*mut OVERLAPPED) -> Result<()>) -> Result<(usize, bool)> {
        let mut state = OVERLAPPED { hEvent: raw(event), ..Default::default() };
        match begin(&mut state) {
            Err(no) if !is(&no, ERROR_IO_PENDING) && !is(&no, ERROR_MORE_DATA) => return Err(no),
            _ => {}
        }
        if self.closed.load(SeqCst) {
            // SAFETY: the state is still here. Whoever closed this may have come before there was anything to end.
            let _ = unsafe { CancelIoEx(raw(&self.handle), Some(&state)) };
        }
        let mut count = 0;
        // SAFETY: the state lives here, and this returns only when Windows does not use it any more.
        match unsafe { GetOverlappedResult(raw(&self.handle), &state, &mut count, true) } {
            Err(no) if !is(&no, ERROR_MORE_DATA) => Err(no),
            other => Ok((count as usize, other.is_err())),
        }
    }

    /// Ends whatever anybody waits for at this end, from any thread. The other end learns of it when this one is dropped.
    pub fn close(&self) {
        self.closed.store(true, SeqCst);
        // SAFETY: the handle is open for as long as this lives.
        let _ = unsafe { CancelIoEx(raw(&self.handle), None) };
    }

    /// The process at the other end. Windows says so, not the app.
    pub fn program(&self) -> u32 {
        let mut process = 0;
        // SAFETY: as in close().
        let _ = unsafe { GetNamedPipeClientProcessId(raw(&self.handle), &mut process) };
        process
    }
}

/// Where apps come in. Only one process can have the name.
pub struct Door {
    name: HSTRING,
    only_us: Descriptor,
    next: Mutex<Option<Arc<Pipe>>>,
    closed: AtomicBool,
}

impl Door {
    pub fn open(name: &str) -> Result<Door> {
        let door = Door {
            name: name.into(),
            only_us: Descriptor::for_this_user()?,
            next: Mutex::default(),
            closed: AtomicBool::new(false),
        };
        *locked(&door.next) = Some(door.place(FILE_FLAG_FIRST_PIPE_INSTANCE)?);
        Ok(door)
    }

    fn place(&self, how: FILE_FLAGS_AND_ATTRIBUTES) -> Result<Arc<Pipe>> {
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.only_us.0.0,
            bInheritHandle: false.into(),
        };
        let (how, room) = (how | PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, ROOM as u32);
        let kind = PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
        // SAFETY: the name and the attributes live as long as the call.
        let handle = unsafe {
            CreateNamedPipeW(&self.name, how, kind, PIPE_UNLIMITED_INSTANCES, room, room, 0, Some(&attributes))
        };
        if handle.is_invalid() {
            return Err(Error::from_thread());
        }
        Pipe::of(own(handle)).map(Arc::new)
    }

    /// Waits for the next app.
    pub fn accept(&self) -> Result<Arc<Pipe>> {
        let waiting = locked(&self.next).clone();
        let pipe = match waiting {
            Some(pipe) => pipe,
            None => self.place(Default::default())?,
        };
        if self.closed.load(SeqCst) {
            pipe.close();
        }
        let done = pipe.connect();
        // The next place comes before this one is given away, so that the name never disappears.
        *locked(&self.next) = self.place(Default::default()).ok();
        done.map(|()| pipe)
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(SeqCst)
    }

    pub fn close(&self) {
        self.closed.store(true, SeqCst);
        if let Some(pipe) = &*locked(&self.next) {
            pipe.close();
        }
    }
}

/// Who may use something.
struct Descriptor(PSECURITY_DESCRIPTOR);

// SAFETY: it is only read once it is made.
unsafe impl Send for Descriptor {}
// SAFETY: as above.
unsafe impl Sync for Descriptor {}

impl Descriptor {
    fn for_this_user() -> Result<Descriptor> {
        let mut made = PSECURITY_DESCRIPTOR::default();
        let rule = HSTRING::from(format!("D:P(A;;GA;;;{})", this_user()?));
        // SAFETY: the text lives as long as the call, and what it makes is freed in drop().
        unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(&rule, SDDL_REVISION_1, &mut made, None) }?;
        Ok(Descriptor(made))
    }
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: Windows has made it with LocalAlloc, and nobody uses it after this.
        unsafe { LocalFree(Some(HLOCAL(self.0.0))) };
    }
}

/// Whoever runs this program, by the number that Windows knows them by.
fn this_user() -> Result<String> {
    let mut token = HANDLE::default();
    // SAFETY: the handle is ours from then on.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }?;
    let (token, mut size) = (own(token), 0);
    let mut room = [0u64; 32]; // more than the longest one needs, and aligned
    let (most, mut text) = (size_of_val(&room) as u32, PWSTR::null());
    // SAFETY: Windows writes no more than most. The number that it points to lies in room, too, and the text is freed.
    unsafe {
        GetTokenInformation(raw(&token), TokenUser, Some(room.as_mut_ptr().cast()), most, &mut size)?;
        ConvertSidToStringSidW((*room.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut text)?;
        let user = text.to_string();
        LocalFree(Some(HLOCAL(text.0.cast())));
        Ok(user?)
    }
}

/// What only somebody who has the key can make out of a message: HMAC with SHA-256.
pub fn proof(key: &[u8], message: &[u8]) -> Result<[u8; 32]> {
    let mut proof = [0; 32];
    // SAFETY: all three are slices, and Windows gets their lengths.
    unsafe { BCryptHash(BCRYPT_HMAC_SHA256_ALG_HANDLE, Some(key), message, &mut proof) }.ok()?;
    Ok(proof)
}

/// Bytes that nobody can guess.
pub fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    // SAFETY: a slice with its length.
    unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.ok()?;
    Ok(bytes)
}

/// Windows tells this program the places of windows in real pixels from now on, whatever the scale of a screen is.
pub fn count_in_pixels() {
    // SAFETY: it takes a constant. An error means that somebody has said so already.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rules about who may do what, as Windows writes them.
    fn rules(of: PSECURITY_DESCRIPTOR) -> String {
        let mut text = PWSTR::null();
        // SAFETY: the descriptor is there, and the text is freed.
        unsafe {
            let which = DACL_SECURITY_INFORMATION;
            ConvertSecurityDescriptorToStringSecurityDescriptorW(of, SDDL_REVISION_1, which, &mut text, None).unwrap();
            let rules = text.to_string().unwrap();
            LocalFree(Some(HLOCAL(text.0.cast())));
            rules
        }
    }

    #[test]
    fn only_this_user_may_use_the_pipe() {
        let door = Door::open(&format!(r"\\.\pipe\lighttravel-rust-who-{}", std::process::id())).unwrap();
        let (pipe, mut about) = (locked(&door.next).clone().unwrap(), PSECURITY_DESCRIPTOR::default());
        let (which, what) = (DACL_SECURITY_INFORMATION, SE_KERNEL_OBJECT);
        // SAFETY: the handle is open. What Windows makes stays until the end of the test.
        let asked =
            unsafe { GetSecurityInfo(raw(&pipe.handle), what, which, None, None, None, None, Some(&mut about)) };
        asked.ok().unwrap();
        let (is, wanted) = (rules(about), rules(door.only_us.0));
        // One rule, for one person, and none from anywhere else. FA is what GA means for a pipe.
        let is = is.replace(";GA;", ";FA;");
        assert_eq!(is, wanted.replace(";GA;", ";FA;"), "{}", this_user().unwrap());
        assert!(is.starts_with("D:P(A;;FA;;;") && is.matches('(').count() == 1, "{is}");
    }
}
