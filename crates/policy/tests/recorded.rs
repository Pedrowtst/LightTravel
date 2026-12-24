// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Calls and requests, and what the rules say about them. Version 0.5 (commit c815b32) wrote it down.

use lighttravel_policy::*;
use serde_json::{Value, json};

fn cases(name: &str) -> Vec<Value> {
    let mut all: Value = serde_json::from_str(include_str!("expected/policy.json")).unwrap();
    serde_json::from_value(all[name].take()).unwrap()
}

#[test]
fn the_same_calls_are_refused_and_asked_about() {
    for case in cases("calls") {
        let (tool, args) = (case[0].as_str().unwrap(), &case[1]);
        // Where nothing is said about it, the call makes no sense, and then it is refused.
        assert_eq!(blocked(tool, args), case[2].as_bool().unwrap_or(true), "blocked: {case}");
        assert_eq!(sensitive(tool, args), case[3].as_bool().unwrap_or(true), "sensitive: {case}");
    }
}

#[test]
fn the_same_requests_need_no_model() {
    for case in cases("requests") {
        let norm = |_: &str| case[1].as_str().unwrap().to_owned();
        let found = match simple_request(case[0].as_str().unwrap(), norm) {
            Some(Simple::Open(name)) => json!(["open_app", {"target": name}]),
            Some(Simple::MinimizeAll) => json!(["window_control", {"action": "minimize_all"}]),
            Some(Simple::Clear) => json!(["clear_screen", {}]),
            None => json!(null),
        };
        assert_eq!(found, case[2], "{case}");
    }
}
