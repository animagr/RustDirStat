use std::fs::{self, FileType};
use std::io;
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
/// A symbolic link or junction is removed itself and counted as one file; whatever it
/// points to is left alone.
///
/// # Errors
/// Returns [`FsOpError::Io`] if reading a directory or removing a file/directory fails.
/// Whatever was removed up to that point stays removed.
pub fn delete_recursive(path: &Path) -> Result<usize, FsOpError> {
    // Not `Path::is_dir`: that follows links, and the contents of a link's target must
    // not be deleted.
    let file_type = fs::symlink_metadata(path)?.file_type();
    if !file_type.is_dir() {
        remove_file_or_link(path, file_type)?;
        return Ok(1);
    }
    let mut count = 0;
    for entry in fs::read_dir(path)? {
        count += delete_recursive(&entry?.path())?;
    }
    fs::remove_dir(path)?;
    Ok(count)
}

/// Removes the file or link at `path`, never what a link points to.
fn remove_file_or_link(path: &Path, file_type: FileType) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileTypeExt;
        // A junction or a link to a directory is a directory entry itself and has to be
        // removed as one.
        if file_type.is_symlink_dir() {
            return fs::remove_dir(path);
        }
    }
    #[cfg(not(windows))]
    let _ = file_type;
    fs::remove_file(path)
}

#[cfg(test)]
mod tests {
    use super::delete_recursive;
    use std::fs;
    use std::path::Path;

    /// Makes `link` a junction (Windows) or symbolic link (elsewhere) to the folder
    /// `target`. Neither needs special rights.
    fn link_folder(target: &Path, link: &Path) {
        #[cfg(windows)]
        {
            let status = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(link)
                .arg(target)
                .stdout(std::process::Stdio::null())
                .status()
                .expect("run mklink");
            assert!(status.success(), "mklink /J failed");
        }
        #[cfg(not(windows))]
        std::os::unix::fs::symlink(target, link).expect("create symlink");
    }

    #[test]
    fn deletes_a_folder_with_everything_in_it() {
        let dir = tempfile::tempdir().expect("temp dir");
        let doomed = dir.path().join("doomed");
        fs::create_dir_all(doomed.join("inner")).expect("create folders");
        fs::write(doomed.join("a.txt"), b"a").expect("write a.txt");
        fs::write(doomed.join("inner").join("b.txt"), b"b").expect("write b.txt");

        assert_eq!(delete_recursive(&doomed).expect("delete"), 2);
        assert!(!doomed.exists());
    }

    #[test]
    fn a_link_to_a_folder_is_removed_without_touching_its_target() {
        let dir = tempfile::tempdir().expect("temp dir");
        let target = dir.path().join("target");
        let doomed = dir.path().join("doomed");
        fs::create_dir(&target).expect("create target");
        fs::create_dir(&doomed).expect("create doomed");
        fs::write(target.join("keep.txt"), b"keep").expect("write keep.txt");
        link_folder(&target, &doomed.join("link"));
        assert!(doomed.join("link").join("keep.txt").exists());

        // The link alone counts as the one thing removed.
        assert_eq!(delete_recursive(&doomed).expect("delete"), 1);

        assert!(!doomed.exists());
        assert!(target.join("keep.txt").exists(), "the target was emptied");
    }
}
