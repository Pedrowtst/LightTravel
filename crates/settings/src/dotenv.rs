// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Reads the file with the settings, .env, as python-dotenv does. People have such files from the Python version, with
//! quotes, comments and whatever else works there.

/// A name and its value. A name can stand there alone, too.
type Setting = (String, Option<String>);

/// What the file says, in its order. outside: what is set elsewhere, which counts more where a value refers to another.
pub fn read(text: &str, outside: impl Fn(&str) -> Option<String>) -> Vec<Setting> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text).replace("\r\n", "\n").replace('\r', "\n");
    let (mut rest, mut found) = (text.as_str(), Vec::<Setting>::new());
    while !rest.is_empty() {
        rest = rest.trim_start_matches(is_space);
        let line;
        (line, rest) = match setting(rest) {
            Ok(done) => done,
            // Whatever makes no sense is left out up to the end of its line.
            Err(at) => (None, at.split_once('\n').map_or("", |(_, after)| after)),
        };
        let Some((name, value)) = line else { continue };
        let known = |other: &str| {
            let inside =
                || found.iter().find(|(name, _)| name == other).map(|(_, value)| value.clone().unwrap_or_default());
            outside(other).or_else(inside)
        };
        let value = value.map(|value| fill_in(&value, known));
        match found.iter_mut().find(|(other, _)| *other == name) {
            Some(before) => before.1 = value,
            None => found.push((name, value)),
        }
    }
    found
}

/// Python counts four more signs as a space than Rust does.
pub fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\x1c'..='\x1f').contains(&c)
}

fn is_gap(c: char) -> bool {
    is_space(c) && c != '\n'
}

/// One setting, or none in a comment, and what comes after it. The error is where it stops to make sense.
fn setting(text: &str) -> Result<(Option<Setting>, &str), &str> {
    let bare = text.strip_prefix("export").filter(|rest| rest.starts_with(is_gap));
    let text = bare.map_or(text, |rest| rest.trim_start_matches(is_gap));
    let (name, rest) = if text.is_empty() || text.starts_with('#') {
        (None, text)
    } else if let Some(quoted) = text.strip_prefix('\'') {
        let (name, rest) = quoted.split_once('\'').filter(|(name, _)| !name.is_empty()).ok_or(text)?;
        (Some(name), rest)
    } else {
        let end = text.find(|c| c == '=' || c == '#' || is_space(c)).unwrap_or(text.len());
        let (name, rest) = text.split_at_checked(end).filter(|(name, _)| !name.is_empty()).ok_or(text)?;
        (Some(name), rest)
    };
    let mut rest = rest.trim_start_matches(is_gap);
    let mut value = None;
    if let Some(after) = rest.strip_prefix('=') {
        rest = after.trim_start_matches(is_gap);
        let mut said = String::new();
        if !(rest.starts_with('#') && rest.len() < after.len()) {
            (said, rest) = value_of(rest)?;
        }
        value = Some(said);
    }
    let gap = rest.trim_start_matches(is_gap);
    let end = if gap.starts_with('#') { gap.trim_start_matches(|c| c != '\n') } else { gap };
    let after = if end.is_empty() { end } else { end.strip_prefix('\n').ok_or(rest)? };
    Ok((name.map(|name| (name.to_owned(), value)), after))
}

fn value_of(text: &str) -> Result<(String, &str), &str> {
    let Some(quote) = text.chars().next().filter(|c| matches!(c, '\'' | '"')) else {
        let (line, rest) = text.split_at(text.find('\n').unwrap_or(text.len()));
        // A comment begins with a # after a gap.
        let comment = line.match_indices('#').map(|(at, _)| at).find(|&at| line[..at].ends_with(is_space));
        return Ok((line[..comment.unwrap_or(line.len())].trim_end_matches(is_space).to_owned(), rest));
    };
    let (mut value, mut signs) = (String::new(), text[1..].chars());
    loop {
        let c = signs.next().ok_or(text)?;
        if c == quote {
            return Ok((value, signs.as_str()));
        }
        if c != '\\' {
            value.push(c);
            continue;
        }
        let c = signs.next().ok_or(text)?;
        match (c, quote) {
            ('\\' | '\'', _) | ('"', '"') => value.push(c),
            ('a', '"') => value.push('\x07'),
            ('b', '"') => value.push('\x08'),
            ('f', '"') => value.push('\x0c'),
            ('n', '"') => value.push('\n'),
            ('r', '"') => value.push('\r'),
            ('t', '"') => value.push('\t'),
            ('v', '"') => value.push('\x0b'),
            _ => value.extend(['\\', c]),
        }
    }
}

/// Puts the values of others in the place of ${NAME} and ${NAME:-something else}.
fn fill_in(value: &str, known: impl Fn(&str) -> Option<String>) -> String {
    let (mut out, mut rest) = (String::new(), value);
    while let Some((before, inside)) = rest.split_once("${") {
        out += before;
        let (name, after) = inside.split_at(inside.find(['}', ':']).unwrap_or(inside.len()));
        let with_another = after.strip_prefix(":-").and_then(|after| after.split_once('}'));
        if let Some((another, after)) = with_another.or(after.strip_prefix('}').map(|after| ("", after))) {
            out += &known(name).unwrap_or_else(|| another.to_owned());
            rest = after;
        } else {
            out += "$";
            rest = &rest[before.len() + 1..];
        }
    }
    out + rest
}
