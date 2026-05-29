//! Aggregation of file sizes/counts by extension.

mod common;

use common::sample_tree;
use rustdirstat::build_extension_index;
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
