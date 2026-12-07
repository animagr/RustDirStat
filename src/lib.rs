#![forbid(unsafe_code)]

pub mod fsops;
pub mod gui;
pub mod model;
pub mod scanner;
pub mod treemap;

pub use gui::RustDirStatApp;
pub use model::extension_index::{build_extension_index, ExtensionIndex, ExtensionStat};
pub use scanner::{
    scan, BackgroundTraversal, EntryData, ScanError, ScanOutput, ScanProgress, ScannedEntry,
    Traversal, TraversalStats, Tree, TreeIndex, WalkOptions,
};
pub use treemap::{
    find_tile, get_palette, hit_test, hit_test_index, render_cushions, squarify, CushionOptions,
    Rect, Tile, FALLBACK_COLOR,
};
