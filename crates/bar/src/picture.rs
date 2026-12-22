// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Writes a picture to a file, for tests. As a PNG that is not packed, because that takes no library.

use std::path::Path;
use std::{fs, io};

/// pixels: rows of blue, green, red and alpha, with the colours already multiplied by alpha.
pub fn save(path: &Path, pixels: &[u8], width: usize, height: usize) -> io::Result<()> {
    let mut rows = Vec::with_capacity(pixels.len() + height);
    for row in pixels.chunks_exact(width * 4) {
        rows.push(0); // as it is, without a filter
        for c in row.chunks_exact(4) {
            let whole = |part: u8| if c[3] == 0 { 0 } else { (part as u32 * 255 / c[3] as u32).min(255) as u8 };
            rows.extend([whole(c[2]), whole(c[1]), whole(c[0]), c[3]]);
        }
    }
    let mut packed = vec![0x78, 0x01];
    let blocks = rows.chunks(65535);
    let last = blocks.len() - 1;
    for (i, block) in blocks.enumerate() {
        packed.push((i == last) as u8);
        packed.extend((block.len() as u16).to_le_bytes());
        packed.extend((!(block.len() as u16)).to_le_bytes());
        packed.extend(block);
    }
    let (a, b) = rows.iter().fold((1u32, 0u32), |(a, b), v| ((a + *v as u32) % 65521, (b + a + *v as u32) % 65521));
    packed.extend((b << 16 | a).to_be_bytes());

    let mut head = vec![];
    head.extend((width as u32).to_be_bytes());
    head.extend((height as u32).to_be_bytes());
    head.extend([8, 6, 0, 0, 0]); // eight bits for each of red, green, blue and alpha
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, data) in [(b"IHDR", &head), (b"IDAT", &packed), (b"IEND", &vec![])] {
        out.extend((data.len() as u32).to_be_bytes());
        let from = out.len();
        out.extend(kind);
        out.extend(data);
        out.extend(check(&out[from..]).to_be_bytes());
    }
    fs::write(path, out)
}

/// The part of a larger picture that lies in this area.
pub fn cut(pixels: &[u8], width: usize, (x, y, w, h): (usize, usize, usize, usize)) -> Vec<u8> {
    (y..y + h).flat_map(|row| &pixels[(row * width + x) * 4..][..w * 4]).copied().collect()
}

fn check(data: &[u8]) -> u32 {
    let table: Vec<u32> =
        (0..256).map(|n| (0..8).fold(n, |c, _| if c & 1 == 1 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 })).collect();
    !data.iter().fold(!0, |c, v| table[((c ^ *v as u32) & 255) as usize] ^ (c >> 8))
}
