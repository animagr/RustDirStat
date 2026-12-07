//! The file tree on the left: one row per entry of every expanded folder, largest first.
//!
//! The list of rows is kept between frames and rebuilt only when a folder is expanded or
//! collapsed or the tree changes, and only the rows in view are laid out. Both matter: a
//! single expanded folder can hold hundreds of thousands of files.

use super::format::format_size;
use crate::scanner::{Traversal, TreeIndex};

use eframe::egui;
use std::collections::HashSet;

const INDENT_PER_LEVEL: f32 = 16.0;
const EXPANDER_WIDTH: f32 = 18.0;
const EXPANDER_HEIGHT: f32 = 16.0;
/// Half the length of the expander triangle's base, and half its height.
const ARROW_HALF_SPAN: f32 = 4.5;
const ARROW_HALF_DEPTH: f32 = 3.0;

/// Something the user asked for through the tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TreeAction {
    Select(TreeIndex),
    OpenInExplorer(TreeIndex),
    Rescan(TreeIndex),
    Trash(TreeIndex),
    Delete(TreeIndex),
}

impl TreeAction {
    /// The node the action is about.
    pub fn node(self) -> TreeIndex {
        match self {
            Self::Select(node)
            | Self::OpenInExplorer(node)
            | Self::Rescan(node)
            | Self::Trash(node)
            | Self::Delete(node) => node,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct TreeRow {
    node: TreeIndex,
    depth: usize,
    is_dir: bool,
    is_expanded: bool,
    has_children: bool,
}

/// What happened in one row this frame.
enum RowEvent {
    ToggleExpanded,
    Action(TreeAction),
}

#[derive(Debug, Default)]
pub(super) struct TreePanel {
    rows: Vec<TreeRow>,
    rows_dirty: bool,
    expanded: HashSet<TreeIndex>,
    /// A node to bring into view the next time the panel is shown.
    scroll_to: Option<TreeIndex>,
}

impl TreePanel {
    /// Forgets everything; for a tree that has nothing to do with the last one.
    pub fn reset(&mut self) {
        *self = Self {
            rows_dirty: true,
            ..Self::default()
        };
    }

    /// The tree changed in place, so the rows have to be listed again.
    pub fn tree_changed(&mut self) {
        self.rows_dirty = true;
    }

    pub fn expand(&mut self, node: TreeIndex) {
        if self.expanded.insert(node) {
            self.rows_dirty = true;
        }
    }

    /// Expands every folder above `node` and scrolls it into view.
    pub fn reveal(&mut self, traversal: &Traversal, node: TreeIndex) {
        let mut current = traversal.parent(node);
        while let Some(ancestor) = current {
            self.expand(ancestor);
            current = traversal.parent(ancestor);
        }
        self.scroll_to = Some(node);
    }

    /// Drops what is remembered about the nodes below `node`, and about `node` itself if
    /// `include_node`. Call this before they are removed from the tree: their indices are
    /// handed out again to nodes added later.
    pub fn forget_subtree(&mut self, traversal: &Traversal, node: TreeIndex, include_node: bool) {
        self.expanded.retain(|&expanded| {
            let inside = traversal.is_within(expanded, node);
            !(inside && (include_node || expanded != node))
        });
        self.rows_dirty = true;
    }

    /// Draws the tree and returns what the user asked for. `can_modify` is false while
    /// the tree must not change, which disables deleting and rescanning.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        traversal: &Traversal,
        selected: Option<TreeIndex>,
        can_modify: bool,
    ) -> Vec<TreeAction> {
        if self.rows_dirty {
            self.rebuild_rows(traversal);
        }

        let spacing = ui.spacing();
        let text_height = ui.text_style_height(&egui::TextStyle::Body);
        let row_height = spacing
            .interact_size
            .y
            .max(text_height + 2.0 * spacing.button_padding.y);
        let row_pitch = row_height + spacing.item_spacing.y;

        let mut scroll_area = egui::ScrollArea::both().auto_shrink([false, false]);
        if let Some(target) = self.scroll_to.take() {
            if let Some(row) = self.rows.iter().position(|row| row.node == target) {
                let centred = row as f32 * row_pitch - (ui.available_height() - row_pitch) / 2.0;
                scroll_area = scroll_area.vertical_scroll_offset(centred.max(0.0));
            }
        }

        let mut actions = Vec::new();
        let mut toggled = None;
        scroll_area.show_rows(ui, row_height, self.rows.len(), |ui, visible| {
            for row in &self.rows[visible] {
                let style = RowStyle {
                    height: row_height,
                    is_selected: selected == Some(row.node),
                    can_modify,
                };
                match show_row(ui, traversal, row, &style) {
                    Some(RowEvent::ToggleExpanded) => toggled = Some(row.node),
                    Some(RowEvent::Action(action)) => actions.push(action),
                    None => {}
                }
            }
        });

        if let Some(node) = toggled {
            if !self.expanded.remove(&node) {
                self.expanded.insert(node);
            }
            self.rows_dirty = true;
        }
        actions
    }

    /// The nodes that have a row, top to bottom.
    #[cfg(test)]
    pub fn listed_nodes(&self) -> Vec<TreeIndex> {
        self.rows.iter().map(|row| row.node).collect()
    }

    /// Lists the scanned folders and, below each expanded folder, its children.
    fn rebuild_rows(&mut self, traversal: &Traversal) {
        self.rows.clear();
        // A stack of rows still to be listed; the next row is taken off its end.
        let mut pending = Vec::new();
        push_children(traversal, traversal.root_index, 0, &mut pending);
        while let Some((node, depth)) = pending.pop() {
            let Some(entry) = traversal.tree.node_weight(node) else {
                continue;
            };
            let is_expanded = self.expanded.contains(&node);
            let has_children = if is_expanded {
                let before = pending.len();
                push_children(traversal, node, depth + 1, &mut pending);
                pending.len() > before
            } else {
                traversal.children(node).next().is_some()
            };
            self.rows.push(TreeRow {
                node,
                depth,
                is_dir: entry.is_directory(),
                is_expanded,
                has_children,
            });
        }
        self.rows_dirty = false;
    }
}

/// Puts the children of `node` on the stack so that the largest comes off first.
fn push_children(
    traversal: &Traversal,
    node: TreeIndex,
    depth: usize,
    pending: &mut Vec<(TreeIndex, usize)>,
) {
    let first = pending.len();
    pending.extend(traversal.children(node).map(|child| (child, depth)));
    pending[first..].sort_by_cached_key(|&(child, _)| {
        traversal
            .tree
            .node_weight(child)
            .map_or(0, |entry| entry.size)
    });
}

struct RowStyle {
    height: f32,
    is_selected: bool,
    can_modify: bool,
}

fn show_row(
    ui: &mut egui::Ui,
    traversal: &Traversal,
    row: &TreeRow,
    style: &RowStyle,
) -> Option<RowEvent> {
    let entry = traversal.tree.node_weight(row.node)?;
    let name = entry
        .name
        .file_name()
        .unwrap_or(entry.name.as_os_str())
        .to_string_lossy();
    let label = format!("{name} ({})", format_size(entry.size));

    let mut event = None;
    ui.horizontal(|ui| {
        // Every row is exactly this tall, which is what lets the rows out of view be
        // skipped.
        ui.set_height(style.height);
        ui.add_space(row.depth as f32 * INDENT_PER_LEVEL);

        if row.has_children && row.is_dir {
            if expander(ui, row.is_expanded).clicked() {
                event = Some(RowEvent::ToggleExpanded);
            }
        } else {
            ui.add_space(EXPANDER_WIDTH);
        }

        let response = ui.selectable_label(style.is_selected, label);
        if response.clicked() {
            event = Some(RowEvent::Action(TreeAction::Select(row.node)));
        }
        response.context_menu(|ui| {
            if let Some(action) = context_menu(ui, row, style.can_modify) {
                event = Some(RowEvent::Action(action));
                ui.close_menu();
            }
        });
    });
    event
}

/// The triangle that opens and closes a folder. It is painted because the default fonts
/// have no downward-pointing one.
fn expander(ui: &mut egui::Ui, is_open: bool) -> egui::Response {
    let size = egui::vec2(EXPANDER_WIDTH, EXPANDER_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let color = if response.hovered() {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().text_color()
    };
    let centre = rect.center();
    let offsets = if is_open {
        [
            egui::vec2(-ARROW_HALF_SPAN, -ARROW_HALF_DEPTH),
            egui::vec2(ARROW_HALF_SPAN, -ARROW_HALF_DEPTH),
            egui::vec2(0.0, ARROW_HALF_DEPTH),
        ]
    } else {
        [
            egui::vec2(-ARROW_HALF_DEPTH, -ARROW_HALF_SPAN),
            egui::vec2(ARROW_HALF_DEPTH, 0.0),
            egui::vec2(-ARROW_HALF_DEPTH, ARROW_HALF_SPAN),
        ]
    };
    let points = offsets.iter().map(|&offset| centre + offset).collect();
    ui.painter().add(egui::Shape::convex_polygon(
        points,
        color,
        egui::Stroke::NONE,
    ));
    response
}

fn context_menu(ui: &mut egui::Ui, row: &TreeRow, can_modify: bool) -> Option<TreeAction> {
    let mut action = None;
    if ui.button("Open in Explorer").clicked() {
        action = Some(TreeAction::OpenInExplorer(row.node));
    }
    ui.separator();
    let mut item = |ui: &mut egui::Ui, text: &str, chosen: TreeAction| {
        if ui
            .add_enabled(can_modify, egui::Button::new(text))
            .clicked()
        {
            action = Some(chosen);
        }
    };
    if row.is_dir {
        item(ui, "Rescan Folder", TreeAction::Rescan(row.node));
        ui.separator();
    }
    item(ui, "Move to Trash", TreeAction::Trash(row.node));
    item(ui, "Delete Permanently", TreeAction::Delete(row.node));
    action
}

#[cfg(test)]
mod tests {
    use super::{TreePanel, TreeRow};
    use crate::scanner::{EntryData, ScannedEntry, Traversal, TreeIndex};
    use std::path::PathBuf;

    fn file(name: &str, size: u128) -> ScannedEntry {
        ScannedEntry::leaf(EntryData {
            name: PathBuf::from(name),
            size,
            ..EntryData::default()
        })
    }

    fn dir(name: &str, children: Vec<ScannedEntry>) -> ScannedEntry {
        ScannedEntry {
            data: EntryData {
                name: PathBuf::from(name),
                size: children.iter().map(|child| child.data.size).sum(),
                entry_count: Some(children.iter().map(ScannedEntry::subtree_len).sum()),
                is_dir: true,
                ..EntryData::default()
            },
            children,
        }
    }

    /// `top/{small.txt (1), sub/{b.txt (20), c.txt (30)}, mid.txt (5)}`.
    fn sample() -> Traversal {
        Traversal::from_scan(vec![dir(
            "top",
            vec![
                file("small.txt", 1),
                dir("sub", vec![file("b.txt", 20), file("c.txt", 30)]),
                file("mid.txt", 5),
            ],
        )])
    }

    fn find(traversal: &Traversal, name: &str) -> TreeIndex {
        traversal
            .tree
            .node_indices()
            .find(|&node| traversal.tree[node].name.as_os_str() == name)
            .expect("node with that name")
    }

    fn listed(traversal: &Traversal, rows: &[TreeRow]) -> Vec<(String, usize)> {
        rows.iter()
            .map(|row| {
                let name = traversal.tree[row.node].name.display().to_string();
                (name, row.depth)
            })
            .collect()
    }

    #[test]
    fn rows_list_only_expanded_folders_largest_first() {
        let traversal = sample();
        let mut panel = TreePanel::default();

        panel.rebuild_rows(&traversal);
        assert_eq!(listed(&traversal, &panel.rows), [("top".to_string(), 0)]);
        assert!(panel.rows[0].has_children && !panel.rows[0].is_expanded);

        panel.expand(find(&traversal, "top"));
        panel.rebuild_rows(&traversal);
        let expected = [("top", 0), ("sub", 1), ("mid.txt", 1), ("small.txt", 1)];
        assert_eq!(
            listed(&traversal, &panel.rows),
            expected.map(|(name, depth)| (name.to_string(), depth))
        );
    }

    #[test]
    fn reveal_opens_the_folders_above_and_forgetting_closes_them() {
        let traversal = sample();
        let mut panel = TreePanel::default();

        panel.reveal(&traversal, find(&traversal, "c.txt"));
        panel.rebuild_rows(&traversal);
        let names: Vec<String> = listed(&traversal, &panel.rows)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(
            names,
            ["top", "sub", "c.txt", "b.txt", "mid.txt", "small.txt"]
        );

        let top = find(&traversal, "top");
        panel.forget_subtree(&traversal, top, false);
        assert!(
            panel.expanded.contains(&top),
            "the folder itself stays open"
        );
        assert!(!panel.expanded.contains(&find(&traversal, "sub")));
    }
}
