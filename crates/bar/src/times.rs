// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! For measuring. With LIGHTTRAVEL_TIMES set, the bar says on stderr what it has done when, in
//! milliseconds since Windows has made the process, and how much memory it had of its own by then.

use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::ProcessStatus::{
    K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

fn wanted() -> bool {
    static WANTED: OnceLock<bool> = OnceLock::new();
    *WANTED.get_or_init(|| std::env::var_os("LIGHTTRAVEL_TIMES").is_some())
}

static PICTURES: Mutex<Vec<f64>> = Mutex::new(vec![]); // how long each took, in milliseconds

/// For every picture that was drawn, from when it was begun.
pub fn picture(begun: Instant) {
    if let (true, Ok(mut all)) = (wanted(), PICTURES.lock()) {
        all.push(begun.elapsed().as_secs_f64() * 1000.0);
    }
}

/// How many pictures there were since the last time, and how long they took.
pub fn pictures() {
    let mut all = PICTURES.lock().map(|mut all| std::mem::take(&mut *all)).unwrap_or_default();
    all.sort_by(f64::total_cmp);
    if let (true, Some(most)) = (wanted(), all.last()) {
        let at = |share: f64| all[(all.len() as f64 * share) as usize];
        eprintln!(
            "{} pictures, median {:.2} ms, 95 % under {:.2} ms, at most {most:.2} ms",
            all.len(),
            at(0.5),
            at(0.95)
        );
    }
}

pub fn done(what: &str) {
    if !wanted() {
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
