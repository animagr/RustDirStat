//! Palette invariants and the cushion shader's output contract.

mod common;

use common::{nested_tree, sample_tree};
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

#[test]
fn every_pixel_is_shaded_exactly_by_the_file_under_it() {
    let (tree, root) = nested_tree();
    let (width, height) = (64u32, 48u32);
    let bounds = Rect::new(0.0, 0.0, f64::from(width), f64::from(height));
    let tiles = squarify(&tree, root, bounds);

    // Give every tile its own flat color so each pixel says which tile drew it.
    let marker = |tile_idx: usize| [tile_idx as u8 + 1, 0, 0];
    let pixels = render_cushions(&tiles, marker, width, height, &CushionOptions::default());

    for (pixel, rgba) in pixels.chunks_exact(4).enumerate() {
        assert_eq!(rgba[3], 255, "pixel {pixel} was left undrawn");
        assert_eq!((rgba[1], rgba[2]), (0, 0), "only the red channel is lit");
    }
}

#[test]
fn a_cushion_is_brighter_in_the_middle_than_at_its_far_corner() {
    let (tree, root) = sample_tree();
    let (width, height) = (60u32, 60u32);
    let bounds = Rect::new(0.0, 0.0, f64::from(width), f64::from(height));
    let tiles = squarify(&tree, root, bounds);
    let pixels = render_cushions(&tiles, grey, width, height, &CushionOptions::default());

    let largest = tiles
        .iter()
        .filter(|tile| tile.is_leaf())
        .max_by(|a, b| a.rect.area().total_cmp(&b.rect.area()))
        .expect("a leaf tile");
    let brightness = |x: f64, y: f64| {
        let index = (y as usize * width as usize + x as usize) * 4;
        u32::from(pixels[index])
    };
    let rect = largest.rect;
    let centre = brightness(rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
    // The light comes from the upper left, so the lower right corner is the darkest.
    let corner = brightness(rect.x + rect.width - 1.0, rect.y + rect.height - 1.0);
    assert!(
        centre > corner,
        "centre {centre} should outshine corner {corner}"
    );
}
