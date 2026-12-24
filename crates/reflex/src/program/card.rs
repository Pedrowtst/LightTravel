// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What the person reads before they allow a program. It comes from the program itself.

use lighttravel_hands::key_codes;
use lighttravel_policy::{blocked, sensitive};
use lighttravel_script::Script;
use serde_json::json;

use super::act::parts_of;
use super::explore::{OTHERS, USUAL};
use super::known;

const LONGEST: usize = 24; // letters in the name of a key, or of several together
const SHOWN: usize = 12; // keys that the card names

fn uses(script: &Script, words: &[&str]) -> bool {
    words.iter().any(|word| script.names.contains(*word))
}

/// Every key that it can press, because it stands there as a text of its own.
pub fn keys_in(script: &Script) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    if !uses(script, &["press", "hold", "explore"]) {
        return found;
    }
    for text in script.texts.iter().filter(|text| (1..LONGEST).contains(&text.chars().count())) {
        let mut key = text.trim().to_lowercase();
        if key.is_empty() {
            key = text.chars().take(1).collect();
        }
        let keys = parts_of(&key);
        let what = json!({"keys": keys});
        let is_alone = keys.len() == 1; // such as Enter, which the person can judge from the card
        if !found.contains(&key)
            && key_codes(&keys).is_ok()
            && !blocked("press_hotkey", &what)
            && (is_alone || !sensitive("press_hotkey", &what))
        {
            found.push(key);
        }
    }
    if uses(script, &["explore"]) {
        for key in USUAL.iter().chain(OTHERS) {
            if !found.iter().any(|known| known == key) {
                found.push(key.to_string());
            }
        }
    }
    found
}

/// The functions of its own that go before LightTravel's with the same name, in order.
pub fn own_words(script: &Script) -> Vec<String> {
    let mut own: Vec<String> =
        known().into_iter().filter(|word| script.functions.contains(*word)).map(String::from).collect();
    own.retain(|word| !matches!(&**word, "numbers" | "distance" | "time")); // those are words of the language
    own.sort();
    own
}

/// What it can do, for the card that asks the person.
pub fn powers(script: &Script) -> String {
    let (keys, mut can) = (keys_in(script), Vec::new());
    if uses(script, &["click", "drag", "move", "scroll"]) {
        can.push("click".to_string());
    } else if uses(script, &["explore"]) {
        can.push("move its mouse".into());
    }
    if uses(script, &["type"]) {
        can.push("type".into());
    }
    if !keys.is_empty() {
        let shown: Vec<String> = keys.iter().take(SHOWN).map(|key| title(key)).collect();
        let more = if keys.len() > SHOWN { format!(" and {} more keys", keys.len() - SHOWN) } else { String::new() };
        can.push(format!("press {}{more}", shown.join(", ")));
    }
    if can.is_empty() { "It only looks.".into() } else { format!("It can {}.", can.join(" and ")) }
}

/// The name of a key as it stands on a card: every word in it begins with a capital letter.
fn title(key: &str) -> String {
    if key == " " {
        return "Space".into();
    }
    let (mut shown, mut is_inside) = (String::new(), false);
    for letter in key.strip_prefix("arrow").unwrap_or(key).chars() {
        if is_inside {
            shown.push(letter)
        } else {
            shown.extend(letter.to_uppercase())
        }
        is_inside = letter.is_alphabetic();
    }
    shown
}
