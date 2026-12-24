// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What people get who do not see the bar: its words, its buttons and its field, through the interface
//! that Windows has for screen readers.
//!
//! Screen readers ask at any moment and from any thread. So they read a copy that the bar keeps up to
//! date, and what they press is put into the mailbox like everything else that happens.
#![allow(non_upper_case_globals)] // which is how Windows writes its constants

use std::sync::{Arc, Mutex, MutexGuard};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};
use windows::Win32::System::Variant::{VARIANT, VT_I4};
use windows::Win32::UI::Accessibility::*;
use windows::core::{BOOL, BSTR, Error, HRESULT, IUnknown, Interface, PCWSTR, Result, implement};
use windows_core::IUnknownImpl;

use crate::area::{Area, Rect};
use crate::bar::{Bar, Control, View};
use crate::show::{Mail, Word};

const WORDS: i32 = 1; // the number of the text. Those of the controls follow it

/// One thing in the bar.
#[derive(Clone, Debug, PartialEq)]
struct Thing {
    id: i32,
    control: Option<Control>, // nothing for the words, which only can be read
    name: String,
    area: Area, // in pixels
    works: bool,
    takes_a_hand: bool,
    has_keyboard: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Told {
    things: Vec<Thing>,
    area: Area,
    hears: bool,
    text: String, // in the field
    secret: bool,
}

struct Shared {
    window: isize,
    mail: Mail,
    told: Mutex<Told>,
}

impl Shared {
    fn told(&self) -> MutexGuard<'_, Told> {
        self.told.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    fn thing(&self, id: i32) -> Result<Thing> {
        let gone = || Error::from(HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32));
        self.told().things.iter().find(|thing| thing.id == id).cloned().ok_or_else(gone)
    }
}

pub struct Access {
    shared: Arc<Shared>,
    whole: IRawElementProviderSimple,
}

impl Access {
    pub fn new(window: HWND, mail: Mail) -> Access {
        let shared = Arc::new(Shared { window: window.0 as isize, mail, told: Mutex::default() });
        Access { whole: Whole { shared: shared.clone() }.into(), shared }
    }

    /// What answers when Windows asks the window for it.
    pub fn whole(&self) -> IRawElementProviderSimple {
        self.whole.clone()
    }

    /// Writes down what there is now, and tells those who listen what has changed.
    pub fn tell(&self, bar: &Bar, seen: bool) {
        let now = if seen { copy_of(bar) } else { Told::default() };
        let before = std::mem::replace(&mut *self.shared.told(), now.clone());
        if before == now || !unsafe { UiaClientsAreListening() }.as_bool() {
            return;
        }
        let names = |told: &Told| told.things.iter().map(|t| (t.id, t.name.clone())).collect::<Vec<_>>();
        let focus = |told: &Told| told.things.iter().find(|t| t.has_keyboard).map(|t| t.id);
        // Safe: they only pass on that something has happened.
        unsafe {
            if names(&before) != names(&now) {
                let all = StructureChangeType_ChildrenInvalidated;
                let _ = UiaRaiseStructureChangedEvent(&self.whole, all, std::ptr::null_mut(), 0);
            }
            if let Some(id) = focus(&now).filter(|_| focus(&now) != focus(&before)) {
                let part: IRawElementProviderSimple = Part { shared: self.shared.clone(), id }.into();
                let _ = UiaRaiseAutomationEvent(&part, UIA_AutomationFocusChangedEventId);
            }
        }
    }
}

/// The answer to a message in which Windows asks for the provider of a window.
pub fn answer(window: HWND, w: WPARAM, l: LPARAM, whole: &IRawElementProviderSimple) -> LRESULT {
    unsafe { UiaReturnRawElementProvider(window, w, l, whole) }
}

/// Windows lets go of everything that belongs to a window once it has been told that the window ends.
pub fn leave(window: HWND) {
    unsafe { UiaReturnRawElementProvider(window, WPARAM(0), LPARAM(0), None) };
}

fn copy_of(bar: &Bar) -> Told {
    let k = bar.stage.scale;
    let pixels = |area: Rect| {
        let a = area.moved(bar.place).area();
        Area::new(a.x * k, a.y * k, a.w * k, a.h * k)
    };
    let mut things = vec![];
    let words = words_of(bar);
    if !words.is_empty() {
        let area = pixels(bar.bar);
        let (works, takes_a_hand, has_keyboard) = (true, false, false);
        things.push(Thing { id: WORDS, control: None, name: words, area, works, takes_a_hand, has_keyboard });
    }
    things.extend(bar.shown.iter().map(|button| Thing {
        id: WORDS + 1 + number_of(button.control),
        control: Some(button.control),
        name: button.name.clone(),
        area: pixels(button.area),
        works: bar.works(button.control),
        takes_a_hand: button.does.takes_a_hand(),
        has_keyboard: bar.active && bar.focus == Some(button.control),
    }));
    let secret = bar.field.secret;
    let text = if secret { String::new() } else { bar.field.text() };
    Told { things, area: pixels(bar.bar), hears: bar.hears(), text, secret }
}

/// What stands in the bar beside its buttons.
fn words_of(bar: &Bar) -> String {
    match bar.view {
        View::Busy | View::Voice | View::Done => bar.name().to_owned(),
        View::Plan => format!("{}: {}", bar.name(), bar.drive.steps.join(", ")),
        View::Trouble => bar.trouble.clone(),
        View::Paused => bar.title(),
        view if view.is_card() => format!("{} {}", bar.title(), bar.detail()).trim().to_owned(),
        _ => String::new(),
    }
}

fn number_of(control: Control) -> i32 {
    match control {
        Control::Field => 0,
        Control::Mode => 1,
        Control::Mic => 2,
        Control::Close => 3,
        Control::Stop => 4,
        Control::Allow => 5,
        Control::Always => 6,
        Control::Deny => 7,
        Control::Resume => 8,
        Control::Reveal => 9,
        Control::App(row) => 10 + row as i32,
    }
}

/// The bar itself.
#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IRawElementProviderFragmentRoot)]
struct Whole {
    shared: Arc<Shared>,
}

impl Whole_Impl {
    fn part(&self, thing: Option<&Thing>) -> Result<IRawElementProviderFragment> {
        let thing = thing.ok_or(Error::empty())?;
        Ok(Part { shared: self.shared.clone(), id: thing.id }.into())
    }
}

impl IRawElementProviderSimple_Impl for Whole_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }

    fn GetPatternProvider(&self, _: UIA_PATTERN_ID) -> Result<IUnknown> {
        Err(Error::empty())
    }

    fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let hears = if self.shared.told().hears { "The microphone is on" } else { "The microphone is off" };
        Ok(match property {
            UIA_ControlTypePropertyId => VARIANT::from(UIA_PaneControlTypeId.0),
            UIA_NamePropertyId => VARIANT::from("LightTravel desktop assistant"),
            UIA_FullDescriptionPropertyId | UIA_HelpTextPropertyId => VARIANT::from(hears),
            _ => VARIANT::default(),
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        unsafe { UiaHostProviderFromHwnd(HWND(self.shared.window as *mut _)) }
    }
}

impl IRawElementProviderFragment_Impl for Whole_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let told = self.shared.told();
        match direction {
            NavigateDirection_FirstChild => self.part(told.things.first()),
            NavigateDirection_LastChild => self.part(told.things.last()),
            _ => Err(Error::empty()), // its neighbours are other windows, which Windows knows
        }
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        Err(Error::empty()) // Windows makes one from the window
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        Ok(rect_of(&self.shared.told().area))
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Err(Error::empty())
    }

    fn SetFocus(&self) -> Result<()> {
        Ok(())
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(self.to_interface())
    }
}

impl IRawElementProviderFragmentRoot_Impl for Whole_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let told = self.shared.told();
        let there = |thing: &&Thing| {
            let a = &thing.area;
            x >= a.x && y >= a.y && x < a.right() && y < a.bottom()
        };
        self.part(told.things.iter().rev().find(there)) // the words lie under everything else
    }

    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        let told = self.shared.told();
        self.part(told.things.iter().find(|thing| thing.has_keyboard))
    }
}

/// One thing in it. It may be gone by the time that somebody asks.
#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IInvokeProvider, IValueProvider)]
struct Part {
    shared: Arc<Shared>,
    id: i32,
}

impl Part_Impl {
    fn thing(&self) -> Result<Thing> {
        self.shared.thing(self.id)
    }
}

impl IRawElementProviderSimple_Impl for Part_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }

    fn GetPatternProvider(&self, pattern: UIA_PATTERN_ID) -> Result<IUnknown> {
        match (self.thing()?.control, pattern) {
            (Some(Control::Field), UIA_ValuePatternId) => self.to_interface::<IValueProvider>().cast(),
            (Some(Control::Field) | None, _) => Err(Error::empty()),
            (Some(_), UIA_InvokePatternId) => self.to_interface::<IInvokeProvider>().cast(),
            _ => Err(Error::empty()),
        }
    }

    fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let thing = self.thing()?;
        let kind = match thing.control {
            None => UIA_TextControlTypeId,
            Some(Control::Field) => UIA_EditControlTypeId,
            Some(_) => UIA_ButtonControlTypeId,
        };
        Ok(match property {
            UIA_ControlTypePropertyId => VARIANT::from(kind.0),
            UIA_NamePropertyId => VARIANT::from(thing.name.as_str()),
            UIA_HelpTextPropertyId if thing.takes_a_hand => VARIANT::from("Go there with Tab and press Space"),
            UIA_IsEnabledPropertyId => VARIANT::from(thing.works),
            UIA_IsKeyboardFocusablePropertyId => VARIANT::from(thing.control.is_some() && thing.works),
            UIA_HasKeyboardFocusPropertyId => VARIANT::from(thing.has_keyboard),
            UIA_IsPasswordPropertyId if kind == UIA_EditControlTypeId => VARIANT::from(self.shared.told().secret),
            _ => VARIANT::default(),
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        Err(Error::empty()) // it has no window of its own
    }
}

impl IRawElementProviderFragment_Impl for Part_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let told = self.shared.told();
        let here = told.things.iter().position(|thing| thing.id == self.id);
        let there = match direction {
            NavigateDirection_Parent => return Ok(Whole { shared: self.shared.clone() }.into()),
            NavigateDirection_NextSibling => here.map(|i| i + 1),
            NavigateDirection_PreviousSibling => here.and_then(|i| i.checked_sub(1)),
            _ => None,
        };
        let thing = there.and_then(|i| told.things.get(i)).ok_or(Error::empty())?;
        Ok(Part { shared: self.shared.clone(), id: thing.id }.into())
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        let number = [UiaAppendRuntimeId as i32, self.id];
        // Safe: Windows copies the two numbers, and whoever asked lets go of the array.
        unsafe {
            let array = SafeArrayCreateVector(VT_I4, 0, 2);
            for (i, part) in (0i32..).zip(&number) {
                SafeArrayPutElement(array, &i, (&raw const *part).cast())?;
            }
            Ok(array)
        }
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        Ok(rect_of(&self.thing()?.area))
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Err(Error::empty())
    }

    fn SetFocus(&self) -> Result<()> {
        if let Some(control) = self.thing()?.control {
            self.shared.mail.send(Word::Point(control));
        }
        Ok(())
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(Whole { shared: self.shared.clone() }.into())
    }
}

impl IInvokeProvider_Impl for Part_Impl {
    fn Invoke(&self) -> Result<()> {
        if let Some(control) = self.thing()?.control {
            self.shared.mail.send(Word::Press(control));
        }
        Ok(())
    }
}

impl IValueProvider_Impl for Part_Impl {
    fn SetValue(&self, text: &PCWSTR) -> Result<()> {
        let text = unsafe { text.to_string() }.unwrap_or_default();
        self.shared.mail.send(Word::Write(text));
        Ok(())
    }

    fn Value(&self) -> Result<BSTR> {
        Ok(BSTR::from(&self.shared.told().text)) // nothing for a key
    }

    fn IsReadOnly(&self) -> Result<BOOL> {
        Ok(false.into())
    }
}

fn rect_of(area: &Area) -> UiaRect {
    UiaRect { left: area.x, top: area.y, width: area.w, height: area.h }
}
