// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Letters: which of them Python shows, and how it writes a text down.

/// Whether Python writes it as a code, because nobody would see it: control signs, odd spaces, signs that do not exist.
pub fn is_hidden(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_control();
    }
    let (mut buffer, mut shown) = ([0; 5], String::from("a"));
    shown.push_str(c.encode_utf8(&mut buffer));
    // Rust hides the same signs, and also accents that have no letter before them. So there is one here.
    c != ' ' && c.is_whitespace() || !shown.escape_debug().eq(shown.chars())
}

/// A text between quotes, as repr() gives it.
pub fn quoted(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') { '"' } else { '\'' };
    let mut out = String::with_capacity(text.len() + 2);
    out.push(quote);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if is_hidden(c) => match c as u32 {
                code @ ..0x100 => out.push_str(&format!("\\x{code:02x}")),
                code @ ..0x10000 => out.push_str(&format!("\\u{code:04x}")),
                code => out.push_str(&format!("\\U{code:08x}")),
            },
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}
