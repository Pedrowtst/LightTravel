// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The main screen: its size, the graphics card that shows it, and the desktop as it is right now.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};
use windows::Win32::System::Threading::{CreateEventW, SetEvent};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
use windows::core::{Error, Interface, Result};

use crate::area::Rect;
use crate::glass::{picture_of, texture};
use crate::times;

const RETRY: Duration = Duration::from_millis(500); // the lock screen and other prompts end the watching for a while
const LONG: u32 = 500; // milliseconds. Nothing wakes it from waiting for an image, so it looks up now and then
const OURS_FOR: Duration = Duration::from_millis(150); // until our own frame comes back as a change of the desktop

/// The main screen in pixels, and how many of them are one unit of the desktop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub width: i32,
    pub height: i32,
    pub scale: f64,
}

/// Every thread has to say so for itself. The others are told the sizes of a screen without a scale.
pub fn count_in_pixels() {
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

fn blind(why: &Error) {
    eprintln!("Lightsuit cannot see the desktop, so its glass has nothing behind it: {why}");
}

impl Screen {
    /// Only right on a thread that counts in pixels.
    pub fn main() -> Screen {
        let (mut dpi, mut same) = (96, 96);
        // Safe: these calls only look things up.
        unsafe {
            let monitor = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
            let (width, height) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            Screen { width: width.max(1), height: height.max(1), scale: dpi as f64 / 96.0 }
        }
    }

    /// The same in units of the desktop.
    pub fn units(&self) -> Rect {
        let units = |pixels: i32| (pixels as f64 / self.scale).round() as i32;
        Rect::new(0, 0, units(self.width), units(self.height))
    }
}

/// The graphics card that shows the screen. On a laptop with two it is often the slower one.
pub struct Card {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    output: Option<(IDXGIAdapter1, IDXGIOutput1)>, // nothing when there is no way to see the desktop
}

impl Card {
    /// Naming the card saves up to two seconds: else Windows may wake up another one for it.
    pub fn of(screen: &Screen) -> Result<Card> {
        let output = find_output(screen).inspect_err(blind).ok();
        times::done("found the graphics card");
        let adapter = output.as_ref().and_then(|(adapter, _)| adapter.cast::<IDXGIAdapter>().ok());
        let named = adapter
            .is_some()
            .then(|| create(adapter.as_ref(), D3D_DRIVER_TYPE_UNKNOWN, D3D11_CREATE_DEVICE_BGRA_SUPPORT));
        if let Some(Ok((device, context))) = named {
            return Ok(Card { device, context, output });
        }
        let any = create(None, D3D_DRIVER_TYPE_HARDWARE, D3D11_CREATE_DEVICE_BGRA_SUPPORT);
        let (device, context) = any.or_else(|_| Card::drawn_by_the_processor().map(|c| (c.device, c.context)))?;
        Ok(Card { device, context, output: None })
    }

    /// Without any card, and the same on every computer.
    pub fn drawn_by_the_processor() -> Result<Card> {
        let (device, context) = create(None, D3D_DRIVER_TYPE_WARP, D3D11_CREATE_DEVICE_BGRA_SUPPORT)?;
        Ok(Card { device, context, output: None })
    }
}

fn create(
    adapter: Option<&IDXGIAdapter>,
    kind: D3D_DRIVER_TYPE,
    flags: D3D11_CREATE_DEVICE_FLAG,
) -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let (mut device, mut context) = (None, None);
    // Safe: Windows fills in both, or says that it could not.
    unsafe {
        D3D11CreateDevice(
            adapter,
            kind,
            HMODULE::default(),
            flags,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
    }
    Ok((device.unwrap(), context.unwrap()))
}

fn find_output(screen: &Screen) -> Result<(IDXGIAdapter1, IDXGIOutput1)> {
    let whole = RECT { left: 0, top: 0, right: screen.width, bottom: screen.height };
    // Safe: these calls only look things up.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        for a in 0.. {
            let adapter = factory.EnumAdapters1(a)?; // ends with an error after the last one
            for o in 0.. {
                let Ok(output) = adapter.EnumOutputs(o) else { break };
                if output.GetDesc()?.DesktopCoordinates == whole {
                    return Ok((adapter, output.cast()?));
                }
            }
        }
    }
    Err(Error::from(DXGI_ERROR_NOT_FOUND))
}

/// Something that wakes up the thread that draws.
#[derive(Clone, Copy)]
pub struct Bell(HANDLE);

// Safe: any thread may ring it, and it is never closed while the program runs.
unsafe impl Send for Bell {}
unsafe impl Sync for Bell {}

impl Bell {
    pub fn new() -> Result<Bell> {
        unsafe { CreateEventW(None, false, false, None).map(Bell) }
    }

    pub fn ring(&self) {
        let _ = unsafe { SetEvent(self.0) };
    }

    pub fn handle(&self) -> HANDLE {
        self.0
    }
}

/// Where the desktop has changed since the last look.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Seen {
    #[default]
    Nothing,
    Somewhere, // away from the glass, or only by what the glass itself has drawn
    BehindTheGlass,
}

#[derive(Default)]
struct Notes {
    wanted: bool,
    over: bool,
    ready: bool, // there has been an image since it was wanted
    seen: Seen,
    glass: Vec<RECT>,           // where the glass is
    ours: Vec<(RECT, Instant)>, // what the glass has just drawn
}

#[derive(Default)]
struct Desk {
    notes: Mutex<Notes>,
    changed: Condvar,
}

impl Desk {
    fn notes(&self) -> MutexGuard<'_, Notes> {
        self.notes.lock().unwrap_or_else(|broken| broken.into_inner())
    }
}

/// Watches the desktop from a thread with a small graphics device of its own.
///
/// Windows locks a device for as long as it waits there for the next image of the desktop. On the
/// device that draws, that would stop the drawing, and looking again and again costs power even when
/// nothing happens. The second device takes 15 ms and 2 MB, and then the waiting is free.
pub struct Watch {
    desk: Arc<Desk>,
    image: Shared,
}

impl Watch {
    /// Nothing if this desktop cannot be seen, as in some remote sessions.
    pub fn over(card: &Card, screen: &Screen, bell: Bell, wanted: bool) -> Option<Watch> {
        let (adapter, output) = card.output.clone()?;
        let image = Shared::new(&card.device, screen).inspect_err(blind).ok()?;
        let (desk, handle, screen) = (Arc::new(Desk::default()), image.handle, *screen);
        desk.notes().wanted = wanted;
        let watch = Watch { desk: desk.clone(), image };
        let work = move || {
            count_in_pixels();
            let _ = keep_watching(&desk, &adapter, &output, handle, &screen, bell).inspect_err(blind);
        };
        thread::Builder::new().name("lightsuit-desktop".into()).spawn(work).ok()?;
        Some(watch)
    }

    /// Whether anybody needs it. A game is faster while nobody does.
    pub fn want(&self, wanted: bool) {
        let mut notes = self.desk.notes();
        if notes.wanted != wanted {
            (notes.wanted, notes.ready) = (wanted, false);
            self.desk.changed.notify_all();
        }
    }

    pub fn ready(&self) -> bool {
        self.desk.notes().ready
    }

    pub fn seen(&self) -> Seen {
        self.desk.notes().seen
    }

    /// The whole desktop, to be copied by use(). What has been seen of it is old news then.
    pub fn take(&self, use_: impl FnOnce(&ID3D11Texture2D)) {
        self.desk.notes().seen = Seen::Nothing;
        self.image.with(|| use_(&self.image.picture));
    }

    /// Tells where the glass is and what it has just drawn. Windows reports that as a change of the
    /// desktop, and if it counted as one, the glass would redraw itself for ever.
    pub fn drew(&self, glass: &[RECT], drawn: Option<RECT>) {
        let mut notes = self.desk.notes();
        notes.glass.clear();
        notes.glass.extend_from_slice(glass);
        notes.ours.retain(|(_, at)| at.elapsed() < OURS_FOR);
        notes.ours.extend(drawn.map(|area| (area, Instant::now())));
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.desk.notes().over = true;
        self.desk.changed.notify_all();
    }
}

fn keep_watching(
    desk: &Desk,
    adapter: &IDXGIAdapter1,
    output: &IDXGIOutput1,
    handle: Handle,
    screen: &Screen,
    bell: Bell,
) -> Result<()> {
    let flags = D3D11_CREATE_DEVICE_SINGLETHREADED | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS;
    let (device, context) = create(Some(&adapter.cast()?), D3D_DRIVER_TYPE_UNKNOWN, flags)?;
    let image = Shared::open(&device, handle)?;
    times::done("small device to watch the desktop");
    loop {
        {
            let mut notes = desk.notes();
            while !notes.wanted && !notes.over {
                notes = desk.changed.wait(notes).unwrap_or_else(|broken| broken.into_inner());
            }
            if notes.over {
                return Ok(());
            }
        }
        let watched = unsafe { output.DuplicateOutput(&device) }
            .and_then(|source| watch(desk, &source, &context, &image, screen, bell));
        if watched.is_err() {
            let notes = desk.notes();
            let _ = desk.changed.wait_timeout_while(notes, RETRY, |notes| notes.wanted && !notes.over);
        }
    }
}

/// Until nobody wants it any more, or Windows ends it.
fn watch(
    desk: &Desk,
    source: &IDXGIOutputDuplication,
    context: &ID3D11DeviceContext,
    image: &Shared,
    screen: &Screen,
    bell: Bell,
) -> Result<()> {
    let mut first = true;
    loop {
        {
            let notes = desk.notes();
            if !notes.wanted || notes.over {
                return Ok(());
            }
        }
        let (mut info, mut frame) = Default::default();
        // Safe: the frame is let go of before the next one is asked for.
        unsafe {
            match source.AcquireNextFrame(LONG, &mut info, &mut frame) {
                Err(why) if why.code() == DXGI_ERROR_WAIT_TIMEOUT => continue,
                other => other?,
            }
            let copied = match &frame {
                // Every change of the pointer comes as a frame too, without an image.
                Some(frame) if info.LastPresentTime != 0 => {
                    copy(source, &frame.cast()?, context, image, screen, first).map(Some)
                }
                _ => Ok(None),
            };
            drop(frame);
            source.ReleaseFrame()?;
            let Some(changes) = copied? else { continue };
            let mut notes = desk.notes();
            if first {
                times::done("first image of the desktop");
            }
            let seen = if first { Seen::BehindTheGlass } else { judge(&changes, &notes) };
            (first, notes.ready) = (false, true);
            if seen > notes.seen {
                notes.seen = seen;
                if seen == Seen::BehindTheGlass {
                    bell.ring();
                }
            }
        }
    }
}

/// Copies what is new, and says where that is.
unsafe fn copy(
    source: &IDXGIOutputDuplication,
    frame: &ID3D11Texture2D,
    context: &ID3D11DeviceContext,
    image: &Shared,
    screen: &Screen,
    first: bool,
) -> Result<Vec<RECT>> {
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    unsafe { frame.GetDesc(&mut desc) };
    // A screen that is turned by 90 degrees comes unturned, and copies of another size silently do nothing.
    if (desc.Width as i32, desc.Height as i32, desc.Format) != (screen.width, screen.height, DXGI_FORMAT_B8G8R8A8_UNORM)
    {
        return Err(Error::new(DXGI_ERROR_UNSUPPORTED, "The desktop image does not match the screen"));
    }
    let whole = RECT { left: 0, top: 0, right: screen.width, bottom: screen.height };
    let (mut dirty, mut moved) = ([RECT::default(); 64], [DXGI_OUTDUPL_MOVE_RECT::default(); 64]);
    let (mut some, mut more) = (0, 0);
    let known = !first
        && unsafe {
            source.GetFrameDirtyRects(size_of_val(&dirty) as u32, dirty.as_mut_ptr(), &mut some).is_ok()
                && source.GetFrameMoveRects(size_of_val(&moved) as u32, moved.as_mut_ptr(), &mut more).is_ok()
        };
    let changes = if known {
        let dirty = dirty[..some as usize / size_of::<RECT>()].iter().copied();
        let moved = moved[..more as usize / size_of::<DXGI_OUTDUPL_MOVE_RECT>()].iter().map(|m| m.DestinationRect);
        dirty.chain(moved).collect()
    } else {
        vec![whole]
    };
    image.with(|| {
        for r in &changes {
            let part = D3D11_BOX {
                left: r.left as u32,
                top: r.top as u32,
                right: r.right as u32,
                bottom: r.bottom as u32,
                front: 0,
                back: 1,
            };
            unsafe { context.CopySubresourceRegion(&image.picture, 0, part.left, part.top, 0, frame, 0, Some(&part)) };
        }
    });
    Ok(changes)
}

fn judge(changes: &[RECT], notes: &Notes) -> Seen {
    // Windows rounds, and reports one box around everything that was drawn in one go.
    let same = |a: &RECT, b: &RECT| {
        [a.left - b.left, a.top - b.top, a.right - b.right, a.bottom - b.bottom].iter().all(|d| d.abs() <= 2)
    };
    let ours = |change: &RECT| notes.ours.iter().any(|(area, at)| same(area, change) && at.elapsed() < OURS_FOR);
    let meet = |a: &RECT, b: &RECT| a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom;
    let behind = |change: &RECT| notes.glass.iter().any(|glass| meet(glass, change));
    if changes.iter().any(|change| behind(change) && !ours(change)) { Seen::BehindTheGlass } else { Seen::Somewhere }
}

#[derive(Clone, Copy)]
struct Handle(HANDLE);

// Safe: it is only a number, which another thread turns into the same picture again.
unsafe impl Send for Handle {}

/// A picture that two graphics devices have in common, each of them only while the other leaves it alone.
struct Shared {
    picture: ID3D11Texture2D,
    lock: IDXGIKeyedMutex,
    handle: Handle,
}

impl Shared {
    fn new(device: &ID3D11Device, screen: &Screen) -> Result<Shared> {
        let both = (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32;
        let mut desc = picture_of(screen.width as u32, screen.height as u32, both);
        desc.MiscFlags = D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX.0 as u32;
        let picture = texture(device, &desc)?;
        let handle = unsafe { picture.cast::<IDXGIResource>()?.GetSharedHandle()? };
        Ok(Shared { lock: picture.cast()?, picture, handle: Handle(handle) })
    }

    fn open(device: &ID3D11Device, handle: Handle) -> Result<Shared> {
        let mut picture: Option<ID3D11Texture2D> = None;
        unsafe { device.OpenSharedResource(handle.0, &mut picture)? };
        let picture = picture.unwrap();
        Ok(Shared { lock: picture.cast()?, picture, handle })
    }

    fn with(&self, use_: impl FnOnce()) {
        // Safe: this is what AcquireSync does, but it also tells when it has given up.
        let got = unsafe { (Interface::vtable(&self.lock).AcquireSync)(Interface::as_raw(&self.lock), 0, 1000) };
        if got == S_OK {
            use_();
            let _ = unsafe { self.lock.ReleaseSync(0) };
        }
    }
}
