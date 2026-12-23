// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What a person asks Lightsuit's own assistant for, when that is so plain that no model is needed.

use serde_json::{Value, json};

#[rustfmt::skip]
const MINIMIZE: &[&str] = &[
    "show desktop", "show the desktop", "minimize all", "minimize all windows", "minimize all the windows", "minimize everything",
    "minimize todas as janelas", "minimiza tudo", "minimize tudo", "mostrar area de trabalho", "mostre a area de trabalho",
];
const CLEAR: &[&str] =
    &["clear annotations", "clear drawings", "clear the drawings", "limpar anotacoes", "apague os desenhos"];
#[rustfmt::skip]
const COLORS: &[(&str, &str)] = &[
    ("blue", "#2465D9"), ("azul", "#2465D9"), ("red", "#DA273F"), ("vermelho", "#DA273F"), ("green", "#128956"), ("verde", "#128956"),
    ("yellow", "#FFE34C"), ("amarelo", "#FFE34C"), ("purple", "#8559E8"), ("roxo", "#8559E8"), ("white", "#FFFFFF"),
    ("branco", "#FFFFFF"), ("black", "#17191F"), ("preto", "#17191F"),
];
/// Apps, websites and folders that everybody means the same by. crates/hands/src/open.rs knows what they open.
#[rustfmt::skip]
const KNOWN: &[&str] = &[
    "notepad", "bloco de notas", "calculator", "calc", "calculadora", "explorer", "file explorer", "explorador", "arquivos", "files",
    "settings", "configuracoes", "paint", "task manager", "gerenciador de tarefas", "chrome", "google chrome", "edge", "vscode",
    "vs code", "visual studio code", "spotify", "discord", "steam", "youtube", "gmail", "google", "github", "chatgpt", "whatsapp",
    "twitch", "reddit", "x", "twitter", "cs", "cs2", "cs 2", "csgo", "counter strike", "poe", "poe2", "poe 2", "opera", "opera gx",
    "navegador", "blender", "docker", "obsidian", "roblox", "wemod", "downloads", "documents", "documentos", "counter strike 2",
];

/// The tool and its arguments. Only for a whole, unambiguous command: a launch is never guessed from a question.
/// norm: the one of lightsuit_eyes, which writes a text without accents, capitals and signs.
pub fn local_request(text: &str, norm: impl Fn(&str) -> String) -> Option<(&'static str, Value)> {
    if text.contains(['?', '\n']) {
        return None;
    }
    let request = norm(text);
    let request = ["please ", "por favor "].iter().find_map(|word| request.strip_prefix(word)).unwrap_or(&request);
    let request = [" please", " por favor"].iter().find_map(|word| request.strip_suffix(word)).unwrap_or(request);
    if MINIMIZE.contains(&request) {
        return Some(("window_control", json!({"action": "minimize_all"})));
    }
    if CLEAR.contains(&request) {
        return Some(("clear_screen", json!({})));
    }
    if let Some((_, color)) = COLORS.iter().find(|(name, _)| request.strip_suffix(name).is_some_and(changes_the_color))
    {
        return Some(("set_caption_style", json!({"bg_color": color})));
    }
    let (verb, name) = request.split_once(' ')?;
    let name = ["o ", "a "].iter().find_map(|article| name.strip_prefix(article)).unwrap_or(name);
    let opens = ["open", "launch", "start", "abra", "abre", "abrir", "inicie"].contains(&verb);
    (opens && KNOWN.contains(&name)).then(|| ("open_app", json!({"target": name})))
}

/// What comes before the name of a colour.
fn changes_the_color(words: &str) -> bool {
    let words = words.trim_end();
    let what = words.strip_prefix("make ").or_else(|| words.strip_prefix("change ")?.strip_suffix(" to"));
    let things = ["it", "the arrow", "the arrows", "the note", "the notes", "the ink", "the circle", "the circles"];
    what.is_some_and(|what| things.contains(&what)) || ["mude para", "deixe em"].contains(&words)
}
