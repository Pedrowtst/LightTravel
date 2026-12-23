// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Names of programs that run commands, and names in quotes for messages.

/// Where what is typed runs as a command. A space stands for one space, and * for any number of them.
const TERMINALS: [&str; 16] = [
    "power*shell",
    "pwsh",
    "cmd",
    "wt",
    "windows*terminal",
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

/// Whether one of these names stands in a text as a word of its own.
pub fn names_terminal(text: &str) -> bool {
    let text: Vec<char> = text.chars().map(fold).collect();
    let is_in_a_word = |i: usize| text.get(i).is_some_and(|c| c.is_alphanumeric() || *c == '_');
    let ends = |i: usize, name: &str| {
        let mut at = i;
        for c in name.chars() {
            match (c, text.get(at)) {
                ('*', _) => at += text[at..].iter().take_while(|c| is_space(**c)).count(),
                (_, Some(there)) if *there == c => at += 1,
                _ => return None,
            }
        }
        Some(at)
    };
    (0..text.len())
        .filter(|i| *i == 0 || !is_in_a_word(i - 1))
        .any(|i| TERMINALS.iter().any(|name| ends(i, name).is_some_and(|end| !is_in_a_word(end))))
}

/// Letters that count as the same one, because capitals do not matter.
fn fold(c: char) -> char {
    match c {
        'ſ' => 's',
        'ı' => 'i',
        _ => c.to_lowercase().next().unwrap_or(c),
    }
}

/// Four more signs count as a space than Rust has.
pub fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\x1c'..='\x1f').contains(&c)
}

/// A text in quotes, with nothing in it that could not be seen.
pub fn quoted(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') { '"' } else { '\'' };
    let mut out = String::from(quote);
    for c in text.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote || c == '\\' => out.extend(['\\', c]),
            c if c.is_control() => out.push_str(&format!("\\x{:02x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Python version of commit RECORDED wrote what stands in names.json.
    #[test]
    fn names_mean_the_same_as_ever() {
        let expected: serde_json::Value = serde_json::from_str(include_str!("../tests/expected/names.json")).unwrap();
        for (text, is_one) in expected["terminals"].as_object().unwrap() {
            assert_eq!(names_terminal(text), is_one.as_bool().unwrap(), "{text:?}");
        }
        for (text, written) in expected["quoted"].as_object().unwrap() {
            assert_eq!(quoted(text), written.as_str().unwrap());
        }
    }
}
