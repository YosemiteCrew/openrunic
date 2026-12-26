use crate::support::Repository;
use openrunic_xtask::{Failure, repo};

#[test]
fn every_tracked_file_is_listed_whatever_it_is_called() {
    let made = Repository::new()
        .with("a file.md", "x")
        .with("ünder/ström.txt", "x")
        .with("b", "");
    assert_eq!(
        repo::tracked_files(made.path()),
        Ok(vec![
            "a file.md".into(),
            "b".into(),
            "ünder/ström.txt".into()
        ])
    );
}

#[test]
fn a_folder_that_is_no_repository_could_not_be_looked_at() {
    let nowhere = std::env::temp_dir();
    assert!(
        matches!(repo::tracked_files(&nowhere), Err(Failure::CouldNotRun(why)) if why.starts_with("git ls-files -z: "))
    );
}
