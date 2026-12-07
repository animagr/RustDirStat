//! What a scan records about each file and folder.

use std::fmt;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// What is known about one file or directory.
#[derive(Eq, PartialEq, Clone)]
pub struct EntryData {
    /// The entry's file name. A scan root carries the full path it was scanned from.
    pub name: PathBuf,
    /// Size in bytes; for a directory, the total of everything below it.
    pub size: u128,
    /// When the entry was last modified; the Unix epoch if that could not be read.
    pub mtime: SystemTime,
    /// For a directory, how many entries lie below it. `None` for files.
    pub entry_count: Option<u64>,
    /// True if the entry's metadata, or a folder's contents, could not be read.
    pub metadata_io_error: bool,
    /// True for a directory that was read. See [`is_directory`](Self::is_directory).
    pub is_dir: bool,
}

impl EntryData {
    /// True for directories, including ones that were found but not descended into.
    #[must_use]
    pub fn is_directory(&self) -> bool {
        self.is_dir || self.entry_count.is_some()
    }
}

impl Default for EntryData {
    fn default() -> EntryData {
        EntryData {
            name: PathBuf::default(),
            size: u128::default(),
            mtime: UNIX_EPOCH,
            entry_count: None,
            metadata_io_error: bool::default(),
            is_dir: false,
        }
    }
}

// Debug intentionally omits `mtime` and `is_dir` to keep output concise.
#[allow(clippy::missing_fields_in_debug)]
impl fmt::Debug for EntryData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EntryData")
            .field("name", &self.name)
            .field("size", &self.size)
            .field("entry_count", &self.entry_count)
            .field("metadata_io_error", &self.metadata_io_error)
            .finish()
    }
}

/// One scanned entry together with everything found below it.
///
/// This is what a scan produces before it is turned into a [`Tree`](super::Tree): worker
/// threads can each build their own part without sharing anything.
#[derive(Debug, Clone, Default)]
pub struct ScannedEntry {
    /// The entry itself.
    pub data: EntryData,
    /// What lies directly in it, if it is a directory.
    pub children: Vec<ScannedEntry>,
}

impl ScannedEntry {
    /// An entry with nothing below it.
    #[must_use]
    pub fn leaf(data: EntryData) -> Self {
        Self {
            data,
            children: Vec::new(),
        }
    }

    /// Number of entries in this subtree, counting this one.
    #[must_use]
    pub fn subtree_len(&self) -> u64 {
        1 + self.data.entry_count.unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::EntryData;

    #[test]
    fn size_of_entry_data() {
        assert!(
            std::mem::size_of::<EntryData>() <= 80,
            "EntryData size ({}) should not exceed 80 bytes",
            std::mem::size_of::<EntryData>()
        );
    }
}
