// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Cuts a script into words and signs, by the rules of Python and with its messages.

/// What is wrong with a text, and in which line.
#[derive(Clone, Debug, PartialEq)]
pub struct Wrong {
    pub line: u32,
    pub text: String,
}

impl Wrong {
    pub fn new(line: u32, text: impl Into<String>) -> Self {
        Wrong { line, text: text.into() }
    }
}

macro_rules! signs {
    ($($name:ident $text:literal,)* ; $($word:ident $letters:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum T {
            Name, Number, Text, FStart, FMiddle, FEnd, Newline, Indent, Dedent, End,
            Unknown, // a sign that Python does not have, such as ?
            $($name,)*
            $($word,)*
        }
        pub const SIGNS: &[(T, &str)] = &[$((T::$name, $text),)*];
        /// The words that cannot be names.
        pub const WORDS: &[(T, &str)] = &[$((T::$word, $letters),)*];
    };
}

signs! {
    LParen "(", RParen ")", LSquare "[", RSquare "]", LBrace "{", RBrace "}", Colon ":", Comma ",", Semicolon ";",
    Dot ".", Equal "=", Plus "+", Minus "-", Star "*", Slash "/", Percent "%", At "@", Bar "|", Amper "&", Caret "^",
    Tilde "~", Less "<", Greater ">", Exclamation "!", Walrus ":=", EqEqual "==", NotEqual "!=", OldNotEqual "<>",
    LessEqual "<=", GreaterEqual ">=", LeftShift "<<", RightShift ">>", DoubleStar "**", DoubleSlash "//", Arrow "->",
    PlusEqual "+=", MinusEqual "-=", StarEqual "*=", SlashEqual "/=", PercentEqual "%=", AtEqual "@=", BarEqual "|=",
    AmperEqual "&=", CaretEqual "^=", LeftShiftEqual "<<=", RightShiftEqual ">>=", DoubleStarEqual "**=",
    DoubleSlashEqual "//=", Ellipsis "...",;
    False "False", None "None", True "True", And "and", As "as", Assert "assert", Async "async", Await "await",
    Break "break", Class "class", Continue "continue", Def "def", Del "del", Elif "elif", Else "else", Except "except",
    Finally "finally", For "for", From "from", Global "global", If "if", Import "import", In "in", Is "is",
    Lambda "lambda", Nonlocal "nonlocal", Not "not", Or "or", Pass "pass", Raise "raise", Return "return", Try "try",
    While "while", With "with", Yield "yield",
}

#[derive(Clone, Copy, Debug)]
pub struct Token {
    pub kind: T,
    pub start: usize,
    pub end: usize,
    pub line: u32,
    pub level: u32, // how many brackets are open after it
}

/// Everything up to the end or up to the first mistake.
pub struct Tokens {
    pub all: Vec<Token>,
    pub wrong: Option<Wrong>,
    /// Whether that says more than a mistake in the grammar before it.
    pub loud: bool,
    /// The last bracket that is still open at that point.
    pub unclosed: Option<Wrong>,
}

const INDENTS: usize = 100;
const BRACKETS: usize = 200;
const STRINGS: usize = 150; // f-strings inside each other

pub fn read(text: &str) -> Tokens {
    let mut reader = Reader {
        text: text.as_bytes(), at: 0, line: 1, begins: true, indents: vec![(0, 0)], pending: 0, open: Vec::new(),
        strings: Vec::new(), all: Vec::with_capacity(text.len() / 3), quiet: false,
    };
    let mut wrong = None;
    loop {
        match reader.next() {
            Ok(T::End) => break,
            Ok(_) => {}
            Err(no) => {
                wrong = Some(no);
                break;
            }
        }
    }
    let outside = reader.strings.is_empty(); // what is wrong in an f-string stays there
    let unclosed = reader.unclosed().filter(|_| outside);
    Tokens { loud: !reader.quiet && outside, unclosed, all: reader.all, wrong }
}

/// An f-string that is being read. depth and expr_depth count its brackets as Python does.
struct Inside {
    quote: u8,
    size: usize,
    raw: bool,
    letter: char, // f or t
    line: u32,
    depth: i32,
    expr_depth: i32,
    in_spec: bool,
    expression: bool, // whether it is in the middle of an expression
}

struct Reader<'a> {
    text: &'a [u8],
    at: usize,
    line: u32,
    begins: bool, // at the beginning of a line
    indents: Vec<(usize, usize)>,
    pending: i32,
    open: Vec<(u8, u32)>,
    strings: Vec<Inside>,
    all: Vec<Token>,
    quiet: bool,
}

type Read = Result<T, Wrong>;

fn begins_name(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_' || c >= 128
}

fn goes_on(c: u8) -> bool {
    begins_name(c) || c.is_ascii_digit()
}

impl Reader<'_> {
    /// The next letter, and 0 at the end. A text with a real 0 in it is refused before.
    fn peek(&self, ahead: usize) -> u8 {
        self.text.get(self.at + ahead).copied().unwrap_or(0)
    }

    fn at_end(&self) -> bool {
        self.at >= self.text.len()
    }

    fn wrong<X>(&self, text: impl Into<String>) -> Result<X, Wrong> {
        Err(Wrong::new(self.line, text))
    }

    /// One of the few mistakes that Python only names when it gets there.
    fn quietly<X>(&mut self, text: &str) -> Result<X, Wrong> {
        self.quiet = true;
        self.wrong(text)
    }

    fn unclosed(&self) -> Option<Wrong> {
        self.open.last().map(|(sign, line)| Wrong::new(*line, format!("'{}' was never closed", *sign as char)))
    }

    fn add(&mut self, kind: T, start: usize, line: u32) -> Read {
        self.all.push(Token { kind, start, end: self.at, line, level: self.open.len() as u32 });
        Ok(kind)
    }

    fn next(&mut self) -> Read {
        match self.strings.last() {
            Some(inside) if !inside.expression => self.in_string(),
            _ => self.normal(),
        }
    }

    fn normal(&mut self) -> Read {
        loop {
            let mut blank = false;
            if self.begins {
                self.begins = false;
                blank = self.indent()?;
            }
            if self.pending != 0 {
                let kind = if self.pending < 0 { T::Dedent } else { T::Indent };
                self.pending -= self.pending.signum();
                return self.add(kind, self.at, self.line);
            }
            loop {
                while matches!(self.peek(0), b' ' | b'\t' | 12) {
                    self.at += 1;
                }
                if self.peek(0) != b'\\' {
                    break;
                }
                self.next_line()?;
            }
            if self.peek(0) == b'#' {
                while !self.at_end() && self.peek(0) != b'\n' {
                    self.at += 1;
                }
            }
            if self.at_end() {
                if let Some(wrong) = self.unclosed() {
                    self.quiet = true;
                    return Err(wrong);
                }
                return self.add(T::End, self.at, self.line);
            }
            if self.peek(0) != b'\n' {
                return self.word_or_sign();
            }
            let (start, line) = (self.at, self.line);
            self.at += 1;
            self.begins = true;
            if self.at < self.text.len() {
                self.line += 1;
            }
            if !blank && self.open.is_empty() {
                self.all.push(Token { kind: T::Newline, start, end: start, line, level: 0 });
                return Ok(T::Newline);
            }
        }
    }

    /// Goes on in the next line after a backslash.
    fn next_line(&mut self) -> Result<(), Wrong> {
        if self.peek(1) != b'\n' {
            return self.quietly("unexpected character after line continuation character");
        }
        self.at += 2;
        if self.at_end() {
            return match self.unclosed() {
                Some(wrong) => {
                    self.quiet = true;
                    Err(wrong)
                }
                None => self.quietly("unexpected EOF while parsing"),
            };
        }
        self.line += 1;
        Ok(())
    }

    /// How far the line is indented. True when there is nothing on it.
    fn indent(&mut self) -> Result<bool, Wrong> {
        let (mut wide, mut other, mut first) = (0, 0, 0); // a tab as 8 spaces, a tab as 1, before a backslash
        loop {
            match self.peek(0) {
                b' ' => (wide, other) = (wide + 1, other + 1),
                b'\t' => (wide, other) = ((wide / 8 + 1) * 8, other + 1),
                12 => (wide, other) = (0, 0),
                b'\\' => {
                    first = if first == 0 { wide } else { first };
                    self.next_line()?;
                    continue;
                }
                _ => break,
            }
            self.at += 1;
        }
        if matches!(self.peek(0), b'#' | b'\n') {
            return Ok(true);
        }
        if !self.open.is_empty() {
            return Ok(false);
        }
        if first > 0 {
            (wide, other) = (first, first);
        }
        let mixed = "inconsistent use of tabs and spaces in indentation";
        let (now, other_now) = self.indents[self.indents.len() - 1];
        if wide > now {
            if self.indents.len() >= INDENTS {
                return self.quietly("too many levels of indentation");
            }
            if other <= other_now {
                return self.quietly(mixed);
            }
            self.pending += 1;
            self.indents.push((wide, other));
            return Ok(false);
        }
        while wide < self.indents[self.indents.len() - 1].0 {
            self.indents.pop();
            self.pending -= 1;
        }
        let (now, other_now) = self.indents[self.indents.len() - 1];
        if wide != now {
            return self.quietly("unindent does not match any outer indentation level");
        }
        if other != other_now {
            return self.quietly(mixed);
        }
        Ok(false)
    }

    fn word_or_sign(&mut self) -> Read {
        let (start, line, c) = (self.at, self.line, self.peek(0));
        if begins_name(c) {
            if let Some(length) = self.string_begins()? {
                self.at += length;
                return self.string(start);
            }
            while goes_on(self.peek(0)) {
                self.at += 1;
            }
            self.check_name(start)?;
            let word = &self.text[start..self.at];
            let known = WORDS.iter().find(|(_, text)| text.as_bytes() == word);
            return self.add(known.map_or(T::Name, |(kind, _)| *kind), start, line);
        }
        if c.is_ascii_digit() || c == b'.' && self.peek(1).is_ascii_digit() {
            self.number()?;
            return self.add(T::Number, start, line);
        }
        if c == b'"' || c == b'\'' {
            return self.string(start);
        }
        self.sign(c)
    }

    /// How long the letters before a string are, such as r or f, if this is one.
    fn string_begins(&self) -> Result<Option<usize>, Wrong> {
        let mut seen = String::new();
        loop {
            let c = self.peek(seen.len());
            if c == b'"' || c == b'\'' {
                break;
            }
            let c = c.to_ascii_lowercase() as char;
            if !"bruft".contains(c) || seen.contains(c) {
                return Ok(None);
            }
            seen.push(c);
        }
        for (a, b) in ["ub", "ur", "uf", "ut", "bf", "bt", "ft"].iter().map(|both| both.split_at(1)) {
            if seen.contains(a) && seen.contains(b) {
                return self.wrong(format!("'{a}' and '{b}' prefixes are incompatible"));
            }
        }
        Ok(Some(seen.len()))
    }

    fn check_name(&mut self, start: usize) -> Result<(), Wrong> {
        let word = std::str::from_utf8(&self.text[start..self.at]).unwrap_or_default();
        if word.is_ascii() {
            return Ok(());
        }
        let accent = |c: char| ('\u{300}'..='\u{36f}').contains(&c); // on a letter of its own
        let fits = |(i, c): (usize, char)| c == '_' || c.is_alphabetic() || i > 0 && (c.is_alphanumeric() || accent(c));
        match word.char_indices().find(|one| !fits(*one)) {
            None => Ok(()),
            Some((_, c)) => self.wrong(strange(c)),
        }
    }

    fn number(&mut self) -> Result<(), Wrong> {
        let kind = match (self.peek(0), self.peek(1).to_ascii_lowercase()) {
            (b'0', b'x') => return self.other_base("hexadecimal", 16),
            (b'0', b'o') => return self.other_base("octal", 8),
            (b'0', b'b') => return self.other_base("binary", 2),
            _ => "decimal",
        };
        let start = self.at;
        self.digits(false)?;
        let whole = &self.text[start..self.at];
        let old = whole.len() > 1 && whole[0] == b'0' && whole.iter().any(|c| (b'1'..=b'9').contains(c));
        if self.peek(0) == b'.' {
            self.at += 1;
            self.digits(false)?;
        } else if old && !matches!(self.peek(0).to_ascii_lowercase(), b'e' | b'j') {
            return self.wrong(
                "leading zeros in decimal integer literals are not permitted; use an 0o prefix for octal integers",
            );
        }
        if matches!(self.peek(0), b'e' | b'E') {
            let sign = usize::from(matches!(self.peek(1), b'+' | b'-'));
            if self.peek(1 + sign).is_ascii_digit() {
                self.at += 1 + sign;
                self.digits(false)?;
            } else if sign == 1 {
                return self.wrong("invalid decimal literal");
            } else {
                return self.number_ends(kind);
            }
        }
        if matches!(self.peek(0), b'j' | b'J') {
            self.at += 1;
            return self.number_ends("imaginary");
        }
        self.number_ends(kind)
    }

    /// Digits with single lines between them, such as 1_000.
    fn digits(&mut self, after_line: bool) -> Result<(), Wrong> {
        if after_line && !self.peek(0).is_ascii_digit() {
            return self.wrong("invalid decimal literal");
        }
        while self.peek(0).is_ascii_digit() {
            self.at += 1;
        }
        if self.at > 0 && self.text[self.at - 1].is_ascii_digit() && self.peek(0) == b'_' {
            self.at += 1;
            return self.digits(true);
        }
        Ok(())
    }

    fn other_base(&mut self, kind: &str, base: u32) -> Result<(), Wrong> {
        self.at += 2;
        loop {
            if self.peek(0) == b'_' {
                self.at += 1;
            }
            let c = self.peek(0) as char;
            if !c.is_digit(base) {
                return self.wrong(if c.is_ascii_digit() {
                    format!("invalid digit '{c}' in {kind} literal")
                } else {
                    format!("invalid {kind} literal")
                });
            }
            while (self.peek(0) as char).is_digit(base) {
                self.at += 1;
            }
            if self.peek(0) != b'_' {
                break;
            }
        }
        if self.peek(0).is_ascii_digit() {
            return self.wrong(format!("invalid digit '{}' in {kind} literal", self.peek(0) as char));
        }
        self.number_ends(kind)
    }

    /// No letter may follow, except for some words, as in "1if x else 2".
    fn number_ends(&self, kind: &str) -> Result<(), Wrong> {
        let rest = &self.text[self.at..];
        let whole = |w: &&str| rest.starts_with(w.as_bytes()) && !rest.get(w.len()).is_some_and(|c| goes_on(*c));
        let word = ["if", "in", "is"].iter().any(|w| rest.starts_with(w.as_bytes()))
            || ["and", "else", "for", "or", "not"].iter().any(whole);
        let c = self.peek(0);
        if c < 128 && goes_on(c) && !word { self.wrong(format!("invalid {kind} literal")) } else { Ok(()) }
    }

    /// It is at the first quote. The letters before it begin at start.
    fn string(&mut self, start: usize) -> Read {
        let before = &self.text[start..self.at];
        let is = |letter: u8| before.iter().any(|c| c.eq_ignore_ascii_case(&letter));
        let (quote, first_line) = (self.peek(0), self.line);
        let mut size = if self.peek(1) == quote && self.peek(2) == quote { 3 } else { 1 };
        if is(b'f') || is(b't') {
            self.at += size;
            if self.strings.len() + 1 >= STRINGS {
                return self.wrong("too many nested f-strings or t-strings");
            }
            let letter = if is(b'f') { 'f' } else { 't' };
            let raw = is(b'r');
            self.strings.push(Inside {
                quote, size, raw, letter, line: first_line, depth: 0, expr_depth: -1, in_spec: false,
                expression: false,
            });
            return self.add(T::FStart, start, first_line);
        }
        if size == 1 && self.peek(1) == quote {
            size = 0; // nothing between two quotes
            self.at += 1;
        }
        self.at += size.max(1);
        let (mut found, mut escaped) = (0, false);
        while found != size {
            let c = self.peek(0);
            if self.at_end() || size == 1 && c == b'\n' {
                if let Some(around) = self.strings.last().filter(|s| s.quote == quote && s.size == size) {
                    return Err(Wrong::new(first_line, format!("{}-string: expecting '}}'", around.letter)));
                }
                let how = if size == 3 { "triple-quoted string" } else { "string" };
                let hint = if escaped && size == 1 { "; perhaps you escaped the end quote?" } else { "" };
                return Err(Wrong::new(first_line, format!("unterminated {how} literal (detected at line {}){hint}", self.line)));
            }
            found = if c == quote { found + 1 } else { 0 };
            if c == b'\\' {
                self.at += 1;
                escaped |= self.peek(0) == quote;
            }
            self.pass();
        }
        self.add(T::Text, start, first_line)
    }

    /// Goes past one letter of a string, which can be the end of a line.
    fn pass(&mut self) {
        if self.peek(0) == b'\n' && self.at + 1 < self.text.len() {
            self.line += 1;
        }
        self.at = (self.at + 1).min(self.text.len());
    }

    /// The text of an f-string between its expressions, or its end.
    fn in_string(&mut self) -> Read {
        let (start, line) = (self.at, self.line);
        let Some(inside) = self.strings.last_mut() else { return self.wrong("invalid syntax") };
        let (quote, size, letter) = (inside.quote, inside.size, inside.letter);
        if self.text.get(self.at) == Some(&b'{') && self.text.get(self.at + 1) != Some(&b'{') {
            inside.expr_depth += 1;
            inside.expression = true;
            return self.normal();
        }
        if self.text[self.at..].iter().take(size).filter(|c| **c == quote).count() == size {
            self.at += size;
            self.strings.pop();
            return self.add(T::FEnd, start, line);
        }
        let (mut found, mut named) = (0, false);
        while found != size {
            let c = self.peek(0);
            let inside = &self.strings[self.strings.len() - 1];
            let in_spec = inside.in_spec && inside.expr_depth >= 0;
            if self.at_end() || size == 1 && c == b'\n' {
                if in_spec && !self.at_end() {
                    return self.wrong(format!(
                        "{letter}-string: newlines are not allowed in format specifiers for single quoted {letter}-strings"
                    ));
                }
                let how = if size == 3 { "triple-quoted " } else { "" };
                let text = format!("unterminated {how}{letter}-string literal (detected at line {})", self.line);
                return Err(Wrong::new(inside.line, text));
            }
            if c == quote {
                found += 1;
                self.at += 1;
                continue;
            }
            found = 0;
            match c {
                b'{' => {
                    if self.peek(1) == b'{' && !in_spec {
                        self.at += 1; // the first of the two belongs to the text
                        let done = self.add(T::FMiddle, start, line);
                        self.at += 1;
                        return done;
                    }
                    let inside = self.strings.len() - 1;
                    self.strings[inside].expr_depth += 1;
                    self.strings[inside].expression = true;
                    return self.add(T::FMiddle, start, line);
                }
                b'}' if named => {
                    self.at += 1;
                    return self.add(T::FMiddle, start, line);
                }
                b'}' => {
                    if self.peek(1) == b'}' && !in_spec && inside.depth == 0 {
                        self.at += 1;
                        let done = self.add(T::FMiddle, start, line);
                        self.at += 1;
                        return done;
                    }
                    let inside = self.strings.len() - 1;
                    self.strings[inside].expression = true;
                    return self.add(T::FMiddle, start, line);
                }
                b'\\' => {
                    self.at += 1;
                    if matches!(self.peek(0), b'{' | b'}') {
                        continue;
                    }
                    if !inside.raw && self.peek(0) == b'N' && self.peek(1) == b'{' {
                        self.at += 1;
                        named = true;
                    }
                    if !self.at_end() {
                        self.pass();
                    }
                }
                _ => self.pass(),
            }
        }
        self.at -= size;
        self.add(T::FMiddle, start, line)
    }

    fn sign(&mut self, c: u8) -> Read {
        let (start, line) = (self.at, self.line);
        if c == b':'
            && let Some(inside) = self.strings.last_mut()
            && inside.expr_depth >= 0
            && inside.depth - 1 == inside.expr_depth
        {
            inside.expression = false;
            inside.in_spec = true;
            self.at += 1;
            return self.add(T::Colon, start, line);
        }
        let rest = &self.text[self.at..];
        let longest = SIGNS.iter().filter(|(_, sign)| rest.starts_with(sign.as_bytes()));
        let Some((kind, sign)) = longest.max_by_key(|(_, sign)| sign.len()) else {
            let c = std::str::from_utf8(rest).ok().and_then(|text| text.chars().next()).unwrap_or(' ');
            if c.is_control() {
                return self.wrong(strange(c));
            }
            self.at += 1;
            return self.add(T::Unknown, start, line);
        };
        if sign.len() > 1 {
            self.at += sign.len();
            return self.add(*kind, start, line);
        }
        match c {
            b'(' | b'[' | b'{' => {
                if self.open.len() >= BRACKETS {
                    return self.wrong("too many nested parentheses");
                }
                self.open.push((c, line));
                if let Some(inside) = self.strings.last_mut() {
                    inside.depth += 1;
                }
            }
            b')' | b']' | b'}' => self.close(c)?,
            _ => {}
        }
        self.at += 1;
        self.add(*kind, start, line)
    }

    fn close(&mut self, c: u8) -> Result<(), Wrong> {
        let sign = c as char;
        if let Some(inside) = self.strings.last()
            && inside.depth == 0
            && c == b'}'
        {
            return self.wrong(format!("{}-string: single '}}' is not allowed", inside.letter));
        }
        let Some((opening, line)) = self.open.pop() else { return self.wrong(format!("unmatched '{sign}'")) };
        if !matches!((opening, c), (b'(', b')') | (b'[', b']') | (b'{', b'}')) {
            if let Some(inside) = self.strings.last()
                && opening == b'{'
                && inside.depth - 1 == inside.expr_depth
            {
                return self.wrong(format!("{}-string: unmatched '{sign}'", inside.letter));
            }
            let where_ = if line == self.line { String::new() } else { format!(" on line {line}") };
            return self.wrong(format!(
                "closing parenthesis '{sign}' does not match opening parenthesis '{}'{where_}", opening as char
            ));
        }
        if let Some(inside) = self.strings.last_mut() {
            inside.depth -= 1;
            if inside.depth < 0 {
                let letter = inside.letter;
                return self.wrong(format!("{letter}-string: unmatched '{sign}'"));
            }
            if c == b'}' && inside.depth == inside.expr_depth {
                inside.expr_depth -= 1;
                inside.expression = false;
                inside.in_spec = false;
            }
        }
        Ok(())
    }
}

/// What Python says about a letter that has no meaning in a program.
fn strange(c: char) -> String {
    let shown = !crate::text::is_hidden(c);
    let code = c as u32;
    if shown { format!("invalid character '{c}' (U+{code:04X})") } else { format!("invalid non-printable character U+{code:04X}") }
}
