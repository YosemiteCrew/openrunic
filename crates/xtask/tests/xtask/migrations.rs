//! Noticing a migration that was changed after it was merged.

use crate::support::{Ran, Repository, xtask};
use openrunic_xtask::Failure;
use openrunic_xtask::migrations::run;
use openrunic_xtask::repo::git;
use std::fs;

const LIST: &str = "crates/database/src/migrate.rs";
const OLD: &str = "packages/database/prisma/migrations";
const NEW: &str = "crates/database/migrations";

/// The file with the list, as it is written in this repository, and these lines between its first and its last.
fn list(lines: &str) -> String {
    format!(
        "pub(crate) const MIGRATIONS: &[(&str, &str)] = &[\n{lines}];\n\nconst LOCK: i64 = 1;\n"
    )
}

/// The lines for the two migrations that were merged.
const TWO: &str = "    migration!(\"1_init\"),\n    migration!(\"2_more\"),\n";

/// A repository whose branch `merged` has two migrations.
fn merged(folder: &str) -> Repository {
    let made = Repository::new()
        .with(
            &format!("{folder}/1_init/migration.sql"),
            "CREATE TABLE a ();\n",
        )
        .with(
            &format!("{folder}/2_more/migration.sql"),
            "CREATE TABLE b ();\n",
        )
        .with(LIST, list(TWO))
        .committed();
    git(made.path(), &["branch", "merged"]).unwrap();
    made
}

fn check(made: &Repository) -> Ran {
    xtask(made.path(), &["migrations", "merged"], &[])
}

fn remove(made: &Repository, path: &str) {
    git(made.path(), &["rm", "--quiet", "-r", "--", path]).unwrap();
}

/// What it says about these lines.
fn refused(lines: &str) -> Ran {
    Ran {
        code: Some(1),
        out: String::new(),
        err: format!(
            "migrations: these were merged and are not what they were:\n{lines}\
             A database that has one of them never runs it again, so every practice would keep the\n\
             tables it has while a new database gets others. Put it back as it was, and write\n\
             another migration.\n"
        ),
    }
}

fn passed(merged: usize, new: usize) -> Ran {
    Ran {
        code: Some(0),
        out: format!(
            "migrations: {merged} that were merged are what they were, and {new} are new.\n"
        ),
        err: String::new(),
    }
}

#[test]
fn a_migration_can_be_added() {
    let made = merged(NEW);
    assert_eq!(check(&made), passed(2, 0));
    let made = made
        .with(&format!("{NEW}/3_last.sql"), "CREATE TABLE c ();\n")
        .with(LIST, list(&format!("{TWO}    migration!(\"3_last\"),\n")));
    assert_eq!(check(&made), passed(2, 1));
}

/// Not even a comment, because the text that a database was given is what is recorded there.
#[test]
fn one_that_was_merged_cannot_be_edited_renamed_or_removed() {
    let first = format!("{NEW}/1_init/migration.sql");
    let edited = merged(NEW).with(&first, "-- A comment.\nCREATE TABLE a ();\n");
    let changed = refused("  1_init does not say what it said\n");
    assert_eq!(check(&edited), changed);
    // It makes no difference whether it is committed yet.
    assert_eq!(check(&edited.committed()), changed);

    let made = merged(NEW);
    remove(&made, &first);
    let gone = refused("  1_init is not there any more\n");
    assert_eq!(check(&made), gone);
    let renamed = made
        .with(
            &format!("{NEW}/1_start/migration.sql"),
            "CREATE TABLE a ();\n",
        )
        .with(LIST, list(&TWO.replace("1_init", "1_start")));
    assert_eq!(check(&renamed), gone);
}

#[test]
fn the_folder_can_move_and_a_change_on_the_way_is_found() {
    let made = merged(OLD);
    remove(&made, OLD);
    // One file for each, or a folder for each. Both are the same migration.
    let moved = made
        .with(&format!("{NEW}/1_init.sql"), "CREATE TABLE a ();\n")
        .with(
            &format!("{NEW}/2_more/migration.sql"),
            "CREATE TABLE b ();\n",
        );
    assert_eq!(check(&moved), passed(2, 0));
    let changed = moved.with(&format!("{NEW}/1_init.sql"), "CREATE TABLE A ();\n");
    assert_eq!(
        check(&changed),
        refused("  1_init does not say what it said\n")
    );
}

/// The one that is still right must not hide the other.
#[test]
fn a_changed_copy_beside_the_original_is_found_whichever_folder_it_is_in() {
    for (original, copy) in [(OLD, NEW), (NEW, OLD)] {
        let made = merged(original).with(&format!("{copy}/2_more.sql"), "CREATE TABLE c ();\n");
        assert_eq!(
            check(&made),
            refused("  2_more does not say what it said\n")
        );
    }
}

/// Somebody else's migration arrived after this branch was made. It is not missing here.
#[test]
fn what_was_merged_after_this_branch_was_made_is_nothing_to_it() {
    let made = merged(NEW);
    git(made.path(), &["switch", "--quiet", "merged"]).unwrap();
    let made = made
        .with(&format!("{NEW}/3_theirs.sql"), "CREATE TABLE c ();\n")
        .committed();
    git(made.path(), &["switch", "--quiet", "dev"]).unwrap();
    assert_eq!(check(&made), passed(2, 0));
    let edited = made.with(&format!("{NEW}/2_more/migration.sql"), "");
    assert_eq!(
        check(&edited),
        refused("  2_more does not say what it said\n")
    );
}

/// The list is written by hand, so a file can be there that no database ever sees.
#[test]
fn a_migration_that_nothing_applies_is_found() {
    let made = merged(NEW).with(&format!("{NEW}/3_last.sql"), "CREATE TABLE c ();\n");
    let ran = check(&made);
    assert_eq!((ran.code, ran.out.as_str()), (Some(1), ""));
    assert_eq!(
        ran.err,
        format!(
            "migrations: no database is given these, because {LIST} does not name them:\n  3_last\n"
        )
    );
    let mut made = made;
    for lines in [
        // A name that only begins like it does not count.
        format!("{TWO}    migration!(\"3_last_of_all\"),\n"),
        // Neither does one in a comment, however much it looks like an entry.
        format!("{TWO}\n    // migration!(\"3_last\"),\n"),
        format!("    // \"3_last\" comes after these.\n{TWO}"),
    ] {
        made = made.with(LIST, list(&lines));
        assert_eq!(check(&made), ran, "{lines}");
    }
    // Nor does one that stands where no database looks.
    let elsewhere = format!(
        "{}const OLD: &[&str] = &[\n    \"3_last\",\n];\n",
        list(TWO)
    );
    assert_eq!(check(&made.with(LIST, &elsewhere)), ran);
}

/// What is not an entry can take the ones around it off the list, and they would still look like entries.
#[test]
fn a_list_that_is_written_in_another_way_is_refused() {
    let mut made = merged(NEW).with(&format!("{NEW}/3_last.sql"), "CREATE TABLE c ();\n");
    let last = "    migration!(\"3_last\"),\n";
    let refused = |why: &str| Ran {
        code: Some(2),
        out: String::new(),
        err: format!("migrations could not run: {why}\n"),
    };
    for (lines, line) in [
        (format!("{TWO}    /*\n{last}    */\n"), "/*"),
        (format!("{TWO}    #[cfg(test)]\n{last}"), "#[cfg(test)]"),
        (
            TWO.replace("2_more\"),", "2_more\"), // \"3_last\""),
            "migration!(\"2_more\"), // \"3_last\"",
        ),
        (
            format!("{TWO}    /* migration!(\"3_last\"), */\n"),
            "/* migration!(\"3_last\"), */",
        ),
        (
            format!("{TWO}    (\"3_last\", \"\"),\n"),
            "(\"3_last\", \"\"),",
        ),
    ] {
        made = made.with(LIST, list(&lines));
        let why = format!("cannot parse the list in {LIST} - {line}");
        assert_eq!(check(&made), refused(&why), "{lines}");
    }
    // With two of them, nobody can tell which one counts, and neither with a comment that begins on the first line.
    let begins = "const MIGRATIONS: &[(&str, &str)] = &[";
    let why = format!("{LIST} has to have one list that begins with `{begins}`.");
    let entries = format!("{TWO}{last}");
    for lists in [
        format!("/*\n{}*/\n{}", list(&entries), list(TWO)),
        list(&entries).replace("&[\n", "&[ /*\n"),
        "pub(crate) const MIGRATIONS: &[&str] = &[\"1_init\", \"2_more\", \"3_last\"];\n"
            .to_owned(),
    ] {
        made = made.with(LIST, &lists);
        assert_eq!(check(&made), refused(&why), "{lists}");
    }
}

/// A workflow has no commit to name when a branch is new, and then its argument is empty.
#[test]
fn an_empty_argument_names_no_commit() {
    let made = merged(NEW);
    let place = ["update-ref", "refs/remotes/origin/dev", "merged"];
    git(made.path(), &place).unwrap();
    assert_eq!(xtask(made.path(), &["migrations", ""], &[]), passed(2, 0));
    remove(&made, &format!("{NEW}/2_more"));
    assert_eq!(
        xtask(made.path(), &["migrations", ""], &[]),
        refused("  2_more is not there any more\n")
    );
}

/// Every one of these could be taken for a branch that changed no migration.
#[test]
fn a_comparison_that_compares_nothing_is_not_a_pass() {
    let could_not_run = |made: &Repository, arguments: &[&str]| {
        let arguments: Vec<_> = arguments.iter().map(|word| (*word).to_owned()).collect();
        match run(made.path(), &arguments) {
            Err(Failure::CouldNotRun(why)) => why,
            other => panic!("{other:?}"),
        }
    };
    let made = merged(NEW);
    // There is no `origin/dev` here, and a branch called that in a clone is what it takes when it is
    // not told anything else.
    assert!(could_not_run(&made, &[]).contains("origin/dev"));
    assert!(could_not_run(&made, &[""]).contains("origin/dev"));
    assert!(could_not_run(&made, &["nowhere"]).contains("nowhere"));
    // The last one has Git compare this branch with itself.
    for arguments in [&["merged", "dev"][..], &["", ""], &["--octopus"]] {
        assert!(could_not_run(&made, arguments).starts_with("name one commit"));
    }

    let elsewhere = merged("db/migrations");
    assert_eq!(
        could_not_run(&elsewhere, &["merged"]),
        format!(
            "merged has no migration in {NEW}/ or {OLD}/. If they have moved, this has to know \
             where to."
        )
    );
    // Without a common ancestor there is nothing that was merged.
    git(made.path(), &["switch", "--quiet", "--orphan", "alone"]).unwrap();
    let alone = made.with("a.txt", "a\n").committed();
    could_not_run(&alone, &["merged"]);

    let made = merged(NEW);
    remove(&made, LIST);
    assert_eq!(
        could_not_run(&made, &["merged"]),
        format!("{LIST} is not there, and it has the list of what a database is given.")
    );
}

/// What is staged is what lands, whatever is on the disk.
#[test]
fn an_edit_that_is_not_staged_neither_fails_nor_hides_anything() {
    let made = merged(NEW);
    let first = format!("{NEW}/1_init/migration.sql");
    fs::write(made.path().join(&first), "DROP TABLE a;\n").unwrap();
    assert_eq!(check(&made), passed(2, 0));
    git(made.path(), &["add", "--", &first]).unwrap();
    fs::write(made.path().join(&first), "CREATE TABLE a ();\n").unwrap();
    assert_eq!(
        check(&made),
        refused("  1_init does not say what it said\n")
    );
}
