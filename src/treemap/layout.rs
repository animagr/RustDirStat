use crate::scanner::{Tree, TreeIndex};
use petgraph::Direction;
use std::ops::Range;

#[derive(Debug, Clone, Copy)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    #[must_use]
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    #[must_use]
    pub fn area(&self) -> f64 {
        self.width * self.height
    }

    /// True if the point lies inside, counting the left and top edges but not the others.
    #[must_use]
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }
}

/// One rectangle of a treemap: the area given to a file or directory.
///
/// Tiles come in a list where a tile's parent always comes before it and the tiles of
/// one directory's children sit next to each other.
#[derive(Debug, Clone, Copy)]
pub struct Tile {
    pub node: TreeIndex,
    pub rect: Rect,
    pub depth: usize,
    /// Position of the enclosing directory's tile in the list; `None` for the first tile.
    pub parent: Option<u32>,
    /// Position of the first child tile. Only meaningful when `child_count` is not zero.
    pub first_child: u32,
    /// How many tiles this one was divided into. Zero for a tile that is drawn itself.
    pub child_count: u32,
}

impl Tile {
    /// True for a tile that is drawn itself and not divided any further.
    #[must_use]
    pub fn is_leaf(&self) -> bool {
        self.child_count == 0
    }

    /// Positions of this tile's child tiles in the list.
    #[must_use]
    pub fn children(&self) -> Range<usize> {
        let first = self.first_child as usize;
        first..first + self.child_count as usize
    }
}

/// Directories whose tile is smaller than this many square pixels are drawn as one tile
/// and not divided further.
const MIN_TILE_AREA_PX: f64 = 4.0;

/// Lays out the subtree of `root` inside `bounds` as a squarified treemap.
///
/// The first tile is `root` itself. See [`Tile`] for how the list is ordered.
#[must_use]
pub fn squarify(tree: &Tree, root: TreeIndex, bounds: Rect) -> Vec<Tile> {
    let mut tiles = Vec::new();
    if tree.node_weight(root).is_none() {
        return tiles;
    }
    tiles.push(Tile {
        node: root,
        rect: bounds,
        depth: 0,
        parent: None,
        first_child: 0,
        child_count: 0,
    });

    // Tiles are divided in the order they were added, so the list grows level by level
    // and no recursion is needed however deep the folders nest.
    let mut children = Vec::new();
    let mut next = 0;
    while next < tiles.len() {
        subdivide(tree, next, &mut children, &mut tiles);
        next += 1;
    }
    tiles
}

/// Appends the child tiles of the tile at `index`, if it is a directory large enough to
/// be divided. `children` is scratch space reused between calls.
fn subdivide(
    tree: &Tree,
    index: usize,
    children: &mut Vec<(TreeIndex, f64)>,
    tiles: &mut Vec<Tile>,
) {
    let Tile {
        node, rect, depth, ..
    } = tiles[index];
    if rect.area() < MIN_TILE_AREA_PX {
        return;
    }
    let Some(entry) = tree.node_weight(node) else {
        return;
    };
    if !entry.is_directory() {
        return;
    }

    children.clear();
    children.extend(
        tree.neighbors_directed(node, Direction::Outgoing)
            .filter_map(|child| {
                let size = tree.node_weight(child)?.size;
                (size > 0).then_some((child, size as f64))
            }),
    );
    if children.is_empty() {
        return;
    }
    children.sort_by(|a, b| b.1.total_cmp(&a.1));

    // The list cannot outgrow `u32`: there is at most one tile per tree node, and the
    // tree itself is indexed with `u32`.
    let first_child = tiles.len();
    let parent = Some(index as u32);
    layout_children(children, rect, &mut |node, rect| {
        tiles.push(Tile {
            node,
            rect,
            depth: depth + 1,
            parent,
            first_child: 0,
            child_count: 0,
        });
    });
    tiles[index].first_child = first_child as u32;
    tiles[index].child_count = (tiles.len() - first_child) as u32;
}

fn layout_children(
    children: &[(TreeIndex, f64)],
    rect: Rect,
    place: &mut impl FnMut(TreeIndex, Rect),
) {
    if children.is_empty() || rect.width <= 0.0 || rect.height <= 0.0 {
        return;
    }

    let total_size: f64 = children.iter().map(|(_, s)| s).sum();
    if total_size <= 0.0 {
        return;
    }

    let scale = rect.area() / total_size;
    let mut remaining = rect;
    let mut head = 0;

    while head < children.len() && remaining.width > 0.0 && remaining.height > 0.0 {
        let horizontal = remaining.width >= remaining.height;
        let side = if horizontal {
            remaining.height
        } else {
            remaining.width
        };

        let (row_end, row_size) = find_best_row(children, head, side * side, scale);

        let row_width = if row_size < total_size {
            row_size * scale / side
        } else if horizontal {
            remaining.width
        } else {
            remaining.height
        };

        let row_rect = if horizontal {
            Rect::new(remaining.x, remaining.y, row_width, remaining.height)
        } else {
            Rect::new(remaining.x, remaining.y, remaining.width, row_width)
        };

        layout_row(&children[head..row_end], row_rect, horizontal, place);

        if horizontal {
            remaining.x += row_width;
            remaining.width -= row_width;
        } else {
            remaining.y += row_width;
            remaining.height -= row_width;
        }

        head = row_end;
    }
}

fn find_best_row(children: &[(TreeIndex, f64)], start: usize, hh: f64, scale: f64) -> (usize, f64) {
    let mut sum = 0.0;
    let mut rmax = children[start].1;
    let mut worst = f64::MAX;
    let mut end = start;

    for (i, (_, size)) in children.iter().enumerate().skip(start) {
        if *size <= 0.0 {
            break;
        }

        let rmin = *size;
        let new_sum = sum + rmin;
        let ss = new_sum * new_sum * scale * scale;

        let ratio1 = hh * rmax * scale / ss;
        let ratio2 = ss / (hh * rmin * scale);
        let next_worst = ratio1.max(ratio2);

        if next_worst > worst && i > start {
            break;
        }

        sum = new_sum;
        worst = next_worst;
        end = i + 1;

        if rmin > rmax {
            rmax = rmin;
        }
    }

    (end, sum)
}

fn layout_row(
    row: &[(TreeIndex, f64)],
    rect: Rect,
    horizontal: bool,
    place: &mut impl FnMut(TreeIndex, Rect),
) {
    let total: f64 = row.iter().map(|(_, s)| s).sum();
    if total <= 0.0 {
        return;
    }

    let mut pos = if horizontal { rect.y } else { rect.x };
    let length = if horizontal { rect.height } else { rect.width };

    for (i, (node, size)) in row.iter().enumerate() {
        let fraction = size / total;
        let extent = fraction * length;
        let is_last = i == row.len() - 1;

        let actual_extent = if is_last {
            (if horizontal {
                rect.y + rect.height
            } else {
                rect.x + rect.width
            }) - pos
        } else {
            extent
        };

        let child_rect = if horizontal {
            Rect::new(rect.x, pos, rect.width, actual_extent)
        } else {
            Rect::new(pos, rect.y, actual_extent, rect.height)
        };

        place(*node, child_rect);
        pos += extent;
    }
}

/// Position in `tiles` of the innermost tile under the point, if the point is inside
/// the treemap at all.
#[must_use]
pub fn hit_test_index(tiles: &[Tile], x: f64, y: f64) -> Option<usize> {
    if !tiles.first()?.rect.contains(x, y) {
        return None;
    }
    let mut current = 0;
    loop {
        let inner = tiles[current]
            .children()
            .find(|&child| tiles[child].rect.contains(x, y));
        match inner {
            Some(child) => current = child,
            None => return Some(current),
        }
    }
}

/// The node of the innermost tile under the point.
#[must_use]
pub fn hit_test(tiles: &[Tile], x: f64, y: f64) -> Option<TreeIndex> {
    hit_test_index(tiles, x, y).map(|index| tiles[index].node)
}

/// Position in `tiles` of the tile showing the last node of `ancestry`, a chain of nodes
/// from the top of the tree downwards. A node too small to have a tile of its own is
/// shown by the tile of its closest ancestor that has one.
#[must_use]
pub fn find_tile(tiles: &[Tile], ancestry: &[TreeIndex]) -> Option<usize> {
    let top = tiles.first()?.node;
    let start = ancestry.iter().position(|&node| node == top)?;
    let mut current = 0;
    for &wanted in &ancestry[start + 1..] {
        let child = tiles[current]
            .children()
            .find(|&child| tiles[child].node == wanted);
        match child {
            Some(child) => current = child,
            None => break,
        }
    }
    Some(current)
}
