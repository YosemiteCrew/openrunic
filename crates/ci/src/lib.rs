//! What the workflows do besides running checks: installing programs, promoting, releasing and publishing.
//!
//! A step of a workflow calls a program and nothing else. Whatever has to be decided, repeated or read out of an answer
//! is decided here, where a test can try it. The checks themselves are in `crates/xtask`.
//!
//! This is made of the standard library alone, because some of the jobs that build it can publish a release or read a
//! secret. What it cannot do by itself it asks a program for that the runner has: `gh`, `docker`, `git`, `cargo`, `curl`,
//! `jq`, `tar` and `sha256sum`. `image` also asks `syft`, which the job installs before. One task is for the build of an
//! image, and asks the `cargo` and the `rustc` that are there.

pub mod from_tag;
pub mod gitleaks;
pub mod image;
pub mod install;
pub mod notices;
pub mod program;
pub mod promotion;
pub mod release;
pub mod results;
pub mod runner;
pub mod traffic;

/// Something that a step of a workflow does.
pub struct Task {
    /// What it is called on the command line.
    pub name: &'static str,
    /// What it is for, in one line.
    pub about: &'static str,
    /// Does it, with the arguments that came after the name.
    pub run: fn(&[String]) -> Result<(), Failure>,
}

/// Every task, in the order they are listed.
pub const TASKS: &[Task] = &[
    Task {
        name: "results",
        about: "Every job that this one waits for has succeeded, or is one that may be left out.",
        run: results::run,
    },
    Task {
        name: "install",
        about: "Installs the programs that are named, each in the version and with the sum that are known here.",
        run: install::run,
    },
    Task {
        name: "gitleaks",
        about: "Looks for secrets in the commits after the first one, up to the second: <from> <to>.",
        run: gitleaks::run,
    },
    Task {
        name: "promotion",
        about: "What is merged into main comes from dev (source) and lacks nothing that main has (drift).",
        run: promotion::run,
    },
    Task {
        name: "release",
        about: "Takes a step of a release: version, crates, notes, tags, publish or start <version>, or passed.",
        run: release::run,
    },
    Task {
        name: "from-tag",
        about: "This run was started from the tag that it is about: <tag>.",
        run: from_tag::run,
    },
    Task {
        name: "image",
        about: "Takes a step to the image of a release: name, sign-in, look, contents, configuration, digest, verify, summary.",
        run: image::run,
    },
    Task {
        name: "traffic",
        about: "Asks how often this repository was cloned and looked at (ask), and keeps the history (keep).",
        run: traffic::run,
    },
    Task {
        name: "notices",
        about: "Writes the licences of everything that is linked into a program: <file> <package>[@<target>]...",
        run: notices::run,
    },
];

/// Why a task did not succeed.
///
/// The two are kept apart because what could not run has not found anything in order, and whoever reads the exit code has
/// to be able to tell.
#[derive(Debug, PartialEq)]
pub enum Failure {
    /// It ran, and this is what is wrong. Exit code 1.
    Found(String),
    /// It could not run. Exit code 2.
    CouldNotRun(String),
}
