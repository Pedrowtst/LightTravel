// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Fonts, and texts laid out in lines. All sizes are in the units of the desktop, not in pixels.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use windows::Win32::Graphics::DirectWrite::*;
use windows::core::{HSTRING, Result, w};

/// The kinds of text there are, each with its size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Font {
    Text(u8),
    Title,
    Icon(u8),
}

impl Font {
    fn size(self) -> f32 {
        match self {
            Font::Text(size) | Font::Icon(size) => size as f32,
            Font::Title => 18.0,
        }
    }
}

pub const NOTE: Font = Font::Text(17);

/// Where lines break.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Wrap {
    No,
    Words,          // a word that is too long sticks out
    WordsOrLetters, // or is cut, if it does not fit in a line by itself
}

/// A text in lines, ready to be drawn.
#[derive(Clone)]
pub struct Words {
    pub layout: IDWriteTextLayout,
    pub large: bool, // letters of more than 16 units
    pub lines: u32,
    pub width: f64, // without spaces at the end of a line
    pub advance: f64,
    pub height: f64,
}

impl Words {
    /// Where the letter with this number stands: how far from the left and from the top, and how high its line is.
    pub fn letter(&self, number: usize) -> (f64, f64, f64) {
        let (mut x, mut y, mut hit) = (0.0, 0.0, DWRITE_HIT_TEST_METRICS::default());
        // Safe: it only writes into these three.
        let done = unsafe { self.layout.HitTestTextPosition(number as u32, false, &mut x, &mut y, &mut hit) };
        if done.is_ok() { (x as f64, hit.top as f64, hit.height as f64) } else { (0.0, 0.0, self.height) }
    }
}

struct Line {
    format: IDWriteTextFormat,
    natural: f32,
}

type Key = (String, Font, Wrap, u32);

pub struct Fonts {
    factory: IDWriteFactory,
    lines: RefCell<HashMap<(Font, Wrap), Rc<Line>>>,
    kept: RefCell<HashMap<Key, Words>>,
    names: [HSTRING; 3], // for text, for titles and for icons
}

impl Fonts {
    pub fn new() -> Result<Fonts> {
        let mut all = None;
        // Safe, like all calls in this file: DirectWrite copies what it is given.
        unsafe {
            let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            factory.GetSystemFontCollection(&mut all, false)?;
            let all = all.unwrap();
            let first = |names: [&str; 2]| {
                let there = |name: &HSTRING| {
                    let (mut index, mut exists) = Default::default();
                    all.FindFamilyName(name, &mut index, &mut exists).is_ok() && exists.as_bool()
                };
                let [wanted, else_] = names.map(HSTRING::from);
                if there(&wanted) { wanted } else { else_ }
            };
            let names = [
                first(["Segoe UI Variable Text", "Segoe UI"]),
                first(["Segoe UI Variable Display", "Segoe UI"]),
                first(["Segoe Fluent Icons", "Segoe MDL2 Assets"]),
            ];
            Ok(Fonts { factory, lines: Default::default(), kept: Default::default(), names })
        }
    }

    fn line(&self, font: Font, wrap: Wrap) -> Result<Rc<Line>> {
        if let Some(line) = self.lines.borrow().get(&(font, wrap)) {
            return Ok(line.clone());
        }
        let name = match font {
            Font::Text(_) => &self.names[0],
            Font::Title => &self.names[1],
            Font::Icon(_) => &self.names[2],
        };
        let size = font.size();
        let line = unsafe {
            let format = self.factory.CreateTextFormat(
                name,
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!(""),
            )?;
            format.SetWordWrapping(match wrap {
                Wrap::No => DWRITE_WORD_WRAPPING_NO_WRAP,
                Wrap::Words => DWRITE_WORD_WRAPPING_WHOLE_WORD,
                Wrap::WordsOrLetters => DWRITE_WORD_WRAPPING_EMERGENCY_BREAK,
            })?;
            let mut one = DWRITE_TEXT_METRICS::default();
            self.factory.CreateTextLayout(&[b'x' as u16], &format, 1e4, 1e4)?.GetMetrics(&mut one)?;
            Rc::new(Line { format, natural: one.height })
        };
        self.lines.borrow_mut().insert((font, wrap), line.clone());
        Ok(line)
    }

    /// The words in lines of at most this width. Lines stand whole units apart.
    pub fn lay_out(&self, text: &str, font: Font, wrap: Wrap, limit: f64) -> Result<Words> {
        let key = (text.to_owned(), font, wrap, (limit * 64.0) as u32);
        if let Some(words) = self.kept.borrow().get(&key) {
            return Ok(words.clone());
        }
        let line = self.line(font, wrap)?;
        let text: Vec<u16> = text.encode_utf16().collect();
        let mut m = DWRITE_TEXT_METRICS::default();
        let words = unsafe {
            let layout = self.factory.CreateTextLayout(&text, &line.format, limit as f32, 1e4)?;
            space_lines(&layout, line.natural)?;
            layout.GetMetrics(&mut m)?;
            Words {
                layout,
                large: font.size() > 16.0,
                lines: m.lineCount,
                width: m.width as f64,
                advance: m.widthIncludingTrailingWhitespace as f64,
                height: m.height as f64,
            }
        };
        let mut kept = self.kept.borrow_mut();
        if kept.len() > 300 {
            kept.clear();
        }
        kept.insert(key, words.clone());
        Ok(words)
    }

    /// The words of a note. The lines of a finished one come out about equally long.
    pub fn note(&self, text: &str, limit: f64, even: bool) -> Result<Words> {
        let line = self.line(NOTE, Wrap::WordsOrLetters)?;
        let text: Vec<u16> = text.encode_utf16().collect();
        let layout = unsafe { self.factory.CreateTextLayout(&text, &line.format, limit as f32, 1e4)? };
        let fill = |width: f64| -> Result<DWRITE_TEXT_METRICS> {
            let mut m = DWRITE_TEXT_METRICS::default();
            unsafe {
                layout.SetMaxWidth(width as f32)?;
                layout.GetMetrics(&mut m)?;
            }
            Ok(m)
        };
        space_lines(&layout, line.natural)?;
        let mut m = fill(limit)?;
        if even && 1 < m.lineCount && m.lineCount < 6 {
            let (mut low, mut high) = (m.width as f64 / 2.0, m.width as f64);
            while high - low > 2.0 {
                let middle = (low + high) / 2.0;
                (low, high) = if fill(middle)?.lineCount > m.lineCount { (middle, high) } else { (low, middle) };
            }
            m = fill(high.ceil())?;
        }
        Ok(Words {
            layout,
            large: NOTE.size() > 16.0,
            lines: m.lineCount,
            width: (m.width as f64).ceil(),
            advance: m.widthIncludingTrailingWhitespace as f64,
            height: (m.height as f64).ceil(),
        })
    }

    /// How long a text is in one line, in whole units.
    pub fn advance(&self, text: &str, font: Font) -> i32 {
        self.lay_out(text, font, Wrap::No, 1e4).map_or(0, |words| words.advance.round() as i32)
    }
}

/// Lines stand whole units apart, as far as the highest of them needs: letters of other scripts can
/// be higher than those of the font itself.
fn space_lines(layout: &IDWriteTextLayout, natural: f32) -> Result<()> {
    let mut lines = [DWRITE_LINE_METRICS::default(); 64];
    let mut count = 0;
    unsafe {
        let _ = layout.GetLineMetrics(Some(&mut lines), &mut count);
        let highest = lines[..(count as usize).min(64)].iter().max_by(|a, b| a.height.total_cmp(&b.height));
        let (height, baseline) = highest.map_or((natural, natural), |line| (line.height, line.baseline));
        layout.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, height.ceil(), baseline)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_stay_whole_and_lines_are_even() {
        let fonts = Fonts::new().unwrap();
        let text = "This starts a new mail. Your draft stays where it is, and nothing is sent.";
        let words = fonts.note(text, 300.0, true).unwrap();
        let (mut lines, mut count) = ([DWRITE_LINE_METRICS::default(); 9], 0);
        unsafe { words.layout.GetLineMetrics(Some(&mut lines), &mut count) }.unwrap();
        let mut rest = text;
        let lines = lines[..count as usize].iter().map(|line| {
            let (line, others) = rest.split_at(line.length as usize);
            rest = others;
            line.trim_end()
        });
        let lines: Vec<_> = lines.collect();
        assert_eq!(lines.join(" "), text);
        let shortest = lines.iter().map(|line| fonts.advance(line, NOTE)).min().unwrap();
        assert!(lines.len() > 1 && f64::from(shortest) > 0.6 * words.width, "{lines:?}");
        assert!(words.width <= 300.0);
        // Only a word that is wider than the card is cut.
        let long = fonts.note(&format!("https://example.com/{}", "a".repeat(90)), 300.0, true).unwrap();
        assert!(long.lines > 1 && long.width <= 300.0);
    }
}
