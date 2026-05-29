//! Invariants for the squarified treemap layout and hit-testing.

mod common;

use common::sample_tree;
use rustdirstat::{hit_test, squarify, Rect, Tile};

const W: f64 = 100.0;
const H: f64 = 100.0;

fn sample_tiles() -> Vec<Tile> {
    let (tree, root) = sample_tree();
    squarify(&tree, root, Rect::new(0.0, 0.0, W, H))
}

#[test]
fn squarify_is_deterministic() {
    let (tree, root) = sample_tree();
    let bounds = Rect::new(0.0, 0.0, W, H);

    let first = squarify(&tree, root, bounds);
    let second = squarify(&tree, root, bounds);

    assert_eq!(first.len(), second.len());
    for (a, b) in first.iter().zip(&second) {
        assert_eq!(a.node.index(), b.node.index());
        assert!((a.rect.x - b.rect.x).abs() < f64::EPSILON);
        assert!((a.rect.y - b.rect.y).abs() < f64::EPSILON);
        assert!((a.rect.width - b.rect.width).abs() < f64::EPSILON);
        assert!((a.rect.height - b.rect.height).abs() < f64::EPSILON);
    }
}

#[test]
fn produces_one_tile_per_node() {
    // root + three leaf children.
    assert_eq!(sample_tiles().len(), 4);
}

#[test]
fn root_tile_is_first_and_covers_the_bounds() {
    let tiles = sample_tiles();
    let root = &tiles[0];

    assert_eq!(root.depth, 0);
    assert!(root.rect.x.abs() < f64::EPSILON);
    assert!(root.rect.y.abs() < f64::EPSILON);
    assert!((root.rect.width - W).abs() < f64::EPSILON);
    assert!((root.rect.height - H).abs() < f64::EPSILON);
}

#[test]
fn child_tiles_stay_inside_bounds_and_fill_the_parent() {
    let tiles = sample_tiles();
    let children: Vec<&Tile> = tiles.iter().filter(|t| t.depth == 1).collect();
    assert_eq!(children.len(), 3);

    let mut area_sum = 0.0;
    for t in &children {
        assert!(t.rect.x >= -1e-6 && t.rect.y >= -1e-6);
        assert!(t.rect.x + t.rect.width <= W + 1e-6);
        assert!(t.rect.y + t.rect.height <= H + 1e-6);
        area_sum += t.rect.width * t.rect.height;
    }

    // A squarified layout tiles the parent completely, so the children's areas
    // should sum to (approximately) the parent area.
    assert!(
        (area_sum - W * H).abs() < 1.0,
        "child area sum was {area_sum}, expected ~{}",
        W * H
    );
}

#[test]
fn hit_test_returns_topmost_tile() {
    let tiles = sample_tiles();
    let child = tiles
        .iter()
        .find(|t| t.depth == 1)
        .expect("at least one child tile");

    let cx = child.rect.x + child.rect.width / 2.0;
    let cy = child.rect.y + child.rect.height / 2.0;

    // The child's centre sits over both the child and the root; hit-testing must
    // return the child drawn on top, not the root underneath it.
    assert_eq!(hit_test(&tiles, cx, cy), Some(child.node));
}

#[test]
fn hit_test_outside_bounds_is_none() {
    let tiles = sample_tiles();
    assert_eq!(hit_test(&tiles, W + 10.0, H + 10.0), None);
}
