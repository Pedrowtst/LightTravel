// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! In place of the parts of Lightsuit that other people make, only for the tests of this crate and only until those
//! parts are there. They know no more than these tests need.

use lightsuit_eyes::Item;
use lightsuit_hands::Step;
use lightsuit_judge::Map;
use lightsuit_sight::Picture;
use serde_json::Value;

fn has_word(text: &Value, words: &[&str]) -> bool {
    let text = text.as_str().unwrap_or("").to_lowercase();
    text.split(|c: char| !c.is_alphanumeric()).any(|word| words.contains(&word))
}

fn keys(args: &Value) -> Vec<&str> {
    let usual = |key: &'_ str| match key {
        "control" | "lctrl" | "rctrl" => "ctrl",
        "lalt" | "ralt" | "menu" => "alt",
        "windows" | "super" | "meta" | "cmd" | "lwin" | "rwin" => "win",
        "return" => "enter",
        "del" => "delete",
        "escape" => "esc",
        _ => "",
    };
    let keys = args["keys"].as_array().into_iter().flatten().filter_map(Value::as_str);
    keys.map(|key| if usual(key).is_empty() { key } else { usual(key) }).collect()
}

pub fn blocked(tool: &str, args: &Value) -> bool {
    match tool {
        "press_hotkey" => {
            let keys = keys(args);
            keys == ["win"]
                || keys == ["ctrl", "esc"]
                || keys.contains(&"win") && ["r", "x", "s", "q"].iter().any(|key| keys.contains(key))
        }
        "type_text" => args["text"].as_str().unwrap_or("").starts_with("powershell"),
        _ => has_word(&args["target_description"], &["powershell", "cmd", "terminal"]),
    }
}

pub fn sensitive(tool: &str, args: &Value) -> bool {
    match tool {
        "press_hotkey" => {
            let keys = keys(args);
            let all = |them: &[&str]| them.iter().all(|key| keys.contains(key));
            all(&["enter"]) || all(&["delete"]) || all(&["alt", "f4"]) || all(&["win", "l"])
        }
        "type_text" => args["text"].as_str().unwrap_or("").contains(['\n', '\r']),
        _ => has_word(&args["target_description"], &["send", "submit", "buy", "pay", "delete", "share"]),
    }
}

pub fn key_codes(keys: &[String]) -> Result<Vec<u16>, String> {
    const NAMES: &[&str] = &[
        "backspace",
        "bs",
        "back",
        "tab",
        "enter",
        "return",
        "shift",
        "lshift",
        "rshift",
        "ctrl",
        "control",
        "lctrl",
        "rctrl",
        "alt",
        "menu",
        "lalt",
        "ralt",
        "pause",
        "capslock",
        "esc",
        "escape",
        "space",
        "spacebar",
        "pageup",
        "pgup",
        "pagedown",
        "pgdn",
        "end",
        "home",
        "left",
        "up",
        "right",
        "down",
        "arrowleft",
        "arrowup",
        "arrowright",
        "arrowdown",
        "printscreen",
        "prtsc",
        "insert",
        "ins",
        "delete",
        "del",
        "win",
        "lwin",
        "super",
        "meta",
        "cmd",
        "windows",
        "rwin",
        "apps",
        "f1",
        "f2",
        "f3",
        "f4",
        "f5",
        "f6",
        "f7",
        "f8",
        "f9",
        "f10",
        "f11",
        "f12",
        "volumeup",
        "volumedown",
        "volumemute",
        "mediaplaypause",
        "medianext",
        "mediaprev",
        "plus",
        "minus",
    ];
    let code = |key: &String| {
        let is_one = key.chars().count() == 1 && key.is_ascii();
        let at = NAMES.iter().position(|name| name == key).map(|at| at as u16 + 256);
        at.or(key.bytes().next().filter(|_| is_one).map(u16::from)).ok_or(format!("There is no key called '{key}'."))
    };
    keys.iter().map(code).collect()
}

pub fn way_along(points: &[(f64, f64)], _curve: bool) -> Vec<Step> {
    points.iter().map(|(x, y)| (*x as i32, *y as i32, 0.01)).collect()
}

pub fn parts_of(item: &Item, text: &str) -> Vec<Item> {
    let wanted: String = text.to_lowercase().split_whitespace().collect();
    let (mut found, mut first) = (Vec::new(), 0);
    let there = |first: usize, last: usize| {
        let words = item.words[first..=last].iter().map(|(word, ..)| word.to_lowercase());
        words.collect::<String>().contains(&wanted)
    };
    for last in 0..item.words.len() {
        if first > last || !there(first, last) {
            continue;
        }
        while first < last && there(first + 1, last) {
            first += 1;
        }
        let (left, end) = (item.words[first].1, item.words[last].1 + item.words[last].2);
        let text = item.words[first..=last].iter().map(|(word, ..)| word.as_str()).collect::<Vec<_>>().join(" ");
        found.push(Item { text, left: item.left + left, width: end - left, words: Vec::new(), ..item.clone() });
        first = last + 1;
    }
    found
}

pub fn map_of(picture: Picture) -> Map {
    Map::new(picture)
}
pub fn photo_of(picture: Picture) -> Map {
    Map::photo(picture)
}

/// Nine fields, by their number.
pub fn field(_map: &Map, name: &str) -> (f64, f64, f64, f64) {
    let at = name.parse::<u32>().unwrap_or(1) - 1;
    (f64::from(at % 3 * 100), f64::from(at / 3 * 100), 100.0, 100.0)
}
