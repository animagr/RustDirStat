//! Palette invariants and the cushion shader's output contract.

mod common;

use common::sample_tree;
use rustdirstat::{get_palette, render_cushions, squarify, CushionOptions, Rect, FALLBACK_COLOR};

const PALETTE_LEN: usize = 18;

fn grey(_tile_idx: usize) -> [u8; 3] {
    FALLBACK_COLOR
}

#[test]
fn palette_has_expected_size_and_fallback() {
    assert_eq!(get_palette().len(), PALETTE_LEN);
    assert_eq!(FALLBACK_COLOR, [128, 128, 128]);
}

#[test]
fn render_cushions_fills_an_rgba_buffer_deterministically() {
    let (tree, root) = sample_tree();
    let width = 32u32;
    let height = 32u32;
    let bounds = Rect::new(0.0, 0.0, f64::from(width), f64::from(height));
    let tiles = squarify(&tree, root, bounds);
    let options = CushionOptions::default();

    let first = render_cushions(&tiles, grey, width, height, &options);
    let second = render_cushions(&tiles, grey, width, height, &options);

    assert_eq!(first.len(), (width * height * 4) as usize);
    assert_eq!(
        first, second,
        "rendering the same tiles must be deterministic"
    );
    assert!(
        first.iter().any(|&byte| byte != 0),
        "expected the shader to write some non-zero pixels"
    );
}
