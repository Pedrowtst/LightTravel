// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Reads the words in a picture with what comes with Windows, on this computer. From vision.py.

use lightsuit_sight::Picture;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::Buffer;
use windows::Win32::System::WinRT::IBufferByteAccess;
use windows::core::{Interface, Result as Done};

use crate::shot::small;
use crate::win::keep_com;
use crate::words::Label;

/// The rows are from top to bottom. Full resolution finds several times more words than a small picture.
pub fn read_labels(image: Picture) -> Result<Vec<Vec<Label>>, String> {
    keep_com();
    read(image).map_err(|why| why.message())
}

fn read(image: Picture) -> Done<Vec<Vec<Label>>> {
    let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() else {
        return Ok(Vec::new()); // Windows cannot read any language of this person
    };
    let scale = f64::from(OcrEngine::MaxImageDimension()?) / image.width.max(image.height) as f64;
    let smaller = (scale < 1.0).then(|| small(image, (image.width as f64 * scale) as usize));
    let image = smaller.as_ref().map_or(image, |smaller| smaller.view());
    let bitmap = bitmap_of(image)?;
    let (wide, high) = (image.width as f64, image.height as f64);
    let mut rows = Vec::new();
    let read = engine.RecognizeAsync(&bitmap)?.join()?;
    for line in &read.Lines()? {
        let mut row = Vec::new();
        for word in &line.Words()? {
            let r = word.BoundingRect()?;
            let [x, y, w, h] = [r.X, r.Y, r.Width, r.Height].map(f64::from);
            row.push(Label {
                text: word.Text()?.to_string_lossy(),
                x: 1000.0 * (x + w / 2.0) / wide,
                y: 1000.0 * (y + h / 2.0) / high,
                w: 1000.0 * w / wide,
                h: 1000.0 * h / high,
            });
        }
        rows.push(row);
    }
    _ = bitmap.Close();
    Ok(rows)
}

pub(crate) fn bitmap_of(image: Picture) -> Done<SoftwareBitmap> {
    let size = image.width * image.height * 4;
    let buffer = Buffer::Create(size as u32)?;
    buffer.SetLength(size as u32)?;
    // Safe: the buffer has just been made that large, and nobody else knows of it.
    let bytes = unsafe { std::slice::from_raw_parts_mut(buffer.cast::<IBufferByteAccess>()?.Buffer()?, size) };
    for (to, from) in bytes.chunks_exact_mut(image.width * 4).zip(image.rows()) {
        to.copy_from_slice(from.as_flattened());
    }
    let (wide, high) = (image.width as i32, image.height as i32);
    SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
        &buffer,
        BitmapPixelFormat::Bgra8,
        wide,
        high,
        BitmapAlphaMode::Ignore,
    )
}
