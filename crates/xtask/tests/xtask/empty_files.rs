//! Finding a file that a commit cut down to nothing.

use crate::support::{Repository, xtask};
use openrunic_xtask::Failure;
use openrunic_xtask::empty_files::{empty, run};

/// What Git prints for a file of this size.
fn record(size: &str, path: &str) -> String {
    format!("100644 blob {} {size:>7}\t{path}\0", "a".repeat(40))
}

#[test]
fn the_files_with_nothing_in_them_are_named() {
    let listed = [
        record("34523", "LICENSE"),
        record("0", "README.md"),
        record("10", "a.txt"),
        // Named in full. Nobody can act on a finding about `docs/release`.
        record("0", "docs/release notes.md"),
        record("0", "docs/a\ttab"),
        // Another repository inside this one has no size.
        record("-", "vendor/thing"),
    ];
    assert_eq!(
        empty(listed.concat().as_bytes()).unwrap(),
        ["README.md", "docs/release notes.md", "docs/a\ttab"]
    );
    assert_eq!(empty(b""), Ok(vec![]));
}

#[test]
fn a_record_that_cannot_be_read_is_refused_and_not_passed_over() {
    for bad in [
        "not a git ls-tree record".to_owned(),
        "100644 blob aaaa\tno size".to_owned(),
        "100644 blob aaaa 1 0\ttoo much".to_owned(),
        // What Git prints when it has lost the contents.
        record("BAD", "lost.md"),
    ] {
        let listed = [record("0", "README.md"), bad.clone()].concat();
        let bad = bad.trim_end_matches('\0');
        assert_eq!(
            empty(listed.as_bytes()),
            Err(Failure::CouldNotRun(format!(
                "git ls-tree printed what it never prints: {bad}"
            )))
        );
    }
    assert!(matches!(empty(b"\xff"), Err(Failure::CouldNotRun(_))));
}

/// Git lists the folder it is started in unless it is told otherwise, so a check that forgot to say
/// so would call the top of the repository clean from anywhere below it.
#[test]
fn an_empty_file_at_the_top_is_found_from_a_folder_below() {
    let made = Repository::new()
        .with("LICENSE", "")
        .with("ünder/nothing.txt", "")
        .with("deep/nested/kept.txt", "content\n")
        .committed();
    let ran = xtask(&made.path().join("deep/nested"), &["empty-files"], &[]);
    assert_eq!((ran.code, ran.out.as_str()), (Some(1), ""));
    assert_eq!(
        ran.err,
        "empty-files: these tracked files are empty:\n  LICENSE\n  ünder/nothing.txt\n\
         A file truncated to zero bytes reads as clean to every other gate here.\n\
         Restore the content, or delete the file if it is meant to be gone.\n"
    );
}

#[test]
fn a_repository_whose_files_all_have_something_in_them_is_clean() {
    let made = Repository::new()
        .with("LICENSE", "a licence\n")
        .with("deep/nested/kept.txt", "content\n")
        .committed();
    let ran = xtask(&made.path().join("deep/nested"), &["empty-files"], &[]);
    assert_eq!((ran.code, ran.err.as_str()), (Some(0), ""));
    assert_eq!(ran.out, "empty-files: no tracked file is empty.\n");
}

#[test]
fn what_counts_is_what_was_committed() {
    let made = Repository::new().with("LICENSE", "").committed();
    let restored = made.with("LICENSE", "a licence\n");
    assert!(matches!(run(restored.path(), &[]), Err(Failure::Found(_))));
    assert_eq!(run(restored.committed().path(), &[]), Ok(()));
}

#[test]
fn a_repository_with_no_commit_could_not_be_looked_at() {
    let made = Repository::new().with("LICENSE", "");
    assert!(matches!(
        run(made.path(), &[]),
        Err(Failure::CouldNotRun(_))
    ));
}
