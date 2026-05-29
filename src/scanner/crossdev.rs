use std::{io, path::Path};

#[cfg(unix)]
pub fn init(path: &Path) -> io::Result<u64> {
    use std::os::unix::fs::MetadataExt;
    path.metadata().map(|m| m.dev())
}

#[cfg(unix)]
pub fn is_same_device(device_id: u64, meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    meta.dev() == device_id
}

#[cfg(not(unix))]
pub fn is_same_device(_device_id: u64, _meta: &std::fs::Metadata) -> bool {
    true
}

// Off Unix this is a no-op stub; it keeps the `io::Result<u64>` signature so callers
// can treat it identically to the Unix implementation that can actually fail.
#[cfg(not(unix))]
#[allow(clippy::unnecessary_wraps)]
pub fn init(_path: &Path) -> io::Result<u64> {
    Ok(0)
}
