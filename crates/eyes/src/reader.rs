// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The controls in a window, through the interface that Windows has for screen readers: their names and places, and
//! pressing them. From uia.py.
//!
//! A press that way needs no mouse, no keyboard and no focus. It works in the apps that ignore a click sent as a message,
//! such as the ones that come with Windows 11.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use lightsuit_windows::{Area, Window};
use windows::Win32::Foundation::RECT;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Accessibility::*;
use windows::core::{BSTR, Error, Interface, Result as Done};

use crate::Control;
use crate::desk::is_ours;
use crate::win::{count_in_pixels, handle, keep_com};
use crate::words::{meant, split};

const ANSWER: Duration = Duration::from_secs(4);
const PATIENCE_MS: u32 = 600; // of Windows with an app, for each question
const NOT_OURS: &str = "Lightsuit's own window is for the person alone.";
const UNSURE: &str =
    "The app did not answer in time, so it is not certain whether that worked. Look again before you repeat it.";

fn kind_of(id: UIA_CONTROLTYPE_ID) -> &'static str {
    match id.0 {
        50000 | 50031 => "button",
        50002 => "checkbox",
        50003 => "dropdown",
        50004 => "field",
        50005 => "link",
        50007 | 50024 => "item",
        50011 => "menu",
        50013 => "option",
        50019 => "tab",
        _ => "",
    }
}

const KINDS: [i32; 11] = [50000, 50002, 50003, 50004, 50005, 50007, 50011, 50013, 50019, 50024, 50031];

/// What a control can do.
#[derive(Clone, Copy, PartialEq)]
enum Does {
    Invoke,
    Toggle,
    Expand,
    Select,
}

/// What one click means for each kind of control. A double click opens an item instead.
fn clicks(kind: &str) -> &'static [Does] {
    match kind {
        "button" => &[Does::Invoke, Does::Toggle, Does::Expand],
        "link" => &[Does::Invoke],
        "menu" => &[Does::Invoke, Does::Expand],
        "checkbox" => &[Does::Toggle, Does::Invoke],
        "option" | "tab" => &[Does::Select, Does::Invoke],
        "item" => &[Does::Select],
        "dropdown" => &[Does::Expand],
        _ => &[],
    }
}

type Job = Box<dyn FnOnce(&Done<Asker>) + Send>;

/// Asks an app what is in its window, on a thread of its own, so that an app that hangs holds nobody up.
pub struct Reader {
    jobs: Mutex<Sender<Job>>,
    reading: Arc<AtomicBool>,
}

/// Why there is no answer.
enum No {
    /// The control went away, or does not do that after all. So nothing has happened.
    Not,
    /// The app did not come back in time, and may have done it all the same.
    Perhaps,
}

impl From<Error> for No {
    fn from(_: Error) -> No {
        No::Not
    }
}

/// For what must not be done twice, because that can do harm.
fn once(done: Done<()>) -> Result<(), No> {
    done.map_err(|why| if why.code().0 as u32 == UIA_E_TIMEOUT { No::Perhaps } else { No::Not })
}

impl Default for Reader {
    fn default() -> Self {
        Self::new()
    }
}

impl Reader {
    pub fn new() -> Reader {
        let (jobs, next) = channel::<Job>();
        let work = move || {
            keep_com();
            count_in_pixels();
            let asker = Asker::new();
            next.iter().for_each(|job| job(&asker));
        };
        _ = thread::Builder::new().name("lightsuit-uia".into()).spawn(work);
        Reader { jobs: Mutex::new(jobs), reading: Arc::default() }
    }

    /// What does not begin in time is never done later, when nobody expects it any more.
    fn ask<T: Send + 'static>(
        &self,
        limit: Duration,
        what: impl FnOnce(&Asker) -> Result<T, No> + Send + 'static,
    ) -> Result<T, No> {
        let ((tell, told), taken) = (channel(), Arc::new(AtomicBool::new(false)));
        let mine = taken.clone();
        let job = move |asker: &Done<Asker>| {
            if !mine.swap(true, Ordering::AcqRel) {
                _ = tell.send(asker.as_ref().map_err(|_| No::Not).and_then(what));
            }
        };
        _ = self.jobs.lock().unwrap_or_else(PoisonError::into_inner).send(Box::new(job));
        match told.recv_timeout(limit) {
            Ok(answer) => answer,
            Err(RecvTimeoutError::Timeout) if taken.swap(true, Ordering::AcqRel) => {
                told.try_recv().unwrap_or(Err(No::Perhaps))
            }
            Err(_) => Err(No::Not),
        }
    }

    /// Empty for a window that is slow or tells nothing. Its pixels still can be read.
    pub fn controls(&self, window: Window, limit: Duration) -> Vec<Control> {
        if !window.is_some() || self.reading.load(Ordering::Acquire) {
            return Vec::new(); // the last one is still at it
        }
        let reading = self.reading.clone();
        let read = self.ask(limit, move |asker| {
            reading.store(true, Ordering::Release);
            let found = asker.read(window);
            reading.store(false, Ordering::Release);
            Ok(found?)
        });
        read.unwrap_or_default()
    }

    /// Does what a click there would do, and says which kind of control it was.
    ///
    /// Nothing is pressed for a field, because write() fills it without a click. An empty answer means that this place
    /// needs a real mouse. With heard, that includes the boxes that change this way without telling an app that listens
    /// for the click. An error means that a real mouse must not try it, either.
    pub fn press(&self, window: Window, x: i32, y: i32, double: bool, heard: bool) -> Result<String, String> {
        self.act(window, move |asker| asker.press(window, x, y, double, heard))
    }

    /// The names of the tabs in a browser or another app, without any that belong to a page.
    pub fn tabs(&self, window: Window) -> Result<Vec<String>, String> {
        let names = move |asker: &Asker| Ok(asker.tabs(window)?.into_iter().map(|(name, _)| name).collect());
        Ok(self.ask(ANSWER, names).unwrap_or_default())
    }

    /// Turns to the tab that this title means: "turned", or "there" when it showed already.
    pub fn choose(&self, window: Window, title: &str) -> Result<String, String> {
        if is_ours(window) {
            return Err(NOT_OURS.into());
        }
        let title = title.to_owned();
        Ok(self.ask(ANSWER, move |asker| Ok(asker.choose(window, &title)?)).unwrap_or_default())
    }

    /// Adds text to the field there. False when it has to be typed.
    pub fn write(&self, window: Window, x: i32, y: i32, text: &str) -> Result<bool, String> {
        let text = text.to_owned();
        self.act(window, move |asker| asker.write(window, x, y, &text))
    }

    /// Does what must not be done twice. An AI must never be able to press Allow.
    fn act<T: Default + Send + 'static>(
        &self,
        window: Window,
        what: impl FnOnce(&Asker) -> Result<T, No> + Send + 'static,
    ) -> Result<T, String> {
        if is_ours(window) {
            return Err(NOT_OURS.into());
        }
        match self.ask(ANSWER, what) {
            Ok(answer) => Ok(answer),
            Err(No::Not) => Ok(T::default()),
            Err(No::Perhaps) => Err(UNSURE.into()),
        }
    }
}

/// Lives on the thread of the reader.
struct Asker {
    uia: IUIAutomation,
    values: IUIAutomationCacheRequest, // without the control itself, which is much faster
    live: IUIAutomationCacheRequest,
    wanted: IUIAutomationCondition,
    tabs_or_pages: IUIAutomationCondition,
}

impl Asker {
    fn new() -> Done<Asker> {
        // Safe, like all calls in here: Windows counts who uses these objects.
        unsafe {
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            let how: IUIAutomation2 = uia.cast()?;
            how.SetConnectionTimeout(PATIENCE_MS)?;
            how.SetTransactionTimeout(PATIENCE_MS)?;
            how.SetAutoSetFocus(false)?; // otherwise every press brings its app to the front
            let cache = |mode| {
                let cache = uia.CreateCacheRequest()?;
                for what in [
                    UIA_NamePropertyId,
                    UIA_ControlTypePropertyId,
                    UIA_BoundingRectanglePropertyId,
                    UIA_IsEnabledPropertyId,
                ] {
                    cache.AddProperty(what)?;
                }
                cache.SetAutomationElementMode(mode)?;
                Done::Ok(cache)
            };
            let one_of = |kinds: &[i32]| {
                let is = |kind: &i32| uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &(*kind).into()).map(Some);
                uia.CreateOrConditionFromNativeArray(&kinds.iter().map(is).collect::<Done<Vec<_>>>()?)
            };
            let in_view = uia.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &false.into())?;
            Ok(Asker {
                values: cache(AutomationElementMode_None)?,
                live: cache(AutomationElementMode_Full)?,
                wanted: uia.CreateAndCondition(&in_view, &one_of(&KINDS)?)?,
                tabs_or_pages: one_of(&[UIA_TabItemControlTypeId.0, UIA_DocumentControlTypeId.0])?,
                uia,
            })
        }
    }

    fn find(
        &self,
        window: Window,
        cache: &IUIAutomationCacheRequest,
        wanted: &IUIAutomationCondition,
        most: i32,
    ) -> Done<Vec<IUIAutomationElement>> {
        unsafe {
            let root = self.uia.ElementFromHandle(handle(window))?;
            let found = root.FindAllBuildCache(TreeScope_Descendants, wanted, cache)?;
            (0..found.Length()?.min(most)).map(|i| found.GetElement(i)).collect()
        }
    }

    fn read(&self, window: Window) -> Done<Vec<Control>> {
        let mut controls = Vec::new();
        for element in self.find(window, &self.values, &self.wanted, 400)? {
            let (kind, area) = (kind_of(unsafe { element.CachedControlType()? }), place_of(&element)?);
            let name = name_of(&element)?;
            let seen = area.width() > 3 && area.height() > 3;
            if unsafe { element.CachedIsEnabled()? }.as_bool() && seen && !(name.is_empty() && kind != "field") {
                controls.push(Control { kind, name: name.chars().take(80).collect(), area });
            }
        }
        Ok(controls)
    }

    /// The tabs by their names.
    fn tabs(&self, window: Window) -> Done<Vec<(String, IUIAutomationElement)>> {
        let (mut tabs, mut pages) = (Vec::new(), Vec::new());
        for element in self.find(window, &self.live, &self.tabs_or_pages, 1000)? {
            let area = place_of(&element)?;
            if unsafe { element.CachedControlType()? } == UIA_DocumentControlTypeId {
                pages.push(area);
                continue;
            }
            let middle = |a: i32, b: i32| f64::from((a + b).div_euclid(2));
            let (x, y) = (middle(area.left, area.right), middle(area.top, area.bottom));
            // A page can have tabs of its own. One that is scrolled away has no place.
            if area.width() <= 0 || !pages.iter().any(|page| page.holds(x, y)) {
                tabs.push((name_of(&element)?, element));
            }
        }
        Ok(tabs)
    }

    fn choose(&self, window: Window, title: &str) -> Done<String> {
        let (names, tabs): (Vec<String>, Vec<IUIAutomationElement>) = self.tabs(window)?.into_iter().unzip();
        let Some(i) = meant(title, &names) else { return Ok(String::new()) };
        unsafe {
            let able = tabs[i].GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId);
            let Ok(able) = able else { return Ok(String::new()) };
            if able.CurrentIsSelected()?.as_bool() {
                return Ok("there".into());
            }
            able.Select()?;
        }
        Ok("turned".into())
    }

    /// The smallest control that holds this place, and its kind.
    fn at(&self, window: Window, x: i32, y: i32) -> Done<Option<(IUIAutomationElement, &'static str)>> {
        let mut best: Option<(i64, _, _)> = None;
        for element in self.find(window, &self.live, &self.wanted, i32::MAX)? {
            let area = place_of(&element)?;
            let size = i64::from(area.width()) * i64::from(area.height());
            let smaller = best.as_ref().is_none_or(|(least, ..)| size < *least);
            if smaller && area.holds(x.into(), y.into()) && unsafe { element.CachedIsEnabled()? }.as_bool() {
                let kind = kind_of(unsafe { element.CachedControlType()? });
                best = Some((size, element, kind));
            }
        }
        Ok(best.map(|(_, element, kind)| (element, kind)))
    }

    fn press(&self, window: Window, x: i32, y: i32, double: bool, heard: bool) -> Result<String, No> {
        let Some((element, kind)) = self.at(window, x, y)? else { return Ok(String::new()) };
        if kind == "field" {
            return Ok(kind.into());
        }
        let opens = double && kind == "item";
        for does in if opens { &[Does::Invoke] } else { clicks(kind) } {
            let Some(act) = able(&element, *does) else { continue };
            if heard && is_silent(&element, kind, *does)? {
                return Ok(String::new());
            }
            once(act())?;
            if double && !opens {
                once(act())?;
            }
            return Ok(kind.into());
        }
        Ok(String::new())
    }

    fn write(&self, window: Window, x: i32, y: i32, text: &str) -> Result<bool, No> {
        let Some((element, "field")) = self.at(window, x, y)? else { return Ok(false) };
        unsafe {
            let Ok(able) = element.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) else {
                return Ok(false);
            };
            if able.CurrentIsReadOnly()?.as_bool() {
                return Ok(false);
            }
            let whole = [&*able.CurrentValue()?, &*BSTR::from(text)].concat();
            once(able.SetValue(&BSTR::from_wide(&whole)))?;
        }
        Ok(true)
    }
}

type Act = Box<dyn Fn() -> Done<()>>;

/// How a control does that, or nothing if it cannot.
fn able(element: &IUIAutomationElement, does: Does) -> Option<Act> {
    unsafe {
        Some(match does {
            Does::Invoke => {
                let able: IUIAutomationInvokePattern = element.GetCurrentPatternAs(UIA_InvokePatternId).ok()?;
                Box::new(move || able.Invoke())
            }
            Does::Toggle => {
                let able: IUIAutomationTogglePattern = element.GetCurrentPatternAs(UIA_TogglePatternId).ok()?;
                Box::new(move || able.Toggle())
            }
            Does::Select => {
                let able: IUIAutomationSelectionItemPattern =
                    element.GetCurrentPatternAs(UIA_SelectionItemPatternId).ok()?;
                Box::new(move || able.Select())
            }
            Does::Expand => {
                let able: IUIAutomationExpandCollapsePattern =
                    element.GetCurrentPatternAs(UIA_ExpandCollapsePatternId).ok()?;
                let open = able.CurrentExpandCollapseState().map(|state| state != ExpandCollapseState_Collapsed);
                // A click on something open closes it.
                Box::new(move || if open.clone()? { able.Collapse() } else { able.Expand() })
            }
        })
    }
}

/// Whether the control would change without the click that its app may be listening for.
fn is_silent(element: &IUIAutomationElement, kind: &str, does: Does) -> Done<bool> {
    if does == Does::Toggle {
        return Ok(unsafe { element.CurrentClassName()? } != "ToggleSwitch"); // its apps listen for the change
    }
    Ok(kind == "option" && does == Does::Select)
}

fn place_of(element: &IUIAutomationElement) -> Done<Area> {
    let RECT { left, top, right, bottom } = unsafe { element.CachedBoundingRectangle()? };
    Ok(Area { left, top, right, bottom })
}

/// With one space between two words.
fn name_of(element: &IUIAutomationElement) -> Done<String> {
    let name = String::from_utf16_lossy(&unsafe { element.CachedName()? });
    Ok(split(&name).collect::<Vec<_>>().join(" "))
}
