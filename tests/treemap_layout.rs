//! Invariants for the squarified treemap layout and hit-testing.

mod common;

use common::{nested_tree, sample_tree};
use rustdirstat::{find_tile, hit_test, hit_test_index, squarify, Rect, Tile};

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

#[test]
fn child_tiles_follow_their_parent_and_sit_together() {
    let (tree, root) = nested_tree();
    let tiles = squarify(&tree, root, Rect::new(0.0, 0.0, W, H));

    // root, big.iso, sub, x.log and y.log.
    assert_eq!(tiles.len(), 5);
    assert!(tiles[0].parent.is_none());
    for (index, tile) in tiles.iter().enumerate() {
        for child in tile.children() {
            assert!(child > index, "a tile's children come after it");
            assert_eq!(tiles[child].parent, Some(index as u32));
            assert_eq!(tiles[child].depth, tile.depth + 1);
        }
        if let Some(parent) = tile.parent {
            assert!(tiles[parent as usize].children().contains(&index));
        }
    }

    let leaves = tiles.iter().filter(|tile| tile.is_leaf()).count();
    assert_eq!(leaves, 3, "the three files are drawn, the folders are not");
}

#[test]
fn hit_test_descends_to_the_file_inside_a_nested_folder() {
    let (tree, root) = nested_tree();
    let tiles = squarify(&tree, root, Rect::new(0.0, 0.0, W, H));

    for (index, tile) in tiles.iter().enumerate().filter(|(_, tile)| tile.is_leaf()) {
        let cx = tile.rect.x + tile.rect.width / 2.0;
        let cy = tile.rect.y + tile.rect.height / 2.0;
        assert_eq!(hit_test_index(&tiles, cx, cy), Some(index));
    }
}

#[test]
fn find_tile_follows_the_chain_of_folders_down_to_the_node() {
    let (tree, root) = nested_tree();
    let tiles = squarify(&tree, root, Rect::new(0.0, 0.0, W, H));
    let sub = tiles.iter().find(|tile| tile.depth == 1 && !tile.is_leaf());
    let sub = sub.expect("the nested folder has a tile");
    let file = tiles[sub.children().start].node;

    let found = find_tile(&tiles, &[root, sub.node, file]).expect("tile for the file");
    assert_eq!(tiles[found].node, file);

    // The chain may start above the treemap's top node, as when zoomed in.
    let outside = file;
    assert_eq!(find_tile(&tiles, &[outside]), None);
}

#[test]
fn a_node_too_small_for_its_own_tile_is_shown_by_its_folder() {
    let (tree, root) = nested_tree();
    // One pixel in all: the root is not divided, so it stands in for everything below.
    let tiles = squarify(&tree, root, Rect::new(0.0, 0.0, 1.0, 1.0));
    assert_eq!(tiles.len(), 1);

    let sub = tree
        .neighbors(root)
        .find(|&node| tree[node].is_directory())
        .expect("nested folder");
    assert_eq!(find_tile(&tiles, &[root, sub]), Some(0));
}
