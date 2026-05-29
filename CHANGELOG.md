# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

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

[unreleased]: https://github.com/animagr/RustDirStat/compare/v0.1.2...HEAD
[0.1.2]: https://github.com/animagr/RustDirStat/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/animagr/RustDirStat/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/animagr/RustDirStat/releases/tag/v0.1.0
