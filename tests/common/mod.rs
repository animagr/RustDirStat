//! Shared fixtures for the integration tests.
//!
//! Each file under `tests/` compiles as its own crate, so helpers live here and are
//! pulled in with `mod common;`. Not every test uses every helper, hence the allow.
#![allow(dead_code)]

use rustdirstat::{EntryData, Tree, TreeIndex};
use std::path::PathBuf;

/// A directory node carrying the given rolled-up logical size.
#[must_use]
pub fn dir(size: u128) -> EntryData {
    EntryData {
        size,
        is_dir: true,
        entry_count: Some(0),
        ..Default::default()
    }
}

/// A file leaf named `name` (used for its extension) with the given size.
#[must_use]
pub fn file(name: &str, size: u128) -> EntryData {
    EntryData {
        name: PathBuf::from(name),
        size,
        ..Default::default()
    }
}

/// Builds a small, fixed tree used across the layout/extension/render tests:
///
/// ```text
/// root (dir, 350)
/// ├── c.rs   (200)
/// ├── a.txt  (100)
/// └── b.txt  (50)
/// ```
///
/// Returns the tree and the index of its root node.
#[must_use]
pub fn sample_tree() -> (Tree, TreeIndex) {
    let mut tree = Tree::new();
    let root = tree.add_node(dir(350));
    let c = tree.add_node(file("c.rs", 200));
    let a = tree.add_node(file("a.txt", 100));
    let b = tree.add_node(file("b.txt", 50));
    tree.add_edge(root, c, ());
    tree.add_edge(root, a, ());
    tree.add_edge(root, b, ());
    (tree, root)
}
