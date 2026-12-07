mod background;
mod crossdev;
mod entry;
mod inodefilter;
mod traverse;
mod walk;

pub use background::BackgroundTraversal;
pub use entry::{EntryData, ScannedEntry};
pub use traverse::{Traversal, Tree, TreeIndex};
pub use walk::{
    scan, ByteFormat, ScanError, ScanOutput, ScanProgress, TraversalStats, WalkOptions, WalkResult,
};

pub(crate) fn get_entry_or_panic(tree: &Tree, node_idx: TreeIndex) -> &EntryData {
    tree.node_weight(node_idx)
        .expect("node should always be retrievable with valid index")
}

pub(crate) fn get_size_or_panic(tree: &Tree, node_idx: TreeIndex) -> u128 {
    get_entry_or_panic(tree, node_idx).size
}
