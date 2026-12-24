// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What a person asks LightTravel's own assistant for, when that is so plain that no model is needed.

/// What needs no thought.
#[derive(Clone, Debug, PartialEq)]
pub enum Simple {
    Open(String),
    MinimizeAll,
    /// Whatever LightTravel has written or drawn on the screen goes.
    Clear,
}

#[rustfmt::skip]
const MINIMIZE: &[&str] = &[
    "show desktop", "show the desktop", "minimize all", "minimize all windows", "minimize all the windows", "minimize everything",
    "minimize todas as janelas", "minimiza tudo", "minimize tudo", "mostrar area de trabalho", "mostre a area de trabalho",
];
const CLEAR: &[&str] =
    &["clear annotations", "clear drawings", "clear the drawings", "limpar anotacoes", "apague os desenhos"];
/// Apps, websites and folders that everybody means the same by. crates/hands/src/open.rs knows what they open.
#[rustfmt::skip]
const KNOWN: &[&str] = &[
    "notepad", "bloco de notas", "calculator", "calc", "calculadora", "explorer", "file explorer", "explorador", "arquivos", "files",
    "settings", "configuracoes", "paint", "task manager", "gerenciador de tarefas", "chrome", "google chrome", "edge", "vscode",
    "vs code", "visual studio code", "spotify", "discord", "steam", "youtube", "gmail", "google", "github", "chatgpt", "whatsapp",
    "twitch", "reddit", "x", "twitter", "cs", "cs2", "cs 2", "csgo", "counter strike", "poe", "poe2", "poe 2", "opera", "opera gx",
    "navegador", "blender", "docker", "obsidian", "roblox", "wemod", "downloads", "documents", "documentos", "counter strike 2",
];

/// Only for a whole, unambiguous command: a launch is never guessed from a question.
/// norm: the one of lighttravel_eyes, which writes a text without accents, capitals and signs.
pub fn simple_request(text: &str, norm: impl Fn(&str) -> String) -> Option<Simple> {
    if text.contains(['?', '\n']) {
        return None;
    }
    let request = norm(text);
    let request = ["please ", "por favor "].iter().find_map(|word| request.strip_prefix(word)).unwrap_or(&request);
    let request = [" please", " por favor"].iter().find_map(|word| request.strip_suffix(word)).unwrap_or(request);
    if MINIMIZE.contains(&request) {
        return Some(Simple::MinimizeAll);
    }
    if CLEAR.contains(&request) {
        return Some(Simple::Clear);
    }
    let (verb, name) = request.split_once(' ')?;
    let name = ["o ", "a "].iter().find_map(|article| name.strip_prefix(article)).unwrap_or(name);
    let opens = ["open", "launch", "start", "abra", "abre", "abrir", "inicie"].contains(&verb);
    (opens && KNOWN.contains(&name)).then(|| Simple::Open(name.into()))
}
