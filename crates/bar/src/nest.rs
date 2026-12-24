// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Where LightTravel lives while nobody needs it, and where its symbol flies when somebody closes it: its own button on the
//! taskbar, if the person has pinned it there, or else its icon beside the clock.

use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
use windows::core::{BSTR, Interface, w};

const PATIENCE_MS: u32 = 700; // with a taskbar that is busy

/// Asks Windows on a thread of its own, because a taskbar that hangs must not hold up the picture.
#[derive(Clone, Default)]
pub struct Nest(Arc<Mutex<Option<(f64, f64)>>>);

impl Nest {
    /// The middle of it, in pixels, as far as anybody knows.
    pub fn place(&self) -> Option<(f64, f64)> {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// icon: the window that owns the icon beside the clock.
    pub fn look(&self, icon: Option<HWND>) {
        let (found, icon) = (self.0.clone(), icon.map(|window| window.0 as usize));
        thread::spawn(move || {
            let place = button().or_else(|| beside_the_clock(HWND(icon? as *mut _)));
            if let Some(r) = place.filter(|r| r.right > r.left && r.bottom > r.top) {
                let middle = (f64::from(r.left + r.right) / 2.0, f64::from(r.top + r.bottom) / 2.0);
                *found.lock().unwrap_or_else(PoisonError::into_inner) = Some(middle);
            }
        });
    }
}

/// When the icon is hidden, that is where the arrow is that shows it.
fn beside_the_clock(window: HWND) -> Option<RECT> {
    let icon = NOTIFYICONIDENTIFIER {
        cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
        hWnd: window,
        uID: 1,
        ..Default::default()
    };
    // SAFETY: it only reads what it gets.
    unsafe { Shell_NotifyIconGetRect(&icon) }.ok()
}

/// Every button on the taskbar carries the name under which Windows knows its app.
fn button() -> Option<RECT> {
    // SAFETY: COM is there for this thread, and everything that needs it is gone before it ends.
    unsafe {
        let name = GetCurrentProcessExplicitAppUserModelID().ok()?;
        let wanted = name.to_string().map(|name| BSTR::from(format!("Appid: {name}")));
        CoTaskMemFree(Some(name.0.cast()));
        let taskbar = FindWindowW(w!("Shell_TrayWnd"), None).ok()?;
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
        let look = || {
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
            if let Ok(uia) = uia.cast::<IUIAutomation2>() {
                let _ = uia.SetConnectionTimeout(PATIENCE_MS);
                let _ = uia.SetTransactionTimeout(PATIENCE_MS);
            }
            let named = uia.CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from(wanted.ok()?)).ok()?;
            let button = uia.ElementFromHandle(taskbar).ok()?.FindFirst(TreeScope_Descendants, &named).ok()?;
            button.CurrentBoundingRectangle().ok()
        };
        let found = look();
        CoUninitialize();
        found
    }
}
