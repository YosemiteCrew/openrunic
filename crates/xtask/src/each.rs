//! `each`: runs a program once with every tracked file that fits.
//!
//! The list comes from Git. So a file that is added later is judged without anybody naming it, and one
//! that is not committed is not judged. A program that is given no file finds nothing in it, and
//! finding nothing is what clean looks like. So it is not even started when no file fits.

use crate::{Failure, repo};
use openrunic_ci::program;
use std::path::Path;
use std::process::Command;

/// Every tracked file that fits one of these pathspecs, as a path from the root.
pub(crate) fn fitting(root: &Path, patterns: &[&str]) -> Result<Vec<String>, Failure> {
    let listed = repo::git(root, &[&["ls-files", "-z", "--"], patterns].concat())?;
    let listed = String::from_utf8(listed)
        .map_err(|_| Failure::CouldNotRun("git printed a name that is not UTF-8".to_owned()))?;
    let files = listed.split('\0').filter(|file| !file.is_empty());
    Ok(files.map(str::to_owned).collect())
}

/// The task. It is given pathspecs, `--`, and the program with the arguments that come before the
/// files.
pub fn run(root: &Path, arguments: &[String]) -> Result<(), Failure> {
    let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
    let mut parts = arguments.splitn(2, |argument| *argument == "--");
    let (Some(patterns @ [_, ..]), Some([name, options @ ..])) = (parts.next(), parts.next())
    else {
        let usage = "usage: cargo xtask each <pathspec>... -- <program> [arguments]";
        return Err(Failure::CouldNotRun(usage.to_owned()));
    };
    let mut files = fitting(root, patterns)?;
    if files.is_empty() {
        let patterns = patterns.join(" ");
        return Err(Failure::CouldNotRun(format!(
            "no tracked file fits {patterns}, so {name} would have nothing to look at."
        )));
    }
    for file in &mut files {
        // The program would take it for an option.
        if file.starts_with('-') {
            file.insert_str(0, "./");
        }
    }
    println!("each: {name} looks at {} file(s).", files.len());
    Ok(program::run(
        Command::new(name)
            .current_dir(root)
            .args(options)
            .args(files),
    )?)
}
