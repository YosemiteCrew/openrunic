//! An image that does not say what our program was built from.

use crate::support::{Ran, Repository, xtask};
use serde_json::json;

const DOCKERFILE: &str = "crates/api/Dockerfile";

/// Runs the task on this list.
fn look_at(list: &str) -> Ran {
    let made = Repository::new().with("api.json", list);
    xtask(
        made.path(),
        &["image-contents", "api.json", DOCKERFILE],
        &[],
    )
}

/// A list of packages of these kinds, with some of what syft says besides.
fn list(kinds: &[&str]) -> String {
    let package = |kind| json!({ "name": "made-up", "version": "1.0.0", "type": kind });
    let artifacts: Vec<_> = kinds.iter().map(package).collect();
    json!({ "artifacts": artifacts, "source": { "type": "image" } }).to_string()
}

#[test]
fn it_says_how_many_packages_are_in_an_image() {
    assert_eq!(
        look_at(&list(&["deb", "rust-crate", "binary", "rust-crate", "deb"])),
        Ran {
            code: Some(0),
            out: "2 Rust packages, and 5 in all\n".to_owned(),
            err: String::new(),
        }
    );
}

#[test]
fn an_image_without_a_rust_package_is_refused_however_much_else_is_in_it() {
    for (kinds, all) in [(&["deb", "binary", "rust"][..], 3), (&[], 0)] {
        assert_eq!(
            look_at(&list(kinds)),
            Ran {
                code: Some(1),
                out: format!(
                    "0 Rust packages, and {all} in all\n::error file={DOCKERFILE}::\
                     Nothing in the image says what our program was built from.\n"
                ),
                err: "image-contents: it does when the program is built with `cargo auditable`.\n"
                    .to_owned(),
            }
        );
    }
}

#[test]
fn a_list_that_cannot_be_read_is_not_an_image_without_packages() {
    let no_kind = r#"{ "artifacts": [{ "type": "rust-crate" }, { "name": "made-up" }] }"#;
    for list in ["", "no list", "{}", r#"{ "artifacts": null }"#, no_kind] {
        let ran = look_at(list);
        assert_eq!(ran.code, Some(2), "{list}: {ran:?}");
        assert!(
            ran.err
                .starts_with("image-contents could not run: api.json: "),
            "{ran:?}"
        );
        assert_eq!(ran.out, "");
    }
    let arguments = ["image-contents", "nowhere.json", DOCKERFILE];
    let ran = xtask(Repository::new().path(), &arguments, &[]);
    assert_eq!(ran.code, Some(2));
    assert!(
        ran.err
            .starts_with("image-contents could not run: nowhere.json: "),
        "{ran:?}"
    );
}

#[test]
fn it_needs_a_list_and_a_dockerfile() {
    let made = Repository::new().with("api.json", list(&["rust-crate"]));
    for arguments in [
        &["image-contents"][..],
        &["image-contents", "api.json"],
        &["image-contents", "api.json", DOCKERFILE, "web.json"],
    ] {
        let ran = xtask(made.path(), arguments, &[]);
        assert_eq!(ran.code, Some(2), "{arguments:?}: {ran:?}");
        assert_eq!(
            ran.err,
            "image-contents could not run: it needs the list that syft has made of an image, and the \
             Dockerfile of it.\n"
        );
    }
}
