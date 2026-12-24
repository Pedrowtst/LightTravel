// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What Windows does for the connector: pipes, proofs and programs. All of its unsafe code is here.

use std::ffi::OsStr;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Security::Cryptography::*;
use windows::Win32::Security::SECURITY_ATTRIBUTES;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::*;
use windows::Win32::System::Pipes::*;
use windows::Win32::System::Threading::*;
use windows::core::{Error, HSTRING, PWSTR, Result, w};

const BUSY: Duration = Duration::from_secs(20); // while all places at the host are taken
const ROOM: usize = 1 << 16; // the host's pipe holds as much

/// Which error of Windows it is.
pub fn number(no: &Error) -> u32 {
    no.code().0 as u32 & 0xFFFF
}

pub fn is(no: &Error, which: WIN32_ERROR) -> bool {
    number(no) == which.0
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

/// Our end of the host's pipe. One message of the pipe is one message.
pub struct Pipe {
    handle: OwnedHandle,
    read: Mutex<OwnedHandle>, // the event that ends a read
    sent: Mutex<OwnedHandle>,
}

impl Pipe {
    pub fn open(name: &str) -> Result<Pipe> {
        let (name, end) = (HSTRING::from(name), Instant::now() + BUSY);
        // Whoever holds the pipe may ask who we are, but may not act as us.
        let how = FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION;
        let handle = loop {
            // SAFETY: the name lives as long as both calls.
            let opened = unsafe {
                match WaitNamedPipeW(&name, 1000).ok() {
                    Ok(()) => CreateFileW(
                        &name,
                        GENERIC_READ.0 | GENERIC_WRITE.0,
                        FILE_SHARE_NONE,
                        None,
                        OPEN_EXISTING,
                        how,
                        None,
                    ),
                    Err(no) => Err(no),
                }
            };
            match opened {
                Err(no) if (is(&no, ERROR_SEM_TIMEOUT) || is(&no, ERROR_PIPE_BUSY)) && Instant::now() < end => {}
                other => break own(other?),
            }
        };
        // SAFETY: the handle is open, and the mode is only read.
        unsafe { SetNamedPipeHandleState(raw(&handle), Some(&PIPE_READMODE_MESSAGE), None, None) }?;
        Ok(Pipe { handle, read: Mutex::new(event()?), sent: Mutex::new(event()?) })
    }

    /// From any thread, one after the other.
    pub fn send(&self, message: &[u8]) -> Result<()> {
        let event = self.sent.lock().unwrap();
        // SAFETY: the message stays where it is until finish() has seen the end of the write.
        self.finish(&event, |state| unsafe { WriteFile(raw(&self.handle), Some(message), None, Some(state)) })?;
        Ok(())
    }

    /// Waits for the next message. It replaces what was in there.
    pub fn receive(&self, message: &mut Vec<u8>) -> Result<()> {
        let event = self.read.lock().unwrap();
        message.clear();
        loop {
            let had = message.len();
            message.resize(had + ROOM, 0);
            let free = &mut message[had..];
            // SAFETY: as in send().
            let (count, more) =
                self.finish(&event, |state| unsafe { ReadFile(raw(&self.handle), Some(free), None, Some(state)) })?;
            message.truncate(had + count);
            if !more {
                return Ok(());
            }
        }
    }

    /// Begins a read or a write and waits until Windows is done with it: how much, and whether the message goes on.
    fn finish(&self, event: &OwnedHandle, begin: impl FnOnce(*mut OVERLAPPED) -> Result<()>) -> Result<(usize, bool)> {
        let mut state = OVERLAPPED { hEvent: raw(event), ..Default::default() };
        match begin(&mut state) {
            Err(no) if !is(&no, ERROR_IO_PENDING) && !is(&no, ERROR_MORE_DATA) => return Err(no),
            _ => {}
        }
        let mut count = 0;
        // SAFETY: the state lives here, and this returns only when Windows does not use it any more.
        match unsafe { GetOverlappedResult(raw(&self.handle), &state, &mut count, true) } {
            Err(no) if !is(&no, ERROR_MORE_DATA) => Err(no),
            other => Ok((count as usize, other.is_err())),
        }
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

pub struct Process(OwnedHandle);

impl Process {
    /// Starts a program that outlives this one. It gets none of our handles, or the AI app would wait for
    /// the end of our output until that program has ended, too.
    pub fn start(command: &OsStr, folder: &Path) -> Result<Process> {
        let alone = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP;
        match Self::start_as(command, folder, alone | CREATE_BREAKAWAY_FROM_JOB) {
            // The app keeps its helpers in a job.
            Err(no) if is(&no, ERROR_ACCESS_DENIED) => Self::start_as(command, folder, alone),
            other => other,
        }
    }

    fn start_as(command: &OsStr, folder: &Path, how: PROCESS_CREATION_FLAGS) -> Result<Process> {
        let mut line: Vec<u16> = std::os::windows::ffi::OsStrExt::encode_wide(command).chain([0]).collect();
        let folder = HSTRING::from(folder);
        let shared = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            bInheritHandle: true.into(),
            ..Default::default()
        };
        // SAFETY: everything that Windows gets a pointer to is a local variable here, and outlives CreateProcessW.
        unsafe {
            let read_write = GENERIC_READ.0 | GENERIC_WRITE.0;
            let nothing = own(CreateFileW(
                w!("NUL"),
                read_write,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                Some(&shared),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )?);
            let (nul, mut size) = ([raw(&nothing)], 0);
            let _ = InitializeProcThreadAttributeList(None, 1, None, &mut size); // only says how much room it needs
            let mut room = vec![0usize; size.div_ceil(size_of::<usize>())];
            let list = LPPROC_THREAD_ATTRIBUTE_LIST(room.as_mut_ptr().cast());
            InitializeProcThreadAttributeList(Some(list), 1, None, &mut size)?;
            let mut about = STARTUPINFOEXW { lpAttributeList: list, ..Default::default() };
            about.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
            about.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
            (about.StartupInfo.hStdInput, about.StartupInfo.hStdOutput, about.StartupInfo.hStdError) =
                (nul[0], nul[0], nul[0]);
            let mut made = PROCESS_INFORMATION::default();
            let done = UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                Some(nul.as_ptr().cast()),
                size_of_val(&nul),
                None,
                None,
            )
            .and_then(|()| {
                let how = how | EXTENDED_STARTUPINFO_PRESENT;
                CreateProcessW(
                    None,
                    Some(PWSTR(line.as_mut_ptr())),
                    None,
                    None,
                    true,
                    how,
                    None,
                    &folder,
                    &about.StartupInfo,
                    &mut made,
                )
            });
            DeleteProcThreadAttributeList(list);
            done?;
            drop(own(made.hThread));
            Ok(Process(own(made.hProcess)))
        }
    }

    /// Its exit code, once it has ended.
    pub fn ended(&self) -> Option<u32> {
        let mut code = 0;
        // SAFETY: we hold the handle, so it stays that process.
        unsafe {
            (WaitForSingleObject(raw(&self.0), 0) == WAIT_OBJECT_0).then(|| {
                let _ = GetExitCodeProcess(raw(&self.0), &mut code);
                code
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_proof_is_the_one_that_everybody_makes() {
        let made = proof(b"key", b"The quick brown fox jumps over the lazy dog").unwrap();
        let hex: String = made.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8");
        assert_ne!(random::<40>().unwrap(), random::<40>().unwrap());
    }

    #[test]
    fn a_program_tells_how_it_ended() {
        let process = Process::start(OsStr::new("cmd.exe /c exit 3"), Path::new("C:\\")).unwrap();
        let end = Instant::now() + Duration::from_secs(20);
        while process.ended().is_none() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(process.ended(), Some(3));
        assert!(is(
            &Process::start(OsStr::new("there-is-no-such-program"), Path::new("C:\\")).err().unwrap(),
            ERROR_FILE_NOT_FOUND
        ));
    }
}
