// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Liquid glass: shapes that bend the live desktop behind them, drawn on the graphics card.
//!
//! Lightsuit's windows are hidden from screen capture, so the captured desktop is exactly what lies
//! behind them. Each shape is a lens over that image. Its flat middle stays clear, its curved
//! edge bends light, and shapes that come close flow together like drops.

use std::cell::OnceCell;
use std::ffi::c_void;
use std::mem::size_of;

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::{D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, D3D_SRV_DIMENSION_BUFFER};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{Interface, Result};

const MAX_SHAPES: usize = 24; // in one go, as in build.rs
const COARSE: u32 = 6; // a mip where one texel averages 64 by 64 pixels
const PICTURE: usize = 192; // the side of the pictures that build.rs unpacks
const WITH_LIGHT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ps"));

/// A rounded rectangle of glass, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub radius: f64, // clamped to a capsule
    pub opacity: f64,
    pub bright: f64, // 1 for light glass with dark text, 0 for the opposite
    pub depth: f64,  // width of the curved edge
    pub tint: f64,   // 0 is clear water, 1 a bar, more for a card with small text
    pub frost: f64,
    pub angle: f64,
    pub arrow: f64, // 1 is a pointer of this size, in between it is melting
    pub arrow_size: f64,
    pub pointer: f64,      // 1 is the live light of a cursor
    pub glow: f64,         // 1 when that light runs in its edge
    pub trail: (f64, f64), // back to where a fast light came from
}

impl Default for Shape {
    fn default() -> Shape {
        Shape {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
            radius: 1e6,
            opacity: 1.0,
            bright: 1.0,
            depth: 18.0,
            tint: 1.0,
            frost: 6.0,
            angle: 0.0,
            arrow: 0.0,
            arrow_size: 1.0,
            pointer: 0.0,
            glow: 0.0,
            trail: (0.0, 0.0),
        }
    }
}

/// The picture in the bar: its centre, its size, how visible it is, and how much of its light is home.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Helmet {
    pub x: f64,
    pub y: f64,
    pub side: f64,
    pub opacity: f64,
    pub lit: f64,
}

/// Shapes that are drawn together, and the part of the screen they can reach.
pub struct Group {
    pub area: RECT,
    shapes: Vec<Shape>,
}

impl Group {
    /// Whether any of it is made of the live light.
    fn has_light(&self) -> bool {
        self.shapes.iter().any(|s| s.arrow > 0.0 || s.pointer > 0.0 || s.glow > 0.0)
    }
}

/// As the shader calls it: see the comments there.
#[repr(C)]
#[derive(Clone, Copy)]
struct Scene {
    light: [f32; 2],
    count: f32,
    scale: f32,
    place: [[f32; 4]; MAX_SHAPES],
    look: [[f32; 4]; MAX_SHAPES],
    fill: [[f32; 4]; MAX_SHAPES],
    form: [[f32; 4]; MAX_SHAPES],
    helmet: [f32; 4],
    more: [f32; 4],
}

/// Draws glass over a desktop image into any render target of its size.
pub struct Glass {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    width: u32,
    height: u32,
    scale: f64,
    vertex: ID3D11VertexShader,
    plain: ID3D11PixelShader,
    with_light: OnceCell<Result<ID3D11PixelShader>>, // for the light too, which takes the driver much longer
    scene: ID3D11Buffer,
    sampler: ID3D11SamplerState,
    scissor: ID3D11RasterizerState,
    over: ID3D11BlendState,
    desk: ID3D11Texture2D,
    pictures: [Option<ID3D11ShaderResourceView>; 4], // the desktop, the helmet twice, and the scene
    probe: ID3D11Texture2D,
    small: (u32, u32),
}

impl Glass {
    /// side: how many pixels the helmet takes up in each direction.
    pub fn new(device: &ID3D11Device, width: u32, height: u32, scale: f64, side: f64) -> Result<Glass> {
        let small = ((width >> COARSE).max(1), (height >> COARSE).max(1));
        // Safe, like all calls in this file: Windows keeps nothing of what is lent to it here.
        unsafe {
            let (mut vertex, mut scene, mut sampler) = (None, None, None);
            device.CreateVertexShader(include_bytes!(concat!(env!("OUT_DIR"), "/vs")), None, Some(&mut vertex))?;
            let buffer = D3D11_BUFFER_DESC {
                ByteWidth: size_of::<Scene>() as u32,
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                ..Default::default()
            };
            device.CreateBuffer(&buffer, None, Some(&mut scene))?;
            let numbers = D3D11_SHADER_RESOURCE_VIEW_DESC {
                Format: DXGI_FORMAT_R32G32B32A32_FLOAT,
                ViewDimension: D3D_SRV_DIMENSION_BUFFER,
                Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                    Buffer: D3D11_BUFFER_SRV {
                        Anonymous1: D3D11_BUFFER_SRV_0 { FirstElement: 0 },
                        Anonymous2: D3D11_BUFFER_SRV_1 { NumElements: size_of::<Scene>() as u32 / 16 },
                    },
                },
            };
            let mut scene_view = None;
            device.CreateShaderResourceView(scene.as_ref().unwrap(), Some(&numbers), Some(&mut scene_view))?;
            let sampling = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MaxAnisotropy: 1,
                ComparisonFunc: D3D11_COMPARISON_NEVER,
                MaxLOD: 99.0,
                ..Default::default()
            };
            device.CreateSamplerState(&sampling, Some(&mut sampler))?;
            let state = D3D11_RASTERIZER_DESC {
                FillMode: D3D11_FILL_SOLID,
                CullMode: D3D11_CULL_NONE,
                DepthClipEnable: true.into(),
                ScissorEnable: true.into(),
                ..Default::default()
            };
            let mut scissor = None;
            device.CreateRasterizerState(&state, Some(&mut scissor))?;
            let mut blend = D3D11_BLEND_DESC::default();
            blend.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(), // glass drawn later lies over glass drawn before
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            let mut over = None;
            device.CreateBlendState(&blend, Some(&mut over))?;

            let shown = D3D11_BIND_SHADER_RESOURCE.0 as u32;
            let mut desc = picture_of(width, height, shown | D3D11_BIND_RENDER_TARGET.0 as u32);
            (desc.MipLevels, desc.MiscFlags) = (COARSE + 1, D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32);
            let desk = texture(device, &desc)?;
            let context = device.GetImmediateContext()?;
            let side = side as u32;
            let mut pictures = [Some(view(device, &desk)?), None, None, scene_view];
            let lit = include_bytes!(concat!(env!("OUT_DIR"), "/helmet"));
            let empty = include_bytes!(concat!(env!("OUT_DIR"), "/helmet-empty"));
            for (slot, whole) in pictures[1..].iter_mut().zip([lit, empty]) {
                let pixels = shrink(whole, PICTURE, side as usize);
                let picture = texture(device, &picture_of(side, side, shown))?;
                context.UpdateSubresource(&picture, 0, None, pixels.as_ptr().cast(), side * 4, 0);
                *slot = Some(view(device, &picture)?);
            }
            let mut desc = picture_of(small.0, small.1, 0);
            (desc.Usage, desc.CPUAccessFlags) = (D3D11_USAGE_STAGING, D3D11_CPU_ACCESS_READ.0 as u32);
            Ok(Glass {
                device: device.clone(),
                context,
                width,
                height,
                scale,
                vertex: vertex.unwrap(),
                plain: pixel_shader(device, include_bytes!(concat!(env!("OUT_DIR"), "/ps-plain")))?,
                with_light: Default::default(),
                scene: scene.unwrap(),
                sampler: sampler.unwrap(),
                scissor: scissor.unwrap(),
                over: over.unwrap(),
                desk,
                pictures,
                probe: texture(device, &desc)?,
                small,
            })
        }
    }

    /// The desktop behind the glass, from another picture of the same size.
    pub fn set_desk(&self, picture: &ID3D11Texture2D) {
        unsafe {
            self.context.CopySubresourceRegion(&self.desk, 0, 0, 0, 0, picture, 0, None);
            self.context.GenerateMips(self.pictures[0].as_ref());
        }
    }

    /// The same from rows of blue, green, red and alpha.
    pub fn set_desk_pixels(&self, pixels: &[u8]) {
        assert_eq!(pixels.len(), (self.width * self.height * 4) as usize);
        unsafe {
            self.context.UpdateSubresource(&self.desk, 0, None, pixels.as_ptr().cast(), self.width * 4, 0);
            self.context.GenerateMips(self.pictures[0].as_ref());
        }
    }

    /// Starts reading a tiny copy of the desktop. brightness() collects it later.
    pub fn ask_brightness(&self) {
        unsafe { self.context.CopySubresourceRegion(&self.probe, 0, 0, 0, 0, &self.desk, COARSE, None) }
    }

    /// How bright the desktop is. None while the graphics card is still busy.
    pub fn brightness(&self) -> Option<Brightness> {
        let (w, h) = (self.small.0 as usize, self.small.1 as usize);
        let mut seen = D3D11_MAPPED_SUBRESOURCE::default();
        let no_wait = D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32;
        unsafe {
            self.context.Map(&self.probe, 0, D3D11_MAP_READ, no_wait, Some(&mut seen)).ok()?;
            let row = |y| std::slice::from_raw_parts(seen.pData.cast::<u8>().add(y * seen.RowPitch as usize), w * 4);
            let luma = |c: &[u8]| 0.2126 * c[2] as f64 + 0.7152 * c[1] as f64 + 0.0722 * c[0] as f64;
            let cells = (0..h).flat_map(|y| row(y).chunks_exact(4).map(luma)).collect();
            self.context.Unmap(&self.probe, 0);
            Some(Brightness { cells, w, h })
        }
    }

    /// Shapes near enough to flow together are drawn together, and nothing else is drawn.
    pub fn groups(&self, shapes: &[Shape]) -> Vec<Group> {
        struct Near {
            box_: [f64; 4],
            tail: (f64, f64),
            members: Vec<Shape>,
        }
        let (margin, near) = (50.0 * self.scale, 12.0 * self.scale);
        let mut groups: Vec<Near> = vec![];
        for s in shapes {
            let reach = if s.angle != 0.0 { s.w.max(s.h) / 2.0 } else { 0.0 };
            let reach = reach.max(s.arrow * s.arrow_size);
            let (cx, cy) = (s.x + s.w / 2.0, s.y + s.h / 2.0);
            let (hw, hh) = ((s.w / 2.0).max(reach), (s.h / 2.0).max(reach));
            let mut one = Near { box_: [cx - hw, cy - hh, cx + hw, cy + hh], tail: s.trail, members: vec![*s] };
            let mut apart = vec![];
            for mut other in groups {
                let (a, b) = (one.box_, other.box_);
                if b[0] - near < a[2] + near
                    && a[0] - near < b[2] + near
                    && b[1] - near < a[3] + near
                    && a[1] - near < b[3] + near
                {
                    one.box_ = [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])];
                    if other.tail.0.hypot(other.tail.1) > one.tail.0.hypot(one.tail.1) {
                        one.tail = other.tail;
                    }
                    other.members.append(&mut one.members);
                    one.members = other.members;
                } else {
                    apart.push(other);
                }
            }
            apart.push(one);
            groups = apart;
        }
        let area = |g: &Near| {
            let (b, (tx, ty)) = (g.box_, g.tail);
            RECT {
                left: ((b[0] - margin + tx.min(0.0)) as i32).max(0),
                top: ((b[1] - margin + ty.min(0.0)) as i32).max(0),
                right: ((b[2] + margin + tx.max(0.0)) as i32 + 1).min(self.width as i32),
                bottom: ((b[3] + margin + ty.max(0.0)) as i32 + 1).min(self.height as i32),
            }
        };
        let seen = |a: &RECT| a.left < a.right && a.top < a.bottom;
        groups.into_iter().map(|g| Group { area: area(&g), shapes: g.members }).filter(|g| seen(&g.area)).collect()
    }

    pub fn draw(&self, target: &ID3D11RenderTargetView, groups: &[Group], light: (f64, f64), helmet: &Helmet) {
        let to = &self.context;
        unsafe {
            to.OMSetRenderTargets(Some(&[Some(target.clone())]), None);
            let port = D3D11_VIEWPORT {
                Width: self.width as f32,
                Height: self.height as f32,
                MaxDepth: 1.0,
                ..Default::default()
            };
            to.RSSetViewports(Some(&[port]));
            to.RSSetState(&self.scissor);
            to.OMSetBlendState(&self.over, None, u32::MAX);
            to.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            to.VSSetShader(&self.vertex, None);
            to.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            to.PSSetShaderResources(0, Some(&self.pictures));
            for group in groups {
                let light_too =
                    group.has_light().then(|| self.with_light.get_or_init(|| pixel_shader(&self.device, WITH_LIGHT)));
                to.PSSetShader(light_too.and_then(|shader| shader.as_ref().ok()).unwrap_or(&self.plain), None);
                to.RSSetScissorRects(Some(&[group.area]));
                let scene = self.describe(&group.shapes, light, helmet);
                to.UpdateSubresource(&self.scene, 0, None, (&raw const scene).cast::<c_void>(), 0, 0);
                to.Draw(3, 0);
            }
            to.PSSetShaderResources(0, Some(&[None, None, None, None]));
            to.OMSetRenderTargets(None, None);
        }
    }

    fn describe(&self, shapes: &[Shape], light: (f64, f64), helmet: &Helmet) -> Scene {
        let shapes = &shapes[..shapes.len().min(MAX_SHAPES)];
        let four = |v: [f64; 4]| v.map(|x| x as f32);
        let none = [[0.0; 4]; MAX_SHAPES];
        let mut scene = Scene {
            light: [light.0 as f32, light.1 as f32],
            count: shapes.len() as f32,
            scale: self.scale as f32,
            place: none,
            look: none,
            fill: none,
            form: none,
            helmet: four([helmet.x, helmet.y, helmet.side, helmet.opacity]),
            more: [helmet.lit as f32, 0.0, 0.0, 0.0],
        };
        for (i, s) in shapes.iter().enumerate() {
            let (hw, hh) = ((s.w / 2.0).max(0.5), (s.h / 2.0).max(0.5));
            scene.place[i] = four([s.x + s.w / 2.0, s.y + s.h / 2.0, hw, hh]);
            let (radius, depth) = (s.radius.min(hw).min(hh), s.depth.min(hw).min(hh).max(1.0));
            scene.look[i] = four([radius, s.opacity, s.bright, depth]);
            scene.fill[i] = four([s.tint, s.frost, s.angle.cos(), s.angle.sin()]);
            scene.form[i] = four([s.arrow, s.arrow_size.max(1.0), s.pointer, s.glow]);
            let length = s.trail.0.hypot(s.trail.1);
            if length > 6.0 * self.scale {
                let strength = (length / (90.0 * self.scale)).min(1.0) * 0.62 * s.opacity;
                scene.more[1..].copy_from_slice(&[s.trail.0 as f32, s.trail.1 as f32, strength as f32]);
            }
        }
        scene
    }

    /// A rendered image as rows of blue, green, red and alpha, for tests and design review.
    pub fn read(&self, picture: &ID3D11Texture2D) -> Result<Vec<u8>> {
        let mut desc = picture_of(self.width, self.height, 0);
        (desc.Usage, desc.CPUAccessFlags) = (D3D11_USAGE_STAGING, D3D11_CPU_ACCESS_READ.0 as u32);
        let copy = texture(&self.device, &desc)?;
        let mut seen = D3D11_MAPPED_SUBRESOURCE::default();
        let row = self.width as usize * 4;
        unsafe {
            self.context.CopyResource(&copy, picture);
            self.context.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut seen))?;
            let line = |y| std::slice::from_raw_parts(seen.pData.cast::<u8>().add(y * seen.RowPitch as usize), row);
            let pixels = (0..self.height as usize).flat_map(line).copied().collect();
            self.context.Unmap(&copy, 0);
            Ok(pixels)
        }
    }
}

/// How bright the desktop is, in cells of 64 by 64 pixels.
pub struct Brightness {
    cells: Vec<f64>,
    w: usize,
    h: usize,
}

impl Brightness {
    /// The average behind a shape, 0 to 1. None when the shape is not on the screen.
    pub fn behind(&self, s: &Shape) -> Option<f64> {
        let cell = 1 << COARSE;
        let range = |from: f64, size: f64, most: usize| {
            let (first, last) = ((from as i64).div_euclid(cell), ((from + size) as i64).div_euclid(cell) + 1);
            first.max(0) as usize..last.clamp(0, most as i64) as usize
        };
        let (mut total, mut count) = (0.0, 0);
        for y in range(s.y, s.h, self.h) {
            for x in range(s.x, s.w, self.w) {
                total += self.cells[y * self.w + x];
                count += 1;
            }
        }
        (count > 0).then(|| total / count as f64 / 255.0)
    }
}

fn pixel_shader(device: &ID3D11Device, code: &[u8]) -> Result<ID3D11PixelShader> {
    let mut made = None;
    unsafe { device.CreatePixelShader(code, None, Some(&mut made))? };
    Ok(made.unwrap())
}

/// What a texture of this size is made of.
pub fn picture_of(width: u32, height: u32, bind: u32) -> D3D11_TEXTURE2D_DESC {
    D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        BindFlags: bind,
        ..Default::default()
    }
}

pub fn texture(device: &ID3D11Device, desc: &D3D11_TEXTURE2D_DESC) -> Result<ID3D11Texture2D> {
    let mut made = None;
    unsafe { device.CreateTexture2D(desc, None, Some(&mut made))? };
    Ok(made.unwrap())
}

fn view(device: &ID3D11Device, picture: &ID3D11Texture2D) -> Result<ID3D11ShaderResourceView> {
    let mut made = None;
    unsafe { device.CreateShaderResourceView(picture, None, Some(&mut made))? };
    Ok(made.unwrap())
}

pub fn target(device: &ID3D11Device, picture: &ID3D11Texture2D) -> Result<ID3D11RenderTargetView> {
    let mut made = None;
    unsafe { device.CreateRenderTargetView(&picture.cast::<ID3D11Resource>()?, None, Some(&mut made))? };
    Ok(made.unwrap())
}

/// A square picture at another size. Every new pixel is the average of what it covers.
pub fn shrink(pixels: &[u8], from: usize, to: usize) -> Vec<u8> {
    let step = from as f32 / to as f32;
    // Which old pixels lie under each new one, and how much of them.
    let under: Vec<Vec<(usize, f32)>> = (0..to)
        .map(|i| {
            let (a, b) = (i as f32 * step, ((i + 1) as f32 * step).min(from as f32));
            let share = |p: usize| (b.min(p as f32 + 1.0) - a.max(p as f32)) / step;
            (a as usize..(b.ceil() as usize).min(from)).map(|p| (p, share(p))).collect()
        })
        .collect();
    let mut out = Vec::with_capacity(to * to * 4);
    for rows in &under {
        for columns in &under {
            for channel in 0..4 {
                let row = |y: usize| {
                    columns.iter().map(|&(x, s)| pixels[(y * from + x) * 4 + channel] as f32 * s).sum::<f32>()
                };
                out.push(rows.iter().map(|&(y, s)| row(y) * s).sum::<f32>().round() as u8);
            }
        }
    }
    out
}
