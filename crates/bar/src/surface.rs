// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The one picture that lies over the whole screen: the glass first, then the words on it, all drawn
//! on the graphics card and composed by Windows straight onto the desktop.

use windows::Win32::Foundation::{HANDLE, HWND, RECT};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{Interface, Result};

use crate::glass::{Glass, Helmet, target};
use crate::pen::Pen;
use crate::screen::{Bell, Card, Screen, Watch};
use crate::stage::Stage;
use crate::times;

/// What draws, whatever it draws onto.
pub struct Studio {
    pub card: Card,
    pub glass: Glass,
    pub pen: Pen,
    pub screen: Screen,
    pub watch: Option<Watch>, // without it, the desktop behind the glass is black
}

impl Studio {
    pub fn new(card: Card, screen: Screen) -> Result<Studio> {
        let side = Stage::new(screen.scale).side();
        let glass = Glass::new(&card.device, screen.width as u32, screen.height as u32, screen.scale, side)?;
        times::done("shader and textures of the glass");
        let pen = Pen::new(&card.device, screen.scale)?;
        times::done("Direct2D");
        Ok(Studio { card, glass, pen, screen, watch: None })
    }

    /// For the real screen. wanted: whether there will be something to show at once.
    pub fn on(screen: Screen, bell: Bell, wanted: bool) -> Result<Studio> {
        let card = Card::of(&screen)?;
        times::done("device that draws");
        let watch = Watch::over(&card, &screen, bell, wanted); // it can start while the rest is made
        Ok(Studio { watch, ..Studio::new(card, screen)? })
    }
}

/// What a picture of the glass needs to know.
pub struct Scene {
    pub shapes: Vec<crate::glass::Shape>,
    pub light: (f64, f64),
    pub helmet: Helmet,
    pub words: Vec<RECT>, // where there is more than glass
    pub slow: bool,       // half the frames are plenty
}

pub struct Surface {
    pub studio: Studio,
    context: ID3D11DeviceContext1,
    chain: IDXGISwapChain2,
    turn: HANDLE, // rings when Windows is ready for the next picture
    picture: ID3D11Texture2D,
    target: ID3D11RenderTargetView,
    before: [Vec<RECT>; 2], // what the last two pictures had on them
    pictures: u64,
    clears_parts: bool,
    _composition: (IDCompositionDevice, IDCompositionTarget, IDCompositionVisual),
}

impl Surface {
    pub fn over(window: HWND, studio: Studio) -> Result<Surface> {
        let device = &studio.card.device;
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: studio.screen.width as u32,
            Height: studio.screen.height as u32,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            Flags: DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32,
            ..Default::default()
        };
        // Safe, like all calls in this file: whatever Windows still needs is kept in the surface.
        unsafe {
            let dxgi: IDXGIDevice1 = device.cast()?;
            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let chain: IDXGISwapChain2 = factory.CreateSwapChainForComposition(device, &desc, None)?.cast()?;
            chain.SetMaximumFrameLatency(1)?;
            let composition: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
            let place = composition.CreateTargetForHwnd(window, true)?;
            let visual = composition.CreateVisual()?;
            visual.SetContent(&chain)?;
            place.SetRoot(&visual)?;
            composition.Commit()?;
            let picture: ID3D11Texture2D = chain.GetBuffer(0)?;
            studio.pen.take(&picture)?;
            let mut can = D3D11_FEATURE_DATA_D3D11_OPTIONS::default();
            let size = size_of_val(&can) as u32;
            let asked = device.CheckFeatureSupport(D3D11_FEATURE_D3D11_OPTIONS, (&raw mut can).cast(), size);
            Ok(Surface {
                context: studio.card.context.cast()?,
                target: target(device, &picture)?,
                picture,
                turn: chain.GetFrameLatencyWaitableObject(),
                chain,
                before: Default::default(),
                pictures: 0,
                clears_parts: asked.is_ok() && can.ClearView.as_bool(),
                _composition: (composition, place, visual),
                studio,
            })
        }
    }

    /// Wait for this before each picture.
    pub fn turn(&self) -> HANDLE {
        self.turn
    }

    /// After the pen has drawn something else.
    pub fn take_pen(&self) -> Result<()> {
        self.studio.pen.take(&self.picture)
    }

    /// Only what changes is drawn and handed to Windows, which is a fifth of the work of a whole
    /// screen. Returns where the glass is, and one box around everything that has changed.
    pub fn show(&mut self, scene: &Scene, paint: impl FnOnce(&Pen)) -> Result<(Vec<RECT>, Option<RECT>)> {
        let groups = self.studio.glass.groups(&scene.shapes);
        let glass: Vec<RECT> = groups.iter().map(|g| g.area).collect();
        let whole = RECT { left: 0, top: 0, right: self.studio.screen.width, bottom: self.studio.screen.height };
        let inside = |r: &RECT| RECT {
            left: r.left.max(0),
            top: r.top.max(0),
            right: r.right.min(whole.right),
            bottom: r.bottom.min(whole.bottom),
        };
        let words = scene.words.iter().map(inside).filter(|r| r.left < r.right && r.top < r.bottom);
        let now: Vec<RECT> = glass.iter().copied().chain(words).collect();
        let [last, older] = std::mem::take(&mut self.before);
        let mut changed: Vec<RECT> = now.iter().chain(&last).copied().collect();
        if self.pictures < 2 {
            changed = vec![whole]; // Windows wants the first ones whole
        } else if changed.is_empty() {
            self.before = [now, last];
            return Ok((glass, None));
        }
        unsafe {
            if self.pictures < 2 || !self.clears_parts {
                self.context.ClearRenderTargetView(&self.target, &[0.0; 4]);
            } else {
                // This picture is the last but one, with everything that was on it.
                let stale: Vec<RECT> = changed.iter().chain(&older).copied().collect();
                self.context.ClearView(&self.target, &[0.0; 4], Some(&stale));
            }
            self.studio.glass.draw(&self.target, &groups, scene.light, &scene.helmet);
            self.studio.pen.draw(paint)?;
            let parts = DXGI_PRESENT_PARAMETERS {
                DirtyRectsCount: if self.pictures < 2 { 0 } else { changed.len() as u32 },
                pDirtyRects: if self.pictures < 2 { std::ptr::null_mut() } else { changed.as_mut_ptr() },
                ..Default::default()
            };
            self.chain.Present1(if scene.slow { 2 } else { 1 }, DXGI_PRESENT(0), &parts).ok()?;
        }
        self.before = [now, last];
        self.pictures += 1;
        Ok((glass, Some(around(&changed))))
    }
}

fn around(areas: &[RECT]) -> RECT {
    let one = areas.iter().copied().reduce(|a, b| RECT {
        left: a.left.min(b.left),
        top: a.top.min(b.top),
        right: a.right.max(b.right),
        bottom: a.bottom.max(b.bottom),
    });
    one.unwrap_or_default()
}
