//! Runs a scan on a thread of its own, so the caller only has to poll for the result.

use super::walk::{scan, ScanError, ScanOutput, ScanProgress, WalkOptions};

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;

/// Stack size of the scan thread. A result that nobody is waiting for any more is dropped
/// there, one nested call per folder level, so this is well above the default.
const SCAN_THREAD_STACK_BYTES: usize = 8 * 1024 * 1024;

/// A scan running on its own thread.
///
/// Everything slow happens there, including whatever `finish` does with the result, so the
/// owner only has to poll [`try_finish`](Self::try_finish). Dropping the handle cancels the
/// scan.
#[derive(Debug)]
pub struct BackgroundTraversal<T> {
    progress: Arc<ScanProgress>,
    result_rx: Receiver<Result<T, ScanError>>,
}

impl<T: Send + 'static> BackgroundTraversal<T> {
    /// Starts scanning `roots`. `finish` runs on the scan thread once the scan is done and
    /// turns what was found into the value handed back by this handle.
    ///
    /// # Errors
    /// Returns [`ScanError::Spawn`] if the scan thread cannot be started.
    pub fn start<F>(
        options: &WalkOptions,
        roots: Vec<PathBuf>,
        finish: F,
    ) -> Result<Self, ScanError>
    where
        F: FnOnce(ScanOutput) -> T + Send + 'static,
    {
        let progress = Arc::new(ScanProgress::default());
        let (result_tx, result_rx) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("rustdirstat-scan".to_string())
            .stack_size(SCAN_THREAD_STACK_BYTES)
            .spawn({
                let options = options.clone();
                let progress = Arc::clone(&progress);
                move || {
                    tracing::info!("Scanning {:?}", roots);
                    let result = scan(&options, &roots, &progress).map(finish);
                    // The receiver is gone if the scan was abandoned; nothing to do then.
                    let _ = result_tx.send(result);
                }
            })?;
        Ok(Self {
            progress,
            result_rx,
        })
    }

    /// Live counters of the running scan.
    #[must_use]
    pub fn progress(&self) -> &ScanProgress {
        &self.progress
    }

    /// The scan's result once it is done, `None` while it is still running.
    ///
    /// # Errors
    /// The inner result is an error if the scan failed; see [`scan`].
    #[must_use]
    pub fn try_finish(&self) -> Option<Result<T, ScanError>> {
        match self.result_rx.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(ScanError::Aborted)),
        }
    }

    /// Blocks until the scan is done and returns its result.
    ///
    /// # Errors
    /// Returns an error if the scan failed; see [`scan`].
    pub fn wait(&self) -> Result<T, ScanError> {
        self.result_rx.recv().unwrap_or(Err(ScanError::Aborted))
    }
}

impl<T> Drop for BackgroundTraversal<T> {
    fn drop(&mut self) {
        self.progress.cancel();
    }
}
