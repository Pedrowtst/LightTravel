// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What can be pressed in a window, as Windows tells it to screen readers.

use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoIncrementMTAUsage};
use windows::Win32::UI::Accessibility::*;
use windows::core::Result;

use crate::desktop::{Area, Window};

const PATIENCE_MS: u32 = 600; // so that a window that hangs holds nobody up

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Button,
    Field,
}

#[derive(Clone, Debug)]
pub struct Control {
    pub kind: Kind,
    pub name: String,
    pub area: Area,
}

struct Reader {
    windows: IUIAutomation2,
    wanted: IUIAutomationCacheRequest,
    shown: IUIAutomationCondition,
}

/// Every thread may use what Windows makes for one of them, for as long as this program runs.
pub fn share_with_all_threads() -> Result<()> {
    // SAFETY: a promise to Windows, without anything to point to.
    unsafe { CoIncrementMTAUsage() }.map(drop)
}

impl Reader {
    fn new() -> Result<Reader> {
        // SAFETY: all of these are objects of Windows, which live as long as somebody has them.
        unsafe {
            let windows: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            windows.SetConnectionTimeout(PATIENCE_MS)?;
            windows.SetTransactionTimeout(PATIENCE_MS)?;
            let wanted = windows.CreateCacheRequest()?;
            let about = [
                UIA_NamePropertyId,
                UIA_ControlTypePropertyId,
                UIA_BoundingRectanglePropertyId,
                UIA_IsEnabledPropertyId,
            ];
            about.into_iter().try_for_each(|what| wanted.AddProperty(what))?;
            wanted.SetAutomationElementMode(AutomationElementMode_None)?; // only what it says about itself is much faster
            let shown = windows.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &false.into())?;
            Ok(Reader { windows, wanted, shown })
        }
    }

    fn controls(&self, window: Window) -> Result<Vec<Control>> {
        // SAFETY: as above, and Windows checks the handle.
        unsafe {
            let whole = self.windows.ElementFromHandle(window.handle())?;
            let found = whole.FindAllBuildCache(TreeScope_Descendants, &self.shown, &self.wanted)?;
            (0..found.Length()?)
                .map(|i| found.GetElement(i))
                .filter_map(|one| one.and_then(|one| read(&one)).transpose())
                .collect()
        }
    }
}

/// Nothing when it is neither a button nor a field that can be used.
fn read(one: &IUIAutomationElement) -> Result<Option<Control>> {
    // SAFETY: as above.
    let (kind, works, area, name) = unsafe {
        let area: Area = one.CachedBoundingRectangle()?.into();
        (one.CachedControlType()?, one.CachedIsEnabled()?.as_bool(), area, String::from_utf16_lossy(&one.CachedName()?))
    };
    let kind = match kind {
        _ if !works || area.width() <= 3 || area.height() <= 3 => return Ok(None),
        kind if kind == UIA_ButtonControlTypeId || kind == UIA_SplitButtonControlTypeId => Kind::Button,
        kind if kind == UIA_EditControlTypeId => Kind::Field,
        _ => return Ok(None),
    };
    Ok(Some(Control { kind, name: name.split_whitespace().collect::<Vec<_>>().join(" "), area }))
}

/// The buttons and fields that show in a window and can be used. None of them when it does not answer.
pub fn controls_of(window: Window) -> Vec<Control> {
    // It is never given back, because at the end of a thread or of the program nobody may be there to take it.
    thread_local!(static READER: Option<&'static Reader> = Reader::new().ok().map(|reader| &*Box::leak(Box::new(reader))));
    READER.with(|reader| reader.and_then(|reader| reader.controls(window).ok())).unwrap_or_default()
}
