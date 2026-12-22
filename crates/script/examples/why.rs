// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
use std::io::Read;

fn main() {
    let mut all = String::new();
    std::io::stdin().read_to_string(&mut all).unwrap();
    for text in all.split('\0') {
        print!("{}\0", lightsuit_script::why(text).unwrap_or("fine".into()));
    }
}
