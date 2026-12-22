// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! A small language for the reflexes that an AI writes itself. It reads like Python, which they all know.

mod explain;
mod parse;
mod text;
mod token;
mod tree;

/// For the comparison with Python: what is wrong with a text, or nothing.
pub fn why(source: &str) -> Option<String> {
    let mut source = source.replace("\r\n", "\n").replace('\r', "\n");
    if !source.ends_with('\n') {
        source.push('\n');
    }
    let tokens = token::read(&source);
    if tokens.wrong.is_none() {
        match parse::parse(&source, &tokens.all) {
            Ok(_) => return None,
            Err(parse::No::TooDeep) => return Some("0: The script is nested too deeply".into()),
            Err(parse::No::Syntax) => {}
        }
    }
    let wrong = explain::explain(&source, &tokens);
    Some(format!("{}: {}", wrong.line, wrong.text))
}
