//! Parallel directory walker built on `std::fs::read_dir` and rayon.
//!
//! On Windows, `DirEntry::metadata` reuses what the directory listing already returned, so
//! reading a folder costs one enumeration and no system calls per file.
//!
//! Every folder is read by a task of its own that hands its subfolders on as new tasks
//! and never waits for them, so the depth of the folders does not show up on any stack.
//! The tasks only record what they listed; the nested result is put together at the end.

use super::crossdev;
use super::entry::{EntryData, ScannedEntry};
use super::inodefilter::InodeFilter;

use filesize::PathExt;
use thiserror::Error;

use std::collections::BTreeSet;
use std::fmt;
use std::fs::{self, DirEntry, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

const BYTES_PER_KB: f64 = 1000.0;
const BYTES_PER_KIB: f64 = 1024.0;
const BYTES_PER_MB: f64 = 1_000_000.0;
const BYTES_PER_MIB: f64 = 1_048_576.0;
const BYTES_PER_GB: f64 = 1_000_000_000.0;
const BYTES_PER_GIB: f64 = 1_073_741_824.0;
const BYTES_PER_TB: f64 = 1_000_000_000_000.0;
const BYTES_PER_TIB: f64 = 1_099_511_627_776.0;

#[derive(Debug, Clone, Copy)]
pub enum ByteFormat {
    Metric,
    Binary,
    Bytes,
    GB,
    GiB,
    MB,
    MiB,
}

impl ByteFormat {
    #[must_use]
    pub fn display(self, bytes: u128) -> impl fmt::Display {
        ByteFormatDisplay {
            format: self,
            bytes,
        }
    }
}

struct ByteFormatDisplay {
    format: ByteFormat,
    bytes: u128,
}

impl fmt::Display for ByteFormatDisplay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> Result<(), fmt::Error> {
        use ByteFormat::{Binary, Bytes, GiB, Metric, MiB, GB, MB};
        let bytes = self.bytes as f64;

        match self.format {
            Bytes => write!(f, "{} B", self.bytes),
            GB => write!(f, "{:.2} GB", bytes / BYTES_PER_GB),
            GiB => write!(f, "{:.2} GiB", bytes / BYTES_PER_GIB),
            MB => write!(f, "{:.2} MB", bytes / BYTES_PER_MB),
            MiB => write!(f, "{:.2} MiB", bytes / BYTES_PER_MIB),
            Metric => format_auto(f, bytes, false),
            Binary => format_auto(f, bytes, true),
        }
    }
}

fn format_auto(f: &mut fmt::Formatter<'_>, bytes: f64, binary: bool) -> fmt::Result {
    let (divisors, units): (&[f64], &[&str]) = if binary {
        (
            &[
                BYTES_PER_TIB,
                BYTES_PER_GIB,
                BYTES_PER_MIB,
                BYTES_PER_KIB,
                1.0,
            ],
            &["TiB", "GiB", "MiB", "KiB", "B"],
        )
    } else {
        (
            &[BYTES_PER_TB, BYTES_PER_GB, BYTES_PER_MB, BYTES_PER_KB, 1.0],
            &["TB", "GB", "MB", "KB", "B"],
        )
    };

    for (divisor, unit) in divisors.iter().zip(units.iter()) {
        if bytes >= *divisor {
            return write!(f, "{:.2} {}", bytes / divisor, unit);
        }
    }
    write!(f, "{bytes:.0} B")
}

/// How a scan walks and what it counts.
#[derive(Debug, Clone)]
pub struct WalkOptions {
    /// Number of worker threads; `0` lets rayon choose.
    pub threads: usize,
    /// Count a hard-linked file once per link instead of once in total (Unix only; on
    /// Windows every link is always counted).
    pub count_hard_links: bool,
    /// Report each file's logical size, which the directory listing provides for free.
    /// When `false`, the size on disk is queried for every file, which is far slower.
    pub apparent_size: bool,
    /// Descend into directories that live on another filesystem (Unix only).
    pub cross_filesystems: bool,
    /// Directories (canonical paths) that are listed but not descended into.
    pub ignore_dirs: BTreeSet<PathBuf>,
}

impl Default for WalkOptions {
    fn default() -> Self {
        Self {
            threads: std::thread::available_parallelism().map_or(0, std::num::NonZero::get),
            count_hard_links: false,
            apparent_size: true,
            cross_filesystems: false,
            ignore_dirs: BTreeSet::new(),
        }
    }
}

/// Totals of a finished scan.
#[derive(Debug, Clone, Copy)]
pub struct TraversalStats {
    /// Entries found, the scanned roots included.
    pub entries_traversed: u64,
    /// When the scan started.
    pub start: Instant,
    /// How long the scan took; `None` while it is not finished.
    pub elapsed: Option<Duration>,
    /// Entries and folders that could not be read.
    pub io_errors: u64,
    /// Total size of all the roots; `None` while the scan is not finished.
    pub total_bytes: Option<u128>,
}

impl Default for TraversalStats {
    fn default() -> Self {
        Self {
            entries_traversed: 0,
            start: Instant::now(),
            elapsed: None,
            io_errors: 0,
            total_bytes: None,
        }
    }
}

/// Live counters of a running scan, shared between its worker threads and whoever watches
/// it. Also carries the request to cancel. Use a fresh one for every scan.
#[derive(Debug, Default)]
pub struct ScanProgress {
    entries: AtomicU64,
    io_errors: AtomicU64,
    cancelled: AtomicBool,
}

impl ScanProgress {
    /// Entries found so far.
    #[must_use]
    pub fn entries(&self) -> u64 {
        self.entries.load(Ordering::Relaxed)
    }

    /// Entries or folders that could not be read so far.
    #[must_use]
    pub fn io_errors(&self) -> u64 {
        self.io_errors.load(Ordering::Relaxed)
    }

    /// Asks the scan to stop. It returns [`ScanError::Cancelled`] soon after.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    /// True once [`cancel`](Self::cancel) was called.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    fn add_entries(&self, count: usize) {
        self.entries.fetch_add(count as u64, Ordering::Relaxed);
    }

    fn add_error(&self) {
        self.io_errors.fetch_add(1, Ordering::Relaxed);
    }
}

/// Why a scan produced no result.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum ScanError {
    /// The scan was asked to stop before it was done.
    #[error("the scan was cancelled")]
    Cancelled,
    /// The pool of worker threads could not be built.
    #[error("could not start the scan's worker threads: {0}")]
    ThreadPool(#[from] rayon::ThreadPoolBuildError),
    /// The thread of a background scan could not be started.
    #[error("could not start the scan thread: {0}")]
    Spawn(#[from] io::Error),
    /// The thread of a background scan ended without handing over a result.
    #[error("the scan thread stopped unexpectedly")]
    Aborted,
}

/// Everything a finished scan found.
#[derive(Debug)]
pub struct ScanOutput {
    /// One entry per scanned root, in the order the roots were given. Each is named with
    /// the full path it was scanned from.
    pub roots: Vec<ScannedEntry>,
    /// Totals over all the roots.
    pub stats: TraversalStats,
}

/// Scans `roots` in parallel and returns what was found. Blocks until the scan is done.
///
/// Symbolic links, junctions and mount points are listed with a size of zero and never
/// followed, except for a root that is itself one.
///
/// # Errors
/// Returns [`ScanError::ThreadPool`] if the worker threads cannot be started and
/// [`ScanError::Cancelled`] if `progress` was cancelled before the scan finished. Folders
/// and files that cannot be read are not errors: they are counted in the stats and flagged
/// on their entry.
pub fn scan(
    options: &WalkOptions,
    roots: &[PathBuf],
    progress: &ScanProgress,
) -> Result<ScanOutput, ScanError> {
    let start = Instant::now();
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(options.threads)
        .thread_name(|idx| format!("rustdirstat-walk-{idx}"))
        .build()?;
    let walker = Walker {
        options,
        progress,
        seen_links: Mutex::new(InodeFilter::default()),
        directories: Mutex::new(Vec::new()),
    };

    // Returns once every folder has been read: a scope waits for all the tasks started in
    // it, including the ones they start in turn.
    let mut scanned: Vec<Option<ScannedEntry>> = pool.scope(|scope| {
        roots
            .iter()
            .enumerate()
            .map(|(position, root)| walker.scan_root(scope, position, root))
            .collect()
    });
    if progress.is_cancelled() {
        return Err(ScanError::Cancelled);
    }
    let directories = walker
        .directories
        .into_inner()
        .unwrap_or_else(PoisonError::into_inner);
    assemble(directories, &mut scanned);
    let scanned: Vec<ScannedEntry> = scanned.into_iter().flatten().collect();

    let total_bytes = scanned.iter().map(|entry| entry.data.size).sum();
    Ok(ScanOutput {
        roots: scanned,
        stats: TraversalStats {
            entries_traversed: progress.entries(),
            start,
            elapsed: Some(start.elapsed()),
            io_errors: progress.io_errors(),
            total_bytes: Some(total_bytes),
        },
    })
}

/// What reading one directory entry led to.
enum Found {
    /// A file, a link, or a directory that is not descended into.
    Leaf(EntryData),
    /// A directory whose contents, at the given path, are still to be read.
    Directory(EntryData, PathBuf),
}

/// Where a directory's finished entry belongs.
#[derive(Debug, Clone, Copy)]
enum Owner {
    /// It is a scan root, at this position among the roots.
    Root(usize),
    /// It lies in the directory with this index in [`Walker::directories`].
    Directory(usize),
}

/// A directory while the scan is running.
#[derive(Debug)]
struct DirRecord {
    owner: Owner,
    data: EntryData,
    /// What the listing held, apart from the directories that get a record of their own.
    /// Those are added behind it when the result is put together.
    children: Vec<ScannedEntry>,
}

impl DirRecord {
    fn new(owner: Owner, data: EntryData) -> Self {
        Self {
            owner,
            data,
            children: Vec::new(),
        }
    }
}

struct Walker<'a> {
    options: &'a WalkOptions,
    progress: &'a ScanProgress,
    seen_links: Mutex<InodeFilter>,
    /// Every directory that is read, in the order they were found: each comes after the
    /// directory it lies in.
    directories: Mutex<Vec<DirRecord>>,
}

impl Walker<'_> {
    /// Looks at the root at `position` among the roots. Returns its entry, or `None` for
    /// a directory: that gets a record and a task that reads it.
    fn scan_root<'scope>(
        &'scope self,
        scope: &rayon::Scope<'scope>,
        position: usize,
        root: &Path,
    ) -> Option<ScannedEntry> {
        self.progress.add_entries(1);
        let mut data = EntryData {
            name: root.to_path_buf(),
            ..EntryData::default()
        };
        // Unlike entries found while walking, a root that is a link is followed: it is what
        // the user asked to see.
        let metadata = fs::metadata(root);
        self.note_metadata(&mut data, &metadata);
        let Ok(metadata) = metadata else {
            return Some(ScannedEntry::leaf(data));
        };
        if !metadata.is_dir() {
            data.size = self.file_size(root, &metadata, &mut data);
            return Some(ScannedEntry::leaf(data));
        }
        data.is_dir = true;
        data.entry_count = Some(0);
        let Ok(device) = crossdev::init(root) else {
            self.flag_error(&mut data);
            return Some(ScannedEntry::leaf(data));
        };

        let index = {
            let mut directories = self.lock_directories();
            directories.push(DirRecord::new(Owner::Root(position), data));
            directories.len() - 1
        };
        let path = root.to_path_buf();
        scope.spawn(move |scope| self.read_directory(scope, index, &path, device));
        None
    }

    /// Reads the directory at `path`, which has the record at `index`, and starts a task
    /// for each directory in it.
    fn read_directory<'scope>(
        &'scope self,
        scope: &rayon::Scope<'scope>,
        index: usize,
        path: &Path,
        device: u64,
    ) {
        if self.progress.is_cancelled() {
            return;
        }
        let (children, subdirs) = match self.list(path, device) {
            Ok(listing) => listing,
            Err(err) => {
                tracing::debug!(path = %path.display(), error = %err, "could not read directory");
                if let Some(record) = self.lock_directories().get_mut(index) {
                    self.flag_error(&mut record.data);
                }
                return;
            }
        };
        self.progress.add_entries(children.len() + subdirs.len());

        let (records, paths): (Vec<DirRecord>, Vec<PathBuf>) = subdirs
            .into_iter()
            .map(|(data, subdir)| (DirRecord::new(Owner::Directory(index), data), subdir))
            .unzip();
        let first_index = {
            let mut directories = self.lock_directories();
            if let Some(record) = directories.get_mut(index) {
                record.children = children;
            }
            let first_index = directories.len();
            directories.extend(records);
            first_index
        };
        for (offset, subdir) in paths.into_iter().enumerate() {
            scope.spawn(move |scope| {
                self.read_directory(scope, first_index + offset, &subdir, device);
            });
        }
    }

    /// Lists the directory at `path`: the entries that are complete as they are, and the
    /// directories still to be read. The listing is finished and its handle closed before
    /// anything below is opened, so open handles do not pile up along the way down.
    fn list(&self, path: &Path, device: u64) -> io::Result<Listing> {
        let mut children = Vec::new();
        let mut subdirs = Vec::new();
        for entry in fs::read_dir(path)? {
            let Ok(entry) = entry else {
                self.progress.add_error();
                continue;
            };
            match self.examine(&entry, device) {
                Found::Leaf(data) => children.push(ScannedEntry::leaf(data)),
                Found::Directory(data, subdir) => subdirs.push((data, subdir)),
            }
        }
        Ok((children, subdirs))
    }

    fn lock_directories(&self) -> MutexGuard<'_, Vec<DirRecord>> {
        // A task that panicked while holding the lock left the list usable: every change
        // to it is a single push, extend or assignment.
        self.directories
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn examine(&self, entry: &DirEntry, device: u64) -> Found {
        let mut data = EntryData {
            name: PathBuf::from(entry.file_name()),
            ..EntryData::default()
        };
        let Ok(file_type) = entry.file_type() else {
            self.flag_error(&mut data);
            return Found::Leaf(data);
        };
        let metadata = entry.metadata();
        self.note_metadata(&mut data, &metadata);

        if file_type.is_symlink() {
            // On Windows this covers junctions and mount points too. Following them would
            // count files twice or loop, so they stay zero-size entries.
            return Found::Leaf(data);
        }
        if file_type.is_dir() {
            data.is_dir = true;
            data.entry_count = Some(0);
            let path = entry.path();
            return if self.should_descend(&path, metadata.as_ref().ok(), device) {
                Found::Directory(data, path)
            } else {
                Found::Leaf(data)
            };
        }
        if let Ok(metadata) = &metadata {
            if self.options.count_hard_links || self.is_first_link(metadata) {
                data.size = if self.options.apparent_size {
                    u128::from(metadata.len())
                } else {
                    self.file_size(&entry.path(), metadata, &mut data)
                };
            }
        }
        Found::Leaf(data)
    }

    /// Copies what `metadata` says into `data`, or flags the entry if it could not be read.
    fn note_metadata(&self, data: &mut EntryData, metadata: &io::Result<Metadata>) {
        match metadata.as_ref().map(Metadata::modified) {
            Ok(Ok(modified)) => data.mtime = modified,
            Ok(Err(_)) | Err(_) => self.flag_error(data),
        }
    }

    fn flag_error(&self, data: &mut EntryData) {
        self.progress.add_error();
        data.metadata_io_error = true;
    }

    fn file_size(&self, path: &Path, metadata: &Metadata, data: &mut EntryData) -> u128 {
        if self.options.apparent_size {
            return u128::from(metadata.len());
        }
        let Ok(size) = path.size_on_disk_fast(metadata) else {
            self.flag_error(data);
            return 0;
        };
        u128::from(size)
    }

    /// False for the second and later links to a file that has several hard links.
    fn is_first_link(&self, metadata: &Metadata) -> bool {
        if cfg!(not(unix)) {
            // Links cannot be told apart here, and the shared filter would only make the
            // worker threads wait for each other.
            return true;
        }
        self.seen_links
            .lock()
            .map_or(true, |mut seen| seen.add(metadata))
    }

    fn should_descend(&self, path: &Path, metadata: Option<&Metadata>, device: u64) -> bool {
        let same_filesystem = self.options.cross_filesystems
            || metadata.is_none_or(|metadata| crossdev::is_same_device(device, metadata));
        same_filesystem && !ignore_directory(path, &self.options.ignore_dirs)
    }
}

#[derive(Debug, Default)]
pub struct WalkResult {
    pub num_errors: u64,
}

impl WalkResult {
    #[must_use]
    pub fn to_exit_code(&self) -> i32 {
        i32::from(self.num_errors > 0)
    }
}

/// The entries of one directory that need no further reading, and its directories that do.
type Listing = (Vec<ScannedEntry>, Vec<(EntryData, PathBuf)>);

/// Puts every directory's finished entry where it belongs: into the directory it lies in,
/// or into `roots` at its position.
///
/// A directory always comes after the one it lies in, so going through them backwards
/// meets each one after everything below it is complete.
fn assemble(mut directories: Vec<DirRecord>, roots: &mut [Option<ScannedEntry>]) {
    while let Some(record) = directories.pop() {
        let DirRecord {
            owner,
            mut data,
            children,
        } = record;

        data.is_dir = true;
        data.size = children.iter().map(|child| child.data.size).sum();
        data.entry_count = Some(children.iter().map(ScannedEntry::subtree_len).sum());
        let entry = ScannedEntry { data, children };
        match owner {
            Owner::Root(position) => {
                if let Some(slot) = roots.get_mut(position) {
                    *slot = Some(entry);
                }
            }
            Owner::Directory(parent) => {
                if let Some(parent) = directories.get_mut(parent) {
                    parent.children.push(entry);
                }
            }
        }
    }
}

fn ignore_directory(path: &Path, ignore_dirs: &BTreeSet<PathBuf>) -> bool {
    if ignore_dirs.is_empty() {
        return false;
    }
    match fs::canonicalize(path) {
        Ok(canonical) => ignore_dirs.contains(&canonical),
        Err(_) => false,
    }
}
