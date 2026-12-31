//! What becomes of everything zizmor finds, from a `zizmor` of the test's own.

use crate::stand_in::{path_with, stand_in};
use crate::support::{Ran, Repository, xtask};
use std::fs;

/// Like the real one it says on its error output what it has looked at, and fails when that is not there. It writes down
/// what it was asked.
const ZIZMOR: &str = r#"
echo "$*" >> "$0.asked"
for place; do :; done
[ -d "$place" ] || { echo "fatal: no audit was performed" >&2; exit 1; }
echo " INFO completed .github/workflows/made-up.yml" >&2
case "$*" in
  *--format=sarif*) printf '%s' '{ "runs": [{ "results": [{ "ruleId": "zizmor/made-up" }] }] }' ;;
  *) printf 'warning[made-up]: accepted\n\nwarning[made-up]: not accepted\n\n2 findings\n' ;;
esac
"#;

/// What the task leaves behind.
struct Left {
    ran: Ran,
    report: Option<String>,
    page: Option<String>,
}

/// Runs the task with this on the path, from a folder below the root.
fn audit_in(made: &Repository, path: &str) -> Left {
    let page = made.path().join("page.md");
    let environment = [
        ("PATH", path),
        ("GITHUB_STEP_SUMMARY", page.to_str().unwrap()),
    ];
    Left {
        ran: xtask(
            &made.path().join(".github"),
            &["workflow-audit"],
            &environment,
        ),
        report: fs::read_to_string(made.path().join("target/reports/zizmor.sarif")).ok(),
        page: fs::read_to_string(page).ok(),
    }
}

/// The same in a repository with a workflow, with this script as `zizmor`.
fn audit(script: &str) -> Left {
    let made = Repository::new().with(".github/workflows/made-up.yml", "name: Made up\n");
    audit_in(&made, &path_with(&stand_in("zizmor", script)))
}

#[test]
fn the_report_is_kept_and_everything_is_on_the_page_of_the_run() {
    let made = Repository::new().with(".github/workflows/made-up.yml", "name: Made up\n");
    let zizmor = stand_in("zizmor", ZIZMOR);
    let left = audit_in(&made, &path_with(&zizmor));
    assert_eq!(
        left.ran,
        Ran {
            code: Some(0),
            out: "workflow-audit: the report is target/reports/zizmor.sarif, and everything is on the page \
                  of this run.\n"
                .to_owned(),
            err: String::new(),
        }
    );
    assert_eq!(
        left.report.unwrap(),
        r#"{ "runs": [{ "results": [{ "ruleId": "zizmor/made-up" }] }] }"#
    );
    assert_eq!(
        left.page.unwrap(),
        "## Everything zizmor finds, with what is accepted in .github/zizmor.yml\n\
         ```text\n \
         INFO completed .github/workflows/made-up.yml\n\
         warning[made-up]: accepted\n\n\
         warning[made-up]: not accepted\n\n\
         2 findings\n\
         ```\n"
    );
    // The report leaves out what is accepted, and the page does not.
    assert_eq!(
        fs::read_to_string(zizmor.path().join("zizmor.asked")).unwrap(),
        "--persona=pedantic --min-severity=low --format=sarif .github/\n\
         --no-config --no-exit-codes --persona=pedantic --color=never .github/\n"
    );
}

#[test]
fn a_zizmor_that_is_not_there_is_an_error() {
    // Git is there, and nothing that a workflow installs.
    let made = Repository::new().with(".github/workflows/made-up.yml", "name: Made up\n");
    let left = audit_in(&made, "/usr/bin:/bin");
    assert_eq!(left.ran.code, Some(2));
    let why = "workflow-audit could not run: zizmor did not start: ";
    assert!(left.ran.err.starts_with(why), "{:?}", left.ran);
    assert_eq!((left.report, left.page), (None, None));
}

/// The first answer is the report and the second one is for the page. Nothing is made of one that is no answer.
#[test]
fn a_zizmor_that_does_not_say_what_it_has_found_is_an_error() {
    let report = "--persona=pedantic --min-severity=low --format=sarif";
    let all = "--no-config --no-exit-codes --persona=pedantic --color=never";
    let nothing = |options| format!("`zizmor {options} .github/` did not say what it has found: ");
    let fails = "echo 'a broken file' >&2; echo '{ \"runs\": [{ \"results\": [] }] }'; exit 1";
    let silent = "echo 'looked at nothing' >&2; echo";
    for (options, script, why) in [
        (report, fails, nothing(report) + "a broken file"),
        (report, silent, nothing(report) + "looked at nothing"),
        (all, fails, nothing(all) + "a broken file"),
        (all, silent, nothing(all) + "looked at nothing"),
    ] {
        let left = audit(&format!(
            "if [ \"$*\" = '{options} .github/' ]; then {script}; exit; fi\n{ZIZMOR}"
        ));
        assert_eq!(left.ran.code, Some(2), "{:?}", left.ran);
        assert_eq!(
            left.ran.err,
            format!("workflow-audit could not run: {why}\n")
        );
        assert_eq!((left.report.is_some(), left.page), (options == all, None));
    }
}

/// The step that hands the report to GitHub may fail without anybody noticing.
#[test]
fn a_report_that_is_none_is_an_error() {
    for answer in [
        "No findings to report.",
        "{}",
        r#"{ "runs": [] }"#,
        r#"{ "runs": [{ "results": null }] }"#,
    ] {
        let left = audit(&format!("printf '%s' '{answer}'"));
        assert_eq!(left.ran.code, Some(2), "{:?}", left.ran);
        assert_eq!(
            left.ran.err,
            format!(
                "workflow-audit could not run: zizmor was asked for SARIF and answered something else: {answer}\n"
            )
        );
        assert_eq!((left.report, left.page), (None, None));
    }
}

/// What is said about a long answer is only how it begins.
#[test]
fn a_long_answer_that_is_no_report_is_not_repeated() {
    let left = audit("i=0; while [ $i -lt 1000 ]; do printf 'ä'; i=$((i + 1)); done");
    assert_eq!(left.ran.err.matches('ä').count(), 200);
}

#[test]
fn what_cannot_be_written_down_is_an_error() {
    let zizmor = stand_in("zizmor", ZIZMOR);
    let made = Repository::new()
        .with(".github/workflows/made-up.yml", "name: Made up\n")
        .with("target", "A file where the folder should be.");
    let left = audit_in(&made, &path_with(&zizmor));
    assert_eq!(left.ran.code, Some(2));
    let why = "workflow-audit could not run: target/reports/zizmor.sarif: ";
    assert!(left.ran.err.starts_with(why), "{:?}", left.ran);

    let made = Repository::new().with(".github/workflows/made-up.yml", "name: Made up\n");
    let environment = [
        ("PATH", &path_with(&zizmor)[..]),
        ("GITHUB_STEP_SUMMARY", ""),
    ];
    let ran = xtask(made.path(), &["workflow-audit"], &environment);
    assert_eq!(ran.code, Some(2));
    assert_eq!(
        ran.err,
        "workflow-audit could not run: GITHUB_STEP_SUMMARY is not set.\n"
    );
}
