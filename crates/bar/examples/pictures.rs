// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Draws the bar over pictures of a desktop, without a screen and with a clock of its own. Windows leaves LightTravel out
//! of every screenshot, so that no AI sees it, and this is how pictures of it are made all the same.
//!
//!     cargo run --release -p lighttravel-bar --example pictures -- compare
//!
//! It reads scenes.json in that folder, which git leaves out, and writes NAME.png for each scene:
//!
//!     {"width": 1920, "height": 1080, "scale": 1.25, "scenes": [{"name": "asks", "desk": "desk.bgra", "assistant": false,
//!      "commands": [{"cmd": "drive", "who": "Claude", "state": "ask", "question": "May it?"}, {"wait": 0.5}], "seconds": 2}]}
//!
//! desk is the desktop behind it: blue, green, red and 255 for each pixel. The commands are those of src/talk.rs, or
//! what a person does, such as {"point": [768, 40]} or {"type": "hello"}. The clock stops after so many seconds.
//! For a film, {"desk": "desk7.bgra"} changes what lies behind it, and {"frame": "frame7.bgra"} writes what can be seen then.

use std::fs::{read, write};
use std::path::Path;
use std::rc::Rc;

use lighttravel_bar::bar::{Bar, Control, Input};
use lighttravel_bar::glass::{picture_of, target, texture};
use lighttravel_bar::ink::Ink;
use lighttravel_bar::screen::{Card, Screen};
use lighttravel_bar::show::hear;
use lighttravel_bar::surface::Studio;
use lighttravel_bar::talk::App;
use lighttravel_bar::text::Fonts;
use lighttravel_bar::{paint, picture};
use serde_json::Value;
use windows::Win32::Graphics::Direct3D11::D3D11_BIND_RENDER_TARGET;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_TAB;

fn main() {
    let folder = std::env::args().nth(1).expect("the folder with scenes.json");
    let folder = Path::new(&folder);
    let all: Value = serde_json::from_slice(&read(folder.join("scenes.json")).unwrap()).unwrap();
    let whole = |name: &str| all[name].as_i64().unwrap() as i32;
    let (w, h, k) = (whole("width"), whole("height"), all["scale"].as_f64().unwrap());
    let screen = Screen { width: w, height: h, scale: k, hertz: 60 };
    let studio = Studio::new(Card::of(&Screen::main()).unwrap(), screen).unwrap();
    let page =
        texture(&studio.card.device, &picture_of(w as u32, h as u32, D3D11_BIND_RENDER_TARGET.0 as u32)).unwrap();
    let onto = target(&studio.card.device, &page).unwrap();
    studio.pen.take(&page).unwrap();
    let fonts = Rc::new(Fonts::new().unwrap());

    for scene in all["scenes"].as_array().unwrap() {
        let text = |name: &str| scene[name].as_str().unwrap();
        let mut bar = Bar::new(fonts.clone(), screen.units(), k, scene["assistant"].as_bool().unwrap());
        let mut ink = Ink::new(fonts.clone(), screen.units());
        bar.stage.nest = (f64::from(w) * 0.62, f64::from(h) - 24.0 * k); // as if it lived on a taskbar down there
        bar.stage.symbol.sets_off(bar.stage.nest);
        let step = |bar: &mut Bar, ink: &mut Ink, seconds: f64| {
            for _ in 0..(seconds * 60.0) as i32 {
                for _ in 0..4 {
                    bar.stage.step(1.0 / 240.0);
                }
                bar.now += 1.0 / 60.0;
                ink.now = bar.now;
                bar.tick();
                ink.tick(&mut bar.stage);
                ink.hang_on(bar.whole().moved(bar.place), &mut bar.stage);
            }
        };
        let mut desk = read(folder.join(text("desk"))).unwrap();
        studio.glass.set_desk_pixels(&desk);
        let seen = |bar: &Bar, ink: &Ink, desk: &[u8]| {
            let stage = &bar.stage;
            unsafe { studio.card.context.ClearRenderTargetView(&onto, &[0.0; 4]) };
            studio.glass.draw(&onto, &studio.glass.groups(&stage.shapes(), &stage.stone()), stage.light());
            let paint = |pen: &lighttravel_bar::pen::Pen| {
                paint::notes(pen, ink, stage);
                paint::bar(pen, bar);
            };
            studio.pen.draw(paint).unwrap();
            let mut seen = studio.glass.read(&page).unwrap();
            for (over, under) in seen.chunks_exact_mut(4).zip(desk.chunks_exact(4)) {
                let rest = 255 - over[3] as u32;
                for (c, d) in over[..3].iter_mut().zip(under) {
                    *c = (*c as u32 + (*d as u32 * rest + 127) / 255).min(255) as u8;
                }
                over[3] = 255;
            }
            seen
        };
        for command in scene["commands"].as_array().unwrap() {
            let at = |v: &Value| (v[0].as_f64().unwrap(), v[1].as_f64().unwrap());
            if command.get("cmd").is_some() {
                hear(serde_json::from_value(command.clone()).unwrap(), &mut bar, &mut ink);
            } else if let Some(seconds) = command.get("wait") {
                step(&mut bar, &mut ink, seconds.as_f64().unwrap());
            } else if let Some(name) = command.get("desk") {
                desk = read(folder.join(name.as_str().unwrap())).unwrap();
                studio.glass.set_desk_pixels(&desk);
            } else if let Some(name) = command.get("frame") {
                write(folder.join(name.as_str().unwrap()), seen(&bar, &ink, &desk)).unwrap();
            } else if let Some(place) = command.get("point") {
                bar.input(Input::Move(at(place)));
            } else if let Some(words) = command.get("type") {
                bar.field.insert(words.as_str().unwrap());
                bar.written();
            } else if let Some(away) = command.get("away") {
                bar.away = away.as_bool().unwrap();
                bar.set_talks(bar.talks);
            } else if command.get("select").is_some() {
                bar.field.select_all();
            } else if let Some(light) = command.get("light") {
                bar.stage.tone(|_| Some(light.as_bool().unwrap() as u8 as f64));
                bar.light = bar.stage.bar.light;
            } else if command.get("open_key").is_some() {
                let voice = App { key: "voice".into(), name: "Talk to it yourself".into(), on: false };
                bar.show_apps(vec![voice], String::new());
                bar.click(Control::App(0));
                (bar.active, bar.focus) = (false, None); // nobody has the keyboard here
            } else if command.get("write").is_some() {
                (bar.active, bar.focus) = (true, Some(Control::Field));
            } else if let Some(words) = command.get("draft") {
                let words: Vec<u16> = words.as_str().unwrap().encode_utf16().collect();
                let caret = words.len();
                bar.input(Input::Draft(Some((words, caret))));
            } else if command.get("tab").is_some() {
                bar.active = true;
                bar.input(Input::Key { key: VK_TAB, shift: false, ctrl: false });
            } else {
                panic!("{command}");
            }
        }
        step(&mut bar, &mut ink, scene["seconds"].as_f64().unwrap());

        let seen = seen(&bar, &ink, &desk);
        picture::save(&folder.join(format!("{}.png", text("name"))), &seen, w as usize, h as usize).unwrap();
    }
}
