// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The one picture that lies over the whole screen: the glass first, then the words on it, all drawn
//! on the graphics card and composed by Windows straight onto the desktop.

use std::cell::Cell;
use std::thread;

use windows::Win32::Foundation::{HANDLE, HWND, RECT};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{Interface, Result};

use crate::glass::{Glass, Helmet, Shape, picture_of, target, texture};
use crate::pen::Pen;
use crate::screen::{Bell, Card, Screen, Watch, count_in_pixels};
use crate::stage::Stage;
use crate::times;

/// What draws, whatever it draws onto.
pub struct Studio {
    pub card: Card,
    pub glass: Glass,
    pub pen: Pen,
    pub screen: Screen,
    pub watch: Option<Watch>, // without it, the desktop behind the glass is black
    asked_for_light: Cell<bool>,
}

impl Studio {
    pub fn new(card: Card, screen: Screen) -> Result<Studio> {
        let side = Stage::new(screen.scale).side();
        let glass = Glass::new(&card.device, screen.width as u32, screen.height as u32, screen.scale, side)?;
        times::done("shader and textures of the glass");
        let pen = Pen::new(&card.device, screen.scale)?;
        times::done("Direct2D");
        Ok(Studio { card, glass, pen, screen, watch: None, asked_for_light: Cell::new(false) })
    }

    /// For the real screen. wanted: whether there will be something to show at once.
    pub fn on(screen: Screen, bell: Bell, wanted: bool) -> Result<Studio> {
        let card = Card::of(&screen)?;
        times::done("device that draws");
        let watch = Watch::over(&card, &screen, bell, wanted); // it can start while the rest is made
        Ok(Studio { watch, ..Studio::new(card, screen)? })
    }

    /// A driver translates a shader for its chip only when it is first used. For the live light that takes
    /// 0.2 s, and for that long it would stand still on its first way. The driver keeps the result for
    /// the whole program, so another small device can do it beforehand, on a thread of its own.
    pub fn get_light_ready(&self) {
        if self.asked_for_light.replace(true) {
            return;
        }
        let screen = self.screen;
        thread::spawn(move || {
            count_in_pixels();
            let work = || -> Result<()> {
                let card = Card::of(&screen)?;
                let glass = Glass::new(&card.device, 64, 64, 1.0, 8.0)?;
                let page = texture(&card.device, &picture_of(64, 64, D3D11_BIND_RENDER_TARGET.0 as u32))?;
                let light = Shape { x: 20.0, y: 20.0, w: 20.0, h: 20.0, pointer: 1.0, ..Default::default() };
                let helmet = Helmet { x: 0.0, y: 0.0, side: 8.0, opacity: 0.0, lit: 0.0 };
                glass.draw(&target(&card.device, &page)?, &glass.groups(&[light]), (0.0, 1.0), &helmet);
                glass.read(&page).map(drop) // which waits until it is drawn
            };
            let _ = work(); // then the light has to wait after all
            times::done("shader of the light");
        });
    }
}

/// What a picture of the glass needs to know.
pub struct Scene {
    pub shapes: Vec<Shape>,
    pub light: (f64, f64),
    pub helmet: Helmet,
    pub words: Vec<RECT>, // where there is more than glass
    pub slow: bool,       // only the light turns, and that slowly
}

pub struct Surface {
    pub studio: Studio,
    chain: IDXGISwapChain2,
    turn: HANDLE, // rings when Windows is ready for the next picture
    picture: ID3D11Texture2D,
    target: ID3D11RenderTargetView,
    before: Vec<RECT>, // what the last picture had on it
    pictures: u64,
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
            Ok(Surface {
                target: target(device, &picture)?,
                picture,
                turn: chain.GetFrameLatencyWaitableObject(),
                chain,
                before: vec![],
                pictures: 0,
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

    /// Windows is told which parts have changed, and then has a fifth of the work of a whole screen.
    /// Returns where the glass is, and one box around everything that has changed.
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
        let mut changed = std::mem::replace(&mut self.before, now.clone());
        changed.extend(now);
        let in_parts = self.pictures >= 2; // Windows wants the first ones whole
        if !in_parts {
            changed = vec![whole];
        } else if changed.is_empty() {
            return Ok((glass, None));
        }
        unsafe {
            // The whole of it: graphics cards have a short way for that, which they do not have for parts.
            self.studio.card.context.ClearRenderTargetView(&self.target, &[0.0; 4]);
            self.studio.glass.draw(&self.target, &groups, scene.light, &scene.helmet);
            self.studio.pen.draw(paint)?;
            let parts = DXGI_PRESENT_PARAMETERS {
                DirtyRectsCount: if in_parts { changed.len() as u32 } else { 0 },
                pDirtyRects: if in_parts { changed.as_mut_ptr() } else { std::ptr::null_mut() },
                ..Default::default()
            };
            let every = if scene.slow { self.studio.screen.slowly() } else { 1 };
            self.chain.Present1(every, DXGI_PRESENT(0), &parts).ok()?;
        }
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
