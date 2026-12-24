// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Finds colours, small pictures and what has moved, many times a second.
//!
//! Nothing in here looks at a screen or a window. It gets pictures as rows of pixels, and says what is in them.

mod aim;
mod colors;
mod explore;
mod find;
mod like;
mod mask;
mod picture;
mod settle;
mod wave;

pub use aim::aim;
pub use colors::{made_of, main_colors, nearest_color};
pub use explore::{Change, Item, Moved, Steps, There, Watcher, in_both, what_changed, what_moved};
pub use find::{ColorFinder, Thing};
pub use like::{ImageFinder, Likeness, Place, SameColors};
pub use mask::{ColorMask, Mask, Patch, changed, patches};
pub use picture::{Image, Picture, Pixel, Rgb, apart, differ, edge_density, name, same_spot, thumbnail};
pub use settle::Settling;
