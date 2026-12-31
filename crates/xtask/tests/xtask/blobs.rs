//! Reading the tree a check judges.

use crate::support::Repository;
use openrunic_xtask::Failure;
use openrunic_xtask::blobs::{Tracked, batch, index, texts, tracked};
use openrunic_xtask::repo::git;

fn could_not<T: std::fmt::Debug>(result: Result<T, Failure>) -> String {
    match result {
        Err(Failure::CouldNotRun(why)) => why,
        other => panic!("{other:?}"),
    }
}

fn paths(files: &[Tracked]) -> Vec<&str> {
    files.iter().map(|file| file.path.as_str()).collect()
}

#[test]
fn what_is_read_is_what_is_staged_and_not_what_is_on_the_disk() {
    let made = Repository::new()
        .with("a file.md", "staged")
        .with("ünder/ström.txt", "größer\n")
        .with("empty", "")
        .with("again.md", "staged");
    std::fs::write(made.path().join("a file.md"), "edited").unwrap();
    std::fs::write(made.path().join("new.md"), "new").unwrap();

    let files = tracked(made.path()).unwrap();
    assert_eq!(
        paths(&files),
        ["a file.md", "again.md", "empty", "ünder/ström.txt"]
    );
    assert_eq!(
        texts(made.path(), &files).unwrap(),
        [
            Some("staged".to_owned()),
            Some("staged".to_owned()),
            Some(String::new()),
            Some("größer\n".to_owned())
        ]
    );
    assert_eq!(texts(made.path(), &[]), Ok(vec![]));
}

#[test]
fn more_files_are_read_than_a_pipe_holds() {
    let long = "a line that is not very long\n".repeat(10);
    let made = Repository::new()
        .with("1.txt", format!("1{long}"))
        .with("2.txt", format!("2{long}"));
    let files = tracked(made.path()).unwrap();
    let many: Vec<_> = files.iter().cycle().take(3_000).cloned().collect();
    let read = texts(made.path(), &many).unwrap();
    assert_eq!(read.len(), 3_000);
    assert_eq!(read[2_999].as_deref(), Some(format!("2{long}").as_str()));
}

#[cfg(unix)]
#[test]
fn a_link_is_not_followed_out_of_the_repository() {
    let elsewhere = Repository::new().with("outside.txt", "not for a check to read");
    let target = elsewhere.path().join("outside.txt");
    let made = Repository::new().with("plain.txt", "plain");
    std::os::unix::fs::symlink(&target, made.path().join("link.txt")).unwrap();
    git(made.path(), &["add", "link.txt"]).unwrap();

    assert_eq!(paths(&tracked(made.path()).unwrap()), ["plain.txt"]);

    // Even asked for by name, a link holds the path it points to and nothing of what is there.
    let object = git(made.path(), &["rev-parse", ":link.txt"]).unwrap();
    let link = Tracked {
        path: "link.txt".into(),
        object: String::from_utf8(object).unwrap().trim().into(),
    };
    assert_eq!(
        texts(made.path(), &[link]),
        Ok(vec![Some(target.display().to_string())])
    );
}

#[test]
fn a_binary_file_has_no_text() {
    let made = Repository::new()
        .with("picture.png", b"\x89PNG\0\0")
        .with("latin", b"caf\xe9");
    let files = tracked(made.path()).unwrap();
    assert_eq!(
        texts(made.path(), &files),
        Ok(vec![Some("caf\u{fffd}".into()), None])
    );
}

#[test]
fn only_regular_files_are_listed() {
    let object = "b".repeat(40);
    let record = |mode: &str| format!("{mode} {object} 0\ta\tname").into_bytes();
    let file = Tracked {
        path: "a\tname".into(),
        object: object.clone(),
    };
    assert_eq!(index(&record("100644")), Ok(vec![file.clone()]));
    assert_eq!(index(&record("100755")), Ok(vec![file]));
    assert_eq!(index(&record("120000")), Ok(vec![]));
    assert_eq!(index(&record("160000")), Ok(vec![]));
}

#[test]
fn a_record_that_cannot_be_read_is_refused_and_not_passed_over() {
    let good = format!("100644 {} 0\tkept.md\0", "a".repeat(40));
    assert_eq!(paths(&index(good.as_bytes()).unwrap()), ["kept.md"]);
    for bad in [
        &b"not a record"[..],
        b"100644 aaaa\tshort",
        b"100644 aaaa 0\t\xff",
        b"100600 aaaa 0\ta mode that Git does not have",
    ] {
        let printed = [good.as_bytes(), bad, b"\0"].concat();
        let why = could_not(index(&printed));
        assert!(
            why.starts_with("git ls-files printed what it never prints: "),
            "{why}"
        );
    }
}

#[test]
fn an_answer_that_stops_early_is_refused_and_not_read_short() {
    assert_eq!(
        batch(b"aaaa blob 4\nabcd\n", 1),
        Ok(vec![Some("abcd".into())])
    );
    for (printed, asked, counted) in [
        (&b"aaaa blob 4\nabcd\n"[..], 2, "gave 1 of 2 files"),
        (b"aaaa blob 4", 1, "gave 0 of 1 files"),
        (b"aaaa blob 4\nab", 1, "gave 0 of 1 files"),
    ] {
        let why = could_not(batch(printed, asked));
        assert!(why.ends_with(counted), "{why}");
    }
}

#[test]
fn a_file_git_does_not_have_is_refused() {
    let made = Repository::new().with("plain.txt", "plain");
    let gone = Tracked {
        path: "gone.txt".into(),
        object: "c".repeat(40),
    };
    let why = could_not(texts(made.path(), std::slice::from_ref(&gone)));
    assert!(why.contains(&format!("{} missing", gone.object)), "{why}");

    let why = could_not(texts(&std::env::temp_dir(), &[gone]));
    assert!(why.starts_with("git cat-file --batch: fatal: "), "{why}");
}
