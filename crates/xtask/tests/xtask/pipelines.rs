//! What goes wrong in a pipeline without being red, in small workflows that have it.

use crate::support::{Repository, xtask};
use openrunic_ci::TASKS;
use openrunic_xtask::pipelines::{
    File, aggregates, artifacts, gates, kept_program, own_program, uncalled,
};
use openrunic_xtask::verify::{LEFT_OUT, STEPS};

fn file(text: &str) -> [File; 1] {
    [(".github/workflows/ci.yaml".to_owned(), text.to_owned())]
}

/// The gates of a workflow, held against one step, one command that is left out, and two tasks.
fn held(workflow: &str) -> Vec<String> {
    gates(
        &file(workflow),
        &["cargo fmt --all --check", "xtask roadmap --check"],
        &[("cargo deny", "it needs cargo-deny")],
        &["roadmap"],
    )
    .unwrap()
}

/// One that has everything the lists above name, in each of the ways a command can stand there.
const COMPLETE: &str = "
      - run: cargo fmt --all --check
      - run: |
          xtask roadmap --check
          said=$(cargo deny \\
            --locked check | tee file)
";

#[test]
fn a_command_is_found_wherever_it_stands() {
    assert_eq!(held(COMPLETE), Vec::<String>::new());
    let unknown = |command: &str| {
        format!(
            ".github/workflows/ci.yaml runs `{command}`, which is no step of `cargo xtask verify` \
             and has no reason there"
        )
    };
    for (line, command) in [
        ("      - run: cargo audit --locked", "cargo audit --locked"),
        ("          cargo audit && echo yes", "cargo audit"),
        ("          yes | xtask phi - || failed=1", "xtask phi -"),
        ("          if ! xtask phi; then", "xtask phi"),
        ("          said=$(cargo audit)", "cargo audit"),
        ("          cargo \\\n            audit", "cargo audit"),
        // A gate that is asked for something else is another gate.
        ("          cargo fmt --check", "cargo fmt --check"),
        ("          xtask roadmap", "xtask roadmap"),
        ("          cargo deny-everything", "cargo deny-everything"),
    ] {
        assert_eq!(held(&format!("{COMPLETE}{line}\n")), [unknown(command)]);
    }
    for line in [
        "      # Not cargo audit, for a reason.",
        "      - name: Install cargo-audit and xtask",
        "          test -f crates/xtask/src/lib.rs",
        "          install target/debug/xtask ~/.cargo/bin/xtask",
        "      - name: What `cargo audit` said",
        "      - name: Run cargo audit",
    ] {
        assert_eq!(held(&format!("{COMPLETE}{line}\n")), Vec::<String>::new());
    }
}

#[test]
fn a_gate_that_left_ci_is_found() {
    let without = |line: &str| held(&COMPLETE.replace(line, ""));
    assert_eq!(
        without("      - run: cargo fmt --all --check\n"),
        ["no workflow runs `cargo fmt --all --check`, which is a step of `cargo xtask verify`"]
    );
    // One that only stands in a comment is not run.
    assert_eq!(
        held(&COMPLETE.replace("      - run: cargo fmt", "      # - run: cargo fmt")),
        ["no workflow runs `cargo fmt --all --check`, which is a step of `cargo xtask verify`"]
    );
    assert_eq!(
        held(&COMPLETE.replace("cargo deny", "true")),
        ["`cargo deny` is left out of `cargo xtask verify`, and nothing runs it"]
    );
}

#[test]
fn every_task_is_a_step_or_left_out_and_not_both() {
    let with = |left_out: &[(&str, &str)], tasks: &[&str]| {
        gates(
            &file("      - run: xtask roadmap --check\n"),
            &["xtask roadmap --check"],
            left_out,
            tasks,
        )
        .unwrap()
    };
    // Nobody but a person runs `hooks`, so it does not have to be in a workflow.
    let left_out = [("xtask hooks", "it tells Git which hooks to run")];
    assert_eq!(with(&left_out, &["roadmap", "hooks"]), Vec::<String>::new());
    assert_eq!(
        with(&left_out, &["roadmap", "hooks", "road"]),
        ["`cargo xtask road` is no step of `cargo xtask verify` and has no reason there"]
    );
    assert_eq!(
        with(&left_out, &["roadmap"]),
        ["`xtask hooks` is left out of `cargo xtask verify`, and nothing runs it"]
    );
    assert_eq!(
        with(&[("xtask roadmap", "it makes the page")], &["roadmap"]),
        ["`xtask roadmap` is a step of `cargo xtask verify` and left out of it"]
    );
}

/// Whoever leaves a gate out has to say something that somebody else can disagree with.
#[test]
fn everything_that_is_left_out_has_a_reason() {
    for (command, reason) in LEFT_OUT {
        assert!(reason.split(' ').count() > 2, "{command}: {reason}");
    }
}

const AGGREGATE: &str = "
name: CI

jobs:
  lint:
    name: Lint
    steps:
      - run: true

  test:
    name: Tests
    needs: lint
    steps:
      - run: true

  # The one that is asked for.
  ci-required:
    name: CI Required
    if: always()
    needs:
      - lint
      - test
    runs-on: ubuntu-latest
";

#[test]
fn a_job_whose_failure_stops_nobody_is_found() {
    let looked_at = |workflow: &str| aggregates(&file(workflow)).unwrap();
    assert_eq!(looked_at(AGGREGATE), Vec::<String>::new());
    let on_one_line = AGGREGATE.replace("\n      - lint\n      - test\n", " [lint, test]\n");
    assert_eq!(looked_at(&on_one_line), Vec::<String>::new());

    let passes = ".github/workflows/ci.yaml: `CI Required` passes whatever becomes of `test`";
    for instead in [
        "",
        "      - test-more\n",
        "      # - test\n",
        "      # test\n",
    ] {
        let without = AGGREGATE.replace("      - test\n", instead);
        assert_eq!(looked_at(&without), [passes], "{instead:?}");
    }
    let mentioned = AGGREGATE.replace("- lint\n      - test\n", "- lint # and not test\n");
    assert_eq!(looked_at(&mentioned), [passes]);
    let needs_none = AGGREGATE.replace("    needs:\n      - lint\n      - test\n", "");
    assert_eq!(
        looked_at(&needs_none),
        [
            ".github/workflows/ci.yaml: `CI Required` passes whatever becomes of `lint`",
            passes
        ]
    );
    // With anything after it, there would be a case in which nobody looks and it counts as passed.
    for condition in ["", "    if: always() && github.event_name != 'push'\n"] {
        assert_eq!(
            looked_at(&AGGREGATE.replace("    if: always()\n", condition)),
            [".github/workflows/ci.yaml: `CI Required` is left out when another job fails"]
        );
    }
    assert_eq!(
        looked_at(&AGGREGATE.replace("CI Required", "Everything")),
        ["no workflow has a job called `... Required`"]
    );
}

/// Nothing holds a job to anything that this passes over, so each of these is a finding.
#[test]
fn a_job_in_another_form_is_not_passed_over() {
    let unread = ".github/workflows/ci.yaml has a job that this cannot read. It is `  name:`, right \
                  below `jobs:`";
    for (as_it_is, otherwise) in [
        ("  test:\n", "  test: # everything\n"),
        ("  test:\n", "  'test':\n"),
        ("  test:\n", "  test: { uses: ./more.yaml }\n"),
        ("jobs:\n", "jobs: # all of them\n"),
    ] {
        let workflow = AGGREGATE.replace(as_it_is, otherwise);
        assert!(
            aggregates(&file(&workflow))
                .unwrap()
                .contains(&unread.to_owned()),
            "{otherwise}"
        );
    }
    // However its name is written, the check is still one that stands for the others.
    let without = AGGREGATE.replace("      - test\n", "");
    for name in [
        "'CI Required'",
        "\"CI Required\"",
        "CI Required # asked for",
    ] {
        let workflow = without.replace("CI Required", name);
        assert_eq!(
            aggregates(&file(&workflow)).unwrap(),
            [".github/workflows/ci.yaml: `CI Required` passes whatever becomes of `test`"],
            "{name}"
        );
    }
    // Only a workflow has jobs.
    let action = (
        ".github/actions/more/action.yml".to_owned(),
        "runs:\n  using: composite\n".to_owned(),
    );
    let both = [file(AGGREGATE), [action]].concat();
    assert_eq!(aggregates(&both).unwrap(), Vec::<String>::new());
}

#[test]
fn what_a_job_takes_over_is_kept_for_as_long_as_it_can_be_run_again() {
    let handed = |name: &str, days: &str| {
        format!(
            "
      - name: Hand over the coverage
        uses: actions/upload-artifact@0123 # v7
        with:
          name: {name}
          path: target
{days}
      - name: Keep something else
        uses: actions/upload-artifact@0123 # v7
        with:
          name: report
          retention-days: 7

      - name: Take over the coverage
        uses: actions/download-artifact@0123 # v8
        with:
          name: coverage
"
        )
    };
    let looked_at = |workflow: &str| artifacts(&file(workflow)).unwrap();
    for days in ["30", "90"] {
        let days = format!("          retention-days: {days}\n");
        assert_eq!(looked_at(&handed("coverage", &days)), Vec::<String>::new());
    }
    let gone = [
        ".github/workflows/ci.yaml: a job takes over `coverage`, which is not kept for the 30 days \
         in which it can be run again",
    ];
    assert_eq!(
        looked_at(&handed("coverage", "          retention-days: 29\n")),
        gone
    );
    assert_eq!(looked_at(&handed("coverage", "")), gone);
    assert_eq!(
        looked_at(&handed("covered", "          retention-days: 30\n")),
        gone
    );
}

#[test]
fn a_program_that_was_kept_is_not_older_than_what_it_is_built_from() {
    let action = |key: &str| {
        [(
            ".github/actions/xtask/action.yml".to_owned(),
            format!("        key: xtask-${{{{ hashFiles('Cargo.lock', '{key}') }}}}\n"),
        )]
    };
    let alone = "[package]\nname = \"openrunic-xtask\"\n\n[dependencies]\nregex = \"1\"\n";
    assert_eq!(kept_program(&action("crates/xtask/**"), alone), None);
    for another in [
        "openrunic-i18n.workspace = true\n",
        "[dependencies.openrunic-i18n]\nworkspace = true\n",
        "texts = { package = \"openrunic-i18n\", path = \"../i18n\" }\n",
    ] {
        let not_alone = format!("{alone}{another}");
        let key = action("crates/i18n/**', 'crates/xtask/**");
        assert_eq!(kept_program(&key, &not_alone), None);
        let said = kept_program(&action("crates/xtask/**"), &not_alone).unwrap();
        assert!(
            said.ends_with("its key does not name 'crates/i18n/**'"),
            "{said}"
        );
    }
    assert!(kept_program(&action("crates/i18n/**"), alone).is_some());
}

#[test]
fn what_no_workflow_calls_any_more_is_found() {
    let workflow = file("      - run: ci release tags\n      - run: ci installs\n");
    assert_eq!(
        uncalled(&workflow, &["release", "install"]).unwrap(),
        ["no workflow and no Dockerfile calls `ci install`"]
    );
}

/// The program is not installed where an image is built, so it is run with cargo there.
#[test]
fn a_task_may_be_there_for_the_build_of_an_image() {
    let image = |step: &str| [("crates/api/Dockerfile".to_owned(), step.to_owned())];
    let called =
        "RUN cargo run --locked -p openrunic-ci -- notices target/file \\\n    openrunic-api\n";
    assert_eq!(
        uncalled(&image(called), &["notices"]).unwrap(),
        Vec::<String>::new()
    );
    for step in [
        "# RUN cargo run --locked -p openrunic-ci -- notices target/file\n",
        "RUN cargo run --locked -p openrunic-ci -- noticeses target/file\n",
        "RUN cargo run --locked -p openrunic-xtask -- notices target/file\n",
        "RUN cargo build --locked -p openrunic-ci\nCOPY notices target/file\n",
    ] {
        assert_eq!(
            uncalled(&image(step), &["notices"]).unwrap(),
            ["no workflow and no Dockerfile calls `ci notices`"],
            "{step}"
        );
    }
}

#[test]
fn the_program_of_the_publishing_jobs_is_made_of_nothing_else() {
    let head = "[package]\nname = \"openrunic-ci\"\n\n";
    let tests = "[dev-dependencies]\nserde_json.workspace = true\n\n[lints]\nworkspace = true\n";
    assert_eq!(
        own_program(&format!("{head}# Nothing.\n[dependencies]\n\n{tests}")),
        None
    );
    for (dependencies, named) in [
        (
            "[dependencies]\n# For the sums.\nsha2 = \"0.11\"\n",
            "sha2 = \"0.11\"",
        ),
        (
            "[dependencies.sha2]\nversion = \"0.11\"\n",
            "[dependencies.sha2]",
        ),
        ("[build-dependencies]\ncc = \"1\"\n", "cc = \"1\""),
        (
            "[target.'cfg(unix)'.dependencies]\nlibc = \"0.2\"\n",
            "libc = \"0.2\"",
        ),
    ] {
        let said = own_program(&format!("{head}{dependencies}\n{tests}")).unwrap();
        assert!(said.contains(&format!("`{named}` would run")), "{said}");
    }
}

/// The workflows of a repository that has every gate, as this one is supposed to have them, and a Dockerfile that calls
/// what no workflow does.
#[test]
fn a_repository_is_read_as_it_is_staged() {
    let commands = STEPS
        .iter()
        .chain(LEFT_OUT.iter().map(|(command, _)| command));
    let (last, others) = TASKS.split_last().unwrap();
    let commands: String = commands
        .map(|command| (*command).to_owned())
        .chain(others.iter().map(|task| format!("ci {}", task.name)))
        .map(|command| format!("      - run: {command}\n"))
        .collect();
    let workflow = format!("{AGGREGATE}{commands}");
    let made = Repository::new()
        .with(
            ".github/actions/xtask/action.yml",
            "key: xtask-${{ hashFiles('crates/ci/**', 'crates/xtask/**') }}\n",
        )
        .with(".github/workflows/ci.yaml", &workflow)
        // What else an image is built with is no gate.
        .with(
            "crates/api/Dockerfile",
            format!(
                "RUN cargo auditable build\nRUN cargo run --locked -p openrunic-ci -- {}\n",
                last.name
            ),
        )
        // Neither of these is a workflow or an action.
        .with(".github/notes.md", "      - run: cargo audit\n")
        .with("elsewhere.yml", "      - run: cargo audit\n");
    let ran = xtask(made.path(), &["pipelines"], &[]);
    assert_eq!(
        (ran.code, ran.out.as_str(), ran.err.as_str()),
        (
            Some(0),
            "pipelines: they agree with each other and with `cargo xtask verify`.\n",
            ""
        )
    );

    let made = made
        .with(
            ".github/actions/more/action.yml",
            "      - run: cargo audit\n",
        )
        .with("crates/api/Dockerfile", "RUN cargo auditable build\n");
    let ran = xtask(made.path(), &["pipelines"], &[]);
    assert_eq!(ran.code, Some(1));
    assert_eq!(
        ran.err,
        format!(
            "pipelines: something would go wrong here without anything being red:\n  \
             .github/actions/more/action.yml runs `cargo audit`, which is no step of `cargo xtask \
             verify` and has no reason there\n  \
             no workflow and no Dockerfile calls `ci {}`\n",
            last.name
        )
    );

    // Where there is nothing to read, nothing agrees with anything.
    let ran = xtask(Repository::new().path(), &["pipelines"], &[]);
    assert_eq!(ran.code, Some(1));
    assert!(
        ran.err.contains("no workflow runs `xtask empty-files`"),
        "{}",
        ran.err
    );
}
