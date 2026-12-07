//! The tree a scan is turned into, and the changes made to it afterwards.

use super::entry::{EntryData, ScannedEntry};
use super::get_size_or_panic;

use petgraph::{graph::NodeIndex, stable_graph::StableGraph, Directed, Direction};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Identifies one entry in a [`Tree`]. An index is handed out again after its entry was
/// removed.
pub type TreeIndex = NodeIndex;
/// Every scanned entry, with an edge from each directory to what lies directly in it.
pub type Tree = StableGraph<EntryData, (), Directed>;

/// The tree of everything a scan found, under a nameless root that holds the scanned
/// folders.
#[derive(Debug, Clone)]
pub struct Traversal {
    /// The entries.
    pub tree: Tree,
    /// The nameless node the scanned folders hang from.
    pub root_index: TreeIndex,
    /// When this tree was made.
    pub start_time: Instant,
    /// How long the scan took, if that was recorded.
    pub cost: Option<Duration>,
}

impl Default for Traversal {
    fn default() -> Self {
        Self::new()
    }
}

impl Traversal {
    /// An empty tree: just the nameless root.
    #[must_use]
    pub fn new() -> Self {
        let mut tree = Tree::new();
        let root_index = tree.add_node(EntryData::default());
        Self {
            tree,
            root_index,
            start_time: Instant::now(),
            cost: None,
        }
    }

    /// Builds the tree for the scanned `roots`, which become the children of the root node.
    #[must_use]
    pub fn from_scan(roots: Vec<ScannedEntry>) -> Self {
        let entries: u64 = roots.iter().map(ScannedEntry::subtree_len).sum();
        let capacity = usize::try_from(entries).map_or(0, |n| n.saturating_add(1));
        let mut tree = Tree::with_capacity(capacity, capacity);
        let root_index = tree.add_node(EntryData {
            size: roots.iter().map(|root| root.data.size).sum(),
            entry_count: Some(entries),
            is_dir: true,
            ..EntryData::default()
        });
        let mut traversal = Self {
            tree,
            root_index,
            start_time: Instant::now(),
            cost: None,
        };
        for root in roots {
            traversal.graft(root_index, root);
        }
        traversal
    }

    /// Adds `entry` and everything below it under `parent`, and returns the node made for
    /// `entry`. The totals of `parent` and the nodes above it are left as they are.
    pub fn graft(&mut self, parent: TreeIndex, entry: ScannedEntry) -> TreeIndex {
        let top = self.add_child(parent, entry.data);
        // Not recursive: folders can nest deeper than a small stack allows.
        let mut pending = vec![(top, entry.children)];
        while let Some((node, children)) = pending.pop() {
            for child in children {
                let child_node = self.add_child(node, child.data);
                if !child.children.is_empty() {
                    pending.push((child_node, child.children));
                }
            }
        }
        top
    }

    fn add_child(&mut self, parent: TreeIndex, data: EntryData) -> TreeIndex {
        let node = self.tree.add_node(data);
        self.tree.add_edge(parent, node, ());
        node
    }

    /// The nodes directly below `node`, in no particular order.
    pub fn children(&self, node: TreeIndex) -> impl Iterator<Item = TreeIndex> + '_ {
        self.tree.neighbors_directed(node, Direction::Outgoing)
    }

    /// The directory `node` lies in; `None` for the root and for unknown nodes.
    #[must_use]
    pub fn parent(&self, node: TreeIndex) -> Option<TreeIndex> {
        self.tree
            .neighbors_directed(node, Direction::Incoming)
            .next()
    }

    /// The nodes from the root down to `node`, both included.
    #[must_use]
    pub fn ancestry(&self, node: TreeIndex) -> Vec<TreeIndex> {
        let mut chain = vec![node];
        let mut current = node;
        while let Some(parent) = self.parent(current) {
            chain.push(parent);
            current = parent;
        }
        chain.reverse();
        chain
    }

    /// True if `node` is `ancestor` or lies anywhere below it.
    #[must_use]
    pub fn is_within(&self, node: TreeIndex, ancestor: TreeIndex) -> bool {
        let mut current = Some(node);
        while let Some(index) = current {
            if index == ancestor {
                return true;
            }
            current = self.parent(index);
        }
        false
    }

    /// The full path of `node`, or `None` for the nameless root and for unknown nodes.
    #[must_use]
    pub fn path_of(&self, node: TreeIndex) -> Option<PathBuf> {
        self.tree.node_weight(node)?;
        let mut path = PathBuf::new();
        for index in self.ancestry(node) {
            if let Some(entry) = self.tree.node_weight(index) {
                // A scan root is named with its full path, everything below it with its
                // file name, so pushing them in order rebuilds the path.
                if !entry.name.as_os_str().is_empty() {
                    path.push(&entry.name);
                }
            }
        }
        (!path.as_os_str().is_empty()).then_some(path)
    }

    /// Removes `node` and everything below it, and takes its size and entry count off
    /// every node above it.
    pub fn remove_subtree(&mut self, node: TreeIndex) {
        let Some(entry) = self.tree.node_weight(node) else {
            return;
        };
        let size = entry.size;
        let entries = 1 + entry.entry_count.unwrap_or(0);
        self.adjust_ancestors(node, |ancestor| {
            ancestor.size = ancestor.size.saturating_sub(size);
            if let Some(count) = ancestor.entry_count.as_mut() {
                *count = count.saturating_sub(entries);
            }
        });
        self.remove_nodes(vec![node]);
    }

    /// Replaces everything below the directory `node` with what a fresh scan of it found,
    /// and brings the totals of `node` and of every node above it up to date. The node
    /// keeps its name.
    pub fn replace_children(&mut self, node: TreeIndex, scanned: ScannedEntry) {
        let Some(entry) = self.tree.node_weight(node) else {
            return;
        };
        let (old_size, old_entries) = (entry.size, entry.entry_count.unwrap_or(0));
        let (new_size, new_entries) = (scanned.data.size, scanned.data.entry_count.unwrap_or(0));

        // `children` lists the newest first and `remove_nodes` takes from the end. Turned
        // round, each child is at the head of the folder's list of edges when it is taken
        // out; otherwise every removal would walk that whole list.
        let mut old_children: Vec<TreeIndex> = self.children(node).collect();
        old_children.reverse();
        self.remove_nodes(old_children);
        for child in scanned.children {
            self.graft(node, child);
        }
        if let Some(entry) = self.tree.node_weight_mut(node) {
            entry.size = new_size;
            entry.entry_count = Some(new_entries);
            entry.mtime = scanned.data.mtime;
            entry.metadata_io_error = scanned.data.metadata_io_error;
            entry.is_dir = true;
        }
        self.adjust_ancestors(node, |ancestor| {
            ancestor.size = (ancestor.size + new_size).saturating_sub(old_size);
            if let Some(count) = ancestor.entry_count.as_mut() {
                *count = (*count + new_entries).saturating_sub(old_entries);
            }
        });
    }

    fn adjust_ancestors(&mut self, node: TreeIndex, mut adjust: impl FnMut(&mut EntryData)) {
        let mut current = self.parent(node);
        while let Some(index) = current {
            if let Some(entry) = self.tree.node_weight_mut(index) {
                adjust(entry);
            }
            current = self.parent(index);
        }
    }

    /// Removes `nodes` and everything below them.
    fn remove_nodes(&mut self, mut pending: Vec<TreeIndex>) {
        while let Some(node) = pending.pop() {
            pending.extend(self.children(node));
            self.tree.remove_node(node);
        }
    }

    /// The total size of what lies directly in `node_index`.
    #[must_use]
    pub fn recompute_node_size(&self, node_index: TreeIndex) -> u128 {
        self.tree
            .neighbors_directed(node_index, Direction::Outgoing)
            .map(|idx| get_size_or_panic(&self.tree, idx))
            .sum()
    }

    /// True if the scan took long enough that repeating it should not be done lightly.
    #[must_use]
    pub fn is_costly(&self) -> bool {
        self.cost.is_none_or(|d| d.as_secs_f32() > 10.0)
    }
}

#[cfg(test)]
mod tests {
    use super::{EntryData, ScannedEntry, Traversal, TreeIndex};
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

    /// `top/{a.txt (10), sub/{b.txt (20), c.txt (30)}}`, scanned from `top`.
    fn sample() -> Traversal {
        Traversal::from_scan(vec![dir(
            "top",
            vec![
                file("a.txt", 10),
                dir("sub", vec![file("b.txt", 20), file("c.txt", 30)]),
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

    #[test]
    fn from_scan_builds_every_node_with_totals() {
        let traversal = sample();
        let root = &traversal.tree[traversal.root_index];
        assert_eq!(traversal.tree.node_count(), 6);
        assert_eq!((root.size, root.entry_count), (60, Some(5)));
        let sub = &traversal.tree[find(&traversal, "sub")];
        assert_eq!((sub.size, sub.entry_count), (50, Some(2)));
    }

    #[test]
    fn path_of_joins_names_below_the_scan_root() {
        let traversal = sample();
        let expected: PathBuf = ["top", "sub", "b.txt"].iter().collect();
        assert_eq!(traversal.path_of(find(&traversal, "b.txt")), Some(expected));
        assert_eq!(traversal.path_of(traversal.root_index), None);
    }

    #[test]
    fn remove_subtree_updates_every_ancestor() {
        let mut traversal = sample();
        let sub = find(&traversal, "sub");
        traversal.remove_subtree(sub);

        assert_eq!(traversal.tree.node_count(), 3);
        let top = &traversal.tree[find(&traversal, "top")];
        assert_eq!((top.size, top.entry_count), (10, Some(1)));
        let root = &traversal.tree[traversal.root_index];
        assert_eq!((root.size, root.entry_count), (10, Some(2)));
    }

    #[test]
    fn replace_children_swaps_contents_and_keeps_the_name() {
        let mut traversal = sample();
        let sub = find(&traversal, "sub");
        // A rescan names its top entry with the full path it scanned.
        let rescanned = dir("top/sub", vec![file("d.bin", 5)]);
        traversal.replace_children(sub, rescanned);

        let entry = &traversal.tree[sub];
        assert_eq!(entry.name, PathBuf::from("sub"));
        assert_eq!((entry.size, entry.entry_count), (5, Some(1)));
        let expected: PathBuf = ["top", "sub", "d.bin"].iter().collect();
        assert_eq!(traversal.path_of(find(&traversal, "d.bin")), Some(expected));
        let root = &traversal.tree[traversal.root_index];
        assert_eq!((root.size, root.entry_count), (15, Some(4)));
        assert!(traversal.is_within(find(&traversal, "d.bin"), sub));
        assert!(!traversal.is_within(sub, find(&traversal, "a.txt")));
    }
}
