//! What the tracked files say, read from Git and not from the disk.
//!
//! A check judges what was committed, so an edit nobody staged cannot make it report a clean tree
//! over something that is about to land. And what Git keeps for a link is the path it points to, so
//! a tracked link never makes a check read a file outside the repository.

use crate::{Failure, repo};
use openrunic_ci::program::feed;
use std::path::Path;
use std::process::Command;

/// A regular file that Git tracks.
#[derive(Clone, Debug, PartialEq)]
pub struct Tracked {
    /// Its path from the root.
    pub path: String,
    /// What Git calls its contents.
    pub object: String,
}

/// Every regular file Git tracks, in Git's own order.
pub fn tracked(root: &Path) -> Result<Vec<Tracked>, Failure> {
    index(&repo::git(root, &["ls-files", "--stage", "-z"])?)
}

/// Reads what `git ls-files --stage -z` prints. Links and submodules are left out, because they are
/// not files to read.
///
/// A record that cannot be read is refused and not passed over: it would be a file that nobody
/// checks any more, with nothing to say so.
pub fn index(printed: &[u8]) -> Result<Vec<Tracked>, Failure> {
    let mut files = Vec::new();
    for record in printed.split(|byte| *byte == 0) {
        if record.is_empty() {
            continue;
        }
        let refused = || {
            let record = String::from_utf8_lossy(record);
            Failure::CouldNotRun(format!(
                "git ls-files printed what it never prints: {record}"
            ))
        };
        // It is `<mode> <object> <stage>`, a tab, and the path.
        let record = str::from_utf8(record).map_err(|_| refused())?;
        let (about, path) = record.split_once('\t').ok_or_else(refused)?;
        let about: Vec<_> = about.split(' ').collect();
        let [mode, object, _stage] = about.as_slice() else {
            return Err(refused());
        };
        match *mode {
            "100644" | "100755" => files.push(Tracked {
                path: path.to_owned(),
                object: (*object).to_owned(),
            }),
            // A link and a submodule.
            "120000" | "160000" => {}
            _ => return Err(refused()),
        }
    }
    Ok(files)
}

/// The text of each of these files, in the order they are given, or nothing for a binary one.
pub fn texts(root: &Path, files: &[Tracked]) -> Result<Vec<Option<String>>, Failure> {
    let mut git = Command::new("git");
    git.current_dir(root).args(["cat-file", "--batch"]);
    let asked: String = files
        .iter()
        .map(|file| format!("{}\n", file.object))
        .collect();
    let printed = feed(&mut git, asked.as_bytes())
        .map_err(|why| Failure::CouldNotRun(format!("git cat-file --batch: {why}")))?;
    batch(&printed, files.len())
}

/// Reads what `git cat-file --batch` prints for that many objects.
///
/// It is that many or nothing. An answer that stops early would leave files unread, and whoever
/// asked could not tell those from the binary ones.
pub fn batch(printed: &[u8], asked: usize) -> Result<Vec<Option<String>>, Failure> {
    let mut texts = Vec::new();
    let mut rest = printed;
    loop {
        // For each there is `<object> blob <size>`, a line break, the contents, and a line break.
        let mut parts = rest.splitn(2, |byte| *byte == b'\n');
        let (Some(header), Some(after)) = (parts.next(), parts.next()) else {
            break;
        };
        let header = String::from_utf8_lossy(header);
        let size = header
            .split_once(" blob ")
            .and_then(|(_, size)| size.parse().ok())
            .ok_or_else(|| {
                Failure::CouldNotRun(format!("git cat-file gave what is not a file: {header}"))
            })?;
        // The size is in bytes, so the contents are counted before they are read as text.
        let Some((contents, after)) = after.split_at_checked(size) else {
            break;
        };
        // A null byte is how Git itself tells a binary file.
        let is_text = !contents.contains(&0);
        texts.push(is_text.then(|| String::from_utf8_lossy(contents).into_owned()));
        rest = after.strip_prefix(b"\n").unwrap_or(after);
    }
    if texts.len() == asked {
        return Ok(texts);
    }
    Err(Failure::CouldNotRun(format!(
        "git cat-file gave {} of {asked} files",
        texts.len()
    )))
}
