// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Cuts a script into words and signs.

/// What is wrong with a script, and in which line. Line 0 stands for the whole of it.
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

macro_rules! words {
    ($($sign:ident $text:literal,)* ; $($word:ident $letters:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum T {
            Name, Number, Text, Newline, Indent, Dedent, End,
            /// The beginning of an f-string, a piece of its text, and its end.
            FStart, FMiddle, FEnd,
            $($sign,)*
            $($word,)*
        }
        /// The longer ones first, so that the first one that fits is the right one.
        const SIGNS: &[(T, &str)] = &[$((T::$sign, $text),)*];
        const WORDS: &[(T, &str)] = &[$((T::$word, $letters),)*];
    };
}

words! {
    DoubleStarEqual "**=", DoubleSlashEqual "//=", LeftShiftEqual "<<=", RightShiftEqual ">>=", Ellipsis "...",
    Walrus ":=", EqEqual "==", NotEqual "!=", LessEqual "<=", GreaterEqual ">=", LeftShift "<<", RightShift ">>",
    DoubleStar "**", DoubleSlash "//", Arrow "->", PlusEqual "+=", MinusEqual "-=", StarEqual "*=", SlashEqual "/=",
    PercentEqual "%=", AtEqual "@=", BarEqual "|=", AmperEqual "&=", CaretEqual "^=",
    LParen "(", RParen ")", LSquare "[", RSquare "]", LBrace "{", RBrace "}", Colon ":", Comma ",", Semicolon ";",
    Dot ".", Equal "=", Plus "+", Minus "-", Star "*", Slash "/", Percent "%", At "@", Bar "|", Amper "&", Caret "^",
    Tilde "~", Less "<", Greater ">", Exclamation "!",;
    False "False", None "None", True "True", And "and", As "as", Assert "assert", Async "async", Await "await",
    Break "break", Class "class", Continue "continue", Def "def", Del "del", Elif "elif", Else "else", Except "except",
    Finally "finally", For "for", From "from", Global "global", If "if", Import "import", In "in", Is "is",
    Lambda "lambda", Nonlocal "nonlocal", Not "not", Or "or", Pass "pass", Raise "raise", Return "return", Try "try",
    While "while", With "with", Yield "yield",
}

impl T {
    /// Whether it is one of the words that cannot be a name.
    pub fn is_word(self) -> bool {
        WORDS.iter().any(|(word, _)| *word == self)
    }

    pub fn text(self) -> &'static str {
        SIGNS.iter().chain(WORDS).find(|(kind, _)| *kind == self).map_or("", |(_, text)| text)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Token {
    pub kind: T,
    pub start: usize,
    pub end: usize,
    pub line: u32,
}

const BRACKETS: usize = 200; // inside each other
const LEVELS: usize = 100; // of indentation
const STRINGS: usize = 10; // f-strings inside each other

struct Reader<'a> {
    text: &'a str,
    at: usize,
    line: u32,
    indents: Vec<&'a str>, // what stands before each block, as it is written
    open: Vec<(char, u32)>,
    strings: usize, // how many f-strings it is in
    all: Vec<Token>,
}

type Read = Result<(), Wrong>;

/// The last one is always the end. If something is wrong, those before it come, too.
pub fn read(text: &str) -> (Vec<Token>, Option<Wrong>) {
    let mut reader = Reader { text, at: 0, line: 1, indents: vec![""], open: Vec::new(), strings: 0, all: Vec::new() };
    let mut wrong = None;
    while reader.at < text.len() && wrong.is_none() {
        wrong = reader.whole_line().err();
    }
    if let Some((sign, line)) = reader.open.last().filter(|_| wrong.is_none()) {
        wrong = Some(Wrong::new(*line, format!("'{sign}' was never closed")));
    }
    if reader.all.last().is_some_and(|token| token.kind != T::Newline) {
        reader.add(T::Newline, reader.at);
    }
    for _ in 1..reader.indents.len() {
        reader.add(T::Dedent, reader.at);
    }
    reader.add(T::End, reader.at);
    (reader.all, wrong)
}

impl<'a> Reader<'a> {
    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn wrong<X>(&self, text: impl Into<String>) -> Result<X, Wrong> {
        Err(Wrong::new(self.line, text))
    }

    fn add(&mut self, kind: T, start: usize) {
        self.all.push(Token { kind, start, end: self.at, line: self.line });
    }

    /// Goes past the next letter.
    fn pass(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.at += c.len_utf8();
        self.line += u32::from(c == '\n');
        Some(c)
    }

    fn pass_while(&mut self, wanted: impl Fn(char) -> bool) -> &'a str {
        let rest = self.rest();
        let long = rest.find(|c| !wanted(c)).unwrap_or(rest.len());
        self.at += long;
        &rest[..long]
    }

    /// Spaces, comments, and the ends of lines that do not count, because a bracket is open or a \ stands before them.
    fn pass_nothing(&mut self) {
        loop {
            self.pass_while(|c| matches!(c, ' ' | '\t' | '\u{c}'));
            match self.peek() {
                Some('#') => drop(self.pass_while(|c| c != '\n')),
                Some('\n') if !self.open.is_empty() => drop(self.pass()),
                Some('\\') if self.rest()[1..].starts_with('\n') => {
                    self.at += 1;
                    self.pass();
                }
                _ => return,
            }
        }
    }

    /// A line up to its end, or several that belong together.
    fn whole_line(&mut self) -> Read {
        let indent = self.pass_while(|c| matches!(c, ' ' | '\t'));
        self.pass_nothing();
        if self.peek() == Some('\n') {
            self.pass();
            return Ok(()); // nothing is on it
        }
        if self.at == self.text.len() {
            return Ok(());
        }
        self.indent(indent)?;
        loop {
            self.pass_nothing();
            match self.peek() {
                None => return Ok(()),
                Some('\n') => {
                    self.add(T::Newline, self.at);
                    self.pass();
                    return Ok(());
                }
                Some(c) => self.token(c)?,
            }
        }
    }

    /// A deeper line begins with what stands before the lines around it. So tabs and spaces never have to be compared.
    fn indent(&mut self, indent: &'a str) -> Read {
        let around = self.indents[self.indents.len() - 1];
        if indent != around && indent.starts_with(around) {
            if self.indents.len() > LEVELS {
                return self.wrong("too many levels of indentation");
            }
            self.indents.push(indent);
            self.add(T::Indent, self.at);
            return Ok(());
        }
        while self.indents.last().is_some_and(|around| *around != indent) {
            self.indents.pop();
            self.add(T::Dedent, self.at);
        }
        if self.indents.is_empty() { self.wrong("unindent does not match any outer indentation level") } else { Ok(()) }
    }

    fn token(&mut self, c: char) -> Read {
        let start = self.at;
        if c == '_' || c.is_alphabetic() {
            let word = self.pass_while(|c| c == '_' || c.is_alphanumeric());
            if matches!(self.peek(), Some('"' | '\'')) && word.len() < 3 && word.chars().all(|c| "bBfFrRuU".contains(c))
            {
                return self.string(start, &word.to_lowercase());
            }
            let known = WORDS.iter().find(|(_, letters)| *letters == word);
            self.add(known.map_or(T::Name, |(kind, _)| *kind), start);
            return Ok(());
        }
        if c.is_ascii_digit() || c == '.' && self.rest()[1..].starts_with(|c: char| c.is_ascii_digit()) {
            self.number();
            self.add(T::Number, start);
            return Ok(());
        }
        if c == '"' || c == '\'' {
            return self.string(start, "");
        }
        let Some((kind, text)) = SIGNS.iter().find(|(_, text)| self.rest().starts_with(text)) else {
            return if c.is_ascii() {
                self.wrong("invalid syntax")
            } else {
                self.wrong(format!("invalid character '{c}' (U+{:04X})", c as u32))
            };
        };
        match c {
            '(' | '[' | '{' if self.open.len() == BRACKETS => return self.wrong("too many nested parentheses"),
            '(' | '[' | '{' => self.open.push((c, self.line)),
            ')' | ']' | '}' => match self.open.pop() {
                Some(('(', _)) if c == ')' => {}
                Some(('[', _)) if c == ']' => {}
                Some(('{', _)) if c == '}' => {}
                Some((other, _)) => {
                    return self
                        .wrong(format!("closing parenthesis '{c}' does not match opening parenthesis '{other}'"));
                }
                None => return self.wrong(format!("unmatched '{c}'")),
            },
            _ => {}
        }
        self.at += text.len();
        self.add(*kind, start);
        Ok(())
    }

    /// Everything that could belong to a number. Whether it is one, the parser finds out.
    fn number(&mut self) {
        let start = self.at;
        loop {
            let so_far = &self.text[start..self.at];
            let hex = so_far.starts_with("0x") || so_far.starts_with("0X");
            match self.peek() {
                Some(c) if c == '_' || c.is_alphanumeric() => {}
                Some('.') if !so_far.contains(['.', 'e']) => {}
                Some('+' | '-') if so_far.ends_with(['e', 'E']) && !hex => {}
                _ => return,
            }
            self.pass();
        }
    }

    /// It is at the first quote, and before that stand letters such as r or f.
    fn string(&mut self, start: usize, letters: &str) -> Read {
        let (line, rest) = (self.line, self.rest());
        let (quote, f) = (&rest[..1], letters.contains('f'));
        let long = rest.starts_with(&quote.repeat(3));
        let end = if long { &rest[..3] } else { quote };
        if letters.contains('b') {
            return self.wrong("that kind of value does not exist here");
        }
        self.at += end.len();
        if f {
            if self.strings == STRINGS {
                return self.wrong("too many nested f-strings");
            }
            self.strings += 1;
            self.add(T::FStart, start);
        }
        let mut piece = self.at;
        while !self.rest().starts_with(end) {
            match self.peek() {
                None => return self.unterminated(line, long, f),
                Some('\n') if !long => return self.unterminated(line, long, f),
                Some('\\') => {
                    self.at += 1;
                    if !f || !self.rest().starts_with(['{', '}']) {
                        self.pass();
                    }
                }
                Some(sign @ ('{' | '}')) if f => {
                    let double = self.rest()[1..].starts_with(sign);
                    self.at += usize::from(double);
                    self.add(T::FMiddle, piece); // with one of the two
                    if double {
                        self.at += 1;
                    } else if sign == '{' {
                        self.inside_f(end)?;
                    } else {
                        return self.wrong("f-string: single '}' is not allowed");
                    }
                    piece = self.at;
                }
                _ => drop(self.pass()),
            }
        }
        if f {
            self.add(T::FMiddle, piece);
            self.strings -= 1;
        }
        self.at += end.len();
        self.all.push(Token { kind: if f { T::FEnd } else { T::Text }, start, end: self.at, line });
        Ok(())
    }

    fn unterminated(&self, line: u32, long: bool, f: bool) -> Read {
        let kind = match (long, f) {
            (true, true) => "triple-quoted f-string",
            (true, false) => "triple-quoted string",
            (false, true) => "f-string",
            (false, false) => "string",
        };
        Err(Wrong::new(line, format!("unterminated {kind} literal (detected at line {})", self.line)))
    }

    /// An expression in an f-string, from one bracket to the other, with the form behind its colon.
    fn inside_f(&mut self, end: &str) -> Read {
        let around = self.open.len();
        self.token('{')?;
        loop {
            self.pass_nothing();
            let own = self.open.len() == around + 1;
            // After a value, the quote ends the string around it. Elsewhere it begins one inside.
            let value =
                [T::Name, T::Number, T::RParen, T::RSquare, T::RBrace].contains(&self.all[self.all.len() - 1].kind);
            match self.peek() {
                None => return self.wrong("f-string: expecting '}'"),
                Some('}') if own => return self.token('}'),
                Some(':') if own => {
                    self.at += 1;
                    self.add(T::Colon, self.at - 1);
                    let mut piece = self.at;
                    loop {
                        match self.peek() {
                            Some('{') => {
                                self.add(T::FMiddle, piece);
                                self.inside_f(end)?;
                                piece = self.at;
                            }
                            Some('}') => {
                                self.add(T::FMiddle, piece);
                                return self.token('}');
                            }
                            Some('\n') | None => return self.wrong("f-string: expecting '}'"),
                            _ if self.rest().starts_with(end) => return self.wrong("f-string: expecting '}'"),
                            _ => drop(self.pass()),
                        }
                    }
                }
                Some(_) if own && value && self.rest().starts_with(end) => {
                    return self.wrong("f-string: expecting '}'");
                }
                Some(c) => self.token(c)?,
            }
        }
    }
}
