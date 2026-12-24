// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What a script gives to a word, and the things that it gets back.

use std::rc::Rc;

use lighttravel_script::{Args, Fault, Thing, Value, in_words};
use lighttravel_sight::Rgb;

pub fn number(value: &Value) -> Result<f64, Fault> {
    value.as_f64().ok_or_else(|| Fault::new(format!("must be real number, not {}", value.kind())))
}

/// The number in this place or with this name, or the usual one.
pub fn number_or(args: Args, at: usize, name: &str, usual: f64) -> Result<f64, Fault> {
    args.get(at, name).map_or(Ok(usual), number)
}

/// The same without what comes behind the point.
pub fn whole_or(args: Args, at: usize, name: &str, usual: i64) -> Result<i64, Fault> {
    match args.get(at, name) {
        None => Ok(usual),
        Some(Value::Str(text)) => {
            let no = |_| Fault::new(format!("invalid literal for int() with base 10: '{}'", &***text));
            text.trim().parse().map_err(no)
        }
        Some(value) => Ok(number(value)? as i64),
    }
}

/// Any value as a text, or an empty one.
pub fn text_of(args: Args, at: usize, name: &str) -> String {
    args.get(at, name).map_or(String::new(), in_words)
}

/// One side of a place or an area, which is to be multiplied by the scale.
pub fn side(value: &Value) -> Result<f64, Fault> {
    value.as_f64().ok_or_else(|| match value {
        Value::Str(_) | Value::List(_) | Value::Pair(..) | Value::Tuple(_) | Value::Deque(_) => {
            Fault::new("can't multiply sequence by non-int of type 'float'")
        }
        _ => Fault::new(format!("unsupported operand type(s) for *: '{}' and 'float'", value.kind())),
    })
}

/// What is in a list or a tuple.
pub fn row(value: &Value) -> Option<Vec<Value>> {
    match value {
        Value::List(list) => Some(list.items.borrow().clone()),
        Value::Deque(deque) => Some(deque.all()),
        _ => value.parts().map(|parts| parts.to_vec()),
    }
}

/// A place that was given as a thing, as a pair, or as two numbers.
pub fn place(place: &[Value]) -> Result<(f64, f64), Fault> {
    match place {
        [Value::None] => Err(Fault::new("there is nothing at that place, because the value is None")),
        [one] => pair(one),
        [x, y] => Ok((side(x)?, side(y)?)),
        _ => Err(Fault::new("a place is a thing or x, y")),
    }
}

/// The x and y of a thing, or of a pair of numbers.
pub fn pair(value: &Value) -> Result<(f64, f64), Fault> {
    match (value, row(value).as_deref()) {
        (Value::Thing(thing), _) => Ok(thing.place()),
        (_, Some([x, y, ..])) => Ok((side(x)?, side(y)?)),
        (Value::Str(text), _) if text.len() > 1 => side(value).map(|far| (far, far)), // which no text survives
        (Value::Str(_), _) => Err(Fault::new("string index out of range")),
        (_, Some(_)) => Err(Fault::new(format!("{} index out of range", value.kind()))),
        _ => Err(Fault::new(format!("'{}' object is not subscriptable", value.kind()))),
    }
}

/// What stands there, when it is something that was read.
pub fn written_on(value: &Value) -> Option<String> {
    let Value::Thing(thing) = value else { return None };
    match thing.part("text") {
        Some(Value::Str(text)) if !text.is_empty() => Some(text.to_string()),
        _ => None,
    }
}

/// The same as a name for it.
pub fn briefly(where_: &[Value]) -> Result<String, Fault> {
    if let [Value::Thing(thing)] = where_
        && let Some(Value::Str(text)) = thing.part("text")
        && !text.is_empty()
    {
        return Ok(format!("“{}”", text.chars().take(30).collect::<String>()));
    }
    let (x, y) = place(where_)?;
    Ok(format!("{x:.0},{y:.0}"))
}

pub fn rgb(color: &str) -> Result<Rgb, Fault> {
    let text = color.trim().trim_start_matches('#');
    let part = |at: usize| text.get(at..at + 2).and_then(|two| u8::from_str_radix(two, 16).ok());
    match (text.len(), part(0), part(2), part(4)) {
        (6, Some(r), Some(g), Some(b)) => Ok((r, g, b)),
        _ => Err(Fault::new(format!("“{color}” is not a colour. Give it as #rrggbb"))),
    }
}

/// The nearest number with so many places behind the point.
pub fn rounded(number: f64, places: usize) -> f64 {
    let unit = [1.0, 10.0, 100.0, 1000.0][places];
    let many = number * unit;
    // Only where it is nearly in the middle between two, the quick way could be wrong.
    if (many - many.floor() - 0.5).abs() > 1e-6 && many.abs() < 1e12 {
        return many.round() / unit;
    }
    format!("{number:.places$}").parse().unwrap_or(number)
}

/// Something that a script has found. Its places are pixels of the AI's last screenshot.
pub struct Spot {
    pub x: f64,
    pub y: f64,
    pub sides: [f64; 4], // left, top, right and bottom
    pub size: f64,
    pub color: Rc<str>,
    pub text: Rc<str>,
}

impl Thing for Spot {
    fn kind(&self) -> &'static str {
        "Spot"
    }

    fn part(&self, name: &str) -> Option<Value> {
        let [left, top, right, bottom] = self.sides;
        let side = match name {
            "x" => self.x,
            "y" => self.y,
            "left" => left,
            "top" => top,
            "right" => right,
            "bottom" => bottom,
            "width" => right - left,
            "height" => bottom - top,
            "size" => return Some(Value::Int(self.size.round_ties_even() as i64)),
            "color" => return Some(Value::from(&*self.color)),
            "text" => return Some(Value::from(&*self.text)),
            _ => return None,
        };
        Some(Value::Float(rounded(side, 1)))
    }

    fn shown(&self) -> String {
        let what = match (&*self.text, &*self.color) {
            ("", "") => String::new(),
            ("", color) => format!("{color} "),
            (text, _) => format!("“{text}” "),
        };
        let part = |name| self.part(name).as_ref().map_or(String::new(), in_words);
        format!("<{what}at {},{} size {}x{}>", part("x"), part("y"), part("width"), part("height"))
    }

    fn place(&self) -> (f64, f64) {
        (rounded(self.x, 1), rounded(self.y, 1))
    }
}
