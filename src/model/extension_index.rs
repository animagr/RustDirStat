use crate::scanner::{EntryData, Tree, TreeIndex};
use petgraph::Direction;
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct ExtensionStat {
    pub total_bytes: u128,
    pub file_count: u64,
}

/// Totals per file extension, with the extensions ranked by the bytes they hold.
#[derive(Debug, Clone, Default)]
pub struct ExtensionIndex {
    /// Totals by lowercase extension; files without one are under the empty string.
    pub by_ext: HashMap<OsString, ExtensionStat>,
    /// The extensions, largest total first.
    pub ordered: Vec<OsString>,
    /// Position of each extension in `ordered`.
    rank: HashMap<OsString, usize>,
}

impl ExtensionIndex {
    /// The palette color for the file type of `entry`: the largest type gets the first
    /// color and so on. `None` for directories and for types ranked beyond the palette.
    #[must_use]
    pub fn color_of(&self, entry: &EntryData, palette: &[[u8; 3]]) -> Option<[u8; 3]> {
        if entry.is_directory() {
            return None;
        }
        let rank = *self.rank.get(&get_extension(&entry.name))?;
        palette.get(rank).copied()
    }

    /// Adds the files in the subtree of `node` to the totals.
    pub fn add_subtree(&mut self, tree: &Tree, node: TreeIndex) {
        for_each_file(tree, node, |ext, size| {
            let stat = self.by_ext.entry(ext).or_insert(ExtensionStat {
                total_bytes: 0,
                file_count: 0,
            });
            stat.total_bytes += size;
            stat.file_count += 1;
        });
        self.rank_extensions();
    }

    /// Takes the files in the subtree of `node` out of the totals. Call this while the
    /// subtree is still in `tree`.
    pub fn remove_subtree(&mut self, tree: &Tree, node: TreeIndex) {
        for_each_file(tree, node, |ext, size| {
            if let Some(stat) = self.by_ext.get_mut(&ext) {
                stat.total_bytes = stat.total_bytes.saturating_sub(size);
                stat.file_count = stat.file_count.saturating_sub(1);
            }
        });
        self.by_ext.retain(|_, stat| stat.file_count > 0);
        self.rank_extensions();
    }

    fn rank_extensions(&mut self) {
        let mut ranked: Vec<(&OsString, u128)> = self
            .by_ext
            .iter()
            .map(|(ext, stat)| (ext, stat.total_bytes))
            .collect();
        // Largest first; the name settles ties so the order does not change between runs.
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        self.ordered = ranked.into_iter().map(|(ext, _)| ext.clone()).collect();
        self.rank = self
            .ordered
            .iter()
            .enumerate()
            .map(|(position, ext)| (ext.clone(), position))
            .collect();
    }
}

#[must_use]
pub fn build_extension_index(tree: &Tree, root: TreeIndex) -> ExtensionIndex {
    let mut index = ExtensionIndex::default();
    index.add_subtree(tree, root);
    index
}

/// Calls `visit` with the lowercase extension and size of every file at or below `node`.
fn for_each_file(tree: &Tree, node: TreeIndex, mut visit: impl FnMut(OsString, u128)) {
    let mut pending = vec![node];
    while let Some(node) = pending.pop() {
        let Some(entry) = tree.node_weight(node) else {
            continue;
        };
        if entry.is_directory() {
            pending.extend(tree.neighbors_directed(node, Direction::Outgoing));
        } else {
            visit(get_extension(&entry.name), entry.size);
        }
    }
}

fn get_extension(path: &Path) -> OsString {
    path.extension()
        .map(OsStr::to_ascii_lowercase)
        .unwrap_or_default()
}
