// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! What the glass looks like over a desktop. The processor draws it, so it is the same on every computer.
#![cfg(windows)]

use std::rc::Rc;
use std::thread::sleep;
use std::time::Duration;

use lighttravel_bar::area::Rect;
use lighttravel_bar::bar::Bar;
use lighttravel_bar::glass::{picture_of, target, texture};
use lighttravel_bar::screen::{Card, Screen};
use lighttravel_bar::surface::Studio;
use lighttravel_bar::talk::{Drive, State};
use lighttravel_bar::text::Fonts;
use windows::Win32::Graphics::Direct3D11::D3D11_BIND_RENDER_TARGET;

const WIDTH: usize = 800;
const HEIGHT: usize = 400;

/// How bright a colour is for the eye, from 0 to 1.
fn luminance([b, g, r, _]: [u8; 4]) -> f64 {
    let part = |c: u8| match f64::from(c) / 255.0 {
        c if c <= 0.04045 => c / 12.92,
        c => ((c + 0.055) / 1.055).powf(2.4),
    };
    0.2126 * part(r) + 0.7152 * part(g) + 0.0722 * part(b)
}

#[test]
fn words_stay_readable_where_a_card_lies_half_over_white() {
    let screen = Screen { width: WIDTH as i32, height: HEIGHT as i32, scale: 1.0, hertz: 60 };
    let studio = Studio::new(Card::drawn_by_the_processor().unwrap(), screen).unwrap();
    let kind = picture_of(WIDTH as u32, HEIGHT as u32, D3D11_BIND_RENDER_TARGET.0 as u32);
    let page = texture(&studio.card.device, &kind).unwrap();
    let onto = target(&studio.card.device, &page).unwrap();
    let dark_then_white =
        |n: usize| if n % WIDTH < WIDTH / 2 { [0x33, 0x1A, 0x10, 255] } else { [0xF6, 0xFA, 0xFB, 255] };
    let desk: Vec<[u8; 4]> = (0..WIDTH * HEIGHT).map(dark_then_white).collect();
    studio.glass.set_desk_pixels(desk.as_flattened());

    let mut bar = Bar::new(Rc::new(Fonts::new().unwrap()), Rect::new(0, 0, WIDTH as i32, HEIGHT as i32), 1.0, false);
    let question = "Click “Send”?".to_owned();
    bar.set_drive(Drive { who: "Claude".into(), state: State::Review, question, id: "1".into(), ..Default::default() });
    let settle = |bar: &mut Bar| (0..600).for_each(|_| _ = bar.stage.step(1.0 / 240.0));
    settle(&mut bar);
    studio.glass.ask_brightness();
    let brightness = (0..500).find_map(|_| {
        sleep(Duration::from_millis(10));
        studio.glass.brightness()
    });
    let brightness = brightness.expect("nobody says how bright the desktop is");
    bar.stage.tone(|shape| brightness.behind(shape));
    assert!(!bar.stage.bar.light, "the words are white");
    settle(&mut bar);

    studio.glass.draw(&onto, &studio.glass.groups(&bar.stage.shapes(), &bar.stage.stone()), bar.stage.light());
    let glass = studio.glass.read(&page).unwrap();
    let card = bar.bar.moved(bar.place);
    for x in [card.x + 30, card.x + card.w - 30] {
        let at = (card.y + card.h - 6) as usize * WIDTH + x as usize;
        let over: [u8; 4] = glass[4 * at..4 * at + 4].try_into().unwrap();
        let seen = [0, 1, 2, 3].map(|c| {
            let through = u32::from(desk[at][c]) * (255 - u32::from(over[3])) / 255;
            (u32::from(over[c]) + through).min(255) as u8
        });
        let contrast = 1.05 / (luminance(seen) + 0.05);
        assert!(contrast > 5.5, "white words over {seen:?} have a contrast of {contrast:.1} only");
    }
}
