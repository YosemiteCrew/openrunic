//! Scripts, and shell in a workflow, in small files that have it.

use openrunic_xtask::only_rust::{SCRIPTS_HERE, SHELL_HERE, scripts, shell};

type File = (String, String);

fn file(path: &str, text: &str) -> File {
    (path.to_owned(), text.to_owned())
}

const NONE: Vec<String> = Vec::new();

#[test]
fn a_script_is_known_by_its_name_or_by_its_first_line() {
    let files = [
        file("ops/start.sh", "echo made-up\n"),
        file("tools/count", "#!/usr/bin/env python3\n"),
        file("web/page.tsx", ""),
        file("crates/xtask/hooks/pre-push", "#!/bin/sh\n"),
        file("crates/api/src/main.rs", "#![forbid(unsafe_code)]\n"),
        file("docs/scripts.md", "Run `start.sh`.\n"),
        file("LICENSE", "No ending, and no script.\n"),
    ];
    let hooks = [("crates/xtask/hooks/", "Git starts them")];
    assert_eq!(
        scripts(&files, &hooks),
        [
            "ops/start.sh is a script",
            "tools/count is a script",
            "web/page.tsx is a script"
        ]
    );
    assert_eq!(
        scripts(&files[3..], &[])[0],
        "crates/xtask/hooks/pre-push is a script"
    );
}

#[test]
fn an_exception_that_nothing_needs_is_found() {
    let files = [file("crates/api/src/main.rs", "")];
    assert_eq!(
        scripts(&files, &[(".husky/", "an old clone")]),
        [".husky/ is an exception, and there is no script"]
    );
    let step = [(".github/workflows/a.yml", "Look", "until it is gone")];
    assert_eq!(
        shell(
            &[file(
                ".github/workflows/a.yml",
                "      - name: Look\n        run: ci install gh\n"
            )],
            &step
        ),
        [".github/workflows/a.yml: \"Look\" is an exception, and there is no shell in it"]
    );
}

fn found(run: &str) -> Vec<String> {
    shell(
        &[file(
            ".github/workflows/a.yml",
            &format!("      - name: Look\n        run: {run}\n"),
        )],
        &[],
    )
}

#[test]
fn a_step_may_call_programs_one_after_the_other() {
    for run in [
        "xtask phi",
        "ci install \"$PROGRAMS\"",
        "gh release upload \"$TAG\" sbom/*.json --clobber",
        "cargo clippy --workspace -- -D warnings",
        "docker build --file \"${DOCKERFILE}\" --tag 'a|b' .",
        "|\n          # Both of them; one after the other.\n          rustup toolchain install\n\n          cargo test --locked \\\n            --package openrunic-xtask -- --skip this_repository",
    ] {
        assert_eq!(found(run), NONE, "{run}");
    }
}

#[test]
fn a_step_that_does_more_than_that_is_found() {
    for (run, why) in [
        (
            "curl https://example.org",
            "`curl https://example.org` calls no program that a step may call",
        ),
        (
            "bash start",
            "`bash start` calls no program that a step may call",
        ),
        (
            "X=1 xtask phi",
            "`X=1 xtask phi` calls no program that a step may call",
        ),
        (
            "xtask phi | tee said",
            "`xtask phi | tee said` is shell, because of the `|`",
        ),
        (
            "xtask phi && xtask css",
            "`xtask phi && xtask css` is shell, because of the `&`",
        ),
        (
            "xtask phi; xtask css",
            "`xtask phi; xtask css` is shell, because of the `;`",
        ),
        (
            "xtask phi > said",
            "`xtask phi > said` is shell, because of the `>`",
        ),
        (
            "xtask phi \"$(date)\"",
            "`xtask phi \"$(date)\"` is shell, because of the `$`",
        ),
        (
            "xtask phi `date`",
            "`xtask phi `date`` is shell, because of the ```",
        ),
        (
            "xtask migrations ${BASE:+\"$BASE\"}",
            "`xtask migrations ${BASE:+\"$BASE\"}` is shell, because of the `$`",
        ),
        (
            "xtask phi \"a\" | b",
            "`xtask phi \"a\" | b` is shell, because of the `|`",
        ),
        (
            "|\n          xtask css\n          if xtask phi; then",
            "`if xtask phi; then` calls no program that a step may call",
        ),
        (
            "|\n          xtask css \\\n            | cat",
            "`xtask css | cat` is shell, because of the `|`",
        ),
    ] {
        assert_eq!(
            found(run),
            [format!(".github/workflows/a.yml, line 2: {why}")],
            "{run}"
        );
    }
}

#[test]
fn the_name_of_a_step_and_its_file_are_what_an_exception_is_for() {
    let text =
        "      - name: Look\n        run: a | b\n      - name: Look again\n        run: a | b\n";
    let files = [
        file(".github/workflows/a.yml", text),
        file("docs/a.yml", text),
    ];
    let step = [(".github/workflows/a.yml", "Look", "until it is gone")];
    let said = shell(&files, &step);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].starts_with(".github/workflows/a.yml, line 4: "),
        "{said:?}"
    );
}

#[test]
fn javascript_in_a_workflow_is_found() {
    let text = "      - name: Look\n        uses: actions/github-script@v8\n";
    assert_eq!(
        shell(&[file(".github/workflows/a.yml", text)], &[]),
        [".github/workflows/a.yml has a step in JavaScript"]
    );
}

#[test]
fn every_exception_of_this_repository_has_a_reason() {
    assert!(SCRIPTS_HERE.iter().all(|(_, why)| why.contains(' ')));
    assert!(SHELL_HERE.iter().all(|(_, _, why)| why.contains(' ')));
}
