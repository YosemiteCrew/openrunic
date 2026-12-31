//! The line between a path a check may open and one it may not.

use openrunic_xtask::safe_path::resolve_within;
use std::path::{Path, PathBuf};

const FOLDER: &str = "/tmp/openrunic-safe-path/crates/api";

#[test]
fn a_path_inside_the_folder_is_given_in_full() {
    for (path, full) in [
        ("src/a.ts", "/tmp/openrunic-safe-path/crates/api/src/a.ts"),
        (
            "./src//b/../a.ts",
            "/tmp/openrunic-safe-path/crates/api/src/a.ts",
        ),
        (
            "../api/src/a.ts",
            "/tmp/openrunic-safe-path/crates/api/src/a.ts",
        ),
        (
            "/tmp/openrunic-safe-path/crates/api/src/a.ts",
            "/tmp/openrunic-safe-path/crates/api/src/a.ts",
        ),
        (".", FOLDER),
        ("", FOLDER),
    ] {
        assert_eq!(
            resolve_within(Path::new(FOLDER), path),
            Some(PathBuf::from(full)),
            "{path}"
        );
    }
}

#[test]
fn a_path_that_leads_out_of_the_folder_is_refused() {
    for path in [
        "../web/src/a.ts",
        "src/../../web/src/a.ts",
        "..",
        "../../../../../../..",
        "/etc/passwd",
    ] {
        assert_eq!(resolve_within(Path::new(FOLDER), path), None, "{path}");
    }
}

/// The names start with the name of the folder, and they are other folders and files.
#[test]
fn a_neighbour_with_a_longer_name_is_not_inside() {
    for path in ["../api-generated/src/a.ts", "../api.bak"] {
        assert_eq!(resolve_within(Path::new(FOLDER), path), None, "{path}");
    }
}

#[test]
fn a_folder_given_from_here_is_read_from_here() {
    let here = std::env::current_dir().unwrap();
    assert_eq!(
        resolve_within(Path::new("src"), "lib.rs"),
        Some(here.join("src/lib.rs"))
    );
    assert_eq!(resolve_within(Path::new("."), "../elsewhere"), None);
    assert_eq!(
        resolve_within(Path::new("src/.."), "src"),
        Some(here.join("src"))
    );
    assert_eq!(resolve_within(Path::new(""), "src"), None);
}
