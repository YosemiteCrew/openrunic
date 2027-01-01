//! Running every gate, with a `cargo` of the test's own that only writes down what it is asked.

use crate::stand_in::{path_with, stand_in};
use crate::support::{Ran, Repository, xtask};
use openrunic_xtask::verify::STEPS;
use std::fs;

/// Runs the task with a `cargo` that fails for what has these words in it, and gives what came of it
/// and what that `cargo` was asked, each with the settings that matter.
fn verify(fails: &str, database: &str) -> (Ran, Vec<String>) {
    let asked = Repository::new();
    let list = asked.path().join("asked");
    let cargo = stand_in(
        "cargo",
        &format!(
            "printf '%s, %s\\n' \"$*\" \"$RUSTDOCFLAGS\" >> '{}'\n\
             case \"$*\" in *'{fails}'*) exit 101 ;; esac",
            list.display()
        ),
    );
    let path = path_with(&cargo);
    let environment = [("PATH", path.as_str()), ("DATABASE_URL", database)];
    let ran = xtask(asked.path(), &["verify"], &environment);
    let asked = fs::read_to_string(list).unwrap_or_default();
    (ran, asked.lines().map(str::to_owned).collect())
}

/// What `cargo` is asked for these steps.
fn asked_for(steps: &[&str]) -> Vec<String> {
    let words = |step: &&str| step.strip_prefix("cargo ").unwrap_or(step).to_owned();
    let steps = steps.iter().map(words);
    steps.map(|words| words + ", -D warnings").collect()
}

#[test]
fn every_step_is_run_one_after_the_other() {
    let (ran, asked) = verify("nothing fails", "postgres://localhost");
    assert_eq!(asked, asked_for(STEPS));
    assert_eq!((ran.code, ran.err.as_str()), (Some(0), ""));
    let said: Vec<_> = ran.out.lines().filter(|line| !line.is_empty()).collect();
    let [steps @ .., last] = said.as_slice() else {
        panic!("it says nothing");
    };
    let expected: Vec<_> = STEPS.iter().map(|step| format!("verify: {step}")).collect();
    assert_eq!(steps, expected);
    assert!(last.starts_with("verify: everything passed."), "{last}");
}

#[test]
fn it_stops_at_the_first_step_that_does_not_pass() {
    let (ran, asked) = verify("clippy", "postgres://localhost");
    let failed = STEPS
        .iter()
        .position(|step| step.contains("clippy"))
        .unwrap();
    assert_eq!(asked, asked_for(&STEPS[..=failed]));
    assert_eq!(ran.code, Some(1));
    assert_eq!(
        ran.err,
        format!(
            "verify: `{}` did not pass, and nothing after it was run.\n",
            STEPS[failed]
        )
    );
    assert!(!ran.out.contains("everything passed"), "{}", ran.out);
}

/// It would only be missed by the last step, long after everything else has been waited for.
#[test]
fn nothing_is_started_without_a_database() {
    let (ran, asked) = verify("nothing fails", "");
    assert_eq!((ran.code, ran.out.as_str()), (Some(2), ""));
    assert!(
        ran.err
            .starts_with("verify could not run: DATABASE_URL is not set"),
        "{}",
        ran.err
    );
    assert_eq!(asked, Vec::<String>::new());
}
