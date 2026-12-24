// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Reads TOML, to see that a change to somebody's settings has changed nothing else in them, and writes a table of it. It
//! accepts and refuses what TOML 1.0 does. Numbers and dates stay as they are written, because they are only compared.

use std::collections::{BTreeMap, BTreeSet};
use std::mem::take;

use crate::json::quoted;

const SPACE: &[u8] = b" \t";
const DEEPEST: usize = 200; // lists inside each other

#[derive(Clone, Debug, PartialEq)]
pub enum Toml {
    Text(String),
    /// A number, a date, true or false.
    Word(String),
    List(Vec<Toml>),
    Table(Table),
}

pub type Table = BTreeMap<String, Toml>;
type Key = Vec<String>;

/// A table with its header, and the tables inside it below.
pub fn write(header: &str, table: &Table, end: &str) -> String {
    let (tables, values): (Vec<_>, Vec<_>) = table.iter().partition(|(_, value)| matches!(value, Toml::Table(_)));
    let mut parts = vec![];
    if !values.is_empty() || tables.is_empty() {
        let lines = values.iter().map(|(name, value)| format!("{} = {}{end}", key(name), written(value)));
        parts.push(format!("[{header}]{end}{}", lines.collect::<String>()));
    }
    for (name, value) in tables {
        if let Toml::Table(inner) = value {
            parts.push(write(&format!("{header}.{}", key(name)), inner, end));
        }
    }
    parts.join(end)
}

fn key(name: &str) -> String {
    let is_bare = !name.is_empty() && name.bytes().all(|sign| sign.is_ascii_alphanumeric() || b"_-".contains(&sign));
    if is_bare { name.into() } else { quoted(name) }
}

fn written(value: &Toml) -> String {
    match value {
        Toml::Text(text) => quoted(text),
        Toml::Word(word) => word.clone(),
        Toml::List(list) => format!("[{}]", list.iter().map(written).collect::<Vec<_>>().join(", ")),
        Toml::Table(table) => {
            let pairs: Vec<_> =
                table.iter().map(|(name, value)| format!("{} = {}", key(name), written(value))).collect();
            format!("{{{}}}", pairs.join(", "))
        }
    }
}

/// Nothing when it is not TOML.
pub fn read(text: &str) -> Option<Table> {
    let text = text.replace("\r\n", "\n");
    let mut from = Reader { text: &text, at: 0, deep: 0 };
    let (mut all, mut header) = (Table::new(), Key::new());
    // Tables that cannot be opened again: at once, or from the next header on. And those that were written in one piece.
    let (mut opened, mut opened_later, mut whole) = (BTreeSet::<Key>::new(), BTreeSet::new(), Vec::<Key>::new());
    if text.contains('\0') {
        return None;
    }
    loop {
        from.skip(SPACE);
        match from.next() {
            0 => return Some(all),
            b'\n' | b'#' => {}
            b'[' => {
                let ends = if from.text[from.at..].starts_with("[[") { "]]" } else { "]" };
                from.at += ends.len();
                from.skip(SPACE);
                header = from.key()?;
                opened.extend(take(&mut opened_later));
                if whole.iter().any(|part| header.starts_with(part)) || ends == "]" && opened.contains(&header) {
                    return None;
                }
                if ends == "]" {
                    nest(&mut all, &header, true)?;
                } else {
                    opened.retain(|part| !part.starts_with(&header)); // it is about the next one of the list now
                    whole.retain(|part| !part.starts_with(&header));
                    let (last, parents) = header.split_last()?;
                    let list = nest(&mut all, parents, true)?.entry(last.clone()).or_insert(Toml::List(vec![]));
                    let Toml::List(list) = list else { return None };
                    list.push(Toml::Table(Table::new()));
                }
                opened.insert(header.clone());
                from.expect(ends)?;
            }
            _ => {
                let (key, value) = from.pair()?;
                let (last, parents) = key.split_last()?;
                for many in 1..key.len() {
                    let part = [&header, &key[..many]].concat();
                    if opened.contains(&part) {
                        return None;
                    }
                    opened_later.insert(part);
                }
                let parents = [&header, parents].concat();
                if whole.iter().any(|part| parents.starts_with(part)) {
                    return None;
                }
                if matches!(value, Toml::List(_) | Toml::Table(_)) {
                    whole.push([&header[..], &key].concat());
                }
                let table = nest(&mut all, &parents, true)?;
                if table.insert(last.clone(), value).is_some() {
                    return None;
                }
            }
        }
        from.skip(SPACE);
        from.comment()?;
        match from.next() {
            0 => return Some(all),
            b'\n' => from.at += 1,
            _ => return None,
        }
    }
}

/// The table with this name, which is made when it is not there yet. Of a list of tables, it is the last one.
fn nest<'a>(mut table: &'a mut Table, key: &[String], lists: bool) -> Option<&'a mut Table> {
    for name in key {
        table = match table.entry(name.clone()).or_insert_with(|| Toml::Table(Table::new())) {
            Toml::Table(table) => table,
            Toml::List(list) if lists => match list.last_mut()? {
                Toml::Table(table) => table,
                _ => return None,
            },
            _ => return None,
        };
    }
    Some(table)
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
    deep: usize,
}

impl Reader<'_> {
    /// The next byte, and 0 at the end.
    fn next(&self) -> u8 {
        self.text.as_bytes().get(self.at).copied().unwrap_or(0)
    }

    fn letter(&mut self) -> Option<char> {
        let letter = self.text[self.at..].chars().next()?;
        self.at += letter.len_utf8();
        Some(letter)
    }

    fn skip(&mut self, these: &[u8]) {
        while these.contains(&self.next()) {
            self.at += 1;
        }
    }

    fn expect(&mut self, words: &str) -> Option<()> {
        self.text[self.at..].starts_with(words).then(|| self.at += words.len())
    }

    fn comment(&mut self) -> Option<()> {
        if self.next() == b'#' {
            let text = self.text[self.at..].split('\n').next()?;
            self.at += text.len();
            return (!text.contains(|c: char| c.is_ascii_control() && c != '\t')).then_some(());
        }
        Some(())
    }

    /// Between the parts of a list there can be anything that says nothing.
    fn gap(&mut self) -> Option<()> {
        loop {
            self.skip(b" \t\n");
            if self.next() != b'#' {
                return Some(());
            }
            self.comment()?;
        }
    }

    fn pair(&mut self) -> Option<(Key, Toml)> {
        let key = self.key()?;
        self.expect("=")?;
        self.skip(SPACE);
        Some((key, self.value()?))
    }

    fn key(&mut self) -> Option<Key> {
        let mut key = vec![];
        loop {
            key.push(match self.next() {
                b'\'' => self.plain("'")?,
                b'"' => self.text("\"")?,
                _ => {
                    let rest = &self.text[self.at..];
                    let end =
                        rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_')).unwrap_or(rest.len());
                    self.at += end;
                    (end > 0).then(|| rest[..end].to_string())?
                }
            });
            self.skip(SPACE);
            if self.next() != b'.' {
                return Some(key);
            }
            self.at += 1;
            self.skip(SPACE);
        }
    }

    fn value(&mut self) -> Option<Toml> {
        let rest = &self.text[self.at..];
        Some(match self.next() {
            b'"' => Toml::Text(self.text(if rest.starts_with("\"\"\"") { "\"\"\"" } else { "\"" })?),
            b'\'' => Toml::Text(self.plain(if rest.starts_with("'''") { "'''" } else { "'" })?),
            begin @ (b'[' | b'{') => {
                self.deep += 1;
                self.at += 1;
                let value = match begin {
                    _ if self.deep > DEEPEST => return None,
                    b'[' => Toml::List(self.list()?),
                    _ => Toml::Table(self.table()?),
                };
                self.deep -= 1;
                self.at += 1;
                value
            }
            _ => {
                let word = &rest[..word(rest.as_bytes())?];
                self.at += word.len();
                Toml::Word(word.into())
            }
        })
    }

    fn list(&mut self) -> Option<Vec<Toml>> {
        let mut list = vec![];
        loop {
            self.gap()?;
            if self.next() == b']' {
                return Some(list);
            }
            list.push(self.value()?);
            self.gap()?;
            match self.next() {
                b',' => self.at += 1,
                b']' => return Some(list),
                _ => return None,
            }
        }
    }

    fn table(&mut self) -> Option<Table> {
        let (mut table, mut whole) = (Table::new(), Vec::<Key>::new());
        self.skip(SPACE);
        if self.next() == b'}' {
            return Some(table);
        }
        loop {
            let (key, value) = self.pair()?;
            let (last, parents) = key.split_last()?;
            if whole.iter().any(|part| key.starts_with(part)) {
                return None;
            }
            if matches!(value, Toml::List(_) | Toml::Table(_)) {
                whole.push(key.clone());
            }
            if nest(&mut table, parents, false)?.insert(last.clone(), value).is_some() {
                return None;
            }
            self.skip(SPACE);
            match self.next() {
                b',' => self.at += 1,
                b'}' => return Some(table),
                _ => return None,
            }
            self.skip(SPACE);
        }
    }

    /// Between ' or ''', where nothing has a meaning of its own.
    fn plain(&mut self, ends: &str) -> Option<String> {
        self.at += ends.len();
        let long = ends.len() > 1;
        if long {
            let _ = self.expect("\n");
        }
        let text = self.text[self.at..].split_once(ends)?.0;
        if text.contains(|c: char| c.is_ascii_control() && c != '\t' && !(long && c == '\n')) {
            return None;
        }
        self.at += text.len() + ends.len();
        Some(self.last_ones(text.into(), ends))
    }

    /// Between " or """, where \ has one.
    fn text(&mut self, ends: &str) -> Option<String> {
        self.at += ends.len();
        let (long, mut text) = (ends.len() > 1, String::new());
        if long {
            let _ = self.expect("\n");
        }
        while self.expect(ends).is_none() {
            match self.letter()? {
                '\\' => text.extend(self.escape(long)?),
                c if c.is_ascii_control() && c != '\t' && !(long && c == '\n') => return None,
                c => text.push(c),
            }
        }
        Some(self.last_ones(text, ends))
    }

    /// Up to two of the same kind can stand right before the three that end a long one.
    fn last_ones(&mut self, mut text: String, ends: &str) -> String {
        for _ in 1..ends.len() {
            if self.expect(&ends[..1]).is_none() {
                break;
            }
            text.push_str(&ends[..1]);
        }
        text
    }

    /// What stands behind a \, which can also be the end of a line that goes on in the next one.
    fn escape(&mut self, long: bool) -> Option<Option<char>> {
        Some(Some(match self.letter()? {
            'b' => '\u{8}',
            't' => '\t',
            'n' => '\n',
            'f' => '\u{c}',
            'r' => '\r',
            same @ ('"' | '\\') => same,
            kind @ ('u' | 'U') => {
                let digits = self.text.get(self.at..self.at + if kind == 'u' { 4 } else { 8 })?;
                self.at += digits.len();
                if !digits.bytes().all(|c| c.is_ascii_hexdigit()) {
                    return None;
                }
                char::from_u32(u32::from_str_radix(digits, 16).ok()?)?
            }
            gap @ (' ' | '\t' | '\n') if long => {
                self.skip(SPACE);
                if gap != '\n' && self.next() != b'\n' && self.next() != 0 {
                    return None;
                }
                self.skip(b" \t\n");
                return Some(None);
            }
            _ => return None,
        }))
    }
}

/// How long the word is that begins here.
fn word(text: &[u8]) -> Option<usize> {
    let known = ["true", "false", "inf", "nan", "+inf", "-inf", "+nan", "-nan"];
    let known = known.iter().find(|word| text.starts_with(word.as_bytes())).map(|word| word.len());
    known.or_else(|| date(text)).or_else(|| time(text)).or_else(|| number(text))
}

/// The number that these digits are, when it is one of those.
fn digits(text: &[u8], at: usize, many: usize, from: u32, to: u32) -> Option<u32> {
    let text = text.get(at..at + many).filter(|text| text.iter().all(u8::is_ascii_digit))?;
    std::str::from_utf8(text).ok()?.parse().ok().filter(|number| (from..=to).contains(number))
}

/// 1979-05-27, with a time and how far that is from the one of Greenwich, or without.
fn date(text: &[u8]) -> Option<usize> {
    let (year, month) = (digits(text, 0, 4, 1, 9999)?, digits(text, 5, 2, 1, 12)?);
    let longer = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = [31, if longer { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][month as usize - 1];
    digits(text, 8, 2, 1, days)?;
    if text[4] != b'-' || text[7] != b'-' {
        return None;
    }
    let Some(b'T' | b't' | b' ') = text.get(10) else { return Some(10) };
    let Some(end) = time(&text[11..]).map(|long| 11 + long) else { return Some(10) };
    Some(match text.get(end) {
        Some(b'Z' | b'z') => end + 1,
        Some(b'+' | b'-')
            if digits(text, end + 1, 2, 0, 23).and(digits(text, end + 4, 2, 0, 59)).is_some()
                && text[end + 3] == b':' =>
        {
            end + 6
        }
        _ => end,
    })
}

/// 07:32:00, with or without a part of a second.
fn time(text: &[u8]) -> Option<usize> {
    let parts = digits(text, 0, 2, 0, 23).and(digits(text, 3, 2, 0, 59)).and(digits(text, 6, 2, 0, 59));
    if parts.is_none() || text[2] != b':' || text[5] != b':' {
        return None;
    }
    let part = text[8..].strip_prefix(b".").map_or(0, |rest| rest.iter().take_while(|c| c.is_ascii_digit()).count());
    Some(8 + if part > 0 { 1 + part } else { 0 })
}

fn number(text: &[u8]) -> Option<usize> {
    let long = |at: usize, is: fn(&u8) -> bool| {
        let mut to = at; // single _ can stand between two digits
        while text.get(to).is_some_and(is)
            || to > at && text[to..].starts_with(b"_") && text.get(to + 1).is_some_and(is)
        {
            to += 1;
        }
        to - at
    };
    let other = match text {
        [b'0', b'x', ..] => long(2, u8::is_ascii_hexdigit),
        [b'0', b'o', ..] => long(2, |c| (b'0'..=b'7').contains(c)),
        [b'0', b'b', ..] => long(2, |c| (b'0'..=b'1').contains(c)),
        _ => 0,
    };
    if other > 0 {
        return Some(2 + other);
    }
    let mut at = usize::from(text.starts_with(b"+") || text.starts_with(b"-"));
    at += match long(at, u8::is_ascii_digit) {
        0 => return None,
        _ if text[at] == b'0' => 1,
        many => many,
    };
    if text.get(at) == Some(&b'.') && long(at + 1, u8::is_ascii_digit) > 0 {
        at += 1 + long(at + 1, u8::is_ascii_digit);
    }
    if let Some(b'e' | b'E') = text.get(at) {
        let sign = usize::from(matches!(text.get(at + 1), Some(b'+' | b'-')));
        let many = long(at + 1 + sign, u8::is_ascii_digit);
        at += if many > 0 { 1 + sign + many } else { 0 };
    }
    Some(at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn told(value: Toml) -> Value {
        match value {
            Toml::Text(text) => json!(format!("'{text}")),
            Toml::Word(word) => json!(word),
            Toml::List(list) => list.into_iter().map(told).collect(),
            Toml::Table(table) => table.into_iter().map(|(name, value)| (name, told(value))).collect(),
        }
    }

    /// Another reader of this format gave the answers.
    #[test]
    fn it_reads_and_refuses_as_recorded() {
        let file = std::env::var("LIGHTTRAVEL_TOML").map(|file| std::fs::read_to_string(file).unwrap()); // a larger one
        let file = file.unwrap_or_else(|_| include_str!("../tests/expected/toml.json").into());
        let asked: Vec<(String, Value)> = serde_json::from_str(&file).unwrap();
        assert!(asked.len() > 300);
        for (text, wanted) in asked {
            assert_eq!(read(&text).map_or(Value::Null, |table| told(Toml::Table(table))), wanted, "{text}");
        }
    }

    #[test]
    fn lists_without_an_end_do_not_fill_the_stack() {
        assert!(read(&format!("a = {}", "[".repeat(100_000))).is_none());
    }
}
