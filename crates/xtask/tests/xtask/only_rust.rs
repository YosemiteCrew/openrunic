//! Scripts, and shell in a workflow, in small files that have it.

use openrunic_xtask::only_rust::{
    ACTIONS, PROGRAMS, SCRIPTS_HERE, SHELL_HERE, scripts, shell, unknown,
};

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
        file(".husky/pre-push", "exec something \"$@\"\n"),
        file(
            "hooks/pre-push",
            "#!/usr/bin/env -S A=${A}:/b cargo xtask hook\n# Text.\n",
        ),
        file("crates/api/src/main.rs", "#![forbid(unsafe_code)]\n"),
        file("docs/scripts.md", "Run `start.sh`.\n"),
        file("LICENSE", "No ending, and no script.\n"),
    ];
    assert_eq!(
        scripts(&files, &[(".husky/", "an old clone")]),
        [
            "ops/start.sh is a script",
            "tools/count is a script",
            "web/page.tsx is a script"
        ]
    );
    assert_eq!(scripts(&files[3..], &[]), [".husky/pre-push is a script"]);
}

/// It is what Git starts, so there is no shell between Git and the program.
#[test]
fn a_file_that_has_cargo_started_is_no_script_and_everything_near_that_is_one() {
    for first in [
        "#!/usr/bin/env -S A=cargo sh",
        "#!/usr/bin/env -S sh cargo",
        "#!/usr/bin/env -S",
        "#!/usr/bin/env cargo",
        "#!/bin/sh cargo",
    ] {
        let files = [file("hooks/pre-push", &format!("{first}\ncargo\n"))];
        assert_eq!(
            scripts(&files, &[]),
            ["hooks/pre-push is a script"],
            "{first}"
        );
    }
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

/// One that nobody knows here could be another gate, or run a script that a workflow gives it.
#[test]
fn an_action_that_nobody_knows_is_found() {
    let text = "\
jobs:
  look:
    uses: \"somebody/else/.github/workflows/look.yml@v1\"
    steps:
      - uses: actions/checkout@55cc8345 # v6
      - name: Look
        uses: ./.github/actions/xtask
      - name: Look again
        uses: actions/github-script@55cc8345
      - run: xtask phi
";
    let files = [
        file(".github/workflows/a.yml", text),
        file("docs/a.yml", "uses: somebody/there@v1\n"),
    ];
    let programs = [("xtask", "it is ours")];
    let actions = [("actions/checkout", "it gets the files")];
    assert_eq!(
        unknown(&files, &programs, &actions),
        [
            ".github/workflows/a.yml, line 3: nothing here says what the action \
             somebody/else/.github/workflows/look.yml does",
            ".github/workflows/a.yml, line 9: nothing here says what the action actions/github-script does",
        ]
    );
}

#[test]
fn what_no_workflow_uses_any_more_leaves_the_lists() {
    let files = [
        file(".github/workflows/a.yml", "      - run: xtask phi\n"),
        file("docs/a.md", "uses: actions/checkout\nrun: gh pr\n"),
    ];
    assert_eq!(
        unknown(
            &files,
            &[("gh", "it asks GitHub"), ("xtask", "it is ours")],
            &[("actions/checkout", "it gets the files")]
        ),
        [
            "gh is on a list, and no workflow uses it",
            "actions/checkout is on a list, and no workflow uses it"
        ]
    );
}

#[test]
fn everything_on_a_list_of_this_repository_has_a_reason() {
    let lists = [PROGRAMS, ACTIONS, SCRIPTS_HERE].concat();
    assert!(lists.iter().all(|(_, why)| why.contains(' ')));
    assert!(SHELL_HERE.iter().all(|(_, _, why)| why.contains(' ')));
}
