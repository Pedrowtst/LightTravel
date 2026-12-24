// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What no AI may do, and what needs the person's OK, independent of what a model says. The words for it are found sign by
//! sign, by rules of our own, so that every version of LightTravel refuses the same.

mod letters;
mod request;
mod words;

use std::collections::BTreeSet;

use serde_json::Value;

pub use request::{Simple, simple_request};
use words::{asked_for, found, starts};
pub use words::{is_letter, is_something, is_space, names_a_terminal, one_of, quoted, said};

/// What sends, buys, gives away or deletes something, in English and Portuguese.
#[rustfmt::skip]
const SENSITIVE: &[&str] = &[
    "send", "submit", "publish", "post", "share", "invite", "pay", "order now", "purchase", "buy", "transfer", "checkout",
    "delete", "remove permanently", "empty bin", "empty trash", "empty the bin", "empty the trash", "erase", "format drive",
    "grant access", "enviar", "mandar", "publicar", "compartilhar", "convidar", "pagar", "comprar", "transferir",
    "finalizar pedido", "excluir", "apagar", "esvaziar", "deletar", "conceder acesso",
];
/// What cannot be taken back or reaches others: how a button for it begins, and the words of a person who asks for just that.
#[rustfmt::skip]
const GRAVE: &[(&[&str], &[&str])] = &[
    // Nobody shall pay because of a word that was heard wrong. So no word is enough for this.
    (&["pay", "buy", "purchase", "order now", "place order", "place your order", "confirm order", "checkout", "transfer",
       "pagar", "pague", "comprar", "transferir", "finalizar pedido", "finalizar compra", "confirmar pagamento"], &[]),
    (&["send", "submit", "enviar", "mandar"],
     &["send", "sends", "submit", "reply", "answer", "respond", "forward", "enviar", "envia", "envie", "mandar", "manda",
       "mande", "responder", "responde", "responda", "encaminhar", "encaminha", "encaminhe", "avisar", "avisa", "avise"]),
    (&["publish", "post", "share", "tweet", "publicar", "postar", "compartilhar"],
     &["publish", "post", "share", "tweet", "upload", "publicar", "publica", "publique", "postar", "posta", "poste",
       "compartilhar", "compartilha", "compartilhe"]),
    (&["invite", "grant access", "convidar", "conceder acesso"],
     &["invite", "grant", "access", "share", "convidar", "convida", "convide", "acesso", "compartilhar", "compartilhe"]),
    (&["delete", "remove permanently", "empty bin", "empty trash", "empty the bin", "empty the trash", "erase",
       "format drive", "discard", "don't save", "don’t save", "excluir", "apagar", "esvaziar", "deletar", "descartar",
       "não salvar"],
     &["delete", "remove", "erase", "empty", "discard", "clear", "don't save", "don’t save", "without saving", "excluir",
       "exclui", "exclua", "apagar", "apaga", "apague", "deletar", "deleta", "remover", "remova", "esvaziar", "esvazia",
       "esvazie", "descartar", "descarta", "descarte", "sem salvar", "não salva", "não salve"]),
];
/// Where Enter sends what was typed to somebody.
const CHATS: &[&str] =
    &["whatsapp", "telegram", "discord", "slack", "teams", "signal", "messenger", "skype", "instagram", "wechat"];
/// What a file can end with that starts a program or a script.
const RUNS: &[&str] = &[".ps1", ".cmd", ".bat", ".vbs", ".com", ".msi", ".exe", ".lnk", ".url"];
/// Programs of Windows that end like a web page.
const NO_PAGES: &[&str] = &[
    "chcp.com",
    "command.com",
    "diskcomp.com",
    "diskcopy.com",
    "edit.com",
    "format.com",
    "mode.com",
    "more.com",
    "tree.com",
];
/// What a person says to stop LightTravel's own assistant, as norm() writes it.
#[rustfmt::skip]
pub const STOP_WORDS: &[&str] = &[
    "stop", "cancel", "never mind", "nevermind", "stop now", "cancel that", "pare", "parar", "para", "cancela", "cancelar",
    "deixa pra la",
];

/// Keeps command interpreters and the Run box out of reach.
pub fn blocked(tool: &str, args: &Value) -> bool {
    let text = |name: &str| args.get(name).map_or(String::new(), said);
    match tool {
        "run_powershell" => return true,
        "browser_navigate" if !["http://", "https://"].iter().any(|with| starts(&text("url"), with).is_some()) => {
            return true;
        }
        "open_app" | "click_visual_target" | "ui_action" | "click_coordinates" | "window_control" => {
            let target = ["target", "window_title", "element_query", "label", "target_description"].map(text).join(" ");
            let end = target.trim_end_matches(is_space);
            let end = end.char_indices().rev().nth(3).map_or("", |(at, _)| &end[at..]);
            // open takes such a name to the browser. Anywhere else, only a link in a browser is surely a page, and that often
            // has its title before it.
            let link = target.trim_end_matches(is_space).rsplit(is_space).next().unwrap_or_default();
            let link = ["https://", "http://"].iter().find_map(|with| starts(link, with)).unwrap_or(link);
            let is_page = tool == "open_app" && is_a_page(&target) || args["in_browser"] == true && is_a_page(link);
            if names_a_terminal(&target) || !is_page && RUNS.iter().any(|kind| starts(end, kind) == Some("")) {
                return true;
            }
        }
        "press_hotkey" => {
            let Some(keys) = key_set(args) else { return true };
            let has = |key: &str| keys.contains(key);
            let any = |some: &[&str]| some.iter().any(|key| has(key));
            let start_menu = keys.len() == 1 && has("win") || keys.len() == 2 && has("ctrl") && any(&["esc", "escape"]);
            return start_menu // from which anything can be started
                || has("win") && any(&["r", "x", "s", "q"])
                || has("ctrl") && any(&["backtick", "oem_3", "grave", "`"]);
        }
        _ => {}
    }
    matches!(tool, "type_text" | "ui_action") && begins_a_command(&text("text"))
}

/// Whether this is a web address such as youtube.com, and not a program from the days when they ended like that.
fn is_a_page(text: &str) -> bool {
    let text = text.trim_matches(is_space).to_ascii_lowercase();
    let is_plain = text.chars().all(|sign| sign.is_ascii_alphanumeric() || "-.".contains(sign));
    is_plain && text.strip_suffix(".com").is_some_and(|name| !name.is_empty()) && !NO_PAGES.contains(&text.as_str())
}

fn begins_a_command(text: &str) -> bool {
    let text = text.trim_start_matches(is_space);
    let ends = |rest: &str| rest.chars().next().is_none_or(is_space);
    ["powershell", "pwsh", "cmd", "wt"]
        .iter()
        .filter_map(|word| starts(text, word))
        .any(|rest| ends(rest) || starts(rest, ".exe").is_some_and(ends))
}

pub fn sensitive(tool: &str, args: &Value) -> bool {
    if one_of(args, "review").is_some() {
        return true;
    }
    let is = |name: &str, what: &str| args.get(name).and_then(Value::as_str) == Some(what);
    match tool {
        "press_hotkey" => key_set(args).is_none_or(|keys| {
            let all = |some: &[&str]| some.iter().all(|key| keys.contains(*key));
            all(&["delete"]) || all(&["enter"]) || all(&["alt", "f4"]) || all(&["win", "l"])
        }),
        "window_control" => is("action", "close"),
        "type_text" => {
            let ends_a_line = |text: &Value| text.as_str().is_none_or(|text| text.contains(['\n', '\r']));
            one_of(args, "press_enter").is_some() || args.get("text").is_some_and(ends_a_line)
        }
        "open_app" => false,
        // Nobody has said what is there.
        "browser_interact" if is("action", "click") && one_of(args, "label").is_none() => true,
        "click_coordinates" if one_of(args, "label").is_none() => true,
        _ => ["label", "target_description", "element_query", "action"]
            .iter()
            .any(|name| one_of(args, name).is_some_and(|text| found(&text, SENSITIVE))),
    }
}

/// Whether the person has to say yes before their own assistant presses this. asked: what they want, in their words.
pub fn needs_a_yes(button: &str, asked: &str) -> bool {
    // A mail with the subject “Please send me the report” is no button for sending.
    let mut words = button.split(is_space).filter(|word| word.contains(is_letter));
    let begins: Vec<_> = words.by_ref().take(3).collect();
    let is_a_button = words.count() <= 2;
    is_a_button && GRAVE.iter().any(|(buttons, asks)| found(&begins.join(" "), buttons) && !asked_for(asked, asks))
}

/// The button that these keys stand for in that window, if they do something that cannot be taken back.
pub fn stands_for(keys: &[String], app: &str, title: &str) -> Option<&'static str> {
    let has = |some: &[&str]| keys.iter().any(|key| some.contains(&key.as_str()));
    if has(&["enter", "return"]) && (has(&["ctrl", "control"]) || is_a_chat(app, title)) {
        Some("Send")
    } else if has(&["delete", "del"]) && has(&["shift"]) {
        Some("Delete")
    } else {
        None
    }
}

pub fn is_a_chat(app: &str, title: &str) -> bool {
    found(app, CHATS) || found(title, CHATS)
}

/// Nothing when it is no list. Such a call makes no sense, so it is refused.
fn keys(args: &Value) -> Option<Vec<String>> {
    match args.get("keys") {
        None => Some(vec![]),
        Some(Value::Array(keys)) => Some(keys.iter().map(said).collect()),
        Some(Value::String(keys)) => Some(keys.chars().map(String::from).collect()),
        Some(Value::Object(keys)) => Some(keys.keys().cloned().collect()),
        Some(_) => None,
    }
}

/// By the names that count, because a key has several.
fn key_set(args: &Value) -> Option<BTreeSet<String>> {
    let one = |key: String| {
        let key = key.to_lowercase();
        let key = match key.trim_matches(is_space) {
            "control" | "lctrl" | "rctrl" => "ctrl",
            "lalt" | "ralt" | "menu" => "alt",
            "windows" | "super" | "meta" | "cmd" | "lwin" | "rwin" => "win",
            "return" => "enter",
            "del" => "delete",
            other => other,
        };
        Some(key.to_owned()).filter(|key| !key.is_empty())
    };
    Some(keys(args)?.into_iter().filter_map(one).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn no_shell_routes() {
        for (tool, args) in [
            ("run_powershell", json!({})),
            ("open_app", json!({"target": "PowerShell"})),
            ("open_app", json!({"target": "setup.cmd"})),
            ("press_hotkey", json!({"keys": ["lwin", "r"]})),
            ("press_hotkey", json!({"keys": ["ctrl", "`"]})),
            ("press_hotkey", json!({"keys": 7})),
            ("window_control", json!({"window_title": "Windows Terminal"})),
            ("browser_navigate", json!({"url": "file:///test"})),
            ("type_text", json!({"text": "pwsh -file test.ps1"})),
        ] {
            assert!(blocked(tool, &args), "{tool} {args}");
        }
    }

    #[test]
    fn a_web_page_is_no_program() {
        for name in ["youtube.com", " www.Google.com ", "a-b.c.com"] {
            assert!(!blocked("open_app", &json!({"target": name})), "{name}");
            assert!(
                !blocked("click_visual_target", &json!({"target_description": name, "in_browser": true})),
                "{name}"
            );
            // It can be a file as well, and then it runs.
            assert!(blocked("click_visual_target", &json!({"target_description": name})), "{name}");
        }
        for name in ["format.com", "C:\\Windows\\more.com", ".com", "setup.exe", "youtube.com.exe", "page.url"] {
            assert!(blocked("open_app", &json!({"target": name})), "{name}");
            assert!(blocked("click_visual_target", &json!({"target_description": name, "in_browser": true})), "{name}");
        }
        assert!(blocked("open_app", &json!({"target": "my file.com"})));
        for link in ["YouTube https://www.youtube.com", "Mail - outlook.com\t"] {
            assert!(
                !blocked("click_visual_target", &json!({"target_description": link, "in_browser": true})),
                "{link}"
            );
        }
    }

    #[test]
    fn the_words_of_a_person_are_their_yes() {
        for (button, asked) in [
            ("Send", "tell Andrew that lunch works"),
            ("Enviar mensagem", "escreve um texto para a Marta"),
            ("Send \u{202a}(Ctrl-Enter)\u{202c}", "write a mail to Andrew"),
            ("Buy now", "buy it now"),
            ("Place your order", "order the blue one and pay"),
            ("Don’t save", "close the window"),
            ("Delete", "open the folder"),
            ("Post", "write something nice about it"),
            ("Send", "write to Andrew, but don’t send it yet"),
            ("Enviar", "escreve pra Marta mas não envia ainda"),
            ("Send", "send it to Marta\nwait, do not send it"),
            ("Delete", "close it without deleting anything, and never delete it"),
        ] {
            assert!(needs_a_yes(button, asked), "{button} for {asked}");
        }
        for (button, asked) in [
            ("Send", "write to Andrew that lunch works, and send it"),
            ("Send", "write to Andrew, don’t send it yet\nok, now send it"),
            ("Send", "no, send it to Marta"),
            ("Enviar", "responde a Marta que eu pago amanhã"),
            ("Delete", "delete the mail from Marta"),
            ("Não salvar", "fecha sem salvar"),
            ("Search", "find a hotel"),
            ("OK", "make it larger"),
            ("Please send me the report by Friday, Andrew", "open the mail from Andrew"),
            ("Invoice 2231 attached, pay until Friday please", "open the invoice"),
            ("Postal code", "fill in my address"),
        ] {
            assert!(!needs_a_yes(button, asked), "{button} for {asked}");
        }
        let keys = |some: &[&str]| some.iter().map(|key| key.to_string()).collect::<Vec<_>>();
        assert_eq!(stands_for(&keys(&["enter"]), "chrome", "Google"), None);
        assert_eq!(stands_for(&keys(&["enter"]), "chrome", "(2) WhatsApp - Google Chrome"), Some("Send"));
        assert_eq!(stands_for(&keys(&["enter"]), "ms-teams", "Marta"), Some("Send"));
        assert_eq!(stands_for(&keys(&["ctrl", "enter"]), "chrome", "Inbox - Gmail"), Some("Send"));
        assert_eq!(stands_for(&keys(&["shift", "delete"]), "explorer", "Documents"), Some("Delete"));
        assert_eq!(stands_for(&keys(&["delete"]), "explorer", "Documents"), None);
    }

    #[test]
    fn sensitive_only() {
        for (tool, args) in [
            ("open_app", json!({"target": "Steam"})),
            ("type_text", json!({"text": "a draft"})),
            ("press_hotkey", json!({"keys": ["ctrl", "t"]})),
            ("click_coordinates", json!({"label": "Search"})),
            ("window_control", json!({"action": "maximize"})),
        ] {
            assert!(!sensitive(tool, &args), "{tool} {args}");
        }
        for (tool, args) in [
            ("press_hotkey", json!({"keys": ["shift", "del"]})),
            ("click_coordinates", json!({"label": "Enviar"})),
            ("ui_action", json!({"element_query": "Grant access"})),
            ("type_text", json!({"text": "hi", "press_enter": true})),
            ("browser_interact", json!({"action": "click", "label": "Publish"})),
            ("window_control", json!({"action": "close"})),
        ] {
            assert!(sensitive(tool, &args), "{tool} {args}");
        }
    }
}
