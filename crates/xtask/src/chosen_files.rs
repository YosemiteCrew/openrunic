//! The files a check looks at: the ones it is given by name, or every one there is.

use crate::{Failure, repo};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// The paths from the top of the repository of the files that are named, or of every file that is,
/// or could be, part of the next commit.
///
/// A name that leads to no file of the repository is refused, and does not count as one that is in
/// order. So is one behind a link that leads out of it: whoever writes there changes something
/// else.
pub fn chosen_files(root: &Path, named: &[&str]) -> Result<Vec<String>, Failure> {
    if named.is_empty() {
        let every = [
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "-z",
        ];
        let listed = String::from_utf8(repo::git(root, &every)?)
            .map_err(|_| Failure::CouldNotRun("git printed a name that is not UTF-8".into()))?;
        // A file that was deleted and not yet committed is still on the list, and so is a link.
        let is_file =
            |path: &&str| fs::symlink_metadata(root.join(path)).is_ok_and(|about| about.is_file());
        let files: BTreeSet<_> = listed.split_terminator('\0').filter(is_file).collect();
        return Ok(files.into_iter().map(str::to_owned).collect());
    }
    named
        .iter()
        .map(|name| {
            place(root, name).ok_or_else(|| {
                Failure::CouldNotRun(format!(
                    "there is no file {name}, looking from the top of the repository"
                ))
            })
        })
        .collect()
}

/// Where a file that somebody named is in the repository.
fn place(root: &Path, name: &str) -> Option<String> {
    let root = root.canonicalize().ok()?;
    let file = root
        .join(name)
        .canonicalize()
        .ok()
        .filter(|file| file.is_file())?;
    Some(file.strip_prefix(root).ok()?.to_str()?.to_owned())
}
