// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What a typed sentence asks for, when that is so clear that no model is needed. Only a whole command counts, so that
//! nothing is ever opened because of a question. From interaction.py, vision.py and objects.py.

use serde_json::{Value, json};

use crate::words::{after, before, low, names_a_terminal, norm};

#[rustfmt::skip]
pub const STOP_WORDS: [&str; 12] = [
    "stop", "cancel", "never mind", "nevermind", "stop now", "cancel that", "pare", "parar", "para", "cancela",
    "cancelar", "deixa pra la",
];

#[rustfmt::skip]
const SHOW_DESKTOP: [&str; 11] = [
    "show desktop", "show the desktop", "minimize all", "minimize all windows", "minimize all the windows",
    "minimize everything", "minimize todas as janelas", "minimiza tudo", "minimize tudo", "mostrar area de trabalho",
    "mostre a area de trabalho",
];
const CLEAR: [&str; 5] =
    ["clear annotations", "clear drawings", "clear the drawings", "limpar anotacoes", "apague os desenhos"];
const NOTES: [&str; 8] =
    ["it ", "the arrow ", "the arrows ", "the note ", "the notes ", "the ink ", "the circle ", "the circles "];
#[rustfmt::skip]
const COLORS: [(&str, &str); 14] = [
    ("blue", "#2465D9"), ("azul", "#2465D9"), ("red", "#DA273F"), ("vermelho", "#DA273F"), ("green", "#128956"),
    ("verde", "#128956"), ("yellow", "#FFE34C"), ("amarelo", "#FFE34C"), ("purple", "#8559E8"), ("roxo", "#8559E8"),
    ("white", "#FFFFFF"), ("branco", "#FFFFFF"), ("black", "#17191F"), ("preto", "#17191F"),
];

/// Every app, folder and website that open_app knows by itself.
#[rustfmt::skip]
const KNOWN: [&str; 54] = [
    "arquivos", "blender", "bloco de notas", "calc", "calculadora", "calculator", "chatgpt", "chrome",
    "configuracoes", "counter strike", "counter strike 2", "cs", "cs 2", "cs2", "csgo", "discord", "docker",
    "documentos", "documents", "downloads", "edge", "explorador", "explorer", "file explorer", "files",
    "gerenciador de tarefas", "github", "gmail", "google", "google chrome", "navegador", "notepad", "obsidian",
    "opera", "opera gx", "paint", "poe", "poe 2", "poe2", "reddit", "roblox", "settings", "spotify", "steam",
    "task manager", "twitch", "twitter", "visual studio code", "vs code", "vscode", "wemod", "whatsapp", "x",
    "youtube",
];

/// The tool for it and what it needs.
pub fn local_request(text: &str) -> Option<(&'static str, Value)> {
    if text.contains(['?', '\n']) {
        return None;
    }
    let text = norm(text);
    let text = after(&text, &["please ", "por favor "]).map_or(&text[..], |(_, rest)| rest);
    let text = before(text, &[" please", " por favor"]).unwrap_or(text);
    if SHOW_DESKTOP.contains(&text) {
        return Some(("window_control", json!({"action": "minimize_all"})));
    }
    if CLEAR.contains(&text) {
        return Some(("clear_screen", json!({})));
    }
    let notes = |verb: &str| Some(after(after(text, &[verb])?.1, &NOTES)?.1);
    let to = || after(notes("change ")?, &["to "]).map(|(_, color)| color);
    let color = notes("make ").or_else(to).or_else(|| Some(after(text, &["mude para ", "deixe em "])?.1));
    if let Some((_, hex)) = COLORS.iter().find(|(name, _)| Some(*name) == color) {
        return Some(("set_caption_style", json!({"bg_color": hex})));
    }
    let (_, name) = after(text, &["open ", "launch ", "start ", "abra ", "abre ", "abrir ", "inicie "])?;
    let name = after(name, &["o ", "a "]).map_or(name, |(_, rest)| rest);
    (KNOWN.contains(&name) && !names_a_terminal(name)).then(|| ("open_app", json!({"target": name})))
}

/// The things to mark that a sentence names, as items of draw_on_screen. Anything less clear goes to the model.
pub fn named_marks(text: &str) -> Vec<Value> {
    let text = text.trim();
    note(text)
        .map(|note| vec![json!({"shape": "text", "x": 500, "y": 500, "text": note})])
        .or_else(|| things(text))
        .unwrap_or_default()
}

/// Of: Write "this" on the screen.
fn note(text: &str) -> Option<&str> {
    let (_, rest) = after(text, &["write", "put", "escreva", "coloque"])?;
    let quoted = spaced(rest)?.strip_prefix(['"', '“', '\''])?;
    let quoted = quoted.strip_suffix(['.', '!']).unwrap_or(quoted);
    let quoted = before(quoted, &["on the screen", "on screen", "na tela"])?;
    let note = quoted.trim_end().strip_suffix(['"', '”', '\'']).filter(|_| quoted.ends_with(char::is_whitespace))?;
    ((1..=200).contains(&note.chars().count()) && !note.contains('\n')).then_some(note)
}

/// Of: Circle both Save and Export in red.
fn things(text: &str) -> Option<Vec<Value>> {
    #[rustfmt::skip]
    const VERBS: [&str; 12] = [
        "circle", "underline", "circule", "sublinhe", "where is", "where are", "onde fica", "onde ficam", "onde esta",
        "onde estas", "onde está", "onde estão",
    ];
    const RED: [&str; 2] = ["in red", "em vermelho"];
    let color = if RED.iter().any(|red| low(text).contains(red)) { "#FF3941" } else { "" };
    let text = after(text, &["please ", "por favor "]).map_or(text, |(_, rest)| rest);
    let (verb, rest) = VERBS.iter().find_map(|verb| Some((*verb, spaced(after(text, &[verb])?.1)?)))?;
    let rest = after(rest, &["both ", "os dois "]).map_or(rest, |(_, rest)| rest);
    let rest = rest.strip_suffix(['.', '!', '?']).unwrap_or(rest);
    let plain = before(rest, &RED).filter(|plain| plain.ends_with(char::is_whitespace));
    let names = listed(plain.map_or(rest, str::trim_end));
    if rest.contains('\n') || names.len() > 12 || names.iter().any(|name| name.is_empty() || name.chars().count() > 48)
    {
        return None;
    }
    let shape = if ["underline", "sublinhe"].contains(&verb) { "underline" } else { "circle" };
    Some(names.iter().map(|name| json!({"shape": shape, "target": bare(name), "color": color})).collect())
}

/// What follows after at least one space.
fn spaced(text: &str) -> Option<&str> {
    let rest = text.trim_start();
    (rest.len() < text.len()).then_some(rest)
}

/// The parts between commas and the word "and".
fn listed(text: &str) -> Vec<&str> {
    fn and(text: &str) -> Option<&str> {
        spaced(after(text, &["and", "e"])?.1)
    }
    // What follows if one part ends here.
    let next = |text: &str| match text.strip_prefix(',').map(str::trim_start) {
        Some(rest) => Some(and(rest).unwrap_or(rest).len()),
        None => Some(and(spaced(text)?)?.len()),
    };
    let (mut names, mut rest) = (vec![], text);
    while let Some((at, left)) = rest.char_indices().find_map(|(at, _)| Some((at, next(&rest[at..])?))) {
        names.push(&rest[..at]);
        rest = &rest[rest.len() - left..];
    }
    names.push(rest);
    names
}

/// "the Save button" is Save.
fn bare(name: &str) -> &str {
    let name = name.trim();
    let name = after(name, &["the ", "o ", "a ", "os ", "as "]).map_or(name, |(_, rest)| rest);
    let name = after(name, &["botão ", "botao "]).map_or(name, |(_, rest)| rest);
    before(name, &[" button"]).unwrap_or(name).trim_matches(['\'', '"', ' '])
}

/// The colour and the kind of thing in a sentence such as: circle all the blue buttons.
pub fn object_request(text: &str) -> Option<(&'static str, &'static str)> {
    #[rustfmt::skip]
    const COLORS: [(&str, &str); 16] = [
        ("red", "red"), ("orange", "orange"), ("yellow", "yellow"), ("green", "green"), ("cyan", "cyan"),
        ("blue", "blue"), ("purple", "purple"), ("pink", "pink"), ("vermelho", "red"), ("laranja", "orange"),
        ("amarelo", "yellow"), ("verde", "green"), ("azul", "blue"), ("roxo", "purple"), ("rosa", "pink"),
        ("ciano", "cyan"),
    ];
    #[rustfmt::skip]
    const SHAPES: [(&str, &str); 8] = [
        ("buttons", "button"), ("botoes", "button"), ("squares", "square"), ("quadrados", "square"),
        ("circles", "circle"), ("circulos", "circle"), ("rectangles", "rectangle"), ("retangulos", "rectangle"),
    ];
    let text = norm(text);
    let skip = |text, word: &str| after(text, &[word]).map_or(text, |(_, rest)| rest);
    let (color, kind) =
        if let Some((_, rest)) = after(&text, &["circle ", "mark ", "outline ", "show me ", "where are "]) {
            let (color, kind) = skip(skip(rest, "all "), "the ").split_once(' ')?;
            (COLORS[..8].iter().find(|(name, _)| *name == color)?.1, kind)
        } else {
            let (_, rest) = after(&text, &["circule ", "marque ", "mostre ", "onde estao "])?;
            let (kind, color) = skip(skip(rest, "todos "), "os ").split_once(' ')?;
            let color = if color == "azuis" { "azul" } else { color.strip_suffix('s').unwrap_or(color) };
            (COLORS[8..].iter().find(|(name, _)| *name == color)?.1, kind)
        };
    Some((color, SHAPES.iter().find(|(name, _)| *name == kind)?.1))
}
