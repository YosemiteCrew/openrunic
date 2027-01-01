//! Telling a document that states the rule from one that names a version.

use crate::support::{Ran, Repository, xtask};
use openrunic_xtask::Failure;
use openrunic_xtask::repo::root;
use openrunic_xtask::version_claims::{recognises_versions, run};

/// Every document this check answers for, saying what it is supposed to say.
fn stating_the_rule() -> Repository {
    Repository::new()
        .with(
            "SECURITY.md",
            "Security fixes are made on the most recent release line only.\nSee Releases.\n",
        )
        .with(
            ".github/ISSUE_TEMPLATE/bug_report.yml",
            "name: Bug report\ndescription: Report a defect\n",
        )
        .with(
            ".github/PULL_REQUEST_TEMPLATE.md",
            "## What changed\n\n## How it was verified\n",
        )
}

fn check(made: &Repository) -> Ran {
    xtask(made.path(), &["version-claims"], &[])
}

fn found(made: &Repository) -> String {
    match run(made.path(), &[]) {
        Err(Failure::Found(what)) => what,
        other => panic!("{other:?}"),
    }
}

#[test]
fn documents_that_state_the_rule_are_clean_and_counted() {
    let made = stating_the_rule();
    let clean = |count: usize| Ran {
        code: Some(0),
        out: format!("version-claims: {count} default-branch document(s) name no version.\n"),
        err: String::new(),
    };
    assert_eq!(check(&made), clean(3));
    let made = made.with(
        ".github/ISSUE_TEMPLATE/config.yml",
        "blank_issues_enabled: false\n",
    );
    assert_eq!(check(&made), clean(4));
}

/// The first eight lines each say that a version is the current one. The rest is what such a
/// document has to be able to say about release lines in general, and what only looks like one.
#[test]
fn a_version_is_told_from_talk_about_versions() {
    let said = "0.1.0\n0.1.x\n0.2.0\nv0.3.0\napi-v0.2.0\nweb-v0.2.0\n1.0.0\n10.20.30\n\
                0.x\na 0.2 install\nSemantic Versioning\nsemver.org\n90 days\n0.1.xy\n\
                area1.2.3\na.1.2\n1..2\n1.2.\n";
    let why = "    the Security tab serves it from the default branch, to vulnerability reporters";
    let claims = [
        "0.1.0", "0.1.x", "0.2.0", "v0.3.0", "v0.2.0", "v0.2.0", "1.0.0", "10.20.30",
    ];
    let listed: String = (1..)
        .zip(claims)
        .map(|(line, claim)| format!("  SECURITY.md:{line}  {claim}\n{why}\n\n"))
        .collect();
    assert_eq!(
        check(&stating_the_rule().with("SECURITY.md", said)),
        Ran {
            code: Some(1),
            out: String::new(),
            err: format!(
                "version-claims: these name a concrete version:\n\n{listed}\
                 Nothing bumps these files at release time, so the number is right for one release\n\
                 and wrong for every one after it. State the rule and link the Releases page\n\
                 instead of naming the version.\n"
            ),
        }
    );
}

/// Somebody told only of the first would correct it and be refused again.
#[test]
fn every_version_on_a_line_is_named() {
    let made = stating_the_rule().with(
        ".github/ISSUE_TEMPLATE/bug_report.yml",
        "name: Bug report\n| When 0.2.0 ships, 0.1.x stops |\n",
    );
    let found = found(&made);
    assert!(
        found.contains("  .github/ISSUE_TEMPLATE/bug_report.yml:2  0.2.0\n"),
        "{found}"
    );
    assert!(
        found.contains("  .github/ISSUE_TEMPLATE/bug_report.yml:2  0.1.x\n"),
        "{found}"
    );
    assert_eq!(
        found
            .matches("    issue forms are served from the default branch\n")
            .count(),
        2
    );
}

/// Naming a version is right in all of these. A check that also read them could not be kept.
#[test]
fn no_other_file_is_looked_at() {
    let mut made = stating_the_rule();
    for path in [
        "README.md",
        "RELEASING.md",
        "SECURITY.md.old",
        "docs/SECURITY.md",
        "docs/roadmap.md",
        "docs/verifying-releases.md",
        ".github/workflows/ci.yaml",
        ".github/dependabot.yml",
        ".github/CODEOWNERS",
        ".github/PULL_REQUEST_TEMPLATE.md.old",
        "crates/xtask/src/version_claims.rs",
        "package.json",
        // Only the forms directly in the folder are served.
        ".github/ISSUE_TEMPLATE/archive/old_form.yml",
    ] {
        made = made.with(path, "openrunic 0.3.0 is the current release.\n");
    }
    assert_eq!(
        check(&made).out,
        "version-claims: 3 default-branch document(s) name no version.\n"
    );
}

#[test]
fn a_document_that_moved_is_not_a_clean_one() {
    let made = Repository::new()
        .with("SECURITY-POLICY.md", "0.1.x is the current line.\n")
        .with(".github/ISSUE_TEMPLATE/archive/form.yml", "name: Old\n")
        .with(".github/PULL_REQUEST_TEMPLATE.md", "## What changed\n");
    assert_eq!(
        check(&made),
        Ran {
            code: Some(1),
            out: String::new(),
            err: "version-claims: this guard did not run over what it claims to cover:\n  \
                  scope entry SECURITY.md matched no tracked file (the Security tab serves it from \
                  the default branch, to vulnerability reporters)\n  \
                  scope entry .github/ISSUE_TEMPLATE/ matched no tracked file (issue forms are \
                  served from the default branch)\n\
                  Repoint SCOPE at where the document lives now, or delete the entry.\n"
                .into(),
        }
    );
}

#[test]
fn a_document_that_is_not_text_was_not_read() {
    let made = stating_the_rule().with("SECURITY.md", "Supported versions\0\n");
    assert_eq!(
        found(&made),
        "version-claims: this guard did not run over what it claims to cover:\n  \
         SECURITY.md is a binary blob, so nothing scanned it (the Security tab serves it from the \
         default branch, to vulnerability reporters)"
    );
}

#[test]
fn an_edit_nobody_staged_is_not_looked_at() {
    let made = stating_the_rule();
    std::fs::write(
        made.path().join("SECURITY.md"),
        "0.1.x is the current line.\n",
    )
    .unwrap();
    assert_eq!(run(made.path(), &[]), Ok(()));
}

/// One that recognises nothing would call every document clean, and one that recognises everything
/// would be switched off.
#[test]
fn a_pattern_that_has_lost_the_difference_is_not_used() {
    assert!(recognises_versions(r"\d+\.\d+\.(?:\d+|x)").is_ok());
    for lost in [r"\d+\.\d+\.\d+", r"^\d+\.\d+\.(?:\d+|x)", r"\d+\.(?:\d+|x)"] {
        assert_eq!(
            recognises_versions(lost).unwrap_err(),
            Failure::Found("version-claims: VERSION no longer recognises a version claim".into()),
            "{lost}"
        );
    }
    assert!(matches!(
        recognises_versions("("),
        Err(Failure::CouldNotRun(_))
    ));
}

#[test]
fn this_repository_has_every_document_and_names_no_version_in_them() {
    let ran = xtask(&root().unwrap(), &["version-claims"], &[]);
    assert_eq!((ran.code, ran.err.as_str()), (Some(0), ""));
    let count = ran.out.split(' ').nth(1).unwrap().parse::<usize>().unwrap();
    assert!(count >= 3, "{}", ran.out);
}
