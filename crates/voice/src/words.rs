// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Looking for words in a text, the way the patterns of the Python version do.

use lightsuit_policy::is_letter;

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
    fn beginnings_and_ends() {
        assert_eq!(after("Onde ESTÁ o Save", &["onde está"]), Some(("onde está", " o Save")));
        assert_eq!(after("circle", &["circles", "circle"]), Some(("circle", "")));
        assert_eq!(before("Save em VERMELHO", &["em vermelho"]), Some("Save "));
        assert_eq!(before("x", &["em vermelho"]), None);
    }
}
