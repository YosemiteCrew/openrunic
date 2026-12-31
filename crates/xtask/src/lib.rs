//! The checks and chores this repository runs on itself: from the Git hooks, in CI and by hand.
//!
//! `cargo xtask` lists them and `cargo xtask <name>` runs one. Each is a function here and not a
//! script, so a test can run it over a repository it made up and see what the check catches.

pub mod advisories;
pub mod aikido_coverage;
pub mod blobs;
pub mod chosen_files;
pub mod commit_message;
pub mod compose;
pub mod coverage;
pub mod css;
pub mod curl;
pub mod drill;
pub mod each;
pub mod empty_files;
pub mod exceptions;
mod feature_map;
pub mod fold_traffic;
pub mod forbidden_terms;
pub mod format;
pub mod gallery;
pub mod hooks;
pub mod image_contents;
pub mod images;
pub mod infrastructure;
pub mod migration_notes;
pub mod migrations;
pub mod only_rust;
pub mod packages_listed;
pub mod phi;
pub mod pipelines;
pub mod repo;
pub mod results;
pub mod roadmap;
pub mod safe_path;
pub mod secrets;
pub mod sonar_settings;
pub mod sonar_thresholds;
pub mod staged_files;
pub mod verify;
pub mod version_claims;
pub mod within;
pub mod workflow_audit;

use std::path::Path;

/// One check or chore.
pub struct Task {
    /// What it is called on the command line.
    pub name: &'static str,
    /// What it is for, in one line.
    pub about: &'static str,
    /// Does it in the repository at this path, with the arguments that came after the name.
    pub run: fn(&Path, &[String]) -> Result<(), Failure>,
}

/// Every task, in the order they are listed.
pub const TASKS: &[Task] = &[
    Task {
        name: "advisories",
        about: "Every security advisory this repository names exists.",
        run: advisories::run,
    },
    Task {
        name: "aikido-coverage",
        about: "Aikido has reviewed the head of a pull request: <owner/repo> <sha>.",
        run: aikido_coverage::run,
    },
    Task {
        name: "exceptions",
        about: "Every finding that was accepted is looked at again by its date.",
        run: exceptions::run,
    },
    Task {
        name: "sonar-thresholds",
        about: "Every project meets the bar in docs/quality-gates.md: <commit> <pull request or ''> <project>...",
        run: sonar_thresholds::run,
    },
    Task {
        name: "commit-message",
        about: "A commit, or the title of a pull request, reads `type(scope): subject`.",
        run: commit_message::run,
    },
    Task {
        name: "compose",
        about: "No Compose file leaves a practice's server open: --tracked, or the named ones.",
        run: compose::run,
    },
    Task {
        name: "fold-traffic",
        about: "Writes the last fourteen days of clones and views into the permanent record of them: <folder>.",
        run: fold_traffic::run,
    },
    Task {
        name: "only-rust",
        about: "No file here is a script, and a step of a workflow only calls a program.",
        run: only_rust::run,
    },
    Task {
        name: "results",
        about: "Every job this one waits for has succeeded, except those that --may-be-left-out.",
        run: results::run,
    },
    Task {
        name: "images",
        about: "Names every Dockerfile here, for a job for each of them.",
        run: images::run,
    },
    Task {
        name: "image-contents",
        about: "What is in an image says what our program was built from: <list from syft> <Dockerfile>.",
        run: image_contents::run,
    },
    Task {
        name: "infrastructure",
        about: "Trivy finds nothing in the files that say how this is run, and has read every Dockerfile.",
        run: infrastructure::run,
    },
    Task {
        name: "packages-listed",
        about: "Every package of Cargo.lock is on the list of what this is made of: <SPDX file>.",
        run: packages_listed::run,
    },
    Task {
        name: "sonar-settings",
        about: "What Sonar is told says what is measured and names no program to start.",
        run: sonar_settings::run,
    },
    Task {
        name: "workflow-audit",
        about: "Writes down everything zizmor finds, with what was accepted.",
        run: workflow_audit::run,
    },
    Task {
        name: "migration-notes",
        about: "Points out what a new migration does that a reviewer should look at: [commit to compare with].",
        run: migration_notes::run,
    },
    Task {
        name: "each",
        about: "Runs a program with every tracked file that fits: <pathspec>... -- <program> [arguments].",
        run: each::run,
    },
    Task {
        name: "within",
        about: "Runs a command that may take so many minutes: <minutes> <document> -- <command>.",
        run: within::run,
    },
    Task {
        name: "drill",
        about: "Tries on a runner what an operator does with an installation: <drill>.",
        run: drill::run,
    },
    Task {
        name: "roadmap",
        about: "Makes docs/roadmap.md and docs/feature-map.md. --check says whether they are current.",
        run: roadmap::run,
    },
    Task {
        name: "coverage",
        about: "Every crate has 95% of its lines, functions and regions covered by tests.",
        run: coverage::run,
    },
    Task {
        name: "css",
        about: "Every stylesheet says what its author meant, and takes its colours from the tokens.",
        run: css::run,
    },
    Task {
        name: "empty-files",
        about: "No tracked file is empty.",
        run: empty_files::run,
    },
    Task {
        name: "forbidden-terms",
        about: "No pull request names an external product: secrets, hide, selftest, fetch, collect, scan, scanned.",
        run: forbidden_terms::run,
    },
    Task {
        name: "format",
        about: "Lays out Markdown, YAML, JSON and CSS. --check only says what is not laid out.",
        run: format::run,
    },
    Task {
        name: "gallery",
        about: "Every component of the design system has an example in its gallery.",
        run: gallery::run,
    },
    Task {
        name: "hooks",
        about: "Has Git run the hooks of this repository in this clone, unless you chose others.",
        run: hooks::run,
    },
    Task {
        name: "hook",
        about: "What a Git hook does. The file of the hook starts this: <file> [what Git says].",
        run: hooks::answer,
    },
    Task {
        name: "staged-files",
        about: "What is staged gets formatted, and there is no secret in it.",
        run: staged_files::run,
    },
    Task {
        name: "migrations",
        about: "No migration that was merged has changed, and each is applied: [commit to compare with].",
        run: migrations::run,
    },
    Task {
        name: "pipelines",
        about: "The workflows agree with each other, and `verify` with them.",
        run: pipelines::run,
    },
    Task {
        name: "phi",
        about: "No tracked file holds what looks like the details of a real person.",
        run: phi::run,
    },
    Task {
        name: "secrets",
        about: "No file holds a key, a token or a password: all of them, --tracked, or the named ones.",
        run: secrets::run,
    },
    Task {
        name: "verify",
        about: "Every gate that needs no scanner, browser or internet, the quickest first.",
        run: verify::run,
    },
    Task {
        name: "version-claims",
        about: "No document that GitHub serves from the default branch names a version.",
        run: version_claims::run,
    },
];

/// Why a task did not succeed.
///
/// The two are kept apart because a check that could not run has not found the repository clean, and
/// whoever reads the exit code has to be able to tell.
#[derive(Debug, PartialEq)]
pub enum Failure {
    /// It ran, and this is what is wrong. Exit code 1.
    Found(String),
    /// It could not run. Exit code 2.
    CouldNotRun(String),
}

/// A pattern that does not compile would find nothing, and finding nothing is what clean looks like.
impl From<regex::Error> for Failure {
    fn from(error: regex::Error) -> Self {
        Self::CouldNotRun(error.to_string())
    }
}

/// The same two, from what the publishing jobs use as well.
impl From<openrunic_ci::Failure> for Failure {
    fn from(failure: openrunic_ci::Failure) -> Self {
        match failure {
            openrunic_ci::Failure::Found(what) => Self::Found(what),
            openrunic_ci::Failure::CouldNotRun(why) => Self::CouldNotRun(why),
        }
    }
}
