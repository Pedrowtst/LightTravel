// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! For measuring. With LIGHTSUIT_TIMES set, the bar says on stderr what it has done when, in
//! milliseconds since Windows has made the process, and how much memory it had of its own by then.

use std::sync::OnceLock;

use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::ProcessStatus::{
    K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

pub fn done(what: &str) {
    static WANTED: OnceLock<bool> = OnceLock::new();
    if !WANTED.get_or_init(|| std::env::var_os("LIGHTSUIT_TIMES").is_some()) {
        return;
    }
    let (mut made, mut ended, mut kernel, mut user) = Default::default();
    let mut memory = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = size_of_val(&memory) as u32;
    // Safe: Windows writes no more than these have room for.
    let now = unsafe {
        let _ = GetProcessTimes(GetCurrentProcess(), &mut made, &mut ended, &mut kernel, &mut user);
        let _ = K32GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut memory).cast::<PROCESS_MEMORY_COUNTERS>(), size);
        GetSystemTimePreciseAsFileTime()
    };
    let ms = |t: FILETIME| ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as f64 / 1e4;
    let (since, worked, private) = (ms(now) - ms(made), ms(kernel) + ms(user), memory.PrivateUsage as f64 / 1e6);
    eprintln!("{since:7.1} ms   processor {worked:5.0} ms   {private:5.1} MB   {what}");
}
