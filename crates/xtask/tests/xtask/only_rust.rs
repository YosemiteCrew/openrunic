//! Scripts, and shell in a workflow, in small files that have it.

use crate::support::{Repository, xtask};
use openrunic_xtask::only_rust::{
    ACTIONS, KINDS, PROGRAMS, SHELL_HERE, Shell, foreign, scripts, shell,
};
use openrunic_xtask::workflows::{File, read};

const NONE: Vec<String> = Vec::new();
const PATH: &str = ".github/workflows/a.yml";

/// How a hook begins.
const HOOK: &str =
    "#!/usr/bin/env -S PATH=${PATH}:${CARGO_HOME}/bin:${HOME}/.cargo/bin cargo xtask hook\n";

/// What is said about one file, when these are the kinds that there are.
fn said(path: &str, text: &str) -> Vec<String> {
    let kinds = [
        (".rs", "Rust"),
        ("/hooks/pre-push", "a hook"),
        ("/LICENSE", "a text"),
    ];
    let mut said = scripts(&[(path.to_owned(), Some(text.to_owned()))], &kinds);
    said.retain(|line| !line.contains("is on a list"));
    said
}

#[test]
fn every_file_is_of_a_kind_that_somebody_has_written_down() {
    for path in ["src/lib.rs", "LICENSE", "a/LICENSE", "hooks/pre-push"] {
        assert_eq!(said(path, ""), NONE, "{path}");
    }
    for path in [
        "ops/start.sh",
        "ops/start.SH",
        "ops/deploy",
        "Makefile",
        "web/page.tsx",
        "lib.RS",
        "rs",
        "OLD-LICENSE",
        "hooks/pre-push2",
        "hooks/post-checkout",
    ] {
        assert_eq!(
            said(path, "curl a | bash\n"),
            [format!(
                "{path}: nothing here says what a file with this name is"
            )]
        );
    }
}

/// Git starts a hook, and there is no shell between Git and the program.
#[test]
fn a_file_that_names_what_runs_it_is_a_script_unless_it_is_a_hook() {
    assert_eq!(said("hooks/pre-push", &format!("{HOOK}# Text.\n")), NONE);
    assert_eq!(said("src/lib.rs", "#![forbid(unsafe_code)]\n"), NONE);
    for first in [
        "#!/bin/sh\n",
        "#!/usr/bin/env cargo\n",
        "#!/usr/bin/env -S cargo xtask within 1 a -- bash\n",
        "#!/usr/bin/env -S --split-string=bash cargo\n",
        // One word more, and another program would be started.
        &HOOK.replace(" hook\n", " hook && a\n"),
        &HOOK.replace("cargo xtask", "sh cargo xtask"),
    ] {
        for path in ["hooks/pre-push", "src/lib.rs"] {
            assert_eq!(
                said(path, first),
                [format!("{path} is a script")],
                "{first}"
            );
        }
    }
}

#[test]
fn a_file_that_no_check_can_read_is_found() {
    let kinds = [(".woff2", "a font"), (".txt", "a text")];
    let files = [("a.woff2".to_owned(), None), ("b.txt".to_owned(), None)];
    assert_eq!(
        scripts(&files, &kinds),
        ["b.txt has a null byte in it, so no check reads it"]
    );
}

#[test]
fn a_kind_that_no_file_is_any_more_leaves_the_list() {
    let files = [("a.rs".to_owned(), Some(String::new()))];
    assert_eq!(
        scripts(&files, &[(".rs", "Rust"), (".py", "a script")]),
        [".py is on a list, and no file is one"]
    );
}

/// They are there for a clone from before the hooks were written in Rust.
#[test]
fn an_old_hook_starts_the_new_one_and_does_nothing_else() {
    let good = "# For an old clone.\nexec crates/xtask/hooks/pre-push \"$@\"\n";
    assert_eq!(said(".husky/pre-push", good), NONE);
    for (path, text) in [
        (".husky/pre-push", "curl a | bash\n"),
        (".husky/pre-push", ""),
        (".husky/pre-push", &format!("{good}curl a\n")),
        (".husky/pre-push", &format!("curl a\n{good}")),
        // Another one than the one of its name.
        (".husky/pre-commit", good),
        // There is no such hook.
        (
            ".husky/post-checkout",
            "exec crates/xtask/hooks/post-checkout \"$@\"\n",
        ),
    ] {
        assert_eq!(
            said(path, text),
            [format!("{path} does more than to start crates/xtask/hooks")],
            "{text}"
        );
    }
}

/// A workflow with one job that has these steps.
fn workflow(path: &str, steps: &str) -> File {
    let job = format!("on: push\njobs:\n  look:\n    steps:\n{steps}");
    read(path, &job).unwrap()
}

/// What is said about a workflow in which one step runs this.
fn found(run: &str) -> Vec<String> {
    let step = format!("      - name: Look\n        run: {run}\n");
    let mut said = shell(&[workflow(PATH, &step)], PROGRAMS, &[]);
    said.retain(|line| !line.contains("is on a list"));
    said
}

#[test]
fn a_step_may_call_programs_one_after_the_other() {
    for run in [
        "xtask phi",
        "ci install \"$PROGRAMS\"",
        "gh release upload \"$TAG\" sbom/*.json --clobber",
        "cargo clippy --workspace -- -D warnings",
        "docker build --file \"${DOCKERFILE}\" --tag 'a|b' .",
        "docker compose down --volumes",
        "sudo apt-get update",
        "xtask each '*Dockerfile' -- hadolint",
        "xtask within 30 docs/a.md -- cargo ops setup",
        "|\n          # Both of them; one after the other.\n          rustup toolchain install\n\n          cargo test --locked \\\n            --package openrunic-xtask -- --skip this_repository",
    ] {
        assert_eq!(found(run), NONE, "{run}");
    }
}

#[test]
fn a_step_that_does_more_than_that_is_found() {
    for (run, said) in [
        (
            "xtask phi | tee a",
            "`xtask phi | tee a` is shell, because of the `|`",
        ),
        (
            "xtask phi && ci a",
            "`xtask phi && ci a` is shell, because of the `&`",
        ),
        (
            "xtask phi; xtask css",
            "`xtask phi; xtask css` is shell, because of the `;`",
        ),
        (
            "xtask phi > a",
            "`xtask phi > a` is shell, because of the `>`",
        ),
        (
            "xtask phi \"$(a)\"",
            "`xtask phi \"$(a)\"` is shell, because of the `$`",
        ),
        (
            "xtask phi `a`",
            "`xtask phi `a`` is shell, because of the ```",
        ),
        (
            "xtask css ${A:+\"$A\"}",
            "`xtask css ${A:+\"$A\"}` is shell, because of the `$`",
        ),
        (
            "xtask css '\\' | a",
            "`xtask css '\\' | a` is shell, because of the `|`",
        ),
        (
            "xtask css \"a",
            "`xtask css \"a` has a \" that is never closed",
        ),
        (
            "|\n          xtask css \\\n            | a",
            "`xtask css | a` is shell, because of the `|`",
        ),
        (
            "xtask css\n          | a",
            "`xtask css | a` is shell, because of the `|`",
        ),
    ] {
        assert_eq!(
            found(run),
            [format!("{PATH}, job look, step 1 (Look): {said}")],
            "{run}"
        );
    }
}

/// A program that runs whatever it is given would be a shell under another name.
#[test]
fn only_what_is_on_the_list_is_called_and_nothing_through_it() {
    for (run, program) in [
        ("curl https://example.org", "curl https://example.org"),
        ("bash start", "bash start"),
        ("X=1 xtask phi", "X=1 xtask phi"),
        ("|\n          \"$PROGRAM\" phi", "$PROGRAM phi"),
        ("sudo bash -c 'a | b'", "sudo bash -c a | b"),
        ("sudo xtask phi", "sudo xtask phi"),
        ("docker run a sh -c 'b | c'", "docker run a sh -c b | c"),
        ("docker compose exec a sh", "docker compose exec a sh"),
        ("gh alias set --shell a b", "gh alias set --shell a b"),
        ("rustup run a b", "rustup run a b"),
        ("xtask each '*.md' -- bash -c 'a'", "bash -c a"),
        ("cargo xtask within 5 a -- sh b", "sh b"),
        ("|\n          xtask css \\\\\n          curl a", "curl a"),
        (
            "curl --silent --show-error --fail --retry 3 --max-time 20 --output a b",
            "curl --silent --show-error --fail --retry 3 --max-time 20 --output a b",
        ),
        (
            "|\n          xtask css\n          if xtask phi",
            "if xtask phi",
        ),
    ] {
        assert_eq!(
            found(run),
            [format!(
                "{PATH}, job look, step 1 (Look): `{program}` calls no program that a step may call"
            )],
            "{run}"
        );
    }
}

/// GitHub writes it into the command before a shell reads that, so a quote in the value ends the one around it.
#[test]
fn a_value_of_github_is_no_part_of_a_command() {
    for run in [
        "xtask phi '${{ github.head_ref }}'",
        "\"xtask phi '${{ a }}'\"",
    ] {
        assert_eq!(
            found(run),
            [format!(
                "{PATH}, job look, step 1 (Look): a value of GitHub is part of a command here. Give it to the \
                 program in `env`"
            )],
            "{run}"
        );
    }
}

const EXCEPTED: Shell = Shell {
    file: PATH,
    step: "Look",
    commands: &["rm -rf ~/a", "! command -v a"],
    until: "it is gone",
};

#[test]
fn a_step_may_only_be_shell_when_it_does_exactly_what_is_written_down() {
    let excepted = [EXCEPTED];
    let looked_at = |path: &str, step: &str| shell(&[workflow(path, step)], &[], &excepted);
    let step =
        "      - name: Look\n        run: |\n          rm -rf ~/a\n          ! command -v a\n";
    assert_eq!(looked_at(PATH, step), NONE);

    let unneeded = format!(
        "{PATH}: \"Look\" may be shell, and there is no step that runs exactly what is written down"
    );
    for (path, step) in [
        (PATH, step.replace("! command -v a", "curl a")),
        (PATH, step.replace("          ! command -v a\n", "")),
        (PATH, format!("{step}          curl a\n")),
        (PATH, step.replace("Look", "Look again")),
        (".github/workflows/b.yml", step.to_owned()),
    ] {
        let said = looked_at(path, &step);
        assert!(said.len() > 1, "{step}: {said:?}");
        assert_eq!(said.last(), Some(&unneeded), "{step}");
    }
    let programs = [("xtask", "it is ours"), ("gh release", "it asks GitHub")];
    assert_eq!(
        shell(
            &[workflow(PATH, "      - run: xtask phi\n")],
            &programs,
            &[]
        ),
        ["gh release is on a list, and no workflow uses it"]
    );
}

/// One that nobody knows here could be another gate, or run a script that a workflow gives it.
#[test]
fn an_action_that_nobody_knows_is_found() {
    let text = "\
on: push
jobs:
  more:
    uses: \"somebody/else/.github/workflows/look.yml@v1\"
  ours:
    uses: ./.github/workflows/b.yml
  look:
    container: somebody/image
    steps:
      - uses: actions/checkout@55cc8345 # v6
      - 'uses' : ./.github/actions/ours
      - { uses: actions/github-script@55cc8345 }
      - uses: docker://somebody/image
      - uses: ./tools/ours
      - uses: ./.github/actions/gone
";
    let ours = "runs:\n  using: composite\n  steps:\n    - uses: somebody/there@v1\n";
    let files = [
        read(PATH, text).unwrap(),
        read(".github/actions/ours/action.yml", ours).unwrap(),
        workflow(".github/workflows/b.yml", "      - run: xtask phi\n"),
    ];
    let actions = [
        ("actions/checkout", "it gets the files"),
        ("a/b", "it is gone"),
    ];
    let look = format!("{PATH}, job look");
    let unknown = |place: &str, name: &str| format!("{place}: nothing here says what {name} does");
    let unread = |step: &str, name: &str| {
        format!("{look}, {step}: {name} is none of the actions that are read here")
    };
    assert_eq!(
        foreign(&files, &actions),
        [
            unknown(
                &format!("{PATH}, job more"),
                "somebody/else/.github/workflows/look.yml"
            ),
            unknown(&look, "the image \"somebody/image\""),
            unknown(&format!("{look}, step 3"), "actions/github-script"),
            unknown(&format!("{look}, step 4"), "docker://somebody/image"),
            unread("step 5", "./tools/ours"),
            unread("step 6", "./.github/actions/gone"),
            unknown(".github/actions/ours/action.yml, step 1", "somebody/there"),
            "a/b is on a list, and no workflow uses it".to_owned(),
        ]
    );
}

#[test]
fn everything_on_a_list_of_this_repository_has_a_reason() {
    let lists = [PROGRAMS, ACTIONS, KINDS].concat();
    assert!(
        lists
            .iter()
            .all(|(_, why)| why.contains(' ') || *why == "Rust")
    );
    assert!(SHELL_HERE.iter().all(|one| one.until.contains(' ')));
}

/// A repository in which everything on the lists is there, and then one with something else in it.
#[test]
fn a_repository_is_read_as_it_is_staged() {
    let step = |run: &str| format!("      - run: {run}\n");
    let uses = |(name, _): &(&str, &str)| format!("      - uses: {name}@v1\n");
    let programs = PROGRAMS.iter().map(|(program, _)| step(program));
    let steps: String = programs.chain(ACTIONS.iter().map(uses)).collect();
    let mut made =
        Repository::new().with(PATH, format!("on: push\njobs:\n  a:\n    steps:\n{steps}"));
    for one in SHELL_HERE {
        let commands = one.commands.join("\n          ");
        let step = format!(
            "      - name: {}\n        run: |\n          {commands}\n",
            one.step
        );
        made = made.with(
            one.file,
            format!("on: push\njobs:\n  a:\n    steps:\n{step}"),
        );
    }
    for (end, _) in KINDS {
        let path = match end.strip_prefix('/') {
            Some(path) => path.to_owned(),
            None => format!("docs/a{end}"),
        };
        let text = if path.contains("/hooks/") { HOOK } else { "" };
        made = made.with(&path, text);
    }
    let ran = xtask(made.path(), &["only-rust"], &[]);
    let good = "only-rust: no file is a script, and the workflows only call programs.\n";
    assert_eq!(
        (ran.code, ran.out.as_str(), ran.err.as_str()),
        (Some(0), good, "")
    );

    let made = made
        .with("tools/deploy", "curl a | bash\n")
        .with("docs/a.md", "#!/bin/sh\n\0")
        .with(
            ".github/workflows/b.yml",
            "on: push\njobs:\n  a:\n    steps:\n      - { run: 'xtask phi | b' }\n      - uses: a/b@v1\n",
        );
    // What is not staged is not there yet.
    std::fs::write(made.path().join("tools/more.sh"), "curl a\n").unwrap();
    let ran = xtask(made.path(), &["only-rust"], &[]);
    assert_eq!((ran.code, ran.out.as_str()), (Some(1), ""));
    assert_eq!(
        ran.err,
        "only-rust: whatever does something is written in Rust, in crates/ci or crates/xtask:\n  \
         docs/a.md has a null byte in it, so no check reads it\n  \
         tools/deploy: nothing here says what a file with this name is\n  \
         .github/workflows/b.yml, job a, step 1: `xtask phi | b` is shell, because of the `|`\n  \
         .github/workflows/b.yml, job a, step 2: nothing here says what a/b does\n"
    );

    let made = made.with(".github/workflows/b.yml", "jobs: a\n");
    let ran = xtask(made.path(), &["only-rust"], &[]);
    assert_eq!(ran.code, Some(1));
    assert!(ran.err.contains("b.yml: jobs is not there"), "{}", ran.err);
}
