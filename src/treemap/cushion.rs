use super::layout::{Rect, Tile};
use super::palette::PALETTE_BRIGHTNESS;

const DEFAULT_HEIGHT: f64 = 0.38;
const DEFAULT_SCALE_FACTOR: f64 = 0.91;
const DEFAULT_AMBIENT_LIGHT: f64 = 0.13;
const DEFAULT_BRIGHTNESS: f64 = 0.88;
const LIGHT_SOURCE_X: f64 = -1.0;
const LIGHT_SOURCE_Y: f64 = -1.0;
const LIGHT_SOURCE_Z: f64 = 10.0;

#[derive(Debug, Clone, Copy)]
pub struct CushionOptions {
    pub height: f64,
    pub scale_factor: f64,
    pub ambient_light: f64,
    pub brightness: f64,
    pub light_x: f64,
    pub light_y: f64,
    pub light_z: f64,
}

impl Default for CushionOptions {
    fn default() -> Self {
        Self {
            height: DEFAULT_HEIGHT,
            scale_factor: DEFAULT_SCALE_FACTOR,
            ambient_light: DEFAULT_AMBIENT_LIGHT,
            brightness: DEFAULT_BRIGHTNESS,
            light_x: LIGHT_SOURCE_X,
            light_y: LIGHT_SOURCE_Y,
            light_z: LIGHT_SOURCE_Z,
        }
    }
}

impl CushionOptions {
    fn normalized_light(&self) -> (f64, f64, f64) {
        let len = (self.light_x.powi(2) + self.light_y.powi(2) + self.light_z.powi(2)).sqrt();
        (self.light_x / len, self.light_y / len, self.light_z / len)
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Surface {
    s0: f64,
    s1: f64,
    s2: f64,
    s3: f64,
}

impl Surface {
    fn add_ridge(&mut self, rect: &Rect, h: f64) {
        if rect.width <= 0.0 || rect.height <= 0.0 {
            return;
        }

        let h4 = 4.0 * h;

        let wf = h4 / rect.width;
        self.s2 += wf * (rect.x + rect.x + rect.width);
        self.s0 -= wf;

        let hf = h4 / rect.height;
        self.s3 += hf * (rect.y + rect.y + rect.height);
        self.s1 -= hf;
    }
}

/// Shades `tiles` (as laid out by [`squarify`](super::squarify)) into a `width` x `height`
/// RGBA image, row by row. `color_of` gives the base color of the tile at a position in
/// the list; it is only asked about tiles that are drawn.
///
/// Only the tiles that are not divided further are drawn, each exactly once, so the cost
/// grows with the number of pixels and tiles and not with how deep the tree is. Pixels
/// no tile covers are left transparent.
pub fn render_cushions<F>(
    tiles: &[Tile],
    color_of: F,
    width: u32,
    height: u32,
    options: &CushionOptions,
) -> Vec<u8>
where
    F: Fn(usize) -> [u8; 3],
{
    let mut pixels = vec![0u8; width as usize * height as usize * BYTES_PER_PIXEL];
    let light = options.normalized_light();
    let surfaces = compute_surfaces(tiles, options);

    for (tile_idx, tile) in tiles.iter().enumerate() {
        if !tile.is_leaf() {
            continue;
        }
        let Some(area) = PixelArea::of(&tile.rect, width, height) else {
            continue;
        };
        draw_cushion_tile(
            &mut pixels,
            width,
            &area,
            &surfaces[tile_idx],
            color_of(tile_idx),
            options,
            light,
        );
    }

    pixels
}

const BYTES_PER_PIXEL: usize = 4;

/// The cushion surface of every tile: the ridges of all the directories around it plus
/// its own, each level a little flatter than the one above.
///
/// A tile's parent always comes before it in the list, so one pass that starts each tile
/// from its parent's surface is enough.
fn compute_surfaces(tiles: &[Tile], options: &CushionOptions) -> Vec<Surface> {
    let mut surfaces: Vec<Surface> = Vec::with_capacity(tiles.len());
    for tile in tiles {
        let mut surface = tile
            .parent
            .and_then(|parent| surfaces.get(parent as usize).copied())
            .unwrap_or_default();
        let level = i32::try_from(tile.depth).unwrap_or(i32::MAX);
        surface.add_ridge(
            &tile.rect,
            options.height * options.scale_factor.powi(level),
        );
        surfaces.push(surface);
    }
    surfaces
}

/// The pixels a tile covers. Edges are rounded to the nearest pixel, so neighbouring
/// tiles, which share an edge, never overlap or leave a gap.
struct PixelArea {
    x_start: u32,
    x_end: u32,
    y_start: u32,
    y_end: u32,
}

impl PixelArea {
    /// `None` if the tile rounds to no pixels at all.
    fn of(rect: &Rect, img_width: u32, img_height: u32) -> Option<Self> {
        let edge = |position: f64, limit: u32| (position.round().max(0.0) as u32).min(limit);
        let area = Self {
            x_start: edge(rect.x, img_width),
            x_end: edge(rect.x + rect.width, img_width),
            y_start: edge(rect.y, img_height),
            y_end: edge(rect.y + rect.height, img_height),
        };
        (area.x_start < area.x_end && area.y_start < area.y_end).then_some(area)
    }
}

// Per-tile pixel shader. The short math-y names mirror the lambertian formula, so the
// similar-name lint isn't worth restructuring here.
#[allow(clippy::similar_names)]
fn draw_cushion_tile(
    pixels: &mut [u8],
    img_width: u32,
    area: &PixelArea,
    surface: &Surface,
    color: [u8; 3],
    options: &CushionOptions,
    (lx, ly, lz): (f64, f64, f64),
) {
    let ia = options.ambient_light;
    let is = 1.0 - ia;

    let col_r = color[0] as f64;
    let col_g = color[1] as f64;
    let col_b = color[2] as f64;

    for iy in area.y_start..area.y_end {
        let ny = -(2.0 * surface.s1 * (iy as f64 + 0.5) + surface.s3);
        let row_start = iy as usize * img_width as usize;

        for ix in area.x_start..area.x_end {
            let nx = -(2.0 * surface.s0 * (ix as f64 + 0.5) + surface.s2);

            let cosa = (nx * lx + ny * ly + lz) / (nx * nx + ny * ny + 1.0).sqrt();
            let cosa = cosa.min(1.0);

            let mut pixel = is * cosa;
            pixel = pixel.max(0.0);
            pixel += ia;

            pixel *= options.brightness / PALETTE_BRIGHTNESS;

            let mut red = (col_r * pixel) as i32;
            let mut green = (col_g * pixel) as i32;
            let mut blue = (col_b * pixel) as i32;

            normalize_color(&mut red, &mut green, &mut blue);

            let idx = (row_start + ix as usize) * BYTES_PER_PIXEL;
            pixels[idx] = red as u8;
            pixels[idx + 1] = green as u8;
            pixels[idx + 2] = blue as u8;
            pixels[idx + 3] = 255;
        }
    }
}

fn normalize_color(red: &mut i32, green: &mut i32, blue: &mut i32) {
    if *red > 255 {
        distribute_first(red, green, blue);
    } else if *green > 255 {
        distribute_first(green, red, blue);
    } else if *blue > 255 {
        distribute_first(blue, red, green);
    }

    *red = (*red).clamp(0, 255);
    *green = (*green).clamp(0, 255);
    *blue = (*blue).clamp(0, 255);
}

fn distribute_first(first: &mut i32, second: &mut i32, third: &mut i32) {
    let h = (*first - 255) / 2;
    *first = 255;
    *second += h;
    *third += h;

    if *second > 255 {
        let j = *second - 255;
        *second = 255;
        *third += j;
    } else if *third > 255 {
        let j = *third - 255;
        *third = 255;
        *second += j;
    }
}
