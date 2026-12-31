//! A program of the test's own in the place of a real one, for what a task sends to the outside.

use crate::support::Repository;
use openrunic_xtask::repo::git;
use std::fs;
use std::path::Path;
use std::process::Command;

/// A folder with a shell script of this name in it, to go first on the path.
pub fn stand_in(name: &str, script: &str) -> Repository {
    stand_ins(&[(name, script)])
}

/// The same with several of them.
pub fn stand_ins(programs: &[(&str, &str)]) -> Repository {
    let made = Repository::new();
    for (name, script) in programs {
        put(made.path(), name, &format!("#!/bin/sh\n{script}\n"));
    }
    made
}

/// Puts a program into a folder.
///
/// Another process writes it. Linux starts none that somebody has open for writing, and what this one has open is also
/// open in whatever another test starts at the same moment.
pub fn put(folder: &Path, name: &str, program: &str) {
    let text = folder.join(format!("{name}.txt"));
    fs::create_dir_all(text.parent().unwrap()).unwrap();
    fs::write(&text, program).unwrap();
    let mut install = Command::new("install");
    install
        .args(["-m", "755"])
        .args([&text, &folder.join(name)]);
    assert!(install.status().unwrap().success(), "{name}");
    fs::remove_file(text).unwrap();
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
