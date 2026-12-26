//! Keeping a path inside a folder.

use std::path::{Component, Path, PathBuf, absolute};

/// This path as it reads from a folder, or nothing when it leads out of that folder.
///
/// Whoever gets nothing was handed a path that is not theirs to open. It is worked out from the words
/// alone, so it can be asked before anything on the disk is touched, and for the same reason it does
/// not see where a link leads.
pub fn resolve_within(folder: &Path, path: impl AsRef<Path>) -> Option<PathBuf> {
    let folder = plain(&absolute(folder).ok()?);
    let path = plain(&folder.join(path));
    // This compares whole names. Compared letter by letter, `apps/api-generated` would be in `apps/api`.
    path.starts_with(&folder).then_some(path)
}

/// The path with every `..` worked out.
fn plain(path: &Path) -> PathBuf {
    let mut plain = PathBuf::new();
    for part in path.components() {
        if part == Component::ParentDir {
            plain.pop();
        } else {
            plain.push(part);
        }
    }
    plain
}
