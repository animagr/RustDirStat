//! Aggregation of file sizes/counts by extension.

mod common;

use common::{nested_tree, sample_tree};
use rustdirstat::{build_extension_index, ExtensionIndex};
use std::ffi::OsString;

#[test]
fn aggregates_sizes_and_counts_by_extension() {
    let (tree, root) = sample_tree();
    let index = build_extension_index(&tree, root);

    let txt = index
        .by_ext
        .get(&OsString::from("txt"))
        .expect("txt extension present");
    assert_eq!(txt.total_bytes, 150); // a.txt (100) + b.txt (50)
    assert_eq!(txt.file_count, 2);

    let rs = index
        .by_ext
        .get(&OsString::from("rs"))
        .expect("rs extension present");
    assert_eq!(rs.total_bytes, 200);
    assert_eq!(rs.file_count, 1);
}

#[test]
fn ordered_is_sorted_by_total_bytes_descending() {
    let (tree, root) = sample_tree();
    let index = build_extension_index(&tree, root);

    // rs (200 bytes) ranks ahead of txt (150 bytes).
    assert_eq!(
        index.ordered,
        vec![OsString::from("rs"), OsString::from("txt")]
    );
}

#[test]
fn directories_are_not_counted_as_files() {
    let (tree, root) = sample_tree();
    let index = build_extension_index(&tree, root);

    // Only the two leaf extensions; the root directory contributes nothing.
    assert_eq!(index.by_ext.len(), 2);
}

#[test]
fn colors_follow_the_ranking_and_skip_directories() {
    let (tree, root) = sample_tree();
    let index = build_extension_index(&tree, root);
    let palette = [[1, 1, 1], [2, 2, 2]];

    let color_of_name = |name: &str| {
        let node = tree
            .node_indices()
            .find(|&node| tree[node].name.as_os_str() == name)
            .expect("node with that name");
        index.color_of(&tree[node], &palette)
    };
    assert_eq!(color_of_name("c.rs"), Some([1, 1, 1]));
    assert_eq!(color_of_name("a.txt"), Some([2, 2, 2]));
    assert_eq!(index.color_of(&tree[root], &palette), None);

    // Only as many types get a color as the palette has.
    assert_eq!(index.color_of(&tree[root], &[]), None);
    let one_color = [[9, 9, 9]];
    let txt = tree
        .node_indices()
        .find(|&node| tree[node].name.as_os_str() == "a.txt")
        .expect("a.txt");
    assert_eq!(index.color_of(&tree[txt], &one_color), None);
}

#[test]
fn removing_and_adding_a_subtree_matches_a_fresh_index() {
    let (tree, root) = nested_tree();
    let sub = tree
        .neighbors(root)
        .find(|&node| tree[node].is_directory())
        .expect("nested folder");

    let mut index = build_extension_index(&tree, root);
    index.remove_subtree(&tree, sub);
    assert_eq!(index.ordered, vec![OsString::from("iso")]);
    assert!(!index.by_ext.contains_key(&OsString::from("log")));

    index.add_subtree(&tree, sub);
    let fresh: ExtensionIndex = build_extension_index(&tree, root);
    assert_eq!(index.ordered, fresh.ordered);
    let log = &index.by_ext[&OsString::from("log")];
    assert_eq!((log.total_bytes, log.file_count), (400, 2));
}
