// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The little that everything here needs from Windows first.

use std::sync::Once;

use lighttravel_windows::Window;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::CoIncrementMTAUsage;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};

/// Objects of Windows die with the last thread that uses COM, unless Windows is asked to wait. With this, every thread
/// can use them, too.
pub fn keep_com() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| _ = unsafe { CoIncrementMTAUsage() });
}

/// Every thread has to say so for itself. The others are told the places of windows without the scale of the screen.
pub fn count_in_pixels() {
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

pub fn handle(window: Window) -> HWND {
    HWND(window.0 as *mut _)
}
