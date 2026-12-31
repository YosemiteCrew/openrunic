//! `migration-notes`: points out what a new migration does that a reviewer should look at.
//!
//! A migration that takes something away is sometimes right, so this does not fail for one. What must
//! not happen is that nobody sees it. `lint-migrations` says what each of them does, and writes lines
//! that GitHub shows at their place in the file, where the reviewer is. Of those only the ones about a
//! migration that this branch adds are passed on. Pointed out in every pull request, those that were
//! merged would soon be what nobody looks at. The rest of what it says is a report about all of them,
//! and that is shown as it is.

use crate::migrations::{self, FOLDERS};
use crate::{Failure, repo};
use openrunic_ci::program;
use std::path::Path;
use std::process::Command;

/// What looks at the migrations. It says something about them in any case.
const LINTER: &str = "run --quiet --locked --package openrunic-ops -- lint-migrations --annotate";

/// Compares with a commit, or with `origin/dev` when none is named.
pub fn run(root: &Path, arguments: &[String]) -> Result<(), Failure> {
    let other = migrations::compared_with(arguments)?;
    // One that only moved from one of the folders to the other is not new. One that is merely like
    // another file is, and Git would say of both that they were renamed.
    let range = format!("{other}...HEAD");
    let question = [
        "diff",
        "--name-only",
        "-z",
        "--diff-filter=A",
        "--find-renames=100%",
    ];
    let added = repo::git(root, &[&question[..], &[&range, "--"], &FOLDERS].concat())?;
    let added = String::from_utf8_lossy(&added);
    let added: Vec<_> = added.split('\0').collect();

    let mut cargo = Command::new("cargo");
    let said = program::said(cargo.current_dir(root).args(LINTER.split(' ')))?;
    if said.trim().is_empty() {
        let why = "lint-migrations said nothing, so nobody knows what the migrations do.";
        return Err(Failure::CouldNotRun(why.to_owned()));
    }
    let is_shown = |line: &&str| {
        let about = line.strip_prefix("::warning file=");
        let about = about.and_then(|about| about.split_once(",line="));
        about.is_none_or(|(file, _)| added.contains(&file))
    };
    for line in said.lines().filter(is_shown) {
        println!("{line}");
    }
    Ok(())
}
