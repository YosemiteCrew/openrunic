//! Holding every crate to the bar, over reports that a `cargo` of the test's own writes.

use crate::stand_in::{path_with, stand_in};
use crate::support::{Ran, Repository, xtask};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

/// It writes the report that was prepared where it is told to, and keeps what it was asked.
const CARGO: &str = r#"
for place; do :; done
case "$*" in
  *--json*) cp "$REPORTS/summary.json" "$place" ;;
  *) cp "$REPORTS/lines.lcov" "$place" ;;
esac
printf '%s\n' "$*" >> "$REPORTS/asked"
"#;

const FUNCTION: &str = "/// It does nothing.\npub fn nothing() {}\n";

/// How many there are of something, and how many of them were run.
type Share = (u64, u64);

/// A file, and its lines, functions and regions.
type Measured<'a> = (&'a str, Share, Share, Share);

fn all(path: &str) -> Measured<'_> {
    (path, (10, 10), (2, 2), (20, 20))
}

/// The report about these files, as `cargo llvm-cov --json --summary-only` writes it.
fn summary(root: &Path, files: &[Measured<'_>]) -> String {
    let share = |(count, covered)| json!({ "count": count, "covered": covered, "percent": 0.5 });
    let files: Vec<Value> = files
        .iter()
        .map(|&(path, lines, functions, regions)| {
            json!({
                "filename": root.join(path),
                "summary": {
                    "branches": share((0, 0)),
                    "functions": share(functions),
                    "instantiations": share((1, 0)),
                    "lines": share(lines),
                    "regions": share(regions),
                },
            })
        })
        .collect();
    json!({ "data": [{ "files": files, "totals": {} }], "type": "llvm.coverage.json.export" })
        .to_string()
}

/// The same files as LCOV, each with one line that ran three times and one that did not.
fn lcov(root: &Path, files: &[Measured<'_>]) -> String {
    let record = |(path, ..): &Measured<'_>| {
        format!(
            "SF:{}\nFN:1,nothing\nFNDA:3,nothing\nFNF:1\nFNH:1\nDA:1,3\nDA:2,0\nBRF:0\nBRH:0\n\
             LF:2\nLH:1\nend_of_record\n",
            root.join(path).display()
        )
    };
    files.iter().map(record).collect()
}

/// Runs the task in this repository, with these two reports.
fn with_reports(made: &Repository, summary: &str, lcov: &str, cargo: &str) -> (Ran, Repository) {
    let reports = Repository::new()
        .with("summary.json", summary)
        .with("lines.lcov", lcov);
    let cargo = stand_in("cargo", cargo);
    let place = reports.path().to_str().unwrap();
    let environment = [("PATH", path_with(&cargo).as_str()), ("REPORTS", place)]
        .map(|(name, value)| (name, value.to_owned()));
    let environment = environment
        .each_ref()
        .map(|(name, value)| (*name, value.as_str()));
    (xtask(made.path(), &["coverage"], &environment), reports)
}

/// Runs the task in a repository with these files, each with a function in it, and these numbers.
fn measured(files: &[Measured<'_>]) -> (Ran, Repository) {
    let made = files.iter().fold(Repository::new(), |made, (path, ..)| {
        made.with(path, FUNCTION)
    });
    (report_on(&made, files), made)
}

fn report_on(made: &Repository, files: &[Measured<'_>]) -> Ran {
    let (summary, lcov) = (summary(made.path(), files), lcov(made.path(), files));
    with_reports(made, &summary, &lcov, CARGO).0
}

/// What it says about these problems.
fn refused(problems: &str) -> String {
    format!(
        "coverage: every crate needs 95% of its lines, functions and regions covered:\n{problems}\
         `cargo llvm-cov --package openrunic-<crate> --show-missing-lines` lists the lines.\n"
    )
}

#[test]
fn crates_that_reach_the_bar_are_listed_with_their_numbers() {
    let (ran, _) = measured(&[
        ("crates/ledger/src/lib.rs", (40, 38), (20, 19), (100, 97)),
        all("crates/web-front/src/lib.rs"),
        (
            "crates/web-front/src/deep/down.rs",
            (10, 9),
            (18, 17),
            (0, 0),
        ),
    ]);
    assert_eq!(
        ran,
        Ran {
            code: Some(0),
            out: "coverage of each crate, by lines, functions and regions:\n  \
                  ledger                 95.00%   95.00%   97.00%\n  \
                  web-front              95.00%   95.00%  100.00%\n  \
                  crates/client/src/browser/ is not held to the bar, because only a build for a \
                  browser has it. The tests of crates/client-files drive it there.\n\
                  coverage: every crate has at least 95% of each.\n"
                .to_owned(),
            err: String::new(),
        }
    );
}

/// Together these two are at 98.8%.
#[test]
fn a_crate_nobody_tests_is_not_hidden_by_one_that_is_tested_well() {
    let (ran, _) = measured(&[
        ("crates/big/src/lib.rs", (900, 900), (90, 90), (900, 900)),
        ("crates/small/src/lib.rs", (100, 88), (10, 10), (100, 100)),
    ]);
    assert_eq!(ran.code, Some(1));
    assert_eq!(
        ran.err,
        refused("  small has 88.00% of its lines covered\n")
    );
}

/// Rounded, the first would be told as 95.00% and refused all the same.
#[test]
fn each_of_the_three_counts_and_nothing_is_rounded_up() {
    let short = (100_000, 94_996);
    let (ran, _) = measured(&[
        ("crates/a/src/lib.rs", short, (1, 1), (1, 1)),
        ("crates/b/src/lib.rs", (1, 1), short, (1, 1)),
        ("crates/c/src/lib.rs", (1, 1), (1, 1), short),
        // Nothing to run is not everything run.
        ("crates/d/src/lib.rs", (1, 1), (0, 0), (1, 1)),
    ]);
    assert_eq!(
        ran.err,
        refused(
            "  a has 94.99% of its lines covered\n  \
             b has 94.99% of its functions covered\n  \
             c has 94.99% of its regions covered\n  \
             d has 0.00% of its functions covered\n"
        )
    );
}

/// The report says nothing about any of these, so nothing in it could be too low.
#[test]
fn a_file_that_the_report_leaves_out_is_a_finding() {
    let made = Repository::new()
        .with("crates/a/src/lib.rs", FUNCTION)
        .with("crates/a/src/forgotten.rs", FUNCTION)
        .with(
            "crates/a/src/other.rs",
            "    pub(crate) const fn one() -> u8 {\n        1\n    }\n",
        )
        .with(
            "crates/a/src/pair.rs",
            "pub fn pair(\n    of: [[u8; 2]; 1],\n) -> [u8; 2] {\n    of[0]\n}\n",
        )
        .with("crates/new/src/lib.rs", FUNCTION)
        // There is nothing to run in these.
        .with(
            "crates/a/src/names.rs",
            "//! Like fn in a comment.\npub struct Name;\n",
        )
        .with(
            "crates/a/src/shape.rs",
            "pub trait Shape {\n    fn area(&self) -> [u8; 2];\n}\npub struct Square {}\n",
        )
        .with("crates/a/src/words.txt", FUNCTION)
        .with("crates/a/tests/a/main.rs", FUNCTION)
        .with("crates/a/build.rs", FUNCTION)
        // A whole crate can be like that.
        .with("crates/names/src/lib.rs", "pub const NAME: &str = \"\";\n")
        // And this is left out on purpose.
        .with("crates/client/src/lib.rs", FUNCTION)
        .with("crates/client/src/browser/mod.rs", FUNCTION);
    let ran = report_on(
        &made,
        &[all("crates/a/src/lib.rs"), all("crates/client/src/lib.rs")],
    );
    assert_eq!(ran.code, Some(1));
    assert_eq!(
        ran.err,
        refused(
            "  no test was built with crates/a/src/forgotten.rs\n  \
             no test was built with crates/a/src/other.rs\n  \
             no test was built with crates/a/src/pair.rs\n  \
             no test was built with crates/new/src/lib.rs\n"
        )
    );
}

#[test]
fn every_project_gets_the_lines_of_its_crates_with_paths_from_the_root() {
    let files = [
        "crates/api-portal/src/lib.rs",
        "crates/portal/src/main.rs",
        "crates/web/src/main.rs",
        "crates/web-chart/src/lib.rs",
        // It is not one of the staff application, although its name begins like it.
        "crates/webhooks/src/lib.rs",
    ];
    let (ran, made) = measured(&files.map(all));
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let lines = |project: &str| {
        let place = format!("target/coverage/{project}.lcov");
        fs::read_to_string(made.path().join(place)).unwrap()
    };
    let expected = |files: &[&str]| -> String {
        files
            .iter()
            .map(|file| format!("SF:{file}\nDA:1,3\nDA:2,0\nend_of_record\n"))
            .collect()
    };
    let [of_api, portal, web, chart, webhooks] = files;
    assert_eq!(lines("api"), expected(&[of_api, webhooks]));
    assert_eq!(lines("portal"), expected(&[portal]));
    assert_eq!(lines("web"), expected(&[web, chart]));
}

/// SonarQube Cloud reads the number into 32 bits, and drops the line when it does not fit.
#[test]
fn a_line_that_ran_billions_of_times_still_counts() {
    let made = Repository::new().with("crates/a/src/lib.rs", FUNCTION);
    let files = [all("crates/a/src/lib.rs")];
    let summary = summary(made.path(), &files);
    let lcov = lcov(made.path(), &files).replace("DA:1,3\n", "DA:1,18446744073709551615\n");
    let (ran, _) = with_reports(&made, &summary, &lcov, CARGO);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let lines = fs::read_to_string(made.path().join("target/coverage/api.lcov")).unwrap();
    assert!(lines.contains("DA:1,2147483647\n"), "{lines}");
}

#[test]
fn every_test_of_the_workspace_is_run_with_the_versions_that_are_locked() {
    let made = Repository::new().with("crates/a/src/lib.rs", FUNCTION);
    let files = [all("crates/a/src/lib.rs")];
    let (summary, lcov) = (summary(made.path(), &files), lcov(made.path(), &files));
    let (_, reports) = with_reports(&made, &summary, &lcov, CARGO);
    let folder = made.path().join("target/coverage");
    let folder = folder.display();
    assert_eq!(
        fs::read_to_string(reports.path().join("asked")).unwrap(),
        format!(
            "llvm-cov --workspace --locked --no-fail-fast --json --summary-only \
             --output-path {folder}/summary.json\n\
             llvm-cov report --lcov --output-path {folder}/lines.lcov\n"
        )
    );
}

/// Each of these leaves nothing that was measured, and a report of last week would look like one.
#[test]
fn a_run_that_did_not_measure_anything_is_not_a_pass() {
    let made = Repository::new().with("crates/a/src/lib.rs", FUNCTION);
    let files = [all("crates/a/src/lib.rs")];
    let (good, lines) = (summary(made.path(), &files), lcov(made.path(), &files));
    assert_eq!(with_reports(&made, &good, &lines, CARGO).0.code, Some(0));

    let failed = format!("{CARGO}exit 101");
    let nothing = "exit 0";
    for cargo in [failed.as_str(), nothing] {
        let (ran, _) = with_reports(&made, &good, &lines, cargo);
        assert_eq!((ran.code, ran.out.as_str()), (Some(2), ""), "{ran:?}");
        assert!(
            ran.err
                .starts_with("coverage could not run: cargo llvm-cov --workspace ")
        );
    }

    let elsewhere = lines.replace("crates/a/src/lib.rs", "crates/a/src/gone.rs");
    let in_tests = good.replace("crates/a/src/lib.rs", "crates/a/tests/a/main.rs");
    for (summary, lcov, why) in [
        ("{", lines.as_str(), "summary.json: "),
        (
            r#"{"data":[]}"#,
            lines.as_str(),
            "the report has no file in it",
        ),
        (&good, "", "the report has no file in it"),
        (
            &good,
            &elsewhere,
            "crates/a/src/gone.rs, which is not there",
        ),
        (
            &in_tests,
            &lines,
            "crates/a/tests/a/main.rs, which is not the source of a crate here",
        ),
        (
            &good,
            "SF:/elsewhere/lib.rs\n",
            "/elsewhere/lib.rs, which is not the source of a crate here",
        ),
        (
            &good,
            &lines.replace("DA:1,3", "DA:1,many"),
            "a line that is none: DA:1,many",
        ),
        (
            &good,
            &lines.replace("DA:1,3", "DA:1"),
            "a line that is none: DA:1",
        ),
    ] {
        let (ran, _) = with_reports(&made, summary, lcov, CARGO);
        assert_eq!(
            (ran.code, ran.out.as_str()),
            (Some(2), ""),
            "{why}: {ran:?}"
        );
        assert!(ran.err.contains(why), "{why}: {}", ran.err);
    }
}
