// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The name that somebody may have meant, found as Python's difflib does it.

const LEAST: f64 = 0.6;

pub fn nearest<'a>(name: &str, known: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let wanted: Vec<char> = name.chars().collect();
    let mut best: Option<(f64, &str)> = None;
    for one in known {
        let letters: Vec<char> = one.chars().collect();
        let same = 2.0 * in_common(&letters, &wanted) as f64 / (letters.len() + wanted.len()).max(1) as f64;
        // Of two that are equally close, the one that comes later in the alphabet.
        if same >= LEAST && best.is_none_or(|(so_far, other)| (same, one) > (so_far, other)) {
            best = Some((same, one));
        }
    }
    best.map(|(_, one)| one)
}

/// How many letters both have, as the longest piece that is in both, and then the same before and after it.
fn in_common(a: &[char], b: &[char]) -> usize {
    let (mut best, mut row) = ((0, 0, 0), vec![0; b.len() + 1]);
    for (i, x) in a.iter().enumerate() {
        let mut next = vec![0; b.len() + 1];
        for (j, y) in b.iter().enumerate() {
            if x == y {
                next[j + 1] = row[j] + 1;
                if next[j + 1] > best.2 {
                    best = (i + 1 - next[j + 1], j + 1 - next[j + 1], next[j + 1]);
                }
            }
        }
        row = next;
    }
    match best {
        (_, _, 0) => 0,
        (i, j, long) => long + in_common(&a[..i], &b[..j]) + in_common(&a[i + long..], &b[j + long..]),
    }
}
