//! The repository a task looks at.

use crate::Failure;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The top of the repository the command was started in.
///
/// Not the one this program was built from: CI runs the base branch's copy of a check over the files
/// of a pull request, so that a pull request cannot change the check it has to pass.
pub fn root() -> Result<PathBuf, Failure> {
    let top = git(Path::new("."), &["rev-parse", "--show-toplevel"])?;
    text(top).map(|path| PathBuf::from(path.trim_end_matches('\n')))
}

/// Runs Git in a folder and gives what it printed.
pub fn git(folder: &Path, arguments: &[&str]) -> Result<Vec<u8>, Failure> {
    let ran = Command::new("git")
        .current_dir(folder)
        .args(arguments)
        .output()
        .map_err(|error| Failure::CouldNotRun(format!("git did not start: {error}")))?;
    if ran.status.success() {
        return Ok(ran.stdout);
    }
    let why = String::from_utf8_lossy(&ran.stderr);
    Err(Failure::CouldNotRun(format!(
        "git {}: {}",
        arguments.join(" "),
        why.trim()
    )))
}

/// Every file Git tracks, as a path from the root, in Git's own order.
pub fn tracked_files(root: &Path) -> Result<Vec<String>, Failure> {
    let listed = text(git(root, &["ls-files", "-z"])?)?;
    Ok(listed
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(str::to_owned)
        .collect())
}

fn text(printed: Vec<u8>) -> Result<String, Failure> {
    String::from_utf8(printed)
        .map_err(|_| Failure::CouldNotRun("git printed a name that is not UTF-8".to_owned()))
}
