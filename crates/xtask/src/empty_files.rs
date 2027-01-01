//! No tracked file is empty.
//!
//! A commit that cuts a file down to nothing gets past everything else. A scanner finds nothing in
//! it, a linter has nothing to object to, and a formatter is satisfied. A change that emptied the
//! licence would be caught only by somebody reading the diff.
//!
//! There is no list of exceptions. No tracked file is empty today, so the first one that is meant to
//! be is for somebody to decide in review, and not a hole that stands open until then.

use crate::{Failure, repo};
use std::path::Path;

/// Looks at everything in the last commit, from whichever folder it was started in.
///
/// The commit and not the disk, so that restoring a file without committing it does not hide that it
/// is about to land empty.
pub fn run(root: &Path, _arguments: &[String]) -> Result<(), Failure> {
    let listed = repo::git(root, &["ls-tree", "--full-tree", "-r", "-l", "-z", "HEAD"])?;
    let empty = empty(&listed)?;
    if empty.is_empty() {
        println!("empty-files: no tracked file is empty.");
        return Ok(());
    }
    Err(Failure::Found(format!(
        "empty-files: these tracked files are empty:\n  {}\n\
         A file truncated to zero bytes reads as clean to every other gate here.\n\
         Restore the content, or delete the file if it is meant to be gone.",
        empty.join("\n  ")
    )))
}

/// The empty files in what `git ls-tree -r -l -z` prints.
///
/// A record that cannot be read is refused and not passed over: it would be a file that nobody
/// checks any more, with nothing to say so.
pub fn empty(printed: &[u8]) -> Result<Vec<String>, Failure> {
    let mut empty = Vec::new();
    for record in printed.split(|byte| *byte == 0) {
        if record.is_empty() {
            continue;
        }
        let refused = || {
            let record = String::from_utf8_lossy(record);
            Failure::CouldNotRun(format!(
                "git ls-tree printed what it never prints: {record}"
            ))
        };
        // It is `<mode> <type> <object> <size>`, a tab, and the path. The size has spaces before it.
        let record = str::from_utf8(record).map_err(|_| refused())?;
        let (about, path) = record.split_once('\t').ok_or_else(refused)?;
        let about: Vec<_> = about.split_whitespace().collect();
        let [_mode, _type, _object, size] = about.as_slice() else {
            return Err(refused());
        };
        // Another repository inside this one has a dash there. It has no size, and that is not none.
        if *size != "-" && size.parse::<u64>().map_err(|_| refused())? == 0 {
            empty.push(path.to_owned());
        }
    }
    Ok(empty)
}
