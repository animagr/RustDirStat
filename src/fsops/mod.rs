use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum FsOpError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Trash error: {0}")]
    Trash(#[from] trash::Error),
}

/// Moves `path` to the OS trash/recycle bin.
///
/// # Errors
/// Returns [`FsOpError::Trash`] if the platform trash operation fails.
pub fn trash_path(path: &Path) -> Result<(), FsOpError> {
    trash::delete(path)?;
    Ok(())
}

/// Permanently deletes `path`, recursing into directories, and returns the number of
/// files removed.
///
/// # Errors
/// Returns [`FsOpError::Io`] if reading a directory or removing a file/directory fails.
pub fn delete_recursive(path: &Path) -> Result<usize, FsOpError> {
    let mut count = 0;
    if path.is_dir() {
        for entry in std::fs::read_dir(path)? {
            let entry = entry?;
            count += delete_recursive(&entry.path())?;
        }
        std::fs::remove_dir(path)?;
    } else {
        std::fs::remove_file(path)?;
        count = 1;
    }
    Ok(count)
}
