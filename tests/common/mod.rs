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

/// Builds a tree with a nested directory:
///
/// ```text
/// root (dir, 1000)
/// ├── big.iso        (600)
/// └── sub (dir, 400)
///     ├── x.log      (300)
///     └── y.log      (100)
/// ```
///
/// Returns the tree and the index of its root node.
#[must_use]
pub fn nested_tree() -> (Tree, TreeIndex) {
    let mut tree = Tree::new();
    let root = tree.add_node(dir(1000));
    let big = tree.add_node(file("big.iso", 600));
    let sub = tree.add_node(dir(400));
    let x = tree.add_node(file("x.log", 300));
    let y = tree.add_node(file("y.log", 100));
    tree.add_edge(root, big, ());
    tree.add_edge(root, sub, ());
    tree.add_edge(sub, x, ());
    tree.add_edge(sub, y, ());
    (tree, root)
}
