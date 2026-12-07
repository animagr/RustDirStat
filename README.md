# RustDirStat

<p align="center">
  <img src="RustDirStat.png" alt="RustDirStat Icon" width="128" height="128">
</p>

<p align="center">
  <strong>A WinDirStat-style disk space analyzer with cushion treemap visualization</strong>
</p>

<p align="center">
  <em>"Shows where all your disk space has gone and helps you clean it up."</em>
</p>

[![Version](https://img.shields.io/github/v/release/animagr/RustDirStat)](https://github.com/animagr/RustDirStat/releases)
[![License](https://img.shields.io/badge/license-GPLv3-green.svg)](LICENSE)
![GitHub last commit](https://img.shields.io/github/last-commit/animagr/RustDirStat/main)
![GitHub commit activity](https://img.shields.io/github/commit-activity/m/animagr/RustDirStat/main)
![GitHub Issues](https://img.shields.io/github/issues/animagr/RustDirStat)

---

**RustDirStat** is a graphical disk usage analyzer for Windows, inspired by [WinDirStat](https://windirstat.net/). It provides a cushion-shaded treemap visualization that makes it easy to see which files and folders are consuming your disk space.

Built in Rust using [egui](https://github.com/emilk/egui) for the GUI and [rayon](https://github.com/rayon-rs/rayon) for fast parallel directory scanning.

## Features

- **Cushion Treemap Visualization** - Beautiful 3D-shaded treemap like classic WinDirStat
- **Fast Parallel Scanning** - Each folder is read once, on several threads, with no extra system calls per file
- **Responsive While Working** - Scanning and treemap drawing run on background threads, so the window never freezes
- **File Tree Panel** - Expandable directory tree sorted by size; stays smooth with hundreds of thousands of rows
- **Extension Legend** - Color-coded file type statistics
- **Interactive Selection** - Click treemap tiles or tree items to select; clicking a tile opens and scrolls the tree to it
- **Hover Path Display** - See full path of hovered items in status bar
- **Delete/Trash Files** - Right-click context menu to move files to trash or delete permanently
- **Rescan Folders** - Right-click to rescan individual subfolders without full rescan
- **In-Memory Updates** - Deletions update the tree instantly without rescanning

## Screenshots

*Coming soon*

## Installation

### Pre-built Binaries

See the [Releases](https://github.com/animagr/rustdirstat/releases) page for pre-built Windows executables.

### Build from Source

Requires a recent stable [Rust](https://rustup.rs/) toolchain.

```bash
# Clone the repository
git clone https://github.com/animagr/rustdirstat.git
cd rustdirstat

# Debug build
cargo build

# Release build (optimized, smaller binary)
cargo build --release
```

The executable will be in `target/release/rustdirstat.exe`.

## Usage

### GUI Mode (Default)

Simply run the executable:

```bash
rustdirstat
```

Or double-click `rustdirstat.exe` in Windows Explorer.

To open the window and scan a folder right away, pass it on the command line:

```bash
rustdirstat gui C:\Users\YourName\Downloads
```

1. Click **Open Folder** to select a directory to scan
2. Wait for the scan to complete
3. Explore the treemap and file tree
4. Right-click items to delete or rescan

### Command Line

```bash
# Scan a directory and print statistics
rustdirstat scan C:\Users\YourName\Downloads

# Scan with top N extensions (default: 20)
rustdirstat scan C:\Users\YourName\Downloads --top 30

# Render a treemap to PNG
rustdirstat render C:\Users\YourName\Downloads -o treemap.png

# Render with custom dimensions
rustdirstat render C:\Users\YourName\Downloads -o treemap.png --width 1920 --height 1080
```

## How Sizes Are Counted

- **Logical size.** Sizes are each file's logical size (what Explorer calls *Size*, not *Size on disk*). Compressed, sparse and cloud-only files count at their full size.
- **Symbolic links, junctions and mount points** are listed with a size of zero and are never followed, so nothing is counted twice.
- **Hard links** are counted once per link.
- **Folders that cannot be read** (for example without permission) are counted as errors in the status bar and shown empty.

## Keyboard Shortcuts

| Key | Action |
|-----|--------|
| Click treemap tile | Select file/folder |
| Click tree item | Select and highlight in treemap |
| Right-click | Context menu (delete, rescan) |

## License

GPL-3.0 License

Copyright (c) 2026 animagr

## Contributing

Contributions are welcome! Please feel free to submit issues and pull requests.
