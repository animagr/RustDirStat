use super::format::format_size;
use super::scan_data::ScanData;
use super::tree_panel::{TreeAction, TreePanel};
use super::treemap_view::TreemapView;
use crate::fsops::{delete_recursive, trash_path};
use crate::model::extension_index::build_extension_index;
use crate::scanner::{
    BackgroundTraversal, ScanError, ScanOutput, ScannedEntry, Traversal, TraversalStats, TreeIndex,
    WalkOptions,
};
use crate::treemap::get_palette;

use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone)]
enum PendingAction {
    Trash(PathBuf, TreeIndex),
    Delete(PathBuf, TreeIndex),
}

/// How often the window looks in on a running scan to update the counters it shows.
const SCAN_POLL_INTERVAL: Duration = Duration::from_millis(100);
const LEFT_PANEL_WIDTH: f32 = 300.0;
const LEFT_PANEL_MAX_WIDTH: f32 = 500.0;
const RIGHT_PANEL_WIDTH: f32 = 200.0;
/// Added to the status message when the tree may no longer match what is on disk.
const STALE_VIEW_HINT: &str = " (rescan to bring the view up to date)";
/// Added to the status message when deleting stopped at an error. A folder is deleted
/// piece by piece, so part of it can be gone by then.
const PARTIAL_DELETE_HINT: &str =
    " (some of it may already be deleted; rescan to bring the view up to date)";

/// What the scan thread hands over after a full scan: everything the window shows.
#[derive(Debug)]
struct FullScan {
    data: ScanData,
    stats: TraversalStats,
}

/// What the scan thread hands over after rescanning one folder.
#[derive(Debug)]
struct FolderScan {
    folder: Option<ScannedEntry>,
    stats: TraversalStats,
}

#[derive(Debug, Default)]
enum ScanState {
    #[default]
    Idle,
    Scanning {
        bg: BackgroundTraversal<FullScan>,
    },
    PartialRescan {
        bg: BackgroundTraversal<FolderScan>,
        data: Arc<ScanData>,
        target_node: TreeIndex,
    },
    Complete {
        data: Arc<ScanData>,
    },
}

#[allow(missing_debug_implementations)]
pub struct RustDirStatApp {
    scan_state: ScanState,
    current_path: Option<PathBuf>,
    treemap: TreemapView,
    tree_panel: TreePanel,
    status_message: String,
    selected_node: Option<TreeIndex>,
    hovered_node: Option<TreeIndex>,
    pending_action: Option<PendingAction>,
    show_confirm_dialog: bool,
    show_about_dialog: bool,
}

impl Default for RustDirStatApp {
    fn default() -> Self {
        Self {
            scan_state: ScanState::Idle,
            current_path: None,
            treemap: TreemapView::new(get_palette()),
            tree_panel: TreePanel::default(),
            status_message: String::from("Ready. Click 'Open Folder' to scan a directory."),
            selected_node: None,
            hovered_node: None,
            pending_action: None,
            show_confirm_dialog: false,
            show_about_dialog: false,
        }
    }
}

impl RustDirStatApp {
    /// Creates the app. With `initial_path`, that folder is scanned right away.
    #[must_use]
    pub fn new(_cc: &eframe::CreationContext<'_>, initial_path: Option<PathBuf>) -> Self {
        let mut app = Self::default();
        if let Some(path) = initial_path {
            app.open_initial_path(&path);
        }
        app
    }

    /// Scans the folder named on the command line, or says why it cannot be scanned.
    fn open_initial_path(&mut self, path: &Path) {
        match std::fs::metadata(path) {
            // An absolute path, so that the tree and the paths shown do not depend on the
            // folder the program was started from.
            Ok(_) => self.start_scan(std::path::absolute(path).unwrap_or(path.to_path_buf())),
            Err(e) => {
                self.status_message = format!("Cannot scan {}: {e}", path.display());
            }
        }
    }

    /// The scan on screen, if there is one.
    fn data(&self) -> Option<&Arc<ScanData>> {
        match &self.scan_state {
            ScanState::Complete { data } | ScanState::PartialRescan { data, .. } => Some(data),
            ScanState::Idle | ScanState::Scanning { .. } => None,
        }
    }

    fn start_scan(&mut self, path: PathBuf) {
        // The tree and the file types are built on the scan thread too, so the window
        // gets everything it shows in one piece.
        let finish = |output: ScanOutput| {
            let traversal = Traversal::from_scan(output.roots);
            let ext_index = build_extension_index(&traversal.tree, traversal.root_index);
            FullScan {
                data: ScanData {
                    traversal,
                    ext_index,
                },
                stats: output.stats,
            }
        };

        match BackgroundTraversal::start(&WalkOptions::default(), vec![path.clone()], finish) {
            Ok(bg) => {
                self.current_path = Some(path);
                self.treemap.reset();
                self.tree_panel.reset();
                self.selected_node = None;
                self.hovered_node = None;
                self.scan_state = ScanState::Scanning { bg };
                self.status_message = String::from("Scanning...");
            }
            Err(e) => {
                self.status_message = format!("Failed to start scan: {e}");
            }
        }
    }

    fn start_partial_rescan(&mut self, path: &Path, target_node: TreeIndex) {
        let ScanState::Complete { data } = &self.scan_state else {
            return;
        };
        let data = Arc::clone(data);

        let finish = |output: ScanOutput| FolderScan {
            folder: output.roots.into_iter().next(),
            stats: output.stats,
        };
        match BackgroundTraversal::start(&WalkOptions::default(), vec![path.to_path_buf()], finish)
        {
            Ok(bg) => {
                self.status_message = format!("Rescanning: {}", path.display());
                self.scan_state = ScanState::PartialRescan {
                    bg,
                    data,
                    target_node,
                };
            }
            Err(e) => {
                self.status_message = format!("Failed to start rescan: {e}");
            }
        }
    }

    /// Looks in on a running scan: updates the counters, or takes over its result.
    fn poll_scan(&mut self, ctx: &egui::Context) {
        match &self.scan_state {
            ScanState::Scanning { bg } => {
                if let Some(result) = bg.try_finish() {
                    self.finish_full_scan(result);
                    return;
                }
                let progress = bg.progress();
                self.status_message = format!(
                    "Scanning... {} entries, {} errors",
                    progress.entries(),
                    progress.io_errors()
                );
            }
            ScanState::PartialRescan { bg, .. } => {
                if let Some(result) = bg.try_finish() {
                    self.finish_partial_rescan(result);
                    return;
                }
                self.status_message = format!("Rescanning... {} entries", bg.progress().entries());
            }
            ScanState::Idle | ScanState::Complete { .. } => return,
        }
        ctx.request_repaint_after(SCAN_POLL_INTERVAL);
    }

    fn finish_full_scan(&mut self, result: Result<FullScan, ScanError>) {
        match result {
            Ok(FullScan { data, stats }) => {
                self.status_message = format!(
                    "Complete: {} entries, {} bytes, {:.2}s{}",
                    stats.entries_traversed,
                    stats.total_bytes.unwrap_or(0),
                    stats.elapsed.map_or(0.0, |d| d.as_secs_f64()),
                    unreadable_note(stats.io_errors)
                );
                self.treemap.reset();
                self.tree_panel.reset();
                // Start with the scanned folder open.
                for scanned in data.traversal.children(data.traversal.root_index) {
                    self.tree_panel.expand(scanned);
                }
                self.scan_state = ScanState::Complete {
                    data: Arc::new(data),
                };
            }
            Err(e) => {
                self.status_message = format!("Scan failed: {e}");
                self.scan_state = ScanState::Idle;
            }
        }
    }

    fn finish_partial_rescan(&mut self, result: Result<FolderScan, ScanError>) {
        let ScanState::PartialRescan {
            mut data,
            target_node,
            ..
        } = std::mem::take(&mut self.scan_state)
        else {
            return;
        };

        match result {
            // A folder whose listing failed comes back empty and flagged. What is known
            // about it is kept then, instead of being replaced by nothing.
            Ok(FolderScan {
                folder: Some(folder),
                stats,
            }) if folder.data.is_dir && !folder.data.metadata_io_error => {
                self.replace_folder(&mut data, target_node, folder);
                self.status_message = format!(
                    "Rescan complete: {} entries, {:.2}s{}",
                    stats.entries_traversed,
                    stats.elapsed.map_or(0.0, |d| d.as_secs_f64()),
                    unreadable_note(stats.io_errors)
                );
            }
            Ok(_) => {
                self.status_message =
                    String::from("Rescan failed: the folder could not be read any more.");
            }
            Err(e) => {
                self.status_message = format!("Rescan failed: {e}");
            }
        }
        self.scan_state = ScanState::Complete { data };
    }

    /// Puts the freshly scanned contents of the folder at `target` in place of the old.
    fn replace_folder(
        &mut self,
        data: &mut Arc<ScanData>,
        target: TreeIndex,
        folder: ScannedEntry,
    ) {
        self.treemap.tree_will_change();
        self.tree_panel
            .forget_subtree(&data.traversal, target, false);
        // Nodes below the folder are about to be replaced, so nothing may point at them.
        let is_below = |node: TreeIndex| node != target && data.traversal.is_within(node, target);
        if self.selected_node.is_some_and(is_below) {
            self.selected_node = None;
        }
        self.hovered_node = None;

        let data = Arc::make_mut(data);
        data.ext_index.remove_subtree(&data.traversal.tree, target);
        data.traversal.replace_children(target, folder);
        data.ext_index.add_subtree(&data.traversal.tree, target);

        self.tree_panel.expand(target);
        self.tree_panel.tree_changed();
    }

    fn show_tree_panel(&mut self, ui: &mut egui::Ui) {
        let Some(data) = self.data().cloned() else {
            return;
        };
        let can_modify = matches!(self.scan_state, ScanState::Complete { .. });
        let actions = self
            .tree_panel
            .show(ui, &data.traversal, self.selected_node, can_modify);

        for action in actions {
            if let TreeAction::Select(node) = action {
                self.selected_node = Some(node);
                continue;
            }
            let node = action.node();
            let Some(path) = data.traversal.path_of(node) else {
                continue;
            };
            match action {
                TreeAction::Select(_) => {}
                TreeAction::Trash(_) => {
                    self.pending_action = Some(PendingAction::Trash(path, node));
                    self.show_confirm_dialog = true;
                }
                TreeAction::Delete(_) => {
                    self.pending_action = Some(PendingAction::Delete(path, node));
                    self.show_confirm_dialog = true;
                }
                TreeAction::Rescan(_) => self.start_partial_rescan(&path, node),
                TreeAction::OpenInExplorer(_) => open_in_explorer(&path),
            }
        }
    }

    fn show_confirm_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_confirm_dialog {
            return;
        }

        let action = match &self.pending_action {
            Some(a) => a.clone(),
            None => return,
        };

        let (title, message, path, node) = match &action {
            PendingAction::Trash(p, n) => (
                "Move to Trash",
                format!("Move to trash?\n\n{}", p.display()),
                p.clone(),
                *n,
            ),
            PendingAction::Delete(p, n) => (
                "Delete Permanently",
                format!(
                    "Permanently delete? This cannot be undone!\n\n{}",
                    p.display()
                ),
                p.clone(),
                *n,
            ),
        };

        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(message);
                ui.add_space(10.0);

                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        self.show_confirm_dialog = false;
                        self.pending_action = None;
                    }

                    let confirm_text = match &action {
                        PendingAction::Trash(_, _) => "Move to Trash",
                        PendingAction::Delete(_, _) => "Delete",
                    };

                    if ui.button(confirm_text).clicked() {
                        self.execute_pending_action(&path, &action, node);
                        self.show_confirm_dialog = false;
                        self.pending_action = None;
                    }
                });
            });
    }

    fn show_about_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_about_dialog {
            return;
        }

        egui::Window::new("About RustDirStat")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.heading("RustDirStat - Directory Statistics");
                ui.add_space(10.0);
                ui.label("\"Shows where all your disk space has gone");
                ui.label("and helps you clean it up.\"");
                ui.add_space(10.0);
                ui.label("Based on Byron's dua-cli");
                ui.hyperlink("https://github.com/Byron/dua-cli");
                ui.add_space(10.0);
                ui.label("RustDirStat's home:");
                ui.hyperlink("https://github.com/animagr/rustdirstat");
                ui.add_space(10.0);
                ui.label("Copyright (c) 2026 by animagr");
                ui.add_space(15.0);

                if ui.button("Close").clicked() {
                    self.show_about_dialog = false;
                }
            });
    }

    fn execute_pending_action(&mut self, path: &Path, action: &PendingAction, node: TreeIndex) {
        let result = match action {
            PendingAction::Trash(..) => trash_path(path).map(|()| "Moved to trash"),
            PendingAction::Delete(..) => delete_recursive(path).map(|n| {
                if n == 1 {
                    "Deleted 1 item"
                } else {
                    "Deleted items"
                }
            }),
        };

        match result {
            Ok(msg) => {
                self.status_message = format!("{}: {}", msg, path.display());
                self.remove_node_from_tree(path, node);
            }
            Err(e) => {
                self.status_message = format!("Error: {e}");
                if matches!(action, PendingAction::Delete(..)) {
                    self.status_message.push_str(PARTIAL_DELETE_HINT);
                }
            }
        }
    }

    /// Takes the deleted `node` out of the tree, provided it still stands for `path`.
    fn remove_node_from_tree(&mut self, path: &Path, node: TreeIndex) {
        // The tree cannot be changed while a scan is using it, and it may have changed
        // while the confirmation was on screen: removing whatever now has this index
        // would take out the wrong entry.
        let data = match &mut self.scan_state {
            ScanState::Complete { data }
                if data.traversal.path_of(node).as_deref() == Some(path) =>
            {
                data
            }
            _ => {
                self.status_message.push_str(STALE_VIEW_HINT);
                return;
            }
        };

        self.treemap.tree_will_change();
        self.tree_panel.forget_subtree(&data.traversal, node, true);
        let is_removed = |other: TreeIndex| data.traversal.is_within(other, node);
        if self.selected_node.is_some_and(is_removed) {
            self.selected_node = None;
        }
        self.hovered_node = None;

        let data = Arc::make_mut(data);
        data.ext_index.remove_subtree(&data.traversal.tree, node);
        data.traversal.remove_subtree(node);
    }

    fn show_legend_panel(&self, ui: &mut egui::Ui) {
        let Some(data) = self.data() else {
            return;
        };
        let ext_index = &data.ext_index;
        let palette = self.treemap.palette();

        ui.heading("Extensions");
        ui.separator();

        egui::ScrollArea::vertical().show(ui, |ui| {
            for (ext, color) in ext_index.ordered.iter().zip(palette) {
                let stat = ext_index.by_ext.get(ext);

                ui.horizontal(|ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                    ui.painter().rect_filled(
                        rect,
                        0.0,
                        egui::Color32::from_rgb(color[0], color[1], color[2]),
                    );

                    let ext_str = ext.to_string_lossy();
                    let ext_display = if ext_str.is_empty() {
                        "(none)"
                    } else {
                        &ext_str
                    };

                    if let Some(stat) = stat {
                        ui.label(format!(
                            "{}: {}",
                            ext_display,
                            format_size(stat.total_bytes)
                        ));
                    } else {
                        ui.label(ext_display.to_string());
                    }
                });
            }
        });
    }

    fn show_treemap_panel(&mut self, ui: &mut egui::Ui) {
        let Some(data) = self.data().cloned() else {
            if matches!(self.scan_state, ScanState::Scanning { .. }) {
                ui.centered_and_justified(|ui| {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Scanning...");
                    });
                });
            }
            return;
        };

        let output = self.treemap.show(ui, &data, self.selected_node);
        self.hovered_node = output.hovered;
        if let Some(node) = output.clicked {
            self.selected_node = Some(node);
            self.tree_panel.reveal(&data.traversal, node);
        }
    }

    fn hovered_path(&self) -> Option<PathBuf> {
        self.data()?.traversal.path_of(self.hovered_node?)
    }
}

/// The end of a scan's status message that says how much could not be read, if anything.
fn unreadable_note(io_errors: u64) -> String {
    if io_errors == 0 {
        String::new()
    } else {
        format!(", {io_errors} could not be read")
    }
}

fn open_in_explorer(path: &Path) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer.exe")
            .arg("/select,")
            .arg(path)
            .spawn();
    }
    #[cfg(not(target_os = "windows"))]
    let _ = path;
}

impl eframe::App for RustDirStatApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.ui(ctx);
    }
}

impl RustDirStatApp {
    /// One frame of the whole window.
    fn ui(&mut self, ctx: &egui::Context) {
        self.poll_scan(ctx);
        self.show_confirm_dialog(ctx);
        self.show_about_dialog(ctx);

        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Open Folder").clicked() {
                    if let Some(path) = rfd::FileDialog::new().pick_folder() {
                        self.start_scan(path);
                    }
                }

                if matches!(self.scan_state, ScanState::Complete { .. })
                    && ui.button("Rescan").clicked()
                {
                    if let Some(path) = self.current_path.clone() {
                        self.start_scan(path);
                    }
                }

                if ui.button("About").clicked() {
                    self.show_about_dialog = true;
                }

                ui.separator();

                if let Some(path) = &self.current_path {
                    ui.label(path.display().to_string());
                }
            });
        });

        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(&self.status_message);

                if let Some(path) = self.hovered_path() {
                    ui.separator();
                    ui.label(path.display().to_string());
                }
            });
        });

        egui::SidePanel::left("tree_panel")
            .default_width(LEFT_PANEL_WIDTH)
            .max_width(LEFT_PANEL_MAX_WIDTH)
            .show(ctx, |ui| {
                ui.heading("Files");
                ui.separator();
                self.show_tree_panel(ui);
            });

        egui::SidePanel::right("legend_panel")
            .default_width(RIGHT_PANEL_WIDTH)
            .show(ctx, |ui| {
                self.show_legend_panel(ui);
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            self.show_treemap_panel(ui);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{RustDirStatApp, ScanState};
    use crate::scanner::TreeIndex;

    use eframe::egui;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    const WINDOW: egui::Vec2 = egui::vec2(1280.0, 800.0);
    const PATIENCE: Duration = Duration::from_secs(20);

    /// Drives the app the way the window does, without a window.
    struct Harness {
        app: RustDirStatApp,
        ctx: egui::Context,
        root: PathBuf,
        _dir: tempfile::TempDir,
    }

    impl Harness {
        /// Scans a temporary folder holding `big.bin` (6000 bytes) and `sub` with
        /// `a.txt` (3000) and `b.txt` (1000), and waits for its treemap.
        fn scanned() -> Self {
            let dir = tempfile::tempdir().expect("temp dir");
            let root = dir.path().to_path_buf();
            fs::create_dir(root.join("sub")).expect("create sub");
            fs::write(root.join("big.bin"), vec![0u8; 6000]).expect("write big.bin");
            fs::write(root.join("sub").join("a.txt"), vec![0u8; 3000]).expect("write a.txt");
            fs::write(root.join("sub").join("b.txt"), vec![0u8; 1000]).expect("write b.txt");

            let mut app = RustDirStatApp::default();
            app.start_scan(root.clone());
            let mut harness = Self {
                app,
                ctx: egui::Context::default(),
                root,
                _dir: dir,
            };
            harness.settle();
            harness
        }

        fn frame(&mut self, events: Vec<egui::Event>) {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, WINDOW)),
                events,
                ..egui::RawInput::default()
            };
            let _ = self.ctx.run(input, |ctx| self.app.ui(ctx));
        }

        /// Runs frames until the scan is finished and the treemap shows its result.
        fn settle(&mut self) {
            let deadline = Instant::now() + PATIENCE;
            loop {
                self.frame(Vec::new());
                let complete = matches!(self.app.scan_state, ScanState::Complete { .. });
                if complete && self.app.treemap.is_current() {
                    // Once more, so everything on screen reflects the final state.
                    self.frame(Vec::new());
                    return;
                }
                assert!(Instant::now() < deadline, "the app did not settle");
                std::thread::sleep(Duration::from_millis(5));
            }
        }

        fn click(&mut self, pos: egui::Pos2) {
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            self.frame(vec![egui::Event::PointerMoved(pos)]);
            self.frame(vec![button(true)]);
            self.frame(vec![button(false)]);
            self.frame(Vec::new());
        }

        fn node(&self, relative: &str) -> TreeIndex {
            let path = self.path(relative);
            let data = self.app.data().expect("a finished scan");
            data.traversal
                .tree
                .node_indices()
                .find(|&node| data.traversal.path_of(node).as_deref() == Some(path.as_path()))
                .unwrap_or_else(|| panic!("no node for {}", path.display()))
        }

        fn path(&self, relative: &str) -> PathBuf {
            relative
                .split('/')
                .fold(self.root.clone(), |path, part| path.join(part))
        }

        fn size_of(&self, relative: &str) -> u128 {
            let data = self.app.data().expect("a finished scan");
            data.traversal.tree[self.node(relative)].size
        }

        fn root_size(&self) -> u128 {
            let data = self.app.data().expect("a finished scan");
            data.traversal.tree[data.traversal.root_index].size
        }
    }

    fn display(path: &Path) -> String {
        path.display().to_string()
    }

    #[test]
    fn a_scan_ends_with_the_folder_open_and_a_treemap() {
        let harness = Harness::scanned();

        assert_eq!(harness.root_size(), 10_000);
        assert!(harness
            .app
            .status_message
            .starts_with("Complete: 5 entries"));
        // The scanned folder is listed and open; `sub` is listed but closed.
        let listed = harness.app.tree_panel.listed_nodes();
        let expected = ["", "big.bin", "sub"].map(|name| harness.node(name));
        assert_eq!(listed, expected);
    }

    #[test]
    fn clicking_a_tile_selects_it_and_reveals_it_in_the_tree() {
        let mut harness = Harness::scanned();
        let a_txt = harness.node("sub/a.txt");
        let centre = harness
            .app
            .treemap
            .tile_centre(a_txt)
            .expect("a.txt has a tile");

        harness.click(centre);

        assert_eq!(harness.app.selected_node, Some(a_txt));
        assert_eq!(harness.app.treemap.outlined_node(), Some(a_txt));
        assert_eq!(harness.app.hovered_node, Some(a_txt));
        assert_eq!(
            harness.app.hovered_path().as_deref().map(display),
            Some(display(&harness.path("sub/a.txt")))
        );
        let listed = harness.app.tree_panel.listed_nodes();
        assert!(listed.contains(&a_txt), "the folder above a.txt was opened");
    }

    #[test]
    fn removing_a_deleted_folder_updates_totals_and_the_treemap() {
        let mut harness = Harness::scanned();
        let sub = harness.node("sub");
        harness.app.selected_node = Some(harness.node("sub/b.txt"));
        let sub_path = harness.path("sub");
        fs::remove_dir_all(&sub_path).expect("delete sub");

        harness.app.remove_node_from_tree(&sub_path, sub);
        harness.settle();

        assert_eq!(harness.root_size(), 6000);
        assert_eq!(harness.app.selected_node, None, "the selection was inside");
        let data = harness.app.data().expect("a finished scan");
        assert_eq!(data.ext_index.ordered, ["bin"]);
        assert_eq!(data.traversal.tree.node_count(), 3);
    }

    #[test]
    fn a_node_is_not_removed_if_it_no_longer_stands_for_the_deleted_path() {
        let mut harness = Harness::scanned();
        let big = harness.node("big.bin");

        let other_path = harness.path("sub/a.txt");
        harness.app.remove_node_from_tree(&other_path, big);

        assert_eq!(harness.root_size(), 10_000);
        assert!(harness.app.status_message.ends_with("up to date)"));
    }

    #[test]
    fn a_delete_confirmed_during_a_rescan_says_the_view_is_stale() {
        let mut harness = Harness::scanned();
        let big = harness.node("big.bin");
        let big_path = harness.path("big.bin");
        let sub_path = harness.path("sub");
        harness
            .app
            .start_partial_rescan(&sub_path, harness.node("sub"));

        harness.app.remove_node_from_tree(&big_path, big);

        assert!(harness.app.status_message.ends_with("up to date)"));
        harness.settle();
        assert_eq!(harness.root_size(), 10_000);
    }

    #[test]
    fn rescanning_a_folder_that_is_gone_keeps_what_was_known() {
        let mut harness = Harness::scanned();
        let sub = harness.node("sub");
        let sub_path = harness.path("sub");
        fs::remove_dir_all(&sub_path).expect("delete sub");

        harness.app.start_partial_rescan(&sub_path, sub);
        harness.settle();

        assert!(harness.app.status_message.starts_with("Rescan failed"));
        assert_eq!(harness.size_of("sub"), 4000);
        assert_eq!(harness.root_size(), 10_000);
    }

    #[test]
    fn a_missing_start_folder_is_reported_instead_of_scanned() {
        let dir = tempfile::tempdir().expect("temp dir");
        let mut app = RustDirStatApp::default();

        app.open_initial_path(&dir.path().join("typo"));

        assert!(matches!(app.scan_state, ScanState::Idle));
        assert!(app.status_message.starts_with("Cannot scan"));
    }

    #[test]
    fn rescanning_a_folder_picks_up_changes_with_correct_paths() {
        let mut harness = Harness::scanned();
        let sub = harness.node("sub");
        fs::remove_file(harness.path("sub/b.txt")).expect("delete b.txt");
        fs::write(harness.path("sub/new.log"), vec![0u8; 500]).expect("write new.log");

        let sub_path = harness.path("sub");
        harness.app.start_partial_rescan(&sub_path, sub);
        assert!(matches!(
            harness.app.scan_state,
            ScanState::PartialRescan { .. }
        ));
        harness.settle();

        assert!(harness.app.status_message.starts_with("Rescan complete"));
        assert_eq!(harness.size_of("sub"), 3500);
        assert_eq!(harness.size_of("sub/new.log"), 500);
        assert_eq!(harness.root_size(), 9500);
        let data = harness.app.data().expect("a finished scan");
        assert_eq!(data.ext_index.ordered, ["bin", "txt", "log"]);
        // The scanned folder, big.bin, sub, a.txt and new.log, under the nameless root.
        assert_eq!(data.traversal.tree.node_count(), 6);
    }
}
