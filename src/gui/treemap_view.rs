//! The treemap panel. Laying out and shading the treemap happens on a thread of its own;
//! the window only shows the finished image and draws the selection on top of it.

use super::scan_data::ScanData;
use crate::scanner::TreeIndex;
use crate::treemap::{
    find_tile, hit_test, render_cushions, squarify, CushionOptions, Rect, Tile, FALLBACK_COLOR,
};

use eframe::egui;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long the panel's size has to hold still before the treemap is drawn again for it.
const RESIZE_SETTLE: Duration = Duration::from_millis(100);
const SELECTION_STROKE_WIDTH: f32 = 2.0;
const MESSAGE_FONT_SIZE: f32 = 16.0;

/// Everything that determines the image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RenderKey {
    size: [u32; 2],
    /// Counts the changes to the tree.
    generation: u64,
}

struct Rendered {
    key: RenderKey,
    tiles: Vec<Tile>,
    image: egui::ColorImage,
}

/// The tiles of the image on screen, and the size they were laid out for.
struct Layout {
    tiles: Vec<Tile>,
    size: [u32; 2],
}

/// What the pointer did over the treemap this frame.
#[derive(Debug, Default)]
pub(super) struct TreemapOutput {
    pub clicked: Option<TreeIndex>,
    pub hovered: Option<TreeIndex>,
}

pub(super) struct TreemapView {
    palette: Arc<[[u8; 3]]>,
    texture: Option<egui::TextureHandle>,
    /// `None` while the image on screen shows a tree that has changed since.
    layout: Option<Layout>,
    shown: Option<RenderKey>,
    pending: Option<Receiver<Rendered>>,
    generation: u64,
    /// The latest panel size and when it was first seen, for waiting out a resize.
    wanted_size: [u32; 2],
    size_changed_at: Instant,
    /// The selected node and the tile that shows it, if it has been looked up.
    selection: Option<(TreeIndex, Option<usize>)>,
    /// Where on screen the treemap was drawn last.
    #[cfg(test)]
    last_rect: Option<egui::Rect>,
}

impl TreemapView {
    pub fn new(palette: Vec<[u8; 3]>) -> Self {
        Self {
            palette: palette.into(),
            texture: None,
            layout: None,
            shown: None,
            pending: None,
            generation: 0,
            wanted_size: [0, 0],
            size_changed_at: Instant::now(),
            selection: None,
            #[cfg(test)]
            last_rect: None,
        }
    }

    /// Forgets the image; for a tree that has nothing to do with the last one.
    pub fn reset(&mut self) {
        self.texture = None;
        self.layout = None;
        self.shown = None;
        // An image still being drawn is for the old tree; its thread finds nobody listening.
        self.pending = None;
        self.selection = None;
        self.generation += 1;
    }

    /// Call this just before the tree is changed in place. The image stays on screen until
    /// a new one is ready, but its tiles are dropped: they refer to nodes that may be gone.
    ///
    /// Waits for an image that is being drawn right now, so that the drawing thread no
    /// longer holds on to the tree when this returns.
    pub fn tree_will_change(&mut self) {
        if let Some(pending) = self.pending.take() {
            // Whatever arrives shows the tree as it was, so it is thrown away.
            let _ = pending.recv();
        }
        self.layout = None;
        self.selection = None;
        self.generation += 1;
    }

    pub fn palette(&self) -> &[[u8; 3]] {
        &self.palette
    }

    /// Draws the treemap of `data` into the rest of `ui`, with `selected` outlined.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        data: &Arc<ScanData>,
        selected: Option<TreeIndex>,
    ) -> TreemapOutput {
        let mut output = TreemapOutput::default();
        let rect = ui.available_rect_before_wrap();
        let size = [rect.width() as u32, rect.height() as u32];
        if size[0] == 0 || size[1] == 0 {
            return output;
        }
        let response = ui.allocate_rect(rect, egui::Sense::click());
        #[cfg(test)]
        {
            self.last_rect = Some(rect);
        }

        self.receive(ui.ctx());
        self.request(ui.ctx(), data, size);
        let selected_tile = self.selected_tile(data, selected);

        let painter = ui.painter_at(rect);
        let Some(texture) = &self.texture else {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Drawing treemap...",
                egui::FontId::proportional(MESSAGE_FONT_SIZE),
                ui.visuals().weak_text_color(),
            );
            return output;
        };
        let whole_image = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        painter.image(texture.id(), rect, whole_image, egui::Color32::WHITE);

        let Some(layout) = &self.layout else {
            return output;
        };
        // While a resize settles, the image is stretched over the panel, so screen
        // positions and tile positions differ by this factor.
        let scale = egui::vec2(
            rect.width() / layout.size[0] as f32,
            rect.height() / layout.size[1] as f32,
        );
        let node_at = |pos: egui::Pos2| {
            let x = f64::from((pos.x - rect.left()) / scale.x);
            let y = f64::from((pos.y - rect.top()) / scale.y);
            hit_test(&layout.tiles, x, y)
        };
        output.hovered = response.hover_pos().and_then(node_at);
        if response.clicked() {
            output.clicked = response.interact_pointer_pos().and_then(node_at);
        }

        if let Some(tile) = selected_tile.and_then(|index| layout.tiles.get(index)) {
            let min = egui::pos2(
                rect.left() + tile.rect.x as f32 * scale.x,
                rect.top() + tile.rect.y as f32 * scale.y,
            );
            let tile_size = egui::vec2(
                tile.rect.width as f32 * scale.x,
                tile.rect.height as f32 * scale.y,
            );
            // The stroke is centred on the rectangle it is given, so pull that in by half
            // the width to keep the outline inside the tile. A tile thinner than the stroke
            // is pulled in to a line: a rectangle turned inside out would not be drawn.
            let inset = (SELECTION_STROKE_WIDTH / 2.0).min(tile_size.min_elem() / 2.0);
            let outline = egui::Rect::from_min_size(min, tile_size).shrink(inset);
            painter.rect_stroke(
                outline,
                0.0,
                egui::Stroke::new(SELECTION_STROKE_WIDTH, egui::Color32::WHITE),
            );
        }
        output
    }

    /// True once the image on screen shows the tree as it is now.
    #[cfg(test)]
    pub fn is_current(&self) -> bool {
        self.layout.is_some()
            && self
                .shown
                .is_some_and(|shown| shown.generation == self.generation)
    }

    /// Screen position of the middle of the tile drawn for exactly `node`.
    #[cfg(test)]
    pub fn tile_centre(&self, node: TreeIndex) -> Option<egui::Pos2> {
        let (layout, rect) = (self.layout.as_ref()?, self.last_rect?);
        let tile = layout.tiles.iter().find(|tile| tile.node == node)?;
        let x = (tile.rect.x + tile.rect.width / 2.0) as f32;
        let y = (tile.rect.y + tile.rect.height / 2.0) as f32;
        Some(rect.min + egui::vec2(x, y))
    }

    /// The tile outlined as the selection, as a position in the layout on screen.
    #[cfg(test)]
    pub fn outlined_node(&self) -> Option<TreeIndex> {
        let (_, tile) = self.selection?;
        Some(self.layout.as_ref()?.tiles.get(tile?)?.node)
    }

    /// Takes over an image the drawing thread has finished.
    fn receive(&mut self, ctx: &egui::Context) {
        let Some(pending) = &self.pending else {
            return;
        };
        let rendered = match pending.try_recv() {
            Ok(rendered) => rendered,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.pending = None;
                return;
            }
        };
        self.pending = None;
        if rendered.key.generation != self.generation {
            return;
        }
        let options = egui::TextureOptions::default();
        match &mut self.texture {
            Some(texture) => texture.set(rendered.image, options),
            None => self.texture = Some(ctx.load_texture("treemap", rendered.image, options)),
        }
        self.layout = Some(Layout {
            tiles: rendered.tiles,
            size: rendered.key.size,
        });
        self.shown = Some(rendered.key);
        self.selection = None;
    }

    /// Starts drawing an image for `size` unless the one on screen already fits or another
    /// is on its way.
    fn request(&mut self, ctx: &egui::Context, data: &Arc<ScanData>, size: [u32; 2]) {
        let key = RenderKey {
            size,
            generation: self.generation,
        };
        if self.shown == Some(key) || self.pending.is_some() {
            // The drawing thread asks for a repaint when it is done.
            return;
        }

        let only_resized = self
            .shown
            .is_some_and(|shown| shown.generation == key.generation);
        if only_resized {
            // The size changes every frame while a panel edge or the window border is
            // dragged. The image on screen is stretched to fit meanwhile, and a new one
            // is drawn once the drag has ended and the size has held still for a moment.
            if size != self.wanted_size {
                self.wanted_size = size;
                self.size_changed_at = Instant::now();
            }
            let settling = self.size_changed_at.elapsed() < RESIZE_SETTLE;
            if settling || ctx.input(|input| input.pointer.any_down()) {
                ctx.request_repaint_after(RESIZE_SETTLE);
                return;
            }
        }
        self.pending = spawn_render(Arc::clone(data), Arc::clone(&self.palette), key, ctx);
    }

    /// Position of the tile that shows `selected` in the layout on screen.
    fn selected_tile(&mut self, data: &ScanData, selected: Option<TreeIndex>) -> Option<usize> {
        let (Some(node), Some(layout)) = (selected, &self.layout) else {
            self.selection = None;
            return None;
        };
        if let Some((cached_node, tile)) = self.selection {
            if cached_node == node {
                return tile;
            }
        }
        let tile = find_tile(&layout.tiles, &data.traversal.ancestry(node));
        self.selection = Some((node, tile));
        tile
    }
}

fn spawn_render(
    data: Arc<ScanData>,
    palette: Arc<[[u8; 3]]>,
    key: RenderKey,
    ctx: &egui::Context,
) -> Option<Receiver<Rendered>> {
    let (rendered_tx, rendered_rx) = mpsc::sync_channel(1);
    let ctx = ctx.clone();
    let spawned = std::thread::Builder::new()
        .name("rustdirstat-treemap".to_string())
        .spawn(move || {
            let (tiles, image) = render(&data, &palette, key.size);
            // Let go of the tree before saying the image is ready: the window may want to
            // change the tree as soon as it hears.
            drop(data);
            let _ = rendered_tx.send(Rendered { key, tiles, image });
            ctx.request_repaint();
        });
    match spawned {
        Ok(_) => Some(rendered_rx),
        Err(err) => {
            tracing::error!("could not start the treemap thread: {err}");
            None
        }
    }
}

fn render(data: &ScanData, palette: &[[u8; 3]], size: [u32; 2]) -> (Vec<Tile>, egui::ColorImage) {
    let [width, height] = size;
    let bounds = Rect::new(0.0, 0.0, f64::from(width), f64::from(height));
    let tiles = squarify(&data.traversal.tree, data.traversal.root_index, bounds);
    let pixels = render_cushions(
        &tiles,
        |tile_idx| tile_color(&tiles[tile_idx], data, palette),
        width,
        height,
        &CushionOptions::default(),
    );
    let image =
        egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], &pixels);
    (tiles, image)
}

fn tile_color(tile: &Tile, data: &ScanData, palette: &[[u8; 3]]) -> [u8; 3] {
    data.traversal
        .tree
        .node_weight(tile.node)
        .and_then(|entry| data.ext_index.color_of(entry, palette))
        .unwrap_or(FALLBACK_COLOR)
}
