pub mod cushion;
pub mod layout;
pub mod palette;

pub use crate::scanner::TreeIndex;
pub use cushion::{render_cushions, CushionOptions};
pub use layout::{hit_test, squarify, Rect, Tile};
pub use palette::{get_palette, FALLBACK_COLOR};
