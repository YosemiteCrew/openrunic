//! Pointing out what a new migration does, and nothing about the ones before it.

use crate::stand_in::{path_with, path_with_git_alone, stand_in};
use crate::support::{Ran, Repository, xtask};
use openrunic_xtask::repo::git;
use std::fs;

const NEW: &str = "crates/database/migrations";
const OLD: &str = "packages/database/prisma/migrations";

/// A repository whose branch `merged` has migrations in both folders, and one that was only thought of.
fn merged() -> Repository {
    let made = Repository::new()
        .with(&format!("{NEW}/1_init/migration.sql"), "DROP TABLE a;\n")
        .with(&format!("{OLD}/2_more/migration.sql"), "DROP TABLE b;\n")
        .with(&format!("{OLD}/3_long/migration.sql"), LONG)
        .with("docs/an idea.sql", "DROP TABLE f;\n")
        .committed();
    git(made.path(), &["branch", "merged"]).unwrap();
    made
}

const LONG: &str = "DROP TABLE c;\nDROP TABLE d;\nDROP TABLE e;\n";

/// What the linter says about a migration for GitHub to show, as `crates/ops` writes it.
fn note(name: &str) -> String {
    format!(
        "::warning file={NEW}/{name}/migration.sql,line=1,title=DROP TABLE::Destroys file={name}, \
         line=1.%0A%0AInstead: wait.\n"
    )
}

/// What it says besides. A line for GitHub that is about no migration is not left out.
const REPORT: &str = "\nMigration safety: 3 of 3 migrations carry a statement that needs review.\n\n  \
                      1_init\n    DROP TABLE  (drop-table)\n::error::There is more.\n";

/// Starts the task while the linter says this. It makes no difference in which folder that is.
fn notes(made: &Repository, said: &str, arguments: &[&str]) -> Ran {
    let cargo = stand_in(
        "cargo",
        "echo \"$* in $(pwd)\" > \"$(dirname \"$0\")/told\"; cat \"$(dirname \"$0\")/said\"",
    )
    .with("said", said);
    let arguments = [&["migration-notes"], arguments].concat();
    let folder = made.path().join("docs");
    let ran = xtask(&folder, &arguments, &[("PATH", &path_with(&cargo))]);
    if ran.code == Some(0) {
        assert_eq!(
            fs::read_to_string(cargo.path().join("told")).unwrap(),
            format!(
                "run --quiet --locked --package openrunic-ops -- lint-migrations --annotate in {}\n",
                made.path().display()
            )
        );
    }
    ran
}

fn shown(out: String) -> Ran {
    Ran {
        code: Some(0),
        out,
        err: String::new(),
    }
}

#[test]
fn only_what_this_branch_adds_is_pointed_out_and_the_report_is_whole() {
    let made = merged();
    let said = [&note("1_init"), &note("3, last"), REPORT].concat();
    // Nothing is new yet.
    assert_eq!(notes(&made, &said, &["merged"]), shown(REPORT.to_owned()));
    let made = made
        .with(&format!("{NEW}/3, last/migration.sql"), "DROP TABLE c;\n")
        .committed();
    let expected = shown(note("3, last") + REPORT);
    assert_eq!(notes(&made, &said, &["merged"]), expected);
}

/// Git would call all of them renamed. Only the first one is still what it was when it was merged.
#[test]
fn a_migration_that_only_moved_is_not_new_and_a_file_that_became_one_is() {
    let made = merged();
    for (from, to) in [
        (format!("{OLD}/2_more/migration.sql"), "2_more"),
        (format!("{OLD}/3_long/migration.sql"), "3_long"),
        ("docs/an idea.sql".to_owned(), "4_idea"),
    ] {
        let to = format!("{NEW}/{to}/migration.sql");
        fs::create_dir_all(made.path().join(&to).parent().unwrap()).unwrap();
        git(made.path(), &["mv", &from, &to]).unwrap();
    }
    let changed = LONG.replace("TABLE e", "TABLE e CASCADE");
    let made = made
        .with(&format!("{NEW}/3_long/migration.sql"), changed)
        .with("docs/kept", "")
        .committed();
    let said = ["1_init", "2_more", "3_long", "4_idea"].map(note).concat();
    assert_eq!(
        notes(&made, &(said + REPORT), &["merged"]),
        shown(note("3_long") + &note("4_idea") + REPORT)
    );
}

/// What the other one has gained or lost since is not of this branch.
#[test]
fn it_compares_with_where_this_branch_left_the_other_one() {
    let made = merged();
    git(made.path(), &["switch", "--quiet", "merged"]).unwrap();
    let first = format!("{NEW}/1_init/migration.sql");
    git(made.path(), &["rm", "--quiet", &first]).unwrap();
    let made = made
        .with(&format!("{NEW}/4_theirs/migration.sql"), "DROP TABLE g;\n")
        .committed();
    git(made.path(), &["switch", "--quiet", "dev"]).unwrap();
    let made = made
        .with(&format!("{NEW}/4_ours/migration.sql"), "DROP TABLE g;\n")
        .committed();
    let said = ["1_init", "4_ours", "4_theirs"].map(note).concat() + REPORT;
    let expected = shown(note("4_ours") + REPORT);
    assert_eq!(notes(&made, &said, &["merged"]), expected);

    // By itself it takes this one, and an empty argument names none.
    let place = ["update-ref", "refs/remotes/origin/dev", "merged"];
    git(made.path(), &place).unwrap();
    assert_eq!(notes(&made, &said, &[]), expected);
    assert_eq!(notes(&made, &said, &[""]), expected);
}

/// None of these may look like migrations that take nothing away.
#[test]
fn it_fails_when_it_could_not_look() {
    let made = merged();
    let could_not_run = |ran: Ran| {
        assert_eq!((ran.code, ran.out.as_str()), (Some(2), ""), "{ran:?}");
        let why = ran.err.strip_prefix("migration-notes could not run: ");
        why.unwrap().to_owned()
    };
    for arguments in [&["nowhere"][..], &[], &[""]] {
        let why = could_not_run(notes(&made, REPORT, arguments));
        let other = arguments.first().filter(|name| !name.is_empty());
        let range = format!("{}...HEAD", other.unwrap_or(&"origin/dev"));
        assert!(
            why.starts_with("git diff ") && why.contains(&range),
            "{why}"
        );
    }
    for arguments in [&["merged", "dev"][..], &["--cached"]] {
        let why = could_not_run(notes(&made, REPORT, arguments));
        assert_eq!(why, "name one commit to compare with, or none.\n");
    }
    for nothing in ["", "\n"] {
        assert_eq!(
            could_not_run(notes(&made, nothing, &["merged"])),
            "lint-migrations said nothing, so nobody knows what the migrations do.\n"
        );
    }

    let broken = stand_in(
        "cargo",
        "echo half of it; echo 'error: no such package' >&2; exit 101",
    );
    let arguments = ["migration-notes", "merged"];
    let ran = xtask(made.path(), &arguments, &[("PATH", &path_with(&broken))]);
    assert_eq!(could_not_run(ran), "cargo failed: error: no such package\n");
    let ran = xtask(made.path(), &arguments, &[("PATH", &path_with_git_alone())]);
    assert!(could_not_run(ran).starts_with("cargo did not start: "));
}
