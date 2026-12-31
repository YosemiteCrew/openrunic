//! What Trivy is given, what becomes of what it says, and what it may not pass over.

use crate::stand_in::{path_with, path_with_git_alone, stand_in};
use crate::support::{Ran, Repository, xtask};
use serde_json::json;
use std::fs;
use std::path::Path;

/// In the place of Trivy: it says how it was called and which files it was given, writes the report
/// that a test has put beside it, and ends as the test says.
const TRIVY: &str = r#"
here=$(dirname "$0")
echo "trivy $*"
case "$1 $3" in
  'config json')
    (cd "$8" && find . -type f | LC_ALL=C sort)
    test ! -e "$here/report.json" || cp "$here/report.json" "$5"
    exit "$(cat "$here/ends")" ;;
  'convert table') echo 'What it has found.' ;;
  'convert sarif') cat "$6" "$6" > "$5" ;;
esac"#;

/// A repository with two Dockerfiles, whatever else Trivy looks at, and what is none of its business.
fn repository() -> Repository {
    Repository::new()
        .with("crates/a b/Dockerfile", "FROM scratch\n")
        .with("crates/a b/Dockerfile.dockerignore", "target\n")
        .with("crates/api/Dockerfile.old", "FROM scratch\n")
        .with("charts/web/values.yaml", "a: 1\n")
        .with("deploy/app.yaml", "a: 1\n")
        .with("k8s/app.yaml", "a: 1\n")
        .with("kubernetes/app.yaml", "a: 1\n")
        .with("ops/main.tf", "a = 1\n")
        .with(".github/workflows/ci.yaml", "a: 1\n")
        .with("docker-compose.yml", "a: 1\n")
}

/// The report of Trivy: a file, what it takes it for, and how many of its rules that meets.
fn report(read: &[(&str, &str, u64)]) -> String {
    let results = read.iter().map(|(file, kind, met)| {
        json!({ "Target": file, "Type": kind, "MisconfSummary": { "Successes": met } })
    });
    json!({ "SchemaVersion": 2, "Results": results.collect::<Vec<_>>() }).to_string()
}

fn all_read() -> String {
    report(&[
        ("crates/a b/Dockerfile", "dockerfile", 20),
        ("crates/api/Dockerfile.old", "dockerfile", 1),
        ("deploy/app.yaml", "kubernetes", 3),
    ])
}

/// Trivy with this report, and with this exit code.
fn trivy(report: Option<&str>, ends: i32) -> Repository {
    let trivy = stand_in("trivy", TRIVY).with("ends", ends.to_string());
    fs::create_dir(trivy.path().join("temp")).unwrap();
    match report {
        Some(report) => trivy.with("report.json", report),
        None => trivy,
    }
}

/// Starts the task in this folder. What it hands to Trivy goes to `temp`, beside the stand-in.
fn infrastructure(folder: &Path, trivy: &Repository) -> Ran {
    let temp = trivy.path().join("temp").display().to_string();
    let environment = [("PATH", path_with(trivy)), ("RUNNER_TEMP", temp)];
    let environment = environment
        .each_ref()
        .map(|(name, value)| (*name, value.as_str()));
    xtask(folder, &["infrastructure"], &environment)
}

/// Everything that is said while Trivy is at it.
fn shown(trivy: &Repository) -> String {
    format!(
        "trivy config --format json --output target/reports/trivy.json --exit-code 1 \
         {}/temp/infrastructure\n\
         ./charts/web/values.yaml\n\
         ./crates/a b/Dockerfile\n\
         ./crates/api/Dockerfile.old\n\
         ./deploy/app.yaml\n\
         ./k8s/app.yaml\n\
         ./kubernetes/app.yaml\n\
         ./ops/main.tf\n\
         trivy convert --format table target/reports/trivy.json\n\
         What it has found.\n\
         trivy convert --format sarif --output target/reports/trivy.sarif target/reports/trivy.json\n",
        trivy.path().display()
    )
}

fn refused(trivy: &Repository, why: &str) -> Ran {
    Ran {
        code: Some(1),
        out: shown(trivy),
        err: format!("infrastructure: {why}\n"),
    }
}

fn could_not_run(ran: &Ran) -> &str {
    assert_eq!(ran.code, Some(2), "{ran:?}");
    let why = ran.err.strip_prefix("infrastructure could not run: ");
    why.unwrap().trim_end()
}

const FOUND: &str = "trivy did not succeed: exit status: 1. What it has found is in the table above, \
                     and what is accepted goes into .trivyignore.";

/// The folder with the reports is there afterwards, because a later step sends it to GitHub.
#[test]
fn trivy_is_given_these_files_and_no_other_and_what_it_says_is_kept() {
    let made = repository();
    let found = all_read();
    for (ends, folder) in [(0, "."), (0, "crates/a b"), (1, ".")] {
        let trivy = trivy(Some(&found), ends);
        let ran = infrastructure(&made.path().join(folder), &trivy);
        if ends == 0 {
            let clean = "infrastructure: Trivy was given 7 file(s), has read every Dockerfile and \
                         finds nothing.\n";
            assert_eq!(
                ran,
                Ran {
                    code: Some(0),
                    out: shown(&trivy) + clean,
                    err: String::new(),
                }
            );
        } else {
            // Whatever it finds is shown before the task fails for it.
            assert_eq!(ran, refused(&trivy, FOUND));
        }
        let read = |file: &str| fs::read_to_string(made.path().join("target/reports").join(file));
        assert_eq!(read("trivy.json").unwrap(), found);
        assert_eq!(read("trivy.sarif").unwrap(), found.repeat(2));
        let given = trivy
            .path()
            .join("temp/infrastructure/crates/a b/Dockerfile");
        assert_eq!(fs::read_to_string(given).unwrap(), "FROM scratch\n");
        fs::remove_dir_all(made.path().join("target")).unwrap();
    }
}

/// Nothing is ever found in a file that is passed over.
#[test]
fn a_dockerfile_that_trivy_has_not_read_is_refused() {
    let made = repository();
    let first = ("crates/a b/Dockerfile", "dockerfile", 20);
    let not_read = |file: &str| {
        format!("Trivy has not read {file}, and it finds nothing in a file that it has not read.")
    };
    let second = not_read("crates/api/Dockerfile.old");
    for other in [
        &[][..],
        &[("crates/api/Dockerfile.old", "dockerfile", 0)],
        &[("crates/api/Dockerfile.old", "kubernetes", 5)],
        &[("crates/api/Dockerfile", "kubernetes", 5)],
    ] {
        let trivy = trivy(Some(&report(&[&[first], other].concat())), 0);
        assert_eq!(
            infrastructure(made.path(), &trivy),
            refused(&trivy, &second)
        );
    }
    // It leaves the list out when it recognised nothing.
    let both = format!("{}\ninfrastructure: {second}", not_read(first.0));
    for none in [
        "{}",
        r#"{ "Results": null }"#,
        r#"{ "Results": [{ "Type": "dockerfile" }] }"#,
        r#"{ "Results": [{ "Type": "dockerfile", "MisconfSummary": { "Successes": 2 } }] }"#,
    ] {
        let trivy = trivy(Some(none), 0);
        assert_eq!(infrastructure(made.path(), &trivy), refused(&trivy, &both));
    }
}

/// Its name says it to Trivy alone, so nothing builds it and nothing else looks at it.
#[test]
fn a_dockerfile_that_only_trivy_knows_is_refused_with_everything_else_there_is() {
    let made = repository().with("deploy/Containerfile", "FROM scratch\n");
    let read = [
        ("crates/a b/Dockerfile", "dockerfile", 20),
        ("deploy/Containerfile", "dockerfile", 20),
    ];
    let trivy = trivy(Some(&report(&read)), 1);
    let ran = infrastructure(made.path(), &trivy);
    assert_eq!(ran.code, Some(1));
    assert_eq!(
        ran.err,
        format!(
            "infrastructure: Trivy has not read crates/api/Dockerfile.old, and it finds nothing in a \
             file that it has not read.\n\
             infrastructure: Trivy has read deploy/Containerfile as a Dockerfile, and its name does \
             not say that it is one.\n\
             infrastructure: {FOUND}\n"
        )
    );
}

/// A file that is not here any more, and a report that Trivy did not get to write.
#[test]
fn what_an_earlier_run_has_left_is_not_taken_for_something_of_this_one() {
    let made = repository();
    let old = "temp/infrastructure/crates/web/Dockerfile";
    let trivy_then = trivy(Some(&all_read()), 0).with(old, "FROM scratch\n");
    let ran = infrastructure(made.path(), &trivy_then);
    let folder = trivy_then.path().join("temp/infrastructure");
    let why = format!("{}: File exists (os error 17)", folder.display());
    assert_eq!((could_not_run(&ran), ran.out.as_str()), (why.as_str(), ""));
    assert!(trivy_then.path().join(old).exists());

    let made = made.with("target/reports/trivy.json", all_read());
    let ran = infrastructure(made.path(), &trivy(None, 1));
    let nothing = "target/reports/trivy.json: EOF while parsing a value at line 1 column 0";
    assert_eq!(could_not_run(&ran), nothing);
}

#[test]
fn it_is_not_clean_when_nobody_looked() {
    let made = repository();
    let ran = infrastructure(made.path(), &trivy(Some("half of a rep"), 0));
    assert!(could_not_run(&ran).starts_with("target/reports/trivy.json: expected value at line 1"));
    let lost = stand_in("trivy", "rm target/reports/trivy.json").with("temp/other", "");
    let gone = "target/reports/trivy.json: No such file or directory (os error 2)";
    assert_eq!(could_not_run(&infrastructure(made.path(), &lost)), gone);

    let temp = trivy(None, 0);
    let temp = temp.path().join("temp").display().to_string();
    let git = path_with_git_alone();
    let environment = [("PATH", git.as_str()), ("RUNNER_TEMP", &temp)];
    let ran = xtask(made.path(), &["infrastructure"], &environment);
    let missing = "trivy did not start: No such file or directory (os error 2)";
    assert_eq!(could_not_run(&ran), missing);

    let ran = xtask(made.path(), &["infrastructure"], &[("RUNNER_TEMP", "")]);
    assert_eq!(could_not_run(&ran), "RUNNER_TEMP is not set.");

    let empty = Repository::new().with("docker-compose.yml", "a: 1\n");
    let ran = infrastructure(empty.path(), &trivy(Some("{}"), 0));
    assert_eq!(ran.out, "");
    assert_eq!(
        could_not_run(&ran),
        "there is no Dockerfile here, so this did not look in the right place."
    );
}

/// The table and the file for GitHub are how somebody gets to see what was found.
#[test]
fn a_report_that_cannot_be_shown_is_not_passed_over() {
    let made = repository();
    for format in ["table", "sarif"] {
        let failing = format!("case \"$3\" in {format}) echo no >&2; exit 4 ;; esac\n{TRIVY}");
        let trivy = stand_in("trivy", &failing)
            .with("ends", "0")
            .with("report.json", all_read())
            .with("temp/other", "");
        let ran = infrastructure(made.path(), &trivy);
        assert_eq!(ran.code, Some(1), "{ran:?}");
        assert_eq!(ran.err, "no\ntrivy did not succeed: exit status: 4.\n");
    }
}

#[test]
fn a_file_that_cannot_be_handed_over_is_not_left_out() {
    let made = repository();
    fs::remove_file(made.path().join("ops/main.tf")).unwrap();
    let trivy = trivy(Some(&all_read()), 0);
    let ran = infrastructure(made.path(), &trivy);
    let why = "ops/main.tf: No such file or directory (os error 2)";
    assert_eq!((could_not_run(&ran), ran.out.as_str()), (why, ""));
}

/// Without it nobody would see what was found.
#[test]
fn a_place_for_the_reports_is_needed() {
    let made = repository().with("target", "");
    let ran = infrastructure(made.path(), &trivy(Some(&all_read()), 0));
    let why = "target/reports/trivy.json: ";
    assert!(could_not_run(&ran).starts_with(why), "{ran:?}");
    assert_eq!(ran.out, "");
}
