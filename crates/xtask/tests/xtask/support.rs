//! A repository to try a check on.

use openrunic_xtask::repo::git;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

/// A Git repository in a folder of its own, removed when the test is over.
pub struct Repository(PathBuf);

impl Repository {
    /// An empty one.
    pub fn new() -> Self {
        static MADE: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "xtask-{}-{}",
            std::process::id(),
            MADE.fetch_add(1, Ordering::Relaxed)
        );
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).unwrap();
        let made = Self(folder.canonicalize().unwrap());
        git(&made.0, &["init", "--quiet", "--initial-branch=dev"]).unwrap();
        git(&made.0, &["config", "user.name", "Testina Patientsson"]).unwrap();
        git(&made.0, &["config", "user.email", "testina@example.org"]).unwrap();
        git(&made.0, &["config", "commit.gpgsign", "false"]).unwrap();
        made
    }

    /// Writes a file and has Git track it.
    pub fn with(self, path: &str, contents: impl AsRef<[u8]>) -> Self {
        let file = self.0.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, contents).unwrap();
        git(&self.0, &["add", "--force", "--", path]).unwrap();
        self
    }

    /// Commits what is tracked.
    pub fn committed(self) -> Self {
        git(&self.0, &["commit", "--quiet", "--message=A commit"]).unwrap();
        self
    }

    /// Where it is.
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Repository {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// What came of starting the program: its exit code, what it answered, and what it complained about.
#[derive(Debug, PartialEq)]
pub struct Ran {
    pub code: Option<i32>,
    pub out: String,
    pub err: String,
}

/// Starts the program in this folder with these variables set, for what shows only from the outside.
pub fn xtask(folder: &Path, arguments: &[&str], environment: &[(&str, &str)]) -> Ran {
    let ran = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .current_dir(folder)
        .args(arguments)
        .envs(environment.iter().copied())
        .output()
        .unwrap();
    Ran {
        code: ran.status.code(),
        out: String::from_utf8(ran.stdout).unwrap(),
        err: String::from_utf8(ran.stderr).unwrap(),
    }
}
