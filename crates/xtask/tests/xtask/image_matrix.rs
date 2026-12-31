//! Which images there is a job for in the workflow that scans them.

use crate::support::{Ran, Repository, xtask};
use std::fs;

/// Runs the task in a folder below the root, and gives what it said and what the workflow makes its jobs from.
fn images(made: &Repository) -> (Ran, Option<String>) {
    let (below, output) = (made.path().join("docs"), made.path().join("output"));
    fs::create_dir_all(&below).unwrap();
    let environment = [("GITHUB_OUTPUT", output.to_str().unwrap())];
    let ran = xtask(&below, &["images"], &environment);
    (ran, fs::read_to_string(output).ok())
}

#[test]
fn there_is_a_job_for_every_dockerfile() {
    let made = Repository::new()
        .with("Dockerfile", "")
        .with("crates/api/Dockerfile", "")
        .with("ops/Dockerfile.Backup", "")
        .with("ops/restore.Dockerfile", "")
        // What Docker leaves out when it builds one of them, and what somebody has written about them.
        .with("ops/Dockerfile.Backup.dockerignore", "")
        .with("docs/Dockerfiles.md", "");
    // Git does not have this one.
    fs::write(made.path().join("crates/api/Dockerfile.mine"), "").unwrap();
    let jobs = concat!(
        r#"[{"dockerfile":"Dockerfile","name":"dockerfile"},"#,
        r#"{"dockerfile":"crates/api/Dockerfile","name":"crates-api-dockerfile"},"#,
        r#"{"dockerfile":"ops/Dockerfile.Backup","name":"ops-dockerfile-backup"},"#,
        r#"{"dockerfile":"ops/restore.Dockerfile","name":"ops-restore-dockerfile"}]"#
    );
    let ran = Ran {
        code: Some(0),
        out: format!("{jobs}\n"),
        err: String::new(),
    };
    assert_eq!(images(&made), (ran, Some(format!("images={jobs}\n"))));
}

/// A workflow without a job in it is green.
#[test]
fn no_dockerfile_at_all_is_an_error_and_not_an_empty_list() {
    let made = Repository::new().with("docs/Dockerfiles.md", "");
    let why = "Git tracks no Dockerfile. There are some, so this did not look in the right place.";
    let ran = Ran {
        code: Some(2),
        out: String::new(),
        err: format!("images could not run: {why}\n"),
    };
    assert_eq!(images(&made), (ran, None));
}

#[test]
fn a_git_that_fails_is_not_one_that_tracks_no_dockerfile() {
    let made = Repository::new().with("Dockerfile", "");
    fs::write(made.path().join(".git/index"), "no index").unwrap();
    let (ran, output) = images(&made);
    assert_eq!((ran.code, output), (Some(2), None));
    let begin = "images could not run: git ls-files -z: ";
    assert!(ran.err.starts_with(begin), "{ran:?}");
}

#[test]
fn a_list_that_does_not_reach_the_workflow_is_an_error() {
    let made = Repository::new().with("Dockerfile", "");
    let ran = xtask(made.path(), &["images"], &[("GITHUB_OUTPUT", "")]);
    assert_eq!(ran.code, Some(2));
    assert_eq!(ran.err, "images could not run: GITHUB_OUTPUT is not set.\n");
}
