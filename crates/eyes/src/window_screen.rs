// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The picture of one window, also while other windows cover it.
//!
//! Windows hands over a new picture each time the window draws, with its open menus and lists in it. No other window can
//! ever be part of it. So an AI that works beside the person sees the window it works in, and nothing of theirs.
//!
//! Not every version of Windows does that for dialogs and menus. Those are printed (printer.rs).

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::sleep;
use std::time::Duration;
use std::{mem, slice};

use lighttravel_sight::Image;
use lighttravel_windows::{Area, Window, app_inside, frame_of, menus_of, title_of, why_unseen};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Graphics::Capture::{
    Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromWindow};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::WinRT::Direct3D11::IDirect3DDxgiInterfaceAccess;
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::core::{Error, IInspectable, Interface, Result as Done, factory};

use crate::gpu::{Gpu, gpu};
use crate::printer::{print_parts, print_window};
use crate::scale::{copy_of, pixels_of};
use crate::shot::{Looks, Shot};
use crate::win::{count_in_pixels, handle};
use crate::{Part, Unseen, now};

const FIRST_PICTURE_S: f64 = 1.0; // a window that has just opened may take a moment to draw
const WAKES_S: f64 = 0.8; // and so may a page that was asleep
const PRINT_AGAIN_S: f64 = 0.015; // printing keeps the other program busy, so not more often
const PIXELS: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;

/// From any thread.
pub struct WindowScreen {
    window: Window,
    eye: Arc<Eye>,
}

/// What it shares with the thread of Windows that brings the pictures.
struct Eye {
    now: Mutex<Now>,
    news: Condvar,
}

struct Now {
    title: String,
    inside: Window, // the app in a frame of Windows
    beside: bool,   // the screen, where Windows gives us its first picture and no other one after that
    closed: bool,
    recording: Option<Recording>,
    turn: u64,                   // which recording that is, because an old one may still have something to say
    prints: bool,                // Windows does not record this window
    printed: Option<Arc<Image>>, // so this is its picture
    print_at: f64,
    untouched: bool, // since it was printed for the first time, nobody has done anything to the window
    first: bool,     // there is a picture
    size: (usize, usize),
    needs: SizeInt32, // the window in its last picture, which may have had no room for all of it
    frames: u64,      // so many pictures until now
    when: f64,        // and when the last one was drawn
    read: u64,        // which of them the last shot is
    last: Option<Shot>,
}

impl WindowScreen {
    pub fn new(window: Window) -> Result<WindowScreen, Unseen> {
        count_in_pixels();
        let now = Now {
            title: title_of(window),
            inside: app_inside(window),
            beside: is_beside(window),
            closed: false,
            recording: None,
            turn: 0,
            prints: false,
            printed: None,
            print_at: 0.0,
            untouched: false,
            first: false,
            size: (0, 0),
            needs: SizeInt32::default(),
            frames: 0,
            when: 0.0,
            read: 0,
            last: None,
        };
        let screen = WindowScreen { window, eye: Arc::new(Eye { now: Mutex::new(now), news: Condvar::new() }) };
        screen.check()?;
        screen.open()?;
        Ok(screen)
    }

    pub fn window(&self) -> Window {
        self.window
    }

    pub fn title(&self) -> String {
        self.eye.now().title.clone()
    }

    /// So many recordings until now.
    #[cfg(test)]
    pub fn turn(&self) -> u64 {
        self.eye.now().turn
    }

    #[cfg(test)]
    pub fn is_recorded(&self) -> bool {
        self.eye.now().recording.is_some()
    }

    fn open(&self) -> Result<(), Unseen> {
        let mut now = self.eye.now();
        if now.closed {
            return Err(now.stopped());
        }
        now.turn += 1;
        let begin = || Recording::of(self.window, &self.eye, now.turn, now.needs).ok();
        let recording = if now.beside { None } else { begin() };
        let session = recording.map(|recording| {
            let session = recording.session.clone();
            now.recording = Some(recording); // before it begins, or the first picture would find nobody
            session
        });
        now.prints = false;
        drop(now);
        if session.is_some_and(|session| session.StartCapture().is_ok()) {
            return Ok(());
        }
        self.end(); // it is a dialog, in many versions of Windows. Those have to be printed
        self.eye.now().prints = true;
        self.print(FIRST_PICTURE_S)?;
        self.eye.now().untouched = true;
        Ok(())
    }

    /// Does what arrived() does with a picture from Windows, for a window that has to be asked.
    fn print(&self, patience: f64) -> Result<(), Unseen> {
        let end = now() + patience;
        let picture = loop {
            if let Some(picture) = print_window(self.window) {
                break picture;
            }
            self.check()?;
            if now() >= end {
                return Err(Unseen::new(format!("Windows does not show “{}” to other apps.", self.title())));
            }
            sleep(Duration::from_millis(30));
        };
        let (when, mut now) = (now(), self.eye.now());
        if now.closed {
            return Err(now.stopped());
        }
        (now.print_at, now.untouched) = (when + PRINT_AGAIN_S, false);
        if !now.printed.as_ref().is_some_and(|old| old.view().rows().eq(picture.view().rows())) {
            now.size = (picture.width, picture.height);
            now.printed = Some(Arc::new(picture));
            now.when = when;
            now.frames += 1;
        }
        now.first = true;
        Ok(())
    }

    /// Does what may wake the window up. When it did, waits for the first thing it draws.
    pub fn wake(&self, action: &mut dyn FnMut() -> bool) -> bool {
        if self.eye.now().prints {
            let woke = action();
            self.eye.now().untouched &= !woke;
            return woke;
        }
        let seen = self.eye.wait(0.15, |now| now.first).frames; // what it drew before it fell asleep
        let end = now() + WAKES_S;
        if !action() {
            return false;
        }
        drop(self.eye.wait(end - now(), |now| now.frames != seen));
        true
    }

    /// The window as it is now, and where it is on the screen.
    pub fn grab(&self) -> Result<Shot, Unseen> {
        count_in_pixels();
        self.check()?;
        let old = {
            let mut now = self.eye.now();
            // Whoever looks for the first time has just printed it, to find out whether that works.
            let new = std::mem::take(&mut now.untouched) && crate::now() < now.print_at;
            now.prints && !new
        };
        if old {
            self.print(0.3)?;
        }
        let mut now = self.eye.wait(FIRST_PICTURE_S, |now| now.first || now.closed);
        if now.closed {
            return Err(now.stopped());
        }
        if !now.first {
            return Err(Unseen::new(format!("“{}” has not drawn anything yet.", now.title)));
        }
        let Area { left, top, .. } = frame_of(self.window);
        let shot = match now.last.take() {
            Some(last) if now.read == now.frames => Shot { left, top, at: crate::now(), ..last },
            _ => match &now.printed {
                Some(printed) => Shot::of(printed.clone(), left, top),
                None => Shot::of(Arc::new(now.part((0, 0, now.size.0, now.size.1))?), left, top),
            },
        };
        now.read = now.frames;
        now.last = Some(shot.clone());
        let printed = now.prints; // and its menus with it
        drop(now);
        if printed || menus_of(self.window).is_empty() {
            return Ok(shot);
        }
        let mut pixels = pixels_of(shot.view());
        let place = Area { left, top, right: left + shot.width() as i32, bottom: top + shot.height() as i32 };
        print_parts(self.window, &mut pixels, place);
        let image = Image::new(pixels.into_flattened(), shot.width(), shot.height());
        Ok(Shot { at: shot.at, ..Shot::new(image, left, top) })
    }

    /// That part, if the window has drawn since the picture with this number, with when it was drawn and its number.
    pub fn watch(&self, part: Part, seen: u64) -> Result<Option<(Image, f64, u64)>, Unseen> {
        let (prints, print_at) = {
            let now = self.eye.now();
            (now.prints, now.print_at)
        };
        if prints {
            sleep(Duration::from_secs_f64((print_at - now()).max(0.0)));
            self.print(0.3)?;
        }
        let now = self.eye.now();
        if now.closed {
            return Err(now.stopped());
        }
        if now.frames == seen || !now.first {
            drop(now);
            self.check()?;
            return Ok(None);
        }
        if part.2 > now.size.0 || part.3 > now.size.1 {
            let smaller = Unseen::new(format!("“{}” has become smaller.", now.title));
            drop(now);
            return self.check().and(Err(smaller)); // the last picture of a window that closes can be smaller, too
        }
        Ok(Some((now.part(part)?, now.when, now.frames)))
    }

    /// Whether it is still there, what it is called now, and whether an app has moved into it.
    fn check(&self) -> Result<(), Unseen> {
        let why = why_unseen(self.window);
        let (title, inside, beside) = (title_of(self.window), app_inside(self.window), is_beside(self.window));
        let mut now = self.eye.now();
        if !why.is_empty() {
            return Err(Unseen::new(format!("“{}” {why}.", now.title)));
        }
        if !title.is_empty() {
            now.title = title;
        }
        // A new recording begins with a picture of all of the window, whether or not that one draws once more.
        let over = now.recording.as_ref().is_some_and(|recording| recording.outgrown || recording.gpu.is_lost());
        if (inside, beside) == (now.inside, now.beside) && !over {
            return Ok(());
        }
        (now.inside, now.beside) = (inside, beside); // what was recorded until now stays a frame with a start picture
        drop(now);
        self.end();
        self.open()
    }

    pub fn close(&self) {
        self.eye.now().closed = true;
        self.end();
        self.eye.news.notify_all();
    }

    fn end(&self) {
        let mut now = self.eye.now();
        now.turn += 1; // from here on, nobody listens to it any more
        now.first = false;
        now.printed = None;
        let recording = now.recording.take();
        drop(now);
        drop(recording); // only now, because a thread of Windows may be waiting for the lock, and this for that thread
    }
}

/// Whether nothing of it is on any screen.
fn is_beside(window: Window) -> bool {
    // Safe: this only looks something up.
    unsafe { MonitorFromWindow(handle(window), MONITOR_DEFAULTTONULL) }.is_invalid()
}

impl Drop for WindowScreen {
    fn drop(&mut self) {
        self.close();
    }
}

impl Looks for WindowScreen {
    fn grab(&self) -> Result<Shot, Unseen> {
        self.grab()
    }
}

impl Eye {
    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Until this is so, or the time is up.
    fn wait(&self, seconds: f64, enough: impl Fn(&Now) -> bool) -> MutexGuard<'_, Now> {
        let time = Duration::from_secs_f64(seconds.max(0.0));
        let waited = self.news.wait_timeout_while(self.now(), time, |now| !enough(now));
        waited.unwrap_or_else(PoisonError::into_inner).0
    }

    /// Keeps a copy of the newest picture on the graphics card. Runs on a thread of Windows.
    fn arrived(&self, turn: u64) {
        let now = &mut *self.now();
        let Some(recording) = now.recording.as_mut().filter(|_| now.turn == turn) else { return };
        while let Some(kept) = recording.next() {
            let Ok((needs, when)) = kept else { continue }; // the next one will do
            let part = |all: i32, room: u32| all.clamp(0, room as i32) as usize;
            now.size = (part(needs.Width, recording.room.0), part(needs.Height, recording.room.1));
            (now.needs, now.when, now.first) = (needs, when, true);
            now.frames += 1;
        }
        self.news.notify_all();
    }
}

impl Now {
    fn stopped(&self) -> Unseen {
        Unseen::new(format!("LightTravel has stopped looking at “{}”.", self.title))
    }

    fn part(&self, part: Part) -> Result<Image, Unseen> {
        let (left, top, right, bottom) = part;
        if let Some(printed) = &self.printed {
            return Ok(copy_of(printed.view().part(left, top, right, bottom)));
        }
        let copied = self.recording.as_ref().and_then(|recording| recording.part(part).ok());
        copied.ok_or_else(|| self.stopped())
    }
}

/// A window that Windows records, and its newest picture on the graphics card.
struct Recording {
    gpu: Arc<Gpu>,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    copy: Option<ID3D11Texture2D>,
    room: (u32, u32), // in the copy, and in the pictures that Windows makes for us
    outgrown: bool,   // because the window is larger than that now
}

#[cfg(test)]
thread_local! {
    /// Many versions of Windows do not record dialogs. With this, none does, so that the tests run on all of them.
    pub static REFUSES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl Recording {
    /// It has not begun yet.
    fn of(window: Window, eye: &Arc<Eye>, turn: u64, needs: SizeInt32) -> Done<Recording> {
        #[cfg(test)]
        if REFUSES.get() {
            return Err(Error::empty());
        }
        let gpu = gpu()?;
        let items = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem = unsafe { items.CreateForWindow(handle(window))? };
        let size = item.Size()?;
        let room = SizeInt32 { Width: size.Width.max(needs.Width), Height: size.Height.max(needs.Height) };
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&gpu.winrt, PIXELS, 2, room)?;
        let eye = Arc::downgrade(eye);
        let arrived = move || eye.upgrade().iter().for_each(|eye| eye.arrived(turn));
        pool.FrameArrived(&TypedEventHandler::<_, IInspectable>::new(move |_, _| {
            arrived();
            Ok(())
        }))?;
        let session = pool.CreateCaptureSession(&item)?;
        // Newer versions of Windows have more of these settings. An error means that this one does not.
        _ = session.SetIsCursorCaptureEnabled(false); // the person's pointer in the picture
        _ = session.SetIsBorderRequired(false); // a yellow border on the screen
        // Never IncludeSecondaryWindows. Windows 11 24H2 leaves the open menus out all the same, and lets other windows in
        // that open above this one.
        _ = session.SetMinUpdateInterval(TimeSpan { duration: 10_000 }); // up to 1,000 pictures a second
        Ok(Recording { gpu, pool, session, copy: None, room: (0, 0), outgrown: false })
    }

    /// Copies the next picture that Windows has for us. Says how large the window was, and when it was drawn.
    fn next(&mut self) -> Option<Done<(SizeInt32, f64)>> {
        let gpu = self.gpu.clone();
        gpu.with(|context| {
            let frame = self.pool.TryGetNextFrame().ok()?;
            let kept = self.keep(&frame, context);
            _ = frame.Close();
            Some(kept)
        })
    }

    fn keep(&mut self, frame: &Direct3D11CaptureFrame, context: &ID3D11DeviceContext) -> Done<(SizeInt32, f64)> {
        let (whole, when) = (frame.ContentSize()?, frame.SystemRelativeTime()?);
        let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        let mut like = D3D11_TEXTURE2D_DESC::default();
        // Safe: the copy has the same size and the same kind of pixels.
        unsafe {
            let picture: ID3D11Texture2D = access.GetInterface()?;
            picture.GetDesc(&mut like);
            if self.room != (like.Width, like.Height) {
                self.copy = Some(self.for_us(like.Width, like.Height)?);
                self.room = (like.Width, like.Height);
            }
            context.CopyResource(self.copy.as_ref().ok_or_else(Error::empty)?, &picture);
        }
        self.outgrown = whole.Width > self.room.0 as i32 || whole.Height > self.room.1 as i32;
        // Windows can name the moment at which the screen is going to show it.
        Ok((whole, since_began(when).min(now())))
    }

    /// Room for a picture that the processor can read.
    fn for_us(&self, width: u32, height: u32) -> Done<ID3D11Texture2D> {
        let how = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_STAGING,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..Default::default()
        };
        let mut texture = None;
        unsafe { self.gpu.device.CreateTexture2D(&how, None, Some(&mut texture))? };
        texture.ok_or_else(Error::empty)
    }

    /// Has to lie within the picture.
    fn part(&self, (left, top, right, bottom): Part) -> Done<Image> {
        let copy = self.copy.as_ref().ok_or_else(Error::empty)?;
        let (wide, high) = (right.saturating_sub(left), bottom.saturating_sub(top));
        let mut pixels = Vec::with_capacity(wide * high * 4);
        self.gpu.with(|context| {
            let mut view = D3D11_MAPPED_SUBRESOURCE::default();
            // Safe: until Unmap, there are as many rows as the copy is high, each so many bytes after the last one.
            unsafe {
                context.Map(copy, 0, D3D11_MAP_READ, 0, Some(&mut view))?;
                for y in top..bottom {
                    let row = view.pData.cast::<u8>().add(y * view.RowPitch as usize + left * 4);
                    pixels.extend_from_slice(slice::from_raw_parts(row, wide * 4));
                }
                context.Unmap(copy, 0);
            }
            Ok(Image::new(mem::take(&mut pixels), wide, high))
        })
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        _ = self.session.Close();
        _ = self.pool.Close();
    }
}

/// A time of Windows, which counts since the computer was started, on our clock.
fn since_began(time: TimeSpan) -> f64 {
    let (mut ticks, mut each) = (0, 1);
    // Safe: these calls only look things up.
    unsafe {
        _ = QueryPerformanceCounter(&mut ticks);
        _ = QueryPerformanceFrequency(&mut each);
    }
    now() - (ticks as f64 / each as f64 - time.duration as f64 / 1e7)
}
