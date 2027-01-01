//! A command that may take only so long: what is said about it, and when it fails.

use crate::stand_in::{path_with, stand_in};
use crate::support::{Ran, Repository, xtask};
use std::fs;

/// Starts `within` as a step does, with this script in the place of cargo. Gives what came of it, and what is on the
/// page of the run.
fn within(arguments: &[&str], cargo: &str) -> (Ran, String) {
    let programs = stand_in("cargo", cargo);
    let page = programs.path().join("page");
    let ran = with_page(&programs, arguments, page.to_str().unwrap());
    (ran, fs::read_to_string(page).unwrap_or_default())
}

/// Does the same with the page of the run in this place.
fn with_page(programs: &Repository, arguments: &[&str], page: &str) -> Ran {
    let path = path_with(programs);
    let variables = [("PATH", path.as_str()), ("GITHUB_STEP_SUMMARY", page)];
    let arguments = [&["within"], arguments].concat();
    xtask(programs.path(), &arguments, &variables)
}

#[test]
fn a_command_says_all_it_has_to_say_and_how_long_it_took() {
    let arguments = ["30", "docs/ops-runbook.md", "--", "cargo", "ops", "setup"];
    let (ran, page) = within(
        &arguments,
        "sleep 1; echo \"done: $*\"; echo 'a warning' >&2",
    );
    let seconds: u64 = page
        .strip_prefix("`cargo ops setup` took ")
        .and_then(|page| page.strip_suffix(" s. The budget is 1800 s.\n"))
        .unwrap()
        .parse()
        .unwrap();
    assert!((1..600).contains(&seconds), "{page}");
    let out = format!("done: ops setup\n{page}");
    let err = "a warning\n".to_owned();
    assert_eq!(
        ran,
        Ran {
            code: Some(0),
            out,
            err
        }
    );
}

#[test]
fn a_command_that_took_longer_is_an_error_that_names_the_document() {
    let arguments = ["0", "docs/self-hosting.md", "--", "cargo", "ops"];
    let (ran, page) = within(&arguments, "");
    let why = "`cargo ops` took longer than the 0 minutes in docs/self-hosting.md.\n";
    assert_eq!((ran.code, ran.err.as_str()), (Some(1), why), "{}", ran.out);
    assert_eq!(ran.out, format!("{page}::error::{why}"));
    assert!(page.starts_with("`cargo ops` took "), "{page}");
}

/// Nothing is said about how long it took, whatever the budget is.
#[test]
fn a_command_that_fails_is_no_matter_of_time() {
    for minutes in ["0", "30"] {
        let arguments = [minutes, "docs/ops-runbook.md", "--", "cargo", "ops"];
        let (ran, page) = within(&arguments, "echo it broke; exit 7");
        assert_eq!(ran.code, Some(1));
        assert_eq!(ran.out, "it broke\n");
        assert_eq!(ran.err, "cargo did not succeed: exit status: 7.\n");
        assert_eq!(page, "");
    }
}

#[test]
fn a_command_that_is_not_there_took_no_time() {
    let arguments = ["30", "docs/ops-runbook.md", "--", "no-such-program"];
    let (ran, page) = within(&arguments, "");
    assert_eq!((ran.code, ran.out.as_str()), (Some(2), ""));
    let why = "within could not run: no-such-program did not start: ";
    assert!(ran.err.starts_with(why), "{}", ran.err);
    assert_eq!(page, "");
}

#[test]
fn a_command_gets_its_arguments_as_they_are() {
    let command = ["cargo", "a b", "$HOME", "*", "--", ""];
    let arguments = [&["30", "docs/ops-runbook.md", "--"], &command[..]].concat();
    let (ran, _) = within(&arguments, "printf '[%s]' \"$@\"; echo");
    assert_eq!(ran.code, Some(0), "{}", ran.err);
    assert!(
        ran.out.starts_with("[a b][$HOME][*][--][]\n"),
        "{}",
        ran.out
    );
}

#[test]
fn nothing_is_run_before_it_is_clear_what_is_asked_for() {
    for arguments in [
        &[][..],
        &["30"],
        &["30", "docs/ops-runbook.md"],
        &["30", "docs/ops-runbook.md", "--"],
        &["30", "docs/ops-runbook.md", "cargo"],
        &["30", "docs/ops-runbook.md", "cargo", "ops"],
        &["30", "--", "cargo", "ops"],
        &["half an hour", "docs/ops-runbook.md", "--", "cargo"],
        &["-1", "docs/ops-runbook.md", "--", "cargo"],
        &["", "docs/ops-runbook.md", "--", "cargo"],
    ] {
        let (ran, page) = within(arguments, "echo it ran");
        assert_eq!((ran.code, ran.out.as_str()), (Some(2), ""), "{arguments:?}");
        let usage = "usage: cargo xtask within <minutes> <document> -- <command>\n";
        assert!(ran.err.ends_with(usage), "{}", ran.err);
        assert_eq!(page, "");
    }
}

/// Otherwise somebody learns after half an hour that there was no place for the result.
#[test]
fn nothing_is_run_when_there_is_no_page_to_write_on() {
    let programs = stand_in("cargo", "echo it ran");
    let arguments = ["30", "docs/ops-runbook.md", "--", "cargo"];
    let ran = with_page(&programs, &arguments, "");
    assert_eq!((ran.code, ran.out.as_str()), (Some(2), ""));
    let why = "within could not run: GITHUB_STEP_SUMMARY is not set.\n";
    assert_eq!(ran.err, why);
}

#[test]
fn a_page_that_takes_nothing_is_an_error() {
    let programs = stand_in("cargo", "");
    let arguments = ["30", "docs/ops-runbook.md", "--", "cargo"];
    let a_folder = programs.path().to_str().unwrap();
    let ran = with_page(&programs, &arguments, a_folder);
    assert_eq!(ran.code, Some(2));
    let why = "within could not run: GITHUB_STEP_SUMMARY: ";
    assert!(ran.err.starts_with(why), "{}", ran.err);
}
