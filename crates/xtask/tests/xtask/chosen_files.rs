//! Which files a check looks at.

use crate::support::Repository;
use openrunic_xtask::Failure;
use openrunic_xtask::chosen_files::chosen_files;
use std::fs;

#[test]
fn every_file_that_could_be_in_the_next_commit_is_chosen() {
    let repository = Repository::new()
        .with(".gitignore", "built/\n")
        .with("docs/a b é.md", "")
        .with("gone.md", "")
        .committed();
    let folder = repository.path();
    fs::write(folder.join("new.md"), "").unwrap();
    fs::create_dir(folder.join("built")).unwrap();
    fs::write(folder.join("built/page.md"), "").unwrap();
    fs::remove_file(folder.join("gone.md")).unwrap();

    let chosen = chosen_files(folder, &[]).unwrap();
    assert_eq!(chosen, [".gitignore", "docs/a b é.md", "new.md"]);
}

/// The hook names files in a folder that no Git knows, and it names them in full.
#[test]
fn a_file_can_be_named_from_the_top_or_in_full() {
    let repository = Repository::new().with("docs/a.md", "").with("b.md", "");
    let docs = repository.path().join("docs");
    let in_full = docs.join("a.md");
    for (top, name) in [
        (repository.path(), "docs/a.md"),
        (repository.path(), "docs/../docs/a.md"),
        (repository.path(), in_full.to_str().unwrap()),
    ] {
        assert_eq!(chosen_files(top, &[name]).unwrap(), ["docs/a.md"], "{name}");
    }
    fs::remove_dir_all(repository.path().join(".git")).unwrap();
    assert_eq!(chosen_files(&docs, &["a.md"]).unwrap(), ["a.md"]);
}

/// A check that found nothing to look at under a name would call it clean.
#[test]
fn a_name_that_leads_to_no_file_of_the_repository_is_refused() {
    let other = Repository::new().with("a.md", "");
    let other = other.path().join("a.md");
    let repository = Repository::new().with("docs/a.md", "");
    for name in ["docs/b.md", "docs", "", "../a.md", other.to_str().unwrap()] {
        let refused = Failure::CouldNotRun(format!(
            "there is no file {name}, looking from the top of the repository"
        ));
        assert_eq!(chosen_files(repository.path(), &[name]), Err(refused));
    }
}

/// What a link leads to is looked at where it is. What is written through one that leads out of the
/// repository changes something else.
#[cfg(unix)]
#[test]
fn a_link_is_not_a_way_out_of_the_repository() {
    use std::os::unix::fs::symlink;
    let other = Repository::new().with("a.md", "");
    let repository = Repository::new().with("docs/a.md", "");
    let folder = repository.path();
    symlink("docs/a.md", folder.join("in.md")).unwrap();
    symlink(other.path(), folder.join("out")).unwrap();

    assert_eq!(chosen_files(folder, &[]).unwrap(), ["docs/a.md"]);
    assert_eq!(chosen_files(folder, &["in.md"]).unwrap(), ["docs/a.md"]);
    assert!(chosen_files(folder, &["out/a.md"]).is_err());
}
