// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Just enough JSON to pass it on. Nothing is turned into objects: a value is the part of a text that holds it.
//! It is written as AI apps have always got it from LightTravel, with a space after each comma and each colon.

const DEEPEST: usize = 500; // lists inside each other. A text can ask for any number of them
const SPACE: [char; 4] = [' ', '\t', '\n', '\r'];

/// One value, without spaces around it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Json<'a>(&'a str);

impl<'a> Json<'a> {
    /// Nothing when it is not JSON.
    pub fn read(text: &'a [u8]) -> Option<Self> {
        let text = std::str::from_utf8(text).ok()?;
        let text = text.strip_prefix('\u{feff}').unwrap_or(text).trim_matches(SPACE);
        (end(text.as_bytes(), 0, 0)? == text.len()).then_some(Json(text))
    }

    /// A part of an object. When a name is there twice, the last one counts.
    pub fn get(self, name: &str) -> Option<Json<'a>> {
        self.fields().filter(|(key, _)| key.text() == name).last().map(|(_, value)| value)
    }

    /// The names and values of an object, and nothing when it is something else.
    pub fn fields(self) -> impl Iterator<Item = (Json<'a>, Json<'a>)> {
        Parts::of(self, '{').map(|(key, value)| (key.unwrap_or(value), value))
    }

    pub fn items(self) -> impl Iterator<Item = Json<'a>> {
        Parts::of(self, '[').map(|(_, value)| value)
    }

    pub fn is_object(self) -> bool {
        self.0.starts_with('{')
    }

    pub fn is_list(self) -> bool {
        self.0.starts_with('[')
    }

    pub fn is_null(self) -> bool {
        self.0 == "null"
    }

    /// Whether it says so little that something else counts instead.
    pub fn is_nothing(self) -> bool {
        let empty =
            |ends: [char; 2]| self.0.starts_with(ends[0]) && self.0[1..].trim_start_matches(SPACE).starts_with(ends[1]);
        matches!(self.0, "null" | "false" | "0" | "-0" | "0.0" | "\"\"") || empty(['[', ']']) || empty(['{', '}'])
    }

    /// What it says, as a text.
    pub fn text(self) -> String {
        match self.0 {
            "null" => "None".into(),
            "true" => "True".into(),
            "false" => "False".into(),
            text if text.starts_with('"') => {
                let mut said = String::with_capacity(text.len());
                letters(text, |piece| match piece {
                    Piece::Run(run) => said.push_str(run),
                    Piece::One(letter) => said.push(letter),
                    Piece::Half(_) => said.push(char::REPLACEMENT_CHARACTER),
                });
                said
            }
            text => text.into(),
        }
    }

    pub fn write(self, out: &mut String) {
        let (text, mut at) = (self.0, 0);
        while at < text.len() {
            let to = match text.as_bytes()[at] {
                b'"' => string_end(text.as_bytes(), at).unwrap_or(text.len()),
                _ => at + 1,
            };
            match &text[at..to] {
                "," => out.push_str(", "),
                ":" => out.push_str(": "),
                " " | "\t" | "\n" | "\r" => {}
                string if string.starts_with('"') => {
                    out.push('"');
                    letters(string, |piece| match piece {
                        Piece::Run(run) => out.push_str(run),
                        Piece::One(letter) => push(out, letter),
                        Piece::Half(half) => out.push_str(&format!("\\u{half:04x}")),
                    });
                    out.push('"');
                }
                other => out.push_str(other),
            }
            at = to;
        }
    }

    pub fn written(self) -> String {
        let mut out = String::with_capacity(self.0.len());
        self.write(&mut out);
        out
    }
}

/// A text as JSON.
pub fn quoted(text: &str) -> String {
    let mut out = String::from('"');
    text.chars().for_each(|letter| push(&mut out, letter));
    out.push('"');
    out
}

fn push(out: &mut String, letter: char) {
    match letter {
        '"' => out.push_str("\\\""),
        '\\' => out.push_str("\\\\"),
        '\n' => out.push_str("\\n"),
        '\r' => out.push_str("\\r"),
        '\t' => out.push_str("\\t"),
        '\u{8}' => out.push_str("\\b"),
        '\u{c}' => out.push_str("\\f"),
        ..' ' => out.push_str(&format!("\\u{:04x}", letter as u32)),
        _ => out.push(letter),
    }
}

/// Goes through an object or a list that has been checked already.
struct Parts<'a> {
    text: &'a str,
    at: usize,
    named: bool,
}

impl<'a> Parts<'a> {
    fn of(value: Json<'a>, begin: char) -> Self {
        let text = if value.0.starts_with(begin) { value.0 } else { "" };
        Parts { text, at: 1, named: begin == '{' }
    }

    fn next_value(&mut self) -> Option<Json<'a>> {
        let from = space(self.text.as_bytes(), self.at);
        let to = end(self.text.as_bytes(), from, 0)?;
        self.at = space(self.text.as_bytes(), to) + 1; // after the comma, the colon or the end
        Some(Json(&self.text[from..to]))
    }
}

impl<'a> Iterator for Parts<'a> {
    type Item = (Option<Json<'a>>, Json<'a>);

    fn next(&mut self) -> Option<Self::Item> {
        let key = if self.named { Some(self.next_value()?) } else { None };
        Some((key, self.next_value()?))
    }
}

fn space(text: &[u8], at: usize) -> usize {
    at + text.get(at..).map_or(0, |rest| rest.iter().take_while(|c| b" \t\n\r".contains(c)).count())
}

/// Where the value that begins here ends.
fn end(text: &[u8], at: usize, deep: usize) -> Option<usize> {
    let begin = *text.get(at)?;
    if begin == b'"' {
        return string_end(text, at);
    }
    if begin != b'{' && begin != b'[' {
        return word_end(text, at);
    }
    let close = begin + 2; // so far apart are both pairs
    let mut at = space(text, at + 1);
    if text.get(at) == Some(&close) {
        return Some(at + 1);
    }
    if deep == DEEPEST {
        return None;
    }
    loop {
        if begin == b'{' {
            at = space(text, string_end(text, at)?);
            if text.get(at) != Some(&b':') {
                return None;
            }
            at = space(text, at + 1);
        }
        at = space(text, end(text, at, deep + 1)?);
        match *text.get(at)? {
            b',' => at = space(text, at + 1),
            c if c == close => return Some(at + 1),
            _ => return None,
        }
    }
}

fn string_end(text: &[u8], at: usize) -> Option<usize> {
    if text.get(at) != Some(&b'"') {
        return None;
    }
    let mut at = at + 1;
    loop {
        at += match *text.get(at)? {
            b'"' => return Some(at + 1),
            b'\\' => match *text.get(at + 1)? {
                b'u' if text.get(at + 2..at + 6)?.iter().all(u8::is_ascii_hexdigit) => 6,
                b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => 2,
                _ => return None,
            },
            ..b' ' => return None,
            _ => 1,
        };
    }
}

fn word_end(text: &[u8], at: usize) -> Option<usize> {
    for word in ["null", "true", "false", "NaN", "Infinity", "-Infinity"] {
        if text[at..].starts_with(word.as_bytes()) {
            return Some(at + word.len());
        }
    }
    let digits = |at: usize| text[at.min(text.len())..].iter().take_while(|c| c.is_ascii_digit()).count();
    let mut at = at + usize::from(text[at] == b'-');
    at += match digits(at) {
        0 => return None,
        _ if text[at] == b'0' => 1,
        many => many,
    };
    if text.get(at) == Some(&b'.') && digits(at + 1) > 0 {
        at += 1 + digits(at + 1);
    }
    if matches!(text.get(at), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(text.get(at + 1), Some(b'+' | b'-')));
        if digits(at + 1 + sign) > 0 {
            at += 1 + sign + digits(at + 1 + sign);
        }
    }
    Some(at)
}

enum Piece<'a> {
    Run(&'a str),
    One(char),
    Half(u32), // of a sign such as an emoji, which has lost its other half
}

/// What stands in a string that has been checked already, without its escapes.
fn letters<'a>(string: &'a str, mut each: impl FnMut(Piece<'a>)) {
    let mut rest = &string[1..string.len() - 1];
    let code = |rest: &str| (rest.starts_with("\\u")).then(|| u32::from_str_radix(&rest[2..6], 16).unwrap_or(0));
    while let Some(at) = rest.find('\\') {
        if at > 0 {
            each(Piece::Run(&rest[..at]));
        }
        rest = &rest[at..];
        let Some(first) = code(rest) else {
            each(Piece::One(match rest.as_bytes()[1] {
                b'b' => '\u{8}',
                b'f' => '\u{c}',
                b'n' => '\n',
                b'r' => '\r',
                b't' => '\t',
                other => other.into(),
            }));
            rest = &rest[2..];
            continue;
        };
        rest = &rest[6..];
        match (first, code(rest)) {
            (0xD800..0xDC00, Some(second @ 0xDC00..0xE000)) => {
                let both = 0x10000 + ((first - 0xD800) << 10) + (second - 0xDC00);
                each(Piece::One(char::from_u32(both).unwrap_or(char::REPLACEMENT_CHARACTER)));
                rest = &rest[6..];
            }
            _ => each(char::from_u32(first).map_or(Piece::Half(first), Piece::One)),
        }
    }
    if !rest.is_empty() {
        each(Piece::Run(rest));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(text: &str) -> Option<String> {
        Json::read(text.as_bytes()).map(Json::written)
    }

    #[test]
    fn it_is_written_as_ever() {
        for (text, same) in [
            (r#" {"a":1,"b" :[ true,null , -0.5e+3 ], "c":{}}  "#, r#"{"a": 1, "b": [true, null, -0.5e+3], "c": {}}"#),
            (r#""\u00e9\u0007\/\u0022\ud83d\ude00\b""#, r#""é\u0007/\"😀\b""#),
            (r#""cut in half: \ud83d""#, r#""cut in half: \ud83d""#),
            ("\u{feff}[NaN, -Infinity]", "[NaN, -Infinity]"),
        ] {
            assert_eq!(written(text).as_deref(), Some(same));
        }
    }

    #[test]
    fn what_is_not_json_is_refused() {
        let deep = "[".repeat(100_000);
        for text in [
            "",
            "{",
            "[1,]",
            "{\"a\"}",
            "{a:1}",
            "01",
            "1.",
            "+1",
            "'a'",
            "\"a\nb\"",
            r#""\x""#,
            r#""\u12g4""#,
            "[1] 2",
            "nul",
            "-",
            &deep,
        ] {
            assert_eq!(written(text), None, "{text:.20}");
        }
    }

    #[test]
    fn its_parts() {
        let value = Json::read(br#"{"a": [1, "x"], "b": {"a": 2}, "a" : [ 3 , "\u0041]" ]}"#).unwrap();
        let items: Vec<String> = value.get("a").unwrap().items().map(Json::text).collect();
        assert_eq!(items, ["3", "A]"]);
        assert_eq!(value.get("b").unwrap().get("a").unwrap().text(), "2");
        assert_eq!((value.get("c"), value.items().count()), (None, 0));
        assert!(Json::read(b"[ ]").unwrap().is_nothing() && !Json::read(b"[0]").unwrap().is_nothing());
    }
}
