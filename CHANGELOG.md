# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.0] - 2026-12-07

### Added

- `rustdirstat gui <PATH>` opens the window and starts scanning that folder right away.
  A path that does not exist is reported in the status bar.
- Clicking a treemap tile now scrolls the file tree to the selected item as well as
  opening the folders above it.
- Tests for the directory walker and for in-place tree updates, plus tests that drive the
  whole window without opening one (scan, click a tile, delete, rescan a folder).

### Changed

- Scanning is far faster and no longer freezes the window. Each folder is now read once,
  on several threads, with no extra system calls per file, and the tree is built away
  from the UI thread. A 271,000-entry folder that took about a minute now scans in about
  half a second.
- Sizes are now each file's logical size (what Explorer calls *Size*) instead of its size
  on disk, because the folder listing provides it for free. Compressed, sparse and
  cloud-only files therefore count at their full size.
- Symbolic links, junctions and mount points are listed with a size of zero and are never
  followed.
- The treemap is laid out and shaded on a background thread, and the work no longer grows
  with the square of the number of tiles. The same folder's treemap takes a fraction of a
  second instead of about seven, and the window stays usable meanwhile: after a resize,
  delete or rescan the previous image stays on screen until the new one is ready.
- The file tree only draws the rows in view and keeps its list of rows between frames, so
  expanding a folder with hundreds of thousands of files no longer slows every frame.
- The selection outline is drawn on top of the treemap instead of being painted into the
  image, so selecting an item no longer re-uploads the whole treemap.
- Tile edges now snap to whole pixels and every pixel is shaded once, by the file under
  it. Folders too small to show their files are drawn as one grey tile.
- The file tree starts at the scanned folder, already opened, instead of at a nameless
  row above it.
- Files without an extension are colored like their `(none)` entry in the legend.
- Rescan and delete are disabled in the right-click menu while a folder is being
  rescanned.
- Library API: `BackgroundTraversal` now runs the whole scan on its own thread and hands
  back a finished result, replacing the per-entry `TraversalEvent` stream. New `scan`,
  `ScanProgress`, `ScanOutput`, `ScannedEntry` and `ScanError`; `WalkOptions::sorting` is
  gone and `WalkOptions::apparent_size` now defaults to `true`.

### Removed

- The `jwalk`, `crossbeam-channel` and `num_cpus` dependencies; the walker uses the
  standard library and `rayon`.

### Fixed

- Rescanning a folder no longer nests a copy of the folder inside itself, which also gave
  everything below it a wrong path.
- Empty folders are shown as folders instead of as files.
- Deleting a folder takes all of its entries off the counts of the folders above it, and
  clears the selection if the selected item was inside it.
- File types with the same total size keep the same order and color from one scan to the
  next.
- An opened folder in the file tree shows a downward triangle instead of an empty box.
- *Delete Permanently* on a junction or symbolic link removes the link itself instead of
  deleting everything in the folder it points to.
- The status bar says when the view may be out of date: after a delete that stopped at an
  error part-way, and after a delete confirmed while a folder was being rescanned.

## [0.1.2] - 2026-05-29

### Added

- Integration tests covering the pure-computation layers: squarified layout invariants
  and hit-testing, extension-index aggregation/ordering, and the cushion shader's output
  contract, plus a shared tree fixture under `tests/` (which is no longer git-ignored).

## [0.1.1] - 2026-05-28

### Changed

- Dropped the fixed minimum-supported-Rust-version pin; the project now targets the
  current stable toolchain (the previous `rust-version` claims of 1.75 and 1.82 were
  both below what the code and dependency tree actually require).
- Cleaned up the codebase against `clippy` (let-else, `map_or`, inlined format args,
  `&Path` parameters, doc sections, etc.) and allowed the unavoidable numeric-cast
  lints in the pixel/treemap math; `cargo clippy --all-targets` is now warning-free.
- Enabled the `clippy::all` lint group and added a GitHub Actions CI workflow that runs
  `cargo fmt --check`, `clippy -D warnings`, build, and tests on stable Rust for every
  push and PR, so lint regressions fail the build instead of accumulating.

### Fixed

- Resizing the file tree panel (or the window) no longer freezes the UI. The treemap
  is stretched to fit while you drag and is re-rendered crisply once you release the
  mouse, instead of regenerating on every frame during the drag.
- Selecting a treemap tile no longer lags. The shaded treemap is now cached and the
  selection highlight is overlaid on top, instead of re-shading the whole treemap on
  every click.
- `cargo clippy` now runs again; the lint groups in `Cargo.toml` were given an explicit
  lower priority so their per-lint overrides no longer conflict.
- The treemap is now generated once when a scan completes instead of being repeatedly
  re-shaded on every frame while the scan is still running, which removes the heavy CPU
  use and UI lag during scans. A spinner is shown in the treemap area while scanning.

## [0.1.0] - 2026-04-22

### Added

- Cushion-shaded squarified treemap visualization in the WinDirStat style.
- Fast parallel directory scanning (via jwalk) with live progress while scanning.
- Expandable file tree panel sorted by size.
- Color-coded extension legend showing per-type size and file count.
- Two-way selection sync between the treemap and the file tree.
- Full path of the hovered item shown in the status bar.
- Right-click context menu to move files to the Recycle Bin or delete them permanently,
  with the tree updating in memory afterward (no full rescan).
- Right-click rescan of an individual subfolder without rescanning everything.
- Command-line `scan` subcommand (prints total size and top-N extensions) and `render`
  subcommand (writes a treemap to a PNG).

[unreleased]: https://github.com/animagr/RustDirStat/compare/v0.2.0...HEAD
[0.2.0]: https://github.com/animagr/RustDirStat/compare/v0.1.2...v0.2.0
[0.1.2]: https://github.com/animagr/RustDirStat/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/animagr/RustDirStat/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/animagr/RustDirStat/releases/tag/v0.1.0
