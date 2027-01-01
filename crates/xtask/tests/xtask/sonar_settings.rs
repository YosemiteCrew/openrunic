//! What the settings of Sonar may say, in a repository that has them.

use crate::support::{Ran, Repository, xtask};
use openrunic_xtask::repo;
use openrunic_xtask::sonar_settings::{PROJECTS, place};
use regex::Regex;
use std::fs;

/// Every setting that is on the list, and with them a comment and an empty line.
const ALL: &str = "\
# What is measured ~ and what is not
#

sonar.projectKey=testina_openrunic
sonar.projectName=openrunic Api
sonar.organization=testina
sonar.sourceEncoding=UTF-8
sonar.sources=crates
sonar.inclusions=crates/web/**,crates/web-*/**
sonar.exclusions=
sonar.tests=crates
sonar.test.inclusions=crates/*/tests/**
sonar.test.exclusions=crates/web/**
sonar.coverage.exclusions=crates/*/tests/**
sonar.cpd.exclusions=crates/*/tests/**
sonar.rust.lcov.reportPaths=target/coverage/api.lcov
sonar.issue.ignore.multicriteria=One,2
sonar.issue.ignore.multicriteria.One.ruleKey=docker:S8431
sonar.issue.ignore.multicriteria.2.resourceKey=crates/api/Dockerfile
";

const REFUSED: &str = "crates/xtask/src/sonar_settings.rs has no such setting on its list.";

/// A repository in which every project has these settings.
fn all_with(settings: impl AsRef<[u8]>) -> Repository {
    let with = |made: Repository, project| made.with(&place(project), &settings);
    PROJECTS.into_iter().fold(Repository::new(), with)
}

fn asked(made: &Repository) -> Ran {
    xtask(made.path(), &["sonar-settings"], &[])
}

#[test]
fn settings_that_say_what_is_measured_are_fine() {
    for settings in [ALL, ALL.trim_end(), "\n"] {
        let fine = Ran {
            code: Some(0),
            out: "sonar-settings: they only say what is measured.\n".to_owned(),
            err: String::new(),
        };
        assert_eq!(asked(&all_with(settings)), fine);
    }
}

#[test]
fn whatever_else_is_set_is_named_with_its_file_and_its_line() {
    let made = all_with(ALL)
        .with(&place("api"), "# Made up\nsonar.nodejs.executable=start\n")
        .with(&place("web"), "sonar.token=a\n\nsonar.sources=crates\nb=c")
        .with(&place("portal"), "sonar.host.url=https://example.org\n");
    let ran = asked(&made);
    let lines = [("api", 2), ("web", 1), ("web", 4), ("portal", 1)]
        .map(|(project, line)| (place(project), line));
    let out = lines
        .each_ref()
        .map(|(file, line)| format!("::error file={file},line={line}::{REFUSED}\n"));
    let err = lines.map(|(file, line)| format!("  {file}, line {line}\n"));
    assert_eq!(
        ran,
        Ran {
            code: Some(1),
            out: out.concat(),
            err: format!(
                "sonar-settings: these lines are no setting that says what is measured:\n{}",
                err.concat()
            ),
        }
    );
}

/// The scanner might read each of these in another way than whoever has looked at it.
#[test]
fn a_line_is_a_setting_to_the_letter_and_nothing_that_cannot_be_seen_is_in_it() {
    let bad: [&[u8]; 28] = [
        b"sonar.sources",
        b"sonar.sources:crates",
        b"sonar.sources crates",
        b"sonar.sources =crates",
        b" sonar.sources=crates",
        b" # Made up",
        b"!Made up",
        b"Sonar.sources=crates",
        b"sonarXsources=crates",
        b"sonar.sources.more=crates",
        b"sonar.testXinclusions=crates",
        b"sonar.test=crates",
        b"sonar.coverageXexclusions=crates",
        b"sonar.cpdXexclusions=crates",
        b"sonar.rustXlcov.reportPaths=crates",
        b"sonar.rust.lcovXreportPaths=crates",
        b"sonar.issueXignore.multicriteria=one",
        b"sonar.issue.ignoreXmulticriteria=one",
        b"sonar.issue.ignore.multicriteria.one-two=one",
        b"sonar.issue.ignore.allfile=one",
        b"sonar.sources=crates\r",
        b"sonar.sources=\tcrates",
        b"sonar.sources=cr\x0cates",
        b"sonar.sources=cr\x00ates",
        b"sonar.sources=crates\x7f",
        b"# Made up \xff",
        "# Made up \u{2028}sonar.token=a".as_bytes(),
        "sonar.projectName=Übung".as_bytes(),
    ];
    let made = all_with([b"# Made up", bad.join(&b'\n').as_slice()].join(&b'\n'));
    let ran = asked(&made);
    assert_eq!(ran.code, Some(1));
    let out = PROJECTS.map(|project| {
        let file = place(project);
        let line = |line| format!("::error file={file},line={line}::{REFUSED}\n");
        (2..bad.len() + 2).map(line).collect::<String>()
    });
    assert_eq!(ran.out, out.concat());
}

#[test]
fn settings_that_are_not_there_are_not_fine() {
    for project in PROJECTS {
        let file = place(project);
        let made = all_with(ALL);
        repo::git(made.path(), &["rm", "--quiet", "--cached", &file]).unwrap();
        let ran = asked(&made);
        assert_eq!((ran.code, ran.out.as_str()), (Some(2), ""));
        let why = format!("sonar-settings could not run: git cat-file blob :{file}: ");
        assert!(ran.err.starts_with(&why), "{}", ran.err);

        let ran = asked(&made.with(&file, ""));
        assert_eq!((ran.code, ran.out.as_str()), (Some(2), ""));
        let why = format!("sonar-settings could not run: there is nothing in {file}.\n");
        assert_eq!(ran.err, why);
    }
}

/// What it leads to is fine here, and can be something else where the scanner is.
#[cfg(unix)]
#[test]
fn a_link_to_settings_is_not_fine() {
    let made = all_with(ALL);
    let link = made.path().join(place("web"));
    fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(made.path().join(place("api")), &link).unwrap();
    repo::git(made.path(), &["add", "--all"]).unwrap();
    let ran = asked(&made);
    assert_eq!(ran.code, Some(1), "{ran:?}");
    let out = format!("::error file={},line=1::{REFUSED}\n", place("web"));
    assert_eq!(ran.out, out);
}

/// The job that scans cannot ask this. So it waits for the one that does, and both have the same commit.
#[test]
fn the_workflow_of_this_repository_asks_before_it_scans() {
    let workflow = repo::root().unwrap().join(".github/workflows/ci.yaml");
    let workflow = fs::read_to_string(workflow).unwrap();
    let job = |name: &str| {
        let job = Regex::new(&format!(r"(?ms)^  {name}:\n(.*?)^  \S")).unwrap();
        job.captures(&workflow).unwrap()[1].to_owned()
    };
    let (asks, scans) = (job("repository"), job("sonar-scan"));
    assert!(asks.contains("\n        run: xtask sonar-settings\n"));
    assert!(scans.contains("\n    needs: [test, repository]\n"));
    let commit = "\n          ref: ${{ github.event.pull_request.head.sha || github.sha }}\n";
    assert!(asks.contains(commit) && scans.contains(commit));
}
