// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The window of the matching game. The processor draws it, so no graphics card is woken up for it. All sizes are in the
//! units of the desktop, not in pixels.

use std::cell::RefCell;
use std::fs;
use std::time::Instant;

use lighttravel_bar::screen::count_in_pixels;
use windows::Foundation::Numerics::Vector2;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForSystem, GetDpiForWindow};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, Result, w};

use crate::pairs::{CARDS, COLUMNS, Game, ROWS, Race, Windows};

const CARD: (f32, f32) = (126.0, 54.0);
const GAP: f32 = 9.0;
const EDGE: f32 = 26.0;
const TOP: f32 = 156.0;
const WIDTH: f32 = 2.0 * EDGE + COLUMNS as f32 * CARD.0 + (COLUMNS - 1) as f32 * GAP;
const HEIGHT: f32 = TOP + ROWS as f32 * CARD.1 + (ROWS - 1) as f32 * GAP + 62.0;
const YELLOW: u32 = 0xFFD04A;
const WHITE: u32 = 0xFFFFFF;
const SECOND: usize = 1; // the timer that counts down
const END: usize = 2; // and the one that closes the window

struct Table {
    race: Race,
    game: Option<Game<Windows>>,
    opened: Instant,
    began: f64,
    ended: f64,
    brush: Brush,
}

thread_local! {
    /// The one window that this program has. Windows calls back on the thread that has made it.
    static TABLE: RefCell<Option<Table>> = const { RefCell::new(None) };
}

/// Until the person closes it.
pub fn open(race: Race) -> Result<()> {
    count_in_pixels();
    let (unseen, name) = (race.unseen, w!("LightTravelPairs"));
    let brush = Brush::new()?;
    let table = Table { race, game: None, opened: Instant::now(), began: 0.0, ended: 0.0, brush };
    TABLE.set(Some(table));
    // SAFETY: the names live as long as the program, and the window procedure touches nothing but TABLE.
    unsafe {
        let module = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(hear),
            hInstance: module,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hIcon: LoadIconW(Some(module), PCWSTR(1 as _)).unwrap_or_default(), // that of the program
            lpszClassName: name,
            ..Default::default()
        };
        RegisterClassW(&class);
        let (style, more) =
            (WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX, if unseen { WINDOW_EX_STYLE(0) } else { WS_EX_TOPMOST });
        let dpi = GetDpiForSystem();
        let scale = dpi as f32 / 96.0;
        let mut frame = RECT { right: (WIDTH * scale) as i32, bottom: (HEIGHT * scale) as i32, ..Default::default() };
        AdjustWindowRectExForDpi(&mut frame, style, false, more, dpi)?;
        let (width, height) = (frame.right - frame.left, frame.bottom - frame.top);
        let (mut x, mut y) = (GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN) + 200, 100);
        if !unseen {
            let mut room = RECT::default();
            SystemParametersInfoW(SPI_GETWORKAREA, 0, Some((&raw mut room).cast()), Default::default())?;
            (x, y) = ((room.left + room.right - width) / 2, room.top + (150.0 * scale) as i32);
        }
        let window =
            CreateWindowExW(more, name, w!("Pairs"), style, x, y, width, height, None, None, Some(module), None)?;
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            DispatchMessageW(&message);
        }
    }
    TABLE.set(None);
    Ok(())
}

/// The window procedure.
extern "system" fn hear(window: HWND, message: u32, word: WPARAM, long: LPARAM) -> LRESULT {
    let table = |act: &mut dyn FnMut(&mut Table)| TABLE.with_borrow_mut(|table| table.as_mut().map(act));
    // SAFETY: this window is ours and lives until WM_DESTROY, and what Windows writes into lives here.
    unsafe {
        match message {
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
                let scale = 96.0 / GetDpiForWindow(window) as f32;
                let (x, y) = (f32::from(long.0 as i16) * scale, f32::from((long.0 >> 16) as i16) * scale);
                table(&mut |table| {
                    if table.press(x, y) {
                        SetTimer(Some(window), SECOND, 1000, None);
                    }
                });
                let _ = InvalidateRect(Some(window), None, false);
            }
            WM_TIMER if word.0 == END => _ = DestroyWindow(window),
            WM_TIMER => {
                table(&mut |table| {
                    if table.is_over() {
                        let _ = KillTimer(Some(window), SECOND);
                        if table.race.out.is_some() {
                            SetTimer(Some(window), END, 1500, None);
                        }
                    }
                });
                let _ = InvalidateRect(Some(window), None, false);
            }
            WM_ERASEBKGND => return LRESULT(1), // everything is painted each time
            WM_PAINT => {
                let (mut paint, mut inside) = (PAINTSTRUCT::default(), RECT::default());
                let onto = BeginPaint(window, &mut paint);
                let _ = GetClientRect(window, &mut inside);
                let dpi = GetDpiForWindow(window) as f32;
                table(&mut |table| _ = table.paint(onto, &inside, dpi));
                let _ = EndPaint(window, &paint);
            }
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(window, message, word, long),
        }
    }
    LRESULT(0)
}

fn place(index: usize) -> D2D_RECT_F {
    let (column, row) = ((index % COLUMNS) as f32, (index / COLUMNS) as f32);
    around(EDGE + column * (CARD.0 + GAP), TOP + row * (CARD.1 + GAP), CARD.0, CARD.1)
}

fn around(x: f32, y: f32, width: f32, height: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: x, top: y, right: x + width, bottom: y + height }
}

fn start_button() -> D2D_RECT_F {
    around(WIDTH / 2.0 - 90.0, HEIGHT / 2.0 - 32.0, 180.0, 64.0)
}

fn holds(area: D2D_RECT_F, x: f32, y: f32) -> bool {
    (area.left..=area.right).contains(&x) && (area.top..=area.bottom).contains(&y)
}

impl Table {
    fn now(&self) -> f64 {
        self.opened.elapsed().as_secs_f64()
    }

    /// True when the race begins with it.
    fn press(&mut self, x: f32, y: f32) -> bool {
        let now = self.now();
        match &mut self.game {
            None if holds(start_button(), x, y) => {
                self.game = Some(Game::new(self.race.board, Windows));
                self.began = now;
                return true;
            }
            Some(game) if self.ended == 0.0 => game.click((0..CARDS).find(|i| holds(place(*i), x, y)), now),
            _ => {}
        }
        false
    }

    /// Whether the time is up. Then the result is written down.
    fn is_over(&mut self) -> bool {
        let (now, Some(game)) = (self.now(), &self.game) else { return false };
        if now - self.began < self.race.seconds {
            return false;
        }
        self.ended = now;
        if let Some(out) = &self.race.out {
            let mode = if self.race.board { "board" } else { "one" };
            let _ = fs::write(out, game.score.report(mode, self.ended - self.began).to_string());
        }
        true
    }

    fn paint(&mut self, onto: HDC, inside: &RECT, dpi: f32) -> Result<()> {
        let now = self.now();
        self.brush.begin(onto, inside, dpi)?;
        let brush = &self.brush;
        match &mut self.game {
            None => {
                brush.card(start_button(), "Start", YELLOW, 24.0)?;
                brush.say(60.0, "Every click needs a thought. Wrong ones count against you.", 16.0)?;
            }
            Some(game) if self.ended > 0.0 => {
                let r = game.score.report("", self.ended - self.began);
                brush.say(
                    HEIGHT / 2.0 - 60.0,
                    &format!("{:.0}", r["right_per_minute"].as_f64().unwrap_or(0.0)),
                    84.0,
                )?;
                brush.say(HEIGHT / 2.0 + 20.0, "right clicks a minute", 21.0)?;
                if let Some(average) = r["think_ms_average"].as_f64() {
                    brush.say(
                        HEIGHT / 2.0 + 60.0,
                        &format!("{average:.0} ms to decide, {} wrong", r["wrong"]),
                        16.0,
                    )?;
                }
            }
            Some(game) => {
                if game.board {
                    brush.say(72.0, "Click the two cards that belong together.", 21.0)?;
                } else {
                    brush.say(26.0, "Click the card that belongs with this one.", 16.0)?;
                    brush.card(around(WIDTH / 2.0 - 170.0, 50.0, 340.0, 80.0), &game.question, YELLOW, 36.0)?;
                }
                for (i, word) in game.cards.iter().enumerate() {
                    if let Some(word) = word {
                        brush.card(place(i), word, if game.picked == Some(i) { YELLOW } else { WHITE }, 19.0)?;
                    }
                }
                let left = (self.race.seconds - (now - self.began)).max(0.0);
                let score = format!("{} right, {} wrong, {left:.0} s left", game.score.right, game.score.wrong);
                brush.say(HEIGHT - 30.0, &score, 16.0)?;
                game.shown = game.shown.or(Some(now));
            }
        }
        self.brush.end()
    }
}

/// Draws cards and words onto a window.
struct Brush {
    target: ID2D1DCRenderTarget,
    writer: IDWriteFactory,
    font: HSTRING,
}

fn color(rgb: u32, a: f32) -> D2D1_COLOR_F {
    let part = |shift: u32| (rgb >> shift & 0xFF) as f32 / 255.0;
    D2D1_COLOR_F { r: part(16), g: part(8), b: part(0), a }
}

impl Brush {
    fn new() -> Result<Brush> {
        let format = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE };
        let how = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: format,
            ..Default::default()
        };
        // SAFETY: Windows keeps nothing of what is lent to it here.
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let writer: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let (mut all, mut index, mut exists) = Default::default();
            writer.GetSystemFontCollection(&mut all, false)?;
            let newer = HSTRING::from("Segoe UI Variable Display"); // since Windows 11
            let there = all
                .is_some_and(|all: IDWriteFontCollection| all.FindFamilyName(&newer, &mut index, &mut exists).is_ok());
            let font = if there && exists.as_bool() { newer } else { "Segoe UI".into() };
            Ok(Brush { target: factory.CreateDCRenderTarget(&how)?, writer, font })
        }
    }

    fn begin(&self, onto: HDC, inside: &RECT, dpi: f32) -> Result<()> {
        let stops = [(0.0, 0x1C6B52), (1.0, 0x0D3F31)];
        let stops = stops.map(|(position, rgb)| D2D1_GRADIENT_STOP { position, color: color(rgb, 1.0) });
        let felt = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
            center: Vector2 { x: WIDTH / 2.0, y: 0.0 },
            radiusX: WIDTH * 0.8,
            radiusY: WIDTH * 0.8,
            ..Default::default()
        };
        // SAFETY: the window's drawing context is valid until its painting ends, which is after end().
        unsafe {
            self.target.BindDC(onto, inside)?;
            self.target.SetDpi(dpi, dpi);
            self.target.BeginDraw();
            let stops = self.target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
            let felt = self.target.CreateRadialGradientBrush(&felt, None, &stops)?;
            self.target.FillRectangle(&around(0.0, 0.0, WIDTH + 1.0, HEIGHT + 1.0), &felt);
        }
        Ok(())
    }

    fn end(&self) -> Result<()> {
        // SAFETY: it only ends what begin() has begun.
        unsafe { self.target.EndDraw(None, None) }
    }

    fn card(&self, area: D2D_RECT_F, text: &str, rgb: u32, size: f32) -> Result<()> {
        let shadow = D2D_RECT_F { top: area.top + 2.5, bottom: area.bottom + 2.5, ..area };
        for (rect, color) in [(shadow, color(0, 70.0 / 255.0)), (area, color(rgb, 1.0))] {
            // SAFETY: Windows keeps nothing of what is lent to it.
            unsafe {
                let brush = self.target.CreateSolidColorBrush(&color, None)?;
                self.target.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect, radiusX: 7.0, radiusY: 7.0 }, &brush);
            }
        }
        self.write(area, text, size, DWRITE_FONT_WEIGHT_DEMI_BOLD, 0x10201A)
    }

    fn say(&self, y: f32, text: &str, size: f32) -> Result<()> {
        self.write(around(0.0, y - size, WIDTH, size * 2.0), text, size, DWRITE_FONT_WEIGHT_NORMAL, 0xD8EFE4)
    }

    /// In the middle of an area.
    fn write(&self, area: D2D_RECT_F, text: &str, size: f32, weight: DWRITE_FONT_WEIGHT, rgb: u32) -> Result<()> {
        let text: Vec<u16> = text.encode_utf16().collect();
        // SAFETY: as above.
        unsafe {
            let (style, stretch) = (DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL);
            let format = self.writer.CreateTextFormat(&self.font, None, weight, style, stretch, size, w!(""))?;
            format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let brush = self.target.CreateSolidColorBrush(&color(rgb, 1.0), None)?;
            let mode = DWRITE_MEASURING_MODE_NATURAL;
            self.target.DrawText(&text, &format, &area, &brush, D2D1_DRAW_TEXT_OPTIONS_NONE, mode);
        }
        Ok(())
    }
}
