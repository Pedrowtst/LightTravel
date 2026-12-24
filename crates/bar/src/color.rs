// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Colours, and the names that an AI may use for them.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

pub const WHITE: Color = Color::of(0xFFFFFF);
pub const BLACK: Color = Color::of(0x000000);
pub const NIGHT: Color = Color::of(0x0E141B); // dark words

impl Color {
    pub const fn of(rgb: u32) -> Color {
        let [_, r, g, b] = rgb.to_be_bytes();
        Color { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }
    }

    /// The same, but only so much of it.
    pub const fn at(self, a: f64) -> Color {
        Color { a: a as f32, ..self }
    }

    /// Halfway between its darkest and its brightest part, 0 to 1.
    pub fn lightness(&self) -> f32 {
        (self.r.max(self.g).max(self.b) + self.r.min(self.g).min(self.b)) / 2.0
    }

    /// A name as on web pages, or #rgb, #rrggbb and #aarrggbb.
    pub fn named(name: &str) -> Option<Color> {
        let name: String = name.chars().filter(|c| *c != ' ').collect::<String>().to_lowercase();
        if let Some(digits) = name.strip_prefix('#') {
            let value = u32::from_str_radix(digits, 16).ok().filter(|_| digits.is_ascii())?;
            return match digits.len() {
                3 => Some(Color::of((value >> 8) * 0x110000 | (value >> 4 & 15) * 0x1100 | (value & 15) * 0x11)),
                6 => Some(Color::of(value)),
                8 => Some(Color::of(value & 0xFFFFFF).at((value >> 24) as f64 / 255.0)),
                _ => None,
            };
        }
        let mut words = NAMES.split_whitespace();
        while let (Some(known), Some(digits)) = (words.next(), words.next()) {
            if known == name {
                return u32::from_str_radix(digits, 16).ok().map(Color::of);
            }
        }
        None
    }
}

const NAMES: &str = "
    aliceblue f0f8ff antiquewhite faebd7 aqua 00ffff aquamarine 7fffd4 azure f0ffff beige f5f5dc bisque ffe4c4 black
    000000 blanchedalmond ffebcd blue 0000ff blueviolet 8a2be2 brown a52a2a burlywood deb887 cadetblue 5f9ea0
    chartreuse 7fff00 chocolate d2691e coral ff7f50 cornflowerblue 6495ed cornsilk fff8dc crimson dc143c cyan 00ffff
    darkblue 00008b darkcyan 008b8b darkgoldenrod b8860b darkgray a9a9a9 darkgreen 006400 darkgrey a9a9a9 darkkhaki
    bdb76b darkmagenta 8b008b darkolivegreen 556b2f darkorange ff8c00 darkorchid 9932cc darkred 8b0000 darksalmon
    e9967a darkseagreen 8fbc8f darkslateblue 483d8b darkslategray 2f4f4f darkslategrey 2f4f4f darkturquoise 00ced1
    darkviolet 9400d3 deeppink ff1493 deepskyblue 00bfff dimgray 696969 dimgrey 696969 dodgerblue 1e90ff firebrick
    b22222 floralwhite fffaf0 forestgreen 228b22 fuchsia ff00ff gainsboro dcdcdc ghostwhite f8f8ff gold ffd700
    goldenrod daa520 gray 808080 green 008000 greenyellow adff2f grey 808080 honeydew f0fff0 hotpink ff69b4
    indianred cd5c5c indigo 4b0082 ivory fffff0 khaki f0e68c lavender e6e6fa lavenderblush fff0f5 lawngreen 7cfc00
    lemonchiffon fffacd lightblue add8e6 lightcoral f08080 lightcyan e0ffff lightgoldenrodyellow fafad2 lightgray
    d3d3d3 lightgreen 90ee90 lightgrey d3d3d3 lightpink ffb6c1 lightsalmon ffa07a lightseagreen 20b2aa lightskyblue
    87cefa lightslategray 778899 lightslategrey 778899 lightsteelblue b0c4de lightyellow ffffe0 lime 00ff00
    limegreen 32cd32 linen faf0e6 magenta ff00ff maroon 800000 mediumaquamarine 66cdaa mediumblue 0000cd
    mediumorchid ba55d3 mediumpurple 9370db mediumseagreen 3cb371 mediumslateblue 7b68ee mediumspringgreen 00fa9a
    mediumturquoise 48d1cc mediumvioletred c71585 midnightblue 191970 mintcream f5fffa mistyrose ffe4e1 moccasin
    ffe4b5 navajowhite ffdead navy 000080 oldlace fdf5e6 olive 808000 olivedrab 6b8e23 orange ffa500 orangered
    ff4500 orchid da70d6 palegoldenrod eee8aa palegreen 98fb98 paleturquoise afeeee palevioletred db7093 papayawhip
    ffefd5 peachpuff ffdab9 peru cd853f pink ffc0cb plum dda0dd powderblue b0e0e6 purple 800080 red ff0000 rosybrown
    bc8f8f royalblue 4169e1 saddlebrown 8b4513 salmon fa8072 sandybrown f4a460 seagreen 2e8b57 seashell fff5ee
    sienna a0522d silver c0c0c0 skyblue 87ceeb slateblue 6a5acd slategray 708090 slategrey 708090 snow fffafa
    springgreen 00ff7f steelblue 4682b4 tan d2b48c teal 008080 thistle d8bfd8 tomato ff6347 turquoise 40e0d0 violet
    ee82ee wheat f5deb3 white ffffff whitesmoke f5f5f5 yellow ffff00 yellowgreen 9acd32
";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_knows_names_and_numbers() {
        assert_eq!(Color::named("Dark Orange"), Some(Color::of(0xFF8C00)));
        assert_eq!(Color::named("#28C"), Some(Color::of(0x2288CC)));
        assert_eq!(Color::named("#224488"), Some(Color::of(0x224488)));
        assert_eq!(Color::named("#80ff0000").unwrap().a, 128.0 / 255.0);
        for wrong in ["", "reddish", "#12345", "#ü1"] {
            assert_eq!(Color::named(wrong), None);
        }
    }
}
