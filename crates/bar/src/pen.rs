// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Draws words, buttons and strokes onto the picture that already has the glass on it. All places
//! and sizes are in the units of the desktop.

use std::mem::ManuallyDrop;

use windows::Foundation::Numerics::{Matrix3x2, Vector2};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11Texture2D};
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::{IDXGIDevice, IDXGISurface};
use windows::core::{Interface, Result};

use crate::area::Area;
use crate::color::{BLACK, Color, NIGHT, WHITE};
use crate::text::Words;

pub struct Pen {
    factory: ID2D1Factory1,
    context: ID2D1DeviceContext,
    brush: ID2D1SolidColorBrush,
    gleams: [ID2D1LinearGradientBrush; 2], // over dark words, and over light ones
    round: ID2D1StrokeStyle,
    letters: [IDWriteRenderingParams; 2], // how small and how large ones are smoothed
    scale: f64,
}

impl Pen {
    pub fn new(device: &ID3D11Device, scale: f64) -> Result<Pen> {
        let round = D2D1_STROKE_STYLE_PROPERTIES {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            miterLimit: 10.0,
            ..Default::default()
        };
        // Safe, like all calls in this file: Windows keeps nothing of what is lent to it here.
        unsafe {
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let context = factory
                .CreateDevice(&device.cast::<IDXGIDevice>()?)?
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            context.SetDpi(96.0 * scale as f32, 96.0 * scale as f32);
            // Glass is no paper of one colour, so the edges of letters cannot be coloured to look sharper.
            context.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = context.CreateSolidColorBrush(&color_of(BLACK), None)?;
            let gleam = |color: Color| {
                let stop = |position, a| D2D1_GRADIENT_STOP { position, color: color_of(color.at(a)) };
                let stops = [stop(0.0, 0.70), stop(0.5, 1.0), stop(1.0, 0.70)];
                let stops = context.CreateGradientStopCollection(
                    &stops,
                    D2D1_COLOR_SPACE_SRGB,
                    D2D1_COLOR_SPACE_SRGB,
                    D2D1_BUFFER_PRECISION_8BPC_UNORM,
                    D2D1_EXTEND_MODE_CLAMP,
                    D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
                )?;
                context.CreateLinearGradientBrush(&Default::default(), None, &stops)
            };
            let gleams = [gleam(NIGHT)?, gleam(WHITE)?];
            let round = factory.cast::<ID2D1Factory>()?.CreateStrokeStyle(&round, None)?;
            // The grey of the edges as it comes, not made stronger for black on white. So it looks the same on
            // dark and on light glass.
            let writer: IDWriteFactory3 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let how = |mode| {
                let flat = DWRITE_PIXEL_GEOMETRY_FLAT;
                writer.CreateCustomRenderingParams(1.0, 0.0, 0.0, 0.0, flat, mode, DWRITE_GRID_FIT_MODE_DEFAULT)?.cast()
            };
            let letters = [how(DWRITE_RENDERING_MODE1_NATURAL)?, how(DWRITE_RENDERING_MODE1_NATURAL_SYMMETRIC)?];
            Ok(Pen { factory, context, brush, gleams, round, letters, scale })
        }
    }

    /// From now on it draws onto this picture.
    pub fn take(&self, picture: &ID3D11Texture2D) -> Result<()> {
        let dpi = 96.0 * self.scale as f32;
        let kind = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: dpi,
            dpiY: dpi,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            ..Default::default()
        };
        unsafe {
            let bitmap = self.context.CreateBitmapFromDxgiSurface(&picture.cast::<IDXGISurface>()?, Some(&kind))?;
            self.context.SetTarget(&bitmap);
        }
        Ok(())
    }

    pub fn draw(&self, paint: impl FnOnce(&Pen)) -> Result<()> {
        unsafe {
            self.context.BeginDraw();
            self.context.SetTransform(&Matrix3x2::identity());
            paint(self);
            self.context.EndDraw(None, None)
        }
    }

    /// Counts from this place on, which is moved to a whole pixel so that small things stay sharp.
    pub fn from(&self, (x, y): (i32, i32), paint: impl FnOnce(&Pen)) {
        let whole = |units: i32| ((units as f64 * self.scale).round_ties_even() / self.scale) as f32;
        unsafe {
            self.context.SetTransform(&Matrix3x2::translation(whole(x), whole(y)));
            paint(self);
            self.context.SetTransform(&Matrix3x2::identity());
        }
    }

    /// Only inside of this area.
    pub fn within(&self, area: Area, paint: impl FnOnce(&Pen)) {
        unsafe {
            self.context.PushAxisAlignedClip(&rect_of(area), D2D1_ANTIALIAS_MODE_ALIASED);
            paint(self);
            self.context.PopAxisAlignedClip();
        }
    }

    /// Everything together only so visible.
    pub fn faded(&self, opacity: f64, area: Area, paint: impl FnOnce(&Pen)) {
        if opacity >= 1.0 {
            return paint(self);
        }
        let layer = D2D1_LAYER_PARAMETERS1 {
            contentBounds: rect_of(area),
            geometricMask: ManuallyDrop::new(None),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: opacity as f32,
            opacityBrush: ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
        };
        unsafe {
            self.context.PushLayer(&layer, None);
            paint(self);
            self.context.PopLayer();
        }
    }

    /// The same area with its edges on whole pixels, so that they are sharp.
    pub fn sharp(&self, area: Area) -> Area {
        let whole = |units: f64| (units * self.scale).round() / self.scale;
        let (x, y) = (whole(area.x), whole(area.y));
        Area::new(x, y, whole(area.right()) - x, whole(area.bottom()) - y)
    }

    pub fn fill(&self, area: Area, radius: f64, color: Color) {
        let shape = D2D1_ROUNDED_RECT { rect: rect_of(area), radiusX: radius as f32, radiusY: radius as f32 };
        unsafe {
            self.brush.SetColor(&color_of(color));
            self.context.FillRoundedRectangle(&shape, &self.brush);
        }
    }

    pub fn dot(&self, at: (f64, f64), radius: f64, color: Color) {
        let shape = D2D1_ELLIPSE { point: point_of(at), radiusX: radius as f32, radiusY: radius as f32 };
        unsafe {
            self.brush.SetColor(&color_of(color));
            self.context.FillEllipse(&shape, &self.brush);
        }
    }

    /// A line through all these points, with round ends and corners. Several lines count as one
    /// stroke, so where they cross it does not get darker.
    pub fn stroke(&self, lines: &[&[(f64, f64)]], width: f64, color: Color) {
        let path = || -> Result<ID2D1PathGeometry1> {
            unsafe {
                let path = self.factory.CreatePathGeometry()?;
                let sink = path.Open()?;
                for line in lines.iter().filter(|line| line.len() > 1) {
                    let points: Vec<Vector2> = line.iter().map(|p| point_of(*p)).collect();
                    sink.BeginFigure(points[0], D2D1_FIGURE_BEGIN_HOLLOW);
                    sink.AddLines(&points[1..]);
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                }
                sink.Close()?;
                Ok(path)
            }
        };
        if let Ok(path) = path() {
            unsafe {
                self.brush.SetColor(&color_of(color));
                self.context.DrawGeometry(&path, &self.brush, width as f32, &self.round);
            }
        }
    }

    pub fn words(&self, words: &Words, at: (f64, f64), color: Color) {
        unsafe { self.brush.SetColor(&color_of(color)) };
        self.words_with(words, at, &self.brush);
    }

    /// Words in a quieter colour, but for a gleam around this x.
    pub fn gleaming(&self, words: &Words, at: (f64, f64), color: Color, x: f64) {
        let brush = &self.gleams[usize::from(color.lightness() > 0.5)];
        unsafe {
            brush.SetStartPoint(point_of((x - 46.0, at.1)));
            brush.SetEndPoint(point_of((x + 46.0, at.1 + 14.0)));
        }
        self.words_with(words, at, brush);
    }

    fn words_with(&self, words: &Words, at: (f64, f64), brush: &ID2D1Brush) {
        unsafe {
            self.context.SetTextRenderingParams(&self.letters[words.large as usize]);
            self.context.DrawTextLayout(point_of(at), &words.layout, brush, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
        }
    }
}

fn rect_of(a: Area) -> D2D_RECT_F {
    D2D_RECT_F { left: a.x as f32, top: a.y as f32, right: a.right() as f32, bottom: a.bottom() as f32 }
}

fn point_of((x, y): (f64, f64)) -> Vector2 {
    Vector2 { x: x as f32, y: y as f32 }
}

fn color_of(c: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a: c.a }
}
