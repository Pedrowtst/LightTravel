// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What is in the pictures that LightTravel gives. Windows itself unpacks them.

use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};

use crate::patience::{Done, lost};

/// Red, green and blue.
pub type Pixel = [u8; 3];

pub struct Picture {
    pub width: usize,
    pub height: usize,
    pixels: Vec<Pixel>,
}

impl Picture {
    /// From the text that it travels in.
    pub fn read(text: &str) -> Done<Picture> {
        let Some(file) = from_base64(text) else { return lost("There is no picture, or it is damaged.") };
        unpacked(&file)
    }

    pub fn rows(&self) -> impl Iterator<Item = &[Pixel]> {
        self.pixels.chunks_exact(self.width.max(1))
    }

    /// Without so many pixels at each edge.
    pub fn inside(&self, edge: usize) -> Picture {
        let (width, height) = (self.width.saturating_sub(2 * edge), self.height.saturating_sub(2 * edge));
        let rows = self.rows().skip(edge).take(height);
        Picture { width, height, pixels: rows.flat_map(|row| &row[edge..][..width]).copied().collect() }
    }

    /// How many pixels are like that in each column and in each row.
    pub fn count(&self, is_it: impl Fn(Pixel) -> bool) -> (Vec<usize>, Vec<usize>) {
        let (mut columns, mut rows) = (vec![0; self.width], vec![0; self.height]);
        for (y, row) in self.rows().enumerate() {
            for (x, _) in row.iter().enumerate().filter(|(_, pixel)| is_it(**pixel)) {
                columns[x] += 1;
                rows[y] += 1;
            }
        }
        (columns, rows)
    }
}

/// Whether two colours differ by less than that in each of their parts.
pub fn is_like(one: Pixel, other: Pixel, less_than: u8) -> bool {
    one.iter().zip(other).all(|(a, b)| a.abs_diff(b) < less_than)
}

/// The first and the last of them that has more than so many.
pub fn span(counts: &[usize], more_than: f64) -> Option<(usize, usize)> {
    let has = |count: &usize| *count as f64 > more_than;
    Some((counts.iter().position(has)?, counts.iter().rposition(has)?))
}

pub fn from_base64(text: &str) -> Option<Vec<u8>> {
    let text = text.trim_end_matches('=').as_bytes();
    let mut bytes = Vec::with_capacity(text.len() * 3 / 4);
    let (mut bits, mut many) = (0u32, 0);
    for letter in text {
        let six = match letter {
            b'A'..=b'Z' => letter - b'A',
            b'a'..=b'z' => letter - b'a' + 26,
            b'0'..=b'9' => letter - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | u32::from(six);
        many += 6;
        if many >= 8 {
            many -= 8;
            bytes.push((bits >> many) as u8);
        }
    }
    (!bytes.is_empty()).then_some(bytes)
}

fn unpacked(file: &[u8]) -> Done<Picture> {
    // SAFETY: the file lives until all of this is done, and Windows gets the length of everything it reads or fills.
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = wic.CreateStream()?;
        stream.InitializeFromMemory(file)?;
        let picture = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        let picture = WICConvertBitmapSource(&GUID_WICPixelFormat24bppRGB, &picture.GetFrame(0)?)?;
        let (mut width, mut height) = (0, 0);
        picture.GetSize(&mut width, &mut height)?;
        let (width, height) = (width as usize, height as usize);
        let mut pixels = vec![[0; 3]; width * height];
        picture.CopyPixels(std::ptr::null(), 3 * width as u32, pixels.as_flattened_mut())?;
        Ok(Picture { width, height, pixels })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_becomes_bytes_again() {
        for (text, bytes) in [("TWFu", "Man"), ("TWE=", "Ma"), ("TQ==", "M"), ("bGlnaHQgd29yay4=", "light work.")] {
            assert_eq!(from_base64(text).unwrap(), bytes.as_bytes());
        }
        assert_eq!((from_base64(""), from_base64("a b")), (None, None));
    }

    #[test]
    fn windows_unpacks_a_picture() {
        // One red pixel beside a blue one, as a PNG.
        let file = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAIAAAB7QOjdAAAADUlEQVR42mP4zwAE/wEHAAH/PX2MSQAAAABJRU5ErkJggg==";
        crate::controls::share_with_all_threads().unwrap();
        let picture = Picture::read(file).unwrap();
        assert_eq!((picture.width, picture.height), (2, 1));
        assert_eq!(picture.rows().collect::<Vec<_>>(), [[[255, 0, 0], [0, 0, 255]]]);
        assert!(Picture::read("bm90IGEgcGljdHVyZQ==").is_err());
    }

    #[test]
    fn where_a_colour_is() {
        let (dark, light) = ([10, 20, 30], [200, 210, 220]);
        let pixels = vec![dark, dark, dark, dark, dark, light, light, dark, dark, light, dark, dark];
        let picture = Picture { width: 4, height: 3, pixels };
        let (columns, rows) = picture.count(|pixel| is_like(pixel, [205, 205, 215], 6));
        assert_eq!((columns.as_slice(), rows.as_slice()), (&[0, 2, 1, 0][..], &[0, 2, 1][..]));
        assert_eq!((span(&columns, 0.0), span(&rows, 1.0), span(&rows, 2.0)), (Some((1, 2)), Some((1, 1)), None));
        let inside = picture.inside(1);
        assert_eq!((inside.width, inside.height, inside.pixels), (2, 1, vec![light, light]));
    }
}
