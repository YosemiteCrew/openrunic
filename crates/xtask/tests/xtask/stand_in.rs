//! A program of the test's own in the place of a real one, for what a task sends to the outside.

use crate::support::Repository;
use openrunic_xtask::repo::git;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

/// A folder with a shell script of this name in it, to go first on the path.
pub fn stand_in(name: &str, script: &str) -> Repository {
    stand_ins(&[(name, script)])
}

/// The same with several of them.
pub fn stand_ins(programs: &[(&str, &str)]) -> Repository {
    let mut made = Repository::new();
    for (name, script) in programs {
        made = made.with(name, format!("#!/bin/sh\n{script}\n"));
        let script = made.path().join(name);
        fs::set_permissions(script, fs::Permissions::from_mode(0o755)).unwrap();
    }
    made
}

/// The path with that folder first.
pub fn path_with(stand_ins: &Repository) -> String {
    let path = std::env::var("PATH").unwrap();
    format!("{}:{path}", stand_ins.path().display())
}

/// A path on which there is Git and no other program: the folder where it keeps the parts of itself.
pub fn path_with_git_alone() -> String {
    let folder = git(Path::new("."), &["--exec-path"]).unwrap();
    String::from_utf8(folder).unwrap().trim().to_owned()
}
