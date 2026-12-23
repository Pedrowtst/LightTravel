// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Whether what somebody wants to draw on the screen makes sense.

use serde_json::Value;

use crate::is_space;

/// The error is for the model that has sent them.
pub fn validate_marks(items: &Value) -> Result<(), &'static str> {
    let items =
        items.as_array().filter(|items| (1..=12).contains(&items.len())).ok_or("Provide one to twelve marks.")?;
    items.iter().try_for_each(check)
}

fn check(item: &Value) -> Result<(), &'static str> {
    let text = |name: &str| item.get(name).map_or(Some(""), Value::as_str);
    if !item.is_object() || text("color").is_none() {
        return Err("Invalid mark.");
    }
    let shape = text("shape").unwrap_or_default();
    match shape {
        "arrow" | "line" => {
            let points = item.get("points").and_then(Value::as_array).filter(|points| (2..=80).contains(&points.len()));
            points.ok_or("Supply 2 to 80 points for a line.")?.iter().try_for_each(point)?;
        }
        "circle" | "box" | "point" | "underline" | "text" => {
            point(item)?;
            if item.get("points").is_some() {
                return Err("Only lines and arrows need points.");
            }
        }
        _ => return Err("Invalid mark shape."),
    }
    let fits = |name: &str| item.get(name).is_none_or(|size| number(size).is_some_and(|n| 0.0 < n && n <= 1000.0));
    if !fits("w") || !fits("h") {
        return Err("Invalid dimensions.");
    }
    let words = text("text").filter(|text| text.chars().count() <= 240).ok_or("Shorten the annotation.")?;
    if matches!(shape, "text" | "point") && words.chars().all(is_space) {
        return Err("Missing label.");
    }
    Ok(())
}

fn point(point: &Value) -> Result<(), &'static str> {
    let fits = |name: &str| point.get(name).and_then(number).is_some_and(|n| (0.0..=1000.0).contains(&n));
    if fits("x") && fits("y") { Ok(()) } else { Err("Each point needs x and y between 0 and 1000.") }
}

/// Yes and no count as one and zero.
fn number(value: &Value) -> Option<f64> {
    value.as_f64().or(value.as_bool().map(f64::from))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn bounds() {
        let circle = json!({"shape": "circle", "x": 0, "y": 0});
        for items in [
            json!([]),
            json!([{"shape": "line", "points": []}]),
            json!([{"shape": "circle", "x": 0, "y": 1001}]),
            json!([{"shape": "arrow", "points": [{"x": -1, "y": 2}, {"x": -1, "y": 2}]}]),
            json!(vec![&circle; 13]),
        ] {
            assert!(validate_marks(&items).is_err(), "{items}");
        }
        assert_eq!(validate_marks(&json!(vec![&circle; 12])), Ok(()));
    }
}
