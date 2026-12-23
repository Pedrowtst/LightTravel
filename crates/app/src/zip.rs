// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Unpacks a download. Windows can do that only by starting another program, and an update must not depend on one: whoever
//! has a Lightsuit that cannot unpack gets no newer one, either.
//!
//! The format is that of RFC 1951 and of PKWARE's APPNOTE, as far as a package of Lightsuit uses it. Whoever calls this has
//! compared the fingerprint of the file before, so it does not have to be clever about damaged ones, only never crash.

use std::io;
use std::path::{Component, Path};

const MOST: usize = 200_000_000; // bytes in one file
const END: &[u8] = b"PK\x05\x06";
const ENTRY: &[u8] = b"PK\x01\x02";

/// Writes everything in it into this folder.
pub fn unpack(zip: &[u8], into: &Path) -> io::Result<()> {
    for (name, data) in files(zip).ok_or(io::ErrorKind::InvalidData)? {
        let path = Path::new(&name);
        if !path.components().all(|part| matches!(part, Component::Normal(_))) || name.contains(':') {
            return Err(io::ErrorKind::InvalidData.into()); // it would lead out of the folder
        }
        let path = into.join(path);
        if name.ends_with('/') {
            std::fs::create_dir_all(path)?;
            continue;
        }
        path.parent().map_or(Ok(()), std::fs::create_dir_all)?;
        std::fs::write(path, data)?;
    }
    Ok(())
}

fn number(data: &[u8], at: usize, bytes: usize) -> Option<usize> {
    Some(data.get(at..at + bytes)?.iter().rev().fold(0, |all, byte| all << 8 | usize::from(*byte)))
}

/// The names of all files, and what is in them. Nothing when it is not a zip.
fn files(zip: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
    // The list of them is at the end, with where it begins.
    let end = (0..=zip.len().checked_sub(22)?).rev().take(66_000).find(|at| zip[*at..].starts_with(END))?;
    let (many, mut at) = (number(zip, end + 10, 2)?, number(zip, end + 16, 4)?);
    let mut found = Vec::new();
    for _ in 0..many {
        if !zip.get(at..)?.starts_with(ENTRY) {
            return None;
        }
        let [how, name, extra, comment] = [10, 28, 30, 32].map(|part| number(zip, at + part, 2));
        let [packed, size, start] = [20, 24, 42].map(|part| number(zip, at + part, 4));
        let (name, start) = (name?, start?);
        let text = std::str::from_utf8(zip.get(at + 46..at + 46 + name)?).ok()?;
        // In front of the data stands the name once more, and other things that may be longer there.
        let data = start + 30 + number(zip, start + 26, 2)? + number(zip, start + 28, 2)?;
        let data = zip.get(data..data + packed?)?;
        let data = match how? {
            0 => data.to_vec(),
            8 => inflate(data, size?)?,
            _ => return None,
        };
        if data.len() != size? {
            return None;
        }
        found.push((text.to_string(), data));
        at += 46 + name + extra? + comment?;
    }
    Some(found)
}

/// Bits, from the lowest one of each byte on.
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    held: u64,
    many: u32,
}

impl Bits<'_> {
    fn take(&mut self, many: u32) -> Option<usize> {
        while self.many < many {
            self.held |= u64::from(*self.data.get(self.at)?) << self.many;
            (self.at, self.many) = (self.at + 1, self.many + 8);
        }
        let bits = self.held & ((1 << many) - 1);
        (self.held, self.many) = (self.held >> many, self.many - many);
        Some(bits as usize)
    }

    /// The next letter of a code.
    fn letter(&mut self, code: &Code) -> Option<usize> {
        let (mut bits, mut first, mut before) = (0, 0, 0);
        for many in &code.many {
            bits |= self.take(1)?;
            if bits < first + many {
                return Some(code.letters[before + bits - first]);
            }
            before += many;
            first = (first + many) << 1;
            bits <<= 1;
        }
        None
    }
}

/// A code of Huffman: how many letters have each length, and all letters in the order of their codes.
struct Code {
    many: [usize; 15],
    letters: Vec<usize>,
}

impl Code {
    fn new(lengths: &[usize]) -> Code {
        let mut many = [0; 15];
        lengths.iter().filter(|long| **long > 0).for_each(|long| many[long - 1] += 1);
        let mut letters: Vec<usize> = (0..lengths.len()).filter(|letter| lengths[*letter] > 0).collect();
        letters.sort_by_key(|letter| lengths[*letter]);
        Code { many, letters }
    }
}

/// Undoes "deflate". Nothing when the data is damaged, or when more comes out than there should be.
fn inflate(data: &[u8], size: usize) -> Option<Vec<u8>> {
    let mut bits = Bits { data, at: 0, held: 0, many: 0 };
    let mut out = Vec::with_capacity(size.min(MOST));
    loop {
        let (is_last, how) = (bits.take(1)? == 1, bits.take(2)?);
        match how {
            0 => {
                bits.take(bits.many % 8)?; // up to the next whole byte
                let (long, _) = (bits.take(16)?, bits.take(16)?);
                for _ in 0..long {
                    out.push(bits.take(8)? as u8);
                }
            }
            1 => {
                let lengths = [(8, 144), (9, 112), (7, 24), (8, 8)].map(|(long, many)| vec![long; many]).concat();
                copy(&mut bits, &Code::new(&lengths), &Code::new(&[5; 30]), &mut out, size)?;
            }
            2 => {
                let (letters, places) = codes(&mut bits)?;
                copy(&mut bits, &letters, &places, &mut out, size)?;
            }
            _ => return None,
        }
        if is_last || out.len() > size {
            return (out.len() == size).then_some(out);
        }
    }
}

/// The two codes of a block, which are written in a third one.
fn codes(bits: &mut Bits) -> Option<(Code, Code)> {
    const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
    let (letters, places, own) = (bits.take(5)? + 257, bits.take(5)? + 1, bits.take(4)? + 4);
    let mut lengths = [0; 19];
    for at in &ORDER[..own] {
        lengths[*at] = bits.take(3)?;
    }
    let (code, mut lengths) = (Code::new(&lengths), Vec::new());
    while lengths.len() < letters + places {
        let (long, again) = match bits.letter(&code)? {
            16 => (*lengths.last()?, 3 + bits.take(2)?),
            17 => (0, 3 + bits.take(3)?),
            18 => (0, 11 + bits.take(7)?),
            long => (long, 1),
        };
        lengths.resize(lengths.len() + again, long);
    }
    (lengths.len() == letters + places).then(|| (Code::new(&lengths[..letters]), Code::new(&lengths[letters..])))
}

/// One block: letters, and parts that were there before.
fn copy(bits: &mut Bits, letters: &Code, places: &Code, out: &mut Vec<u8>, size: usize) -> Option<()> {
    loop {
        match bits.letter(letters)? {
            letter @ 0..256 => out.push(letter as u8),
            256 => return Some(()),
            // Both numbers are given roughly by a letter, and then exactly by some more bits.
            285 => repeat(out, 258, far(bits, places)?)?,
            letter @ 257..285 => {
                let step = letter - 257;
                let more = (step / 4).saturating_sub(1) as u32;
                let long = if step < 8 { step + 3 } else { ((4 + step % 4) << more) + 3 };
                let long = long + bits.take(more)?;
                repeat(out, long, far(bits, places)?)?;
            }
            _ => return None,
        }
        if out.len() > size {
            return None;
        }
    }
}

fn far(bits: &mut Bits, places: &Code) -> Option<usize> {
    let step = bits.letter(places)?;
    let more = (step / 2).saturating_sub(1) as u32;
    let far = if step < 4 { step + 1 } else { ((2 + step % 2) << more) + 1 };
    (step < 30).then_some(far + bits.take(more)?)
}

fn repeat(out: &mut Vec<u8>, long: usize, far: usize) -> Option<()> {
    let from = out.len().checked_sub(far)?;
    (from..from + long).for_each(|at| out.push(out[at])); // which may reach into what it has just written
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// tests/packed.zip was made by Python's zipfile: a text, one that repeats itself, chance, zeros, and an empty file, by
    /// the levels from 0 to 9, and also without any packing. Their names say what has to come out.
    #[test]
    fn everything_comes_out_as_python_has_put_it_in() {
        let all = files(include_bytes!("../tests/packed.zip")).unwrap();
        assert_eq!(all.len(), 41);
        for (name, data) in &all {
            let text = (0..3000).flat_map(|n: u32| format!("line {} of {}\n", n * n % 977, n % 13).into_bytes());
            let wanted: Vec<u8> = match name.rsplit('/').next().unwrap() {
                "text" if name.starts_with("plain") => text.take(5000).collect(),
                "text" => text.collect(),
                "again" => b"abc".repeat(30_000),
                "zeros" => vec![0; 100_000],
                "empty" => vec![],
                // The same small generator as in the script that made it.
                _ => (0..70_000u32)
                    .scan(1u32, |state, _| {
                        *state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                        Some((*state >> 16) as u8)
                    })
                    .collect(),
            };
            assert!(*data == wanted, "{name}");
        }
    }

    #[test]
    fn damaged_ones_are_refused_and_never_crash() {
        let good = include_bytes!("../tests/packed.zip");
        assert!(files(b"").is_none() && files(b"PK").is_none() && files(&good[..good.len() - 9]).is_none());
        let mut state = 7u32;
        for _ in 0..400 {
            let mut bad = good.to_vec();
            for _ in 0..3 {
                state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                let at = state as usize % bad.len();
                bad[at] ^= 1 << (state >> 29);
            }
            let _ = files(&bad);
        }
    }

    #[test]
    fn nothing_leaves_the_folder() {
        let place = std::env::temp_dir().join(format!("lightsuit-zip-{}", std::process::id()));
        std::fs::create_dir_all(&place).unwrap();
        for name in ["../out.txt", "/out.txt", "a/../../out.txt", "C:/out.txt", "a:b"] {
            let mut zip =
                [b"PK\x03\x04".as_slice(), &[0; 22], &[name.len() as u8, 0, 0, 0], name.as_bytes(), b"x"].concat();
            let start = zip.len() as u8;
            zip.extend(
                [ENTRY, &[0; 16], &[1, 0, 0, 0, 1, 0, 0, 0, name.len() as u8, 0], &[0; 16], name.as_bytes()].concat(),
            );
            zip.extend([END, &[0; 6], &[1, 0], &[0; 4], &[start, 0, 0, 0, 0, 0]].concat());
            assert_eq!(files(&zip).unwrap(), [(name.to_string(), b"x".to_vec())]);
            assert_eq!(unpack(&zip, &place).unwrap_err().kind(), io::ErrorKind::InvalidData, "{name}");
        }
        std::fs::remove_dir(&place).unwrap();
    }
}
