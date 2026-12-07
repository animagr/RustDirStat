//! The directory walker against real files in a temporary folder.

use rustdirstat::{scan, ScanError, ScanProgress, Traversal, TreeIndex, WalkOptions};
use std::fs;
use std::path::{Path, PathBuf};

/// Creates this layout under `root` (sizes in bytes):
///
/// ```text
/// a.txt        (10)
/// empty/
/// sub/b.bin    (300)
/// sub/deep/c.txt (4)
/// ```
fn populate(root: &Path) {
    fs::create_dir(root.join("empty")).expect("create empty");
    fs::create_dir_all(root.join("sub").join("deep")).expect("create sub/deep");
    fs::write(root.join("a.txt"), [0u8; 10]).expect("write a.txt");
    fs::write(root.join("sub").join("b.bin"), [0u8; 300]).expect("write b.bin");
    fs::write(root.join("sub").join("deep").join("c.txt"), [0u8; 4]).expect("write c.txt");
}

fn scan_to_tree(root: &Path) -> Traversal {
    let output = scan(
        &WalkOptions::default(),
        &[root.to_path_buf()],
        &ScanProgress::default(),
    )
    .expect("scan succeeds");
    Traversal::from_scan(output.roots)
}

fn node_at(traversal: &Traversal, path: &Path) -> TreeIndex {
    traversal
        .tree
        .node_indices()
        .find(|&node| traversal.path_of(node).as_deref() == Some(path))
        .unwrap_or_else(|| panic!("no node for {}", path.display()))
}

#[test]
fn finds_every_entry_and_sums_sizes_upwards() {
    let dir = tempfile::tempdir().expect("temp dir");
    populate(dir.path());

    let progress = ScanProgress::default();
    let output = scan(
        &WalkOptions::default(),
        &[dir.path().to_path_buf()],
        &progress,
    )
    .expect("scan succeeds");

    // The root itself plus a.txt, empty, sub, b.bin, deep and c.txt.
    assert_eq!(output.stats.entries_traversed, 7);
    assert_eq!(progress.entries(), 7);
    assert_eq!(output.stats.io_errors, 0);
    assert_eq!(output.stats.total_bytes, Some(314));

    let root = &output.roots[0];
    assert_eq!(root.data.name, dir.path());
    assert!(root.data.is_dir);
    assert_eq!(root.data.size, 314);
    assert_eq!(root.data.entry_count, Some(6));
}

#[test]
fn the_tree_gives_every_entry_its_path_size_and_kind() {
    let dir = tempfile::tempdir().expect("temp dir");
    populate(dir.path());
    let traversal = scan_to_tree(dir.path());

    // The nameless root, the scanned folder and the six entries below it.
    assert_eq!(traversal.tree.node_count(), 8);
    assert_eq!(traversal.tree[traversal.root_index].size, 314);

    let sub = &traversal.tree[node_at(&traversal, &dir.path().join("sub"))];
    assert!(sub.is_directory());
    assert_eq!((sub.size, sub.entry_count), (304, Some(3)));

    let empty = &traversal.tree[node_at(&traversal, &dir.path().join("empty"))];
    assert!(empty.is_directory(), "an empty folder is still a folder");
    assert_eq!((empty.size, empty.entry_count), (0, Some(0)));

    let c_path: PathBuf = dir.path().join("sub").join("deep").join("c.txt");
    let c = &traversal.tree[node_at(&traversal, &c_path)];
    assert!(!c.is_directory());
    assert_eq!(c.size, 4);
    assert!(!c.metadata_io_error);
}

#[test]
fn a_missing_root_is_flagged_and_not_fatal() {
    let dir = tempfile::tempdir().expect("temp dir");
    let missing = dir.path().join("does-not-exist");

    let output = scan(
        &WalkOptions::default(),
        std::slice::from_ref(&missing),
        &ScanProgress::default(),
    )
    .expect("an unreadable root is reported, not an error");

    assert_eq!(output.stats.io_errors, 1);
    assert_eq!(output.roots.len(), 1);
    assert_eq!(output.roots[0].data.name, missing);
    assert!(output.roots[0].data.metadata_io_error);
    assert!(output.roots[0].children.is_empty());
}

#[test]
fn a_cancelled_scan_returns_no_result() {
    let dir = tempfile::tempdir().expect("temp dir");
    populate(dir.path());

    let progress = ScanProgress::default();
    progress.cancel();
    let result = scan(
        &WalkOptions::default(),
        &[dir.path().to_path_buf()],
        &progress,
    );

    assert!(matches!(result, Err(ScanError::Cancelled)));
}

#[test]
fn ignored_directories_are_listed_but_not_read() {
    let dir = tempfile::tempdir().expect("temp dir");
    populate(dir.path());
    let mut options = WalkOptions::default();
    options
        .ignore_dirs
        .insert(fs::canonicalize(dir.path().join("sub")).expect("canonical sub"));

    let output = scan(
        &options,
        &[dir.path().to_path_buf()],
        &ScanProgress::default(),
    )
    .expect("scan succeeds");

    // The root, a.txt, empty and sub; nothing below sub.
    assert_eq!(output.stats.entries_traversed, 4);
    assert_eq!(output.stats.total_bytes, Some(10));
}

#[test]
fn a_very_deep_chain_of_folders_is_scanned() {
    // Deep enough to overflow the stack of a walker that calls itself once per level,
    // and no deeper: creating and removing the chain takes time that grows with the
    // square of its length.
    const LEVELS: usize = 400;
    let dir = tempfile::tempdir().expect("temp dir");
    let mut deepest = dir.path().to_path_buf();
    for _ in 0..LEVELS {
        deepest.push("d");
        fs::create_dir(&deepest).expect("create nested folder");
    }
    fs::write(deepest.join("f.txt"), [0u8; 7]).expect("write f.txt");

    let traversal = scan_to_tree(dir.path());

    // The nameless root, the scanned folder, the chain and the file at its end.
    assert_eq!(traversal.tree.node_count(), LEVELS + 3);
    assert_eq!(traversal.tree[traversal.root_index].size, 7);
    let mut last = traversal.root_index;
    while let Some(child) = traversal.children(last).next() {
        last = child;
    }
    assert_eq!(traversal.ancestry(last).len(), LEVELS + 3);
    assert_eq!(traversal.path_of(last), Some(deepest.join("f.txt")));
}

#[test]
fn folders_come_back_complete_whatever_order_they_were_read_in() {
    // Many sibling folders are read by different threads at the same time.
    const FOLDERS: usize = 200;
    let dir = tempfile::tempdir().expect("temp dir");
    for index in 0..FOLDERS {
        let folder = dir.path().join(format!("folder-{index}"));
        fs::create_dir_all(folder.join("inner")).expect("create folders");
        fs::write(folder.join("inner").join("x.dat"), vec![0u8; index]).expect("write x.dat");
    }

    let traversal = scan_to_tree(dir.path());

    for index in 0..FOLDERS {
        let folder = dir.path().join(format!("folder-{index}"));
        let entry = &traversal.tree[node_at(&traversal, &folder)];
        assert_eq!((entry.size, entry.entry_count), (index as u128, Some(2)));
        let file = &traversal.tree[node_at(&traversal, &folder.join("inner").join("x.dat"))];
        assert_eq!(file.size, index as u128);
    }
    let expected_total: usize = (0..FOLDERS).sum();
    assert_eq!(
        traversal.tree[traversal.root_index].size,
        expected_total as u128
    );
}
