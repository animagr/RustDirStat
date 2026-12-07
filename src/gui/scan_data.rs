use crate::model::extension_index::ExtensionIndex;
use crate::scanner::Traversal;

/// A finished scan as the window shows it. It is shared with the thread that draws the
/// treemap, which is why it is kept whole behind one `Arc`.
#[derive(Debug, Clone)]
pub(super) struct ScanData {
    pub traversal: Traversal,
    pub ext_index: ExtensionIndex,
}
