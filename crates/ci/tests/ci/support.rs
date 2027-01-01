//! A runner of GitHub, as far as a task can see of it.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

/// Where GitHub reads what a step has to say: the variable that names the file, and the file.
const TOLD: [(&str, &str); 4] = [
    ("GITHUB_OUTPUT", "outputs"),
    ("GITHUB_ENV", "variables"),
    ("GITHUB_PATH", "folders"),
    ("GITHUB_STEP_SUMMARY", "summary"),
];

/// What came of a task: its exit code, and what it said on both ways out.
#[derive(Debug, PartialEq)]
pub struct Ran {
    pub code: Option<i32>,
    pub out: String,
    pub err: String,
}

/// A folder of its own, with the programs that stand in for real ones in `programs` and the place a step runs in, `work`.
/// It is gone when the test is over.
pub struct Runner(PathBuf);

impl Runner {
    pub fn new() -> Self {
        static MADE: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "ci-{}-{}",
            std::process::id(),
            MADE.fetch_add(1, Ordering::Relaxed)
        );
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(folder.join("programs")).unwrap();
        fs::create_dir_all(folder.join("work")).unwrap();
        Self(folder.canonicalize().unwrap())
    }

    /// Writes a file. Its path is from the folder of the runner, so one of the step begins with `work/`.
    pub fn with(self, path: &str, contents: impl AsRef<[u8]>) -> Self {
        let file = self.0.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, contents).unwrap();
        self
    }

    /// Puts a shell script in the place of a program. `$here` is the folder of the runner, where a script finds what the
    /// test has written down for it, and where it writes what was asked of it.
    pub fn with_program(self, name: &str, script: &str) -> Self {
        let [text, place] =
            ["programs/{}.txt", "programs/{}"].map(|place| place.replace("{}", name));
        let script = format!("#!/bin/sh\nset -eu\nhere={}\n{script}\n", self.0.display());
        let made = self.with(&text, script);
        // Another process writes the program. Linux starts none that somebody has open for writing, and what this one
        // has open is also open in whatever another test starts at the same moment.
        let mut install = Command::new("install");
        install
            .current_dir(&made.0)
            .args(["-m", "755", &text, &place]);
        assert!(install.status().unwrap().success(), "{name}");
        made
    }

    /// Where it is.
    pub fn path(&self) -> &Path {
        &self.0
    }

    /// What is in a file, or nothing when it is not there.
    pub fn read(&self, path: &str) -> String {
        fs::read_to_string(self.0.join(path)).unwrap_or_default()
    }

    /// Runs a program in the place a step runs in, which has to succeed, and gives what it printed.
    pub fn does(&self, program: &str, arguments: &[&str]) -> String {
        let ran = Command::new(program)
            .current_dir(self.0.join("work"))
            .args(arguments)
            .output()
            .unwrap();
        assert!(
            ran.status.success(),
            "{program} {arguments:?}: {}",
            String::from_utf8_lossy(&ran.stderr)
        );
        String::from_utf8(ran.stdout).unwrap()
    }

    /// Makes the place a step runs in a Git repository of somebody who does not exist.
    pub fn with_git(self) -> Self {
        for arguments in [
            ["init", "--quiet", "--initial-branch=dev"].as_slice(),
            &["config", "user.name", "Testina Patientsson"],
            &["config", "user.email", "testina@example.org"],
            &["config", "commit.gpgsign", "false"],
        ] {
            self.does("git", arguments);
        }
        self
    }

    /// Starts a task as a step does, with these variables set.
    pub fn ci(&self, arguments: &[&str], variables: &[(&str, &str)]) -> Ran {
        let path = std::env::var("PATH").unwrap();
        let mut ci = Command::new(env!("CARGO_BIN_EXE_ci"));
        ci.current_dir(self.0.join("work")).args(arguments);
        // What the runner has that this test runs on says nothing about the one in here.
        for (name, _) in std::env::vars_os() {
            let name = name.to_string_lossy();
            if name.starts_with("GITHUB_") || name.starts_with("GH_") || name.starts_with("RUNNER_")
            {
                ci.env_remove(name.as_ref());
            }
        }
        for (name, file) in TOLD {
            ci.env(name, self.0.join(file));
        }
        let ran = ci
            .env(
                "PATH",
                format!("{}:{path}", self.0.join("programs").display()),
            )
            .env("RUNNER_TEMP", self.0.join("temp"))
            .envs(variables.iter().copied())
            .output()
            .unwrap();
        Ran {
            code: ran.status.code(),
            out: String::from_utf8(ran.stdout).unwrap(),
            err: String::from_utf8(ran.stderr).unwrap(),
        }
    }
}

impl Drop for Runner {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
