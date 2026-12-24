// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! A program together with everything that it starts. All of it ends with this, however this ends.

use std::ffi::c_void;
use std::os::windows::io::OwnedHandle;

use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNOACTIVATE;
use windows::core::{BOOL, PWSTR, Result};

use crate::desktop::Window;
use crate::programs::{own, process, raw};

pub struct Job {
    handle: OwnedHandle,
    /// The process that began it.
    pub id: u32,
}

impl Job {
    /// Shows it, but takes the keyboard from nobody. It gets none of our handles.
    pub fn start(line: &str, how: PROCESS_CREATION_FLAGS) -> Result<Job> {
        let mut line: Vec<u16> = line.encode_utf16().chain([0]).collect();
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let about = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            dwFlags: STARTF_USESHOWWINDOW,
            wShowWindow: SW_SHOWNOACTIVATE.0 as u16,
            ..Default::default()
        };
        let mut made = PROCESS_INFORMATION::default();
        // SAFETY: everything that Windows gets a pointer to is a local variable here. The handles are new, and only ours.
        unsafe {
            let handle = own(CreateJobObjectW(None, None)?);
            let (kind, size) = (JobObjectExtendedLimitInformation, size_of_val(&limits) as u32);
            SetInformationJobObject(raw(&handle), kind, (&raw const limits).cast(), size)?;
            let (line, how) = (Some(PWSTR(line.as_mut_ptr())), how | CREATE_SUSPENDED); // until the job has it
            CreateProcessW(None, line, None, None, false, how, None, None, &about, &mut made)?;
            let (process, thread) = (own(made.hProcess), own(made.hThread));
            if let Err(no) = AssignProcessToJobObject(raw(&handle), raw(&process)) {
                let _ = TerminateProcess(raw(&process), 1);
                return Err(no);
            }
            ResumeThread(raw(&thread));
            Ok(Job { handle, id: made.dwProcessId })
        }
    }

    /// Whether any of it still runs.
    pub fn is_there(&self) -> bool {
        let mut about = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        let size = size_of_val(&about) as u32;
        let (kind, room) = (JobObjectBasicAccountingInformation, (&raw mut about).cast::<c_void>());
        // SAFETY: Windows writes no more than the size that it is told.
        unsafe { QueryInformationJobObject(Some(raw(&self.handle)), kind, room, size, None) }.is_ok()
            && about.ActiveProcesses > 0
    }

    /// Whether a window belongs to it.
    pub fn has(&self, window: &Window) -> bool {
        let Some(process) = process(window.process()) else { return false };
        let mut is_in_it = BOOL(0);
        // SAFETY: both handles are open, and there is a place for the answer.
        unsafe { IsProcessInJob(raw(&process), Some(raw(&self.handle)), &mut is_in_it) }.is_ok() && is_in_it.as_bool()
    }

    pub fn end(&self) {
        // SAFETY: the job is open.
        let _ = unsafe { TerminateJobObject(raw(&self.handle), 1) };
    }
}
