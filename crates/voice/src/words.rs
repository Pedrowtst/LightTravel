// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Looking for words in a text, the way the patterns of the Python version do.

use windows::Win32::Globalization::{NormalizationKD, NormalizeString};

/// How two texts are compared: without accents, capitals and signs. _norm() in app_launcher.py.
pub fn norm(text: &str) -> String {
    let is_accent = |c: &char| matches!(*c as u32, 0x300..=0x36F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F);
    let plain: String = taken_apart(text).chars().filter(|c| !is_accent(c)).flat_map(char::to_lowercase).collect();
    let words = plain.split(|c: char| !c.is_ascii_alphanumeric()).filter(|word| !word.is_empty());
    words.collect::<Vec<_>>().join(" ")
}

/// Each letter with an accent as two characters. Windows knows how.
fn taken_apart(text: &str) -> String {
    if text.is_ascii() {
        return text.to_owned();
    }
    let wide: Vec<u16> = text.encode_utf16().collect();
    let mut apart = vec![0; wide.len() * 18]; // nothing gets longer than that
    // SAFETY: both are slices, and Windows gets told how long they are.
    let size = unsafe { NormalizeString(NormalizationKD, &wide, Some(&mut apart)) };
    if size > 0 { String::from_utf16_lossy(&apart[..size as usize]) } else { text.to_owned() }
}

pub fn is_letter(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Capitals do not count. Every character stays one, so that places in both texts are the same.
pub fn low(text: &str) -> String {
    text.chars().map(|c| c.to_lowercase().next().unwrap_or(c)).collect()
}

/// Whether one of these stands in a text as words of its own. All of them have to be in small letters.
pub fn says(text: &str, words: &[&str]) -> bool {
    let text = low(text);
    words.iter().any(|word| text.match_indices(word).any(|(at, _)| stands_alone(&text, at, at + word.len())))
}

fn stands_alone(text: &str, start: usize, end: usize) -> bool {
    !text[..start].ends_with(is_letter) && !text[end..].starts_with(is_letter)
}

/// Something that runs commands. TERMINAL in app_launcher.py.
pub fn names_a_terminal(text: &str) -> bool {
    const WORDS: [&str; 14] = [
        "pwsh",
        "cmd",
        "wt",
        "terminal",
        "command prompt",
        "prompt de comando",
        "conhost",
        "wsl",
        "git bash",
        "bash",
        "cscript",
        "wscript",
        "mshta",
        "rundll32",
    ];
    let text = low(text);
    let in_two = |first: &str, second: &str| {
        text.match_indices(first).any(|(at, _)| {
            let rest = text[at + first.len()..].trim_start();
            let end = text.len() - rest.len() + second.len();
            rest.starts_with(second) && stands_alone(&text, at, end)
        })
    };
    says(&text, &WORDS) || in_two("power", "shell") || in_two("windows", "terminal")
}

/// What follows after one of these beginnings, and which one it was. Capitals do not count.
pub fn after<'a, 'b>(text: &'a str, beginnings: &[&'b str]) -> Option<(&'b str, &'a str)> {
    beginnings.iter().find_map(|beginning| {
        let end = text.char_indices().nth(beginning.chars().count()).map_or(text.len(), |(at, _)| at);
        (low(&text[..end]) == *beginning).then(|| (*beginning, &text[end..]))
    })
}

/// What stands before one of these ends.
pub fn before<'a>(text: &'a str, ends: &[&str]) -> Option<&'a str> {
    ends.iter().find_map(|end| {
        let start = text.char_indices().rev().nth(end.chars().count() - 1)?.0;
        (low(&text[start..]) == *end).then(|| &text[..start])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_stand_alone() {
        assert!(says("What is this?", &["what"]) && says("o que é", &["o que"]) && says("NÃO!", &["não"]));
        assert!(!says("whatever", &["what"]) && !says("somewhat", &["what"]) && !says("what_", &["what"]));
        assert!(!says("reopened", &["open"]) && !says("ação", &["a"]), "a letter with an accent is one, too");
    }

    #[test]
    fn terminals() {
        for text in [
            "PowerShell",
            "power   shell",
            "Run cmd.exe",
            "Windows Terminal",
            "WindowsTerminal",
            "git bash",
            "wt",
            "wsl -d x",
        ] {
            assert!(names_a_terminal(text), "{text}");
        }
        for text in ["powers hell", "command", "commander", "Terminals", "bashful", "powershells", "Newton", "windows"]
        {
            assert!(!names_a_terminal(text), "{text}");
        }
    }

    #[test]
    fn beginnings_and_ends() {
        assert_eq!(after("Onde ESTÁ o Save", &["onde está"]), Some(("onde está", " o Save")));
        assert_eq!(after("circle", &["circles", "circle"]), Some(("circle", "")));
        assert_eq!(before("Save em VERMELHO", &["em vermelho"]), Some("Save "));
        assert_eq!(before("x", &["em vermelho"]), None);
    }
}
