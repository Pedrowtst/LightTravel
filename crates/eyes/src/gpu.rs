// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The graphics card that shows the screen, for whatever Windows records.

use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use windows::Graphics::Capture::GraphicsCaptureSession;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_UNKNOWN, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter, IDXGIDevice, IDXGIFactory1};
use windows::Win32::System::WinRT::Direct3D11::CreateDirect3D11DeviceFromDXGIDevice;
use windows::core::{Interface, Result};

use crate::win::{count_in_pixels, keep_com};

/// What every window's recording needs. Making it takes a moment, so it is kept.
pub struct Gpu {
    pub device: ID3D11Device,
    pub winrt: IDirect3DDevice,          // the same, as Windows wants it for recording
    context: Mutex<ID3D11DeviceContext>, // serves one thread at a time
}

// Safe: a card can be used from any thread, except for its context, which only one at a time gets to see.
unsafe impl Send for Gpu {}
unsafe impl Sync for Gpu {}

impl Gpu {
    /// Only ever the card that shows the screen. Left to choose, Windows may wake up another one, which takes two seconds
    /// and is for games. So without it the processor draws.
    fn new() -> Result<Gpu> {
        keep_com();
        count_in_pixels();
        let (device, context) =
            that_shows_the_screen().and_then(|card| device_of(Some(&card))).or_else(|_| device_of(None))?;
        // Safe: this only wraps it.
        let winrt = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?)? }.cast()?;
        _ = GraphicsCaptureSession::IsSupported(); // loads what Windows records with
        Ok(Gpu { device, winrt, context: Mutex::new(context) })
    }

    /// Everything that the card is asked to do has to go through here.
    pub fn with<T>(&self, use_: impl FnOnce(&ID3D11DeviceContext) -> T) -> T {
        use_(&self.context.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Such as after its driver was replaced. Then everything on it has to be made again.
    pub fn is_lost(&self) -> bool {
        unsafe { self.device.GetDeviceRemovedReason() }.is_err()
    }
}

/// The one for all windows.
pub fn gpu() -> Result<Arc<Gpu>> {
    static KEPT: Mutex<Option<Arc<Gpu>>> = Mutex::new(None);
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(gpu) = kept.as_ref().filter(|gpu| !gpu.is_lost()) {
        return Ok(gpu.clone());
    }
    Ok(kept.insert(Arc::new(Gpu::new()?)).clone())
}

/// Warms up what the first picture of a window needs, on a thread that nobody waits for.
pub fn prepare() {
    _ = thread::Builder::new().name("lighttravel-prepare".into()).spawn(gpu);
}

fn device_of(card: Option<&IDXGIAdapter>) -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let kind = if card.is_some() { D3D_DRIVER_TYPE_UNKNOWN } else { D3D_DRIVER_TYPE_WARP };
    let (mut device, mut context) = (None, None);
    // Safe: Windows fills in both, or says that it could not.
    unsafe {
        D3D11CreateDevice(
            card,
            kind,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
    }
    device.zip(context).ok_or_else(windows::core::Error::empty)
}

/// The main screen is the one that begins at zero. On a laptop with two cards it often hangs on the slower one.
fn that_shows_the_screen() -> Result<IDXGIAdapter> {
    // Safe: these calls only look things up.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        for a in 0.. {
            let card = factory.EnumAdapters1(a)?; // ends with an error after the last one
            for o in 0.. {
                let Ok(output) = card.EnumOutputs(o) else { break };
                let place = output.GetDesc()?.DesktopCoordinates;
                if (place.left, place.top) == (0, 0) {
                    return card.cast();
                }
            }
        }
    }
    Err(windows::core::Error::empty())
}
