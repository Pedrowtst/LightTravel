// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Finds colours, small pictures and what has moved, many times a second.
//!
//! Nothing in here looks at a screen or a window. It gets pictures as rows of pixels, and says what is in them.

mod colors;
mod find;
mod like;
mod mask;
mod picture;

pub use colors::{made_of, main_colors, nearest_color};
pub use find::{ColorFinder, Thing};
pub use like::{ImageFinder, Likeness, Place, SameColors};
pub use mask::{ColorMask, Mask, Patch, changed, patches};
pub use picture::{Picture, Pixel, Rgb, apart, differ, edge_density, name, same_spot, thumbnail};
