//! What goes wrong in a pipeline without being red, in small workflows that have it.

use crate::support::{Repository, xtask};
use openrunic_ci::TASKS;
use openrunic_xtask::pipelines::{
    MAY_BE_LEFT_OUT, aggregates, artifacts, gates, kept_program, let_off, own_program, uncalled,
};
use openrunic_xtask::verify::{LEFT_OUT, STEPS};
use openrunic_xtask::workflows::{File, read};

const NONE: Vec<String> = Vec::new();
const PATH: &str = ".github/workflows/ci.yaml";

fn file(text: &str) -> [File; 1] {
    [read(PATH, text).unwrap()]
}

/// A workflow for every pull request, with one job that has these steps.
fn with_steps(steps: &str) -> String {
    format!("on: pull_request\njobs:\n  look:\n    steps:\n{steps}")
}

/// The gates of a workflow, held against one step, one command that is left out, and two tasks.
fn held(workflow: &str) -> Vec<String> {
    gates(
        &file(workflow),
        &["cargo fmt --all --check", "xtask roadmap --check"],
        &[("cargo deny", "it needs cargo-deny")],
        &["roadmap"],
    )
}

/// One that has everything the lists above name.
const COMPLETE: &str = "
      - run: cargo fmt --all --check
      - run: |
          xtask roadmap --check
          cargo deny \\
            --locked check
";

#[test]
fn a_command_that_is_on_no_list_is_found_wherever_it_stands() {
    assert_eq!(held(&with_steps(COMPLETE)), NONE);
    for (run, command) in [
        ("cargo audit --locked", "cargo audit --locked"),
        ("ci install", "ci install"),
        ("xtask phi -", "xtask phi -"),
        ("xtask each '*.md' -- cargo audit", "cargo audit"),
        // A gate that is asked for something else is another gate.
        ("cargo fmt --check", "cargo fmt --check"),
        ("xtask roadmap", "xtask roadmap"),
        ("cargo deny-everything", "cargo deny-everything"),
    ] {
        let said = held(&with_steps(&format!("{COMPLETE}      - run: {run}\n")));
        let said = said
            .iter()
            .find(|said| said.contains(&format!("`{command}`")));
        assert_eq!(
            said.map(String::as_str),
            Some(
                format!(
                    "{PATH}, job look, step 3 runs `{command}`, which is no step of `cargo xtask \
                     verify` and has no reason there"
                )
                .as_str()
            )
        );
    }
    for step in [
        "      - run: mkdir a # cargo audit\n",
        "      - run: mkdir 'cargo audit'\n",
        "      - name: cargo audit\n        run: mkdir a\n",
        "      - uses: a/b@v1\n        with: { run: cargo audit }\n",
    ] {
        assert_eq!(held(&with_steps(&format!("{COMPLETE}{step}"))), NONE);
    }
}

#[test]
fn a_gate_that_not_every_pull_request_is_asked_for_is_found() {
    let gone = [
        "no workflow runs `cargo fmt --all --check` for every pull request, and it is a step of \
         `cargo xtask verify`",
    ];
    let gate = "      - run: cargo fmt --all --check\n";
    let instead = |step: &str| held(&with_steps(&COMPLETE.replace(gate, step)));
    for step in [
        "",
        "      # - run: cargo fmt --all --check\n",
        "      - run: mkdir a # cargo fmt --all --check\n",
        "      - run: mkdir a\n        env: { A: cargo fmt --all --check }\n",
        "      - run: cargo fmt --all --check\n        if: false\n",
        "      - run: cargo fmt --all --check\n        if: github.event_name == 'push'\n",
    ] {
        assert_eq!(instead(step), gone, "{step}");
    }
    let anyway = "      - run: cargo fmt --all --check\n        if: ${{ !cancelled() }}\n";
    assert_eq!(instead(anyway), NONE);

    let complete = with_steps(COMPLETE);
    let when = |on: &str| held(&complete.replace("on: pull_request\n", on));
    for on in [
        "on: [push, pull_request]\n",
        "on:\n  pull_request:\n",
        "on:\n  pull_request:\n    branches: [main, dev]\n",
        "on:\n  pull_request:\n    types: [opened, edited, synchronize]\n",
    ] {
        assert_eq!(when(on), NONE, "{on}");
    }
    for on in [
        "on: workflow_dispatch\n",
        "on: [push, workflow_dispatch]\n",
        "on:\n  push:\n",
        "on:\n  pull_request:\n    branches: [main]\n",
        "on:\n  pull_request:\n    branches: [dev, '!dev']\n",
        "on:\n  pull_request:\n    branches-ignore: [dev]\n",
        "on:\n  pull_request:\n    types: [opened]\n",
        "on:\n  pull_request:\n    types: [synchronize]\n",
        "on:\n  pull_request:\n    paths: [crates/**]\n",
        "on:\n  pull_request:\n    paths-ignore: [docs/**]\n",
        "",
    ] {
        assert_eq!(when(on).len(), 2, "{on}: {:?}", when(on));
    }
    let job = |condition: &str| {
        held(&complete.replace("  look:\n", &format!("  look:\n    if: {condition}\n")))
    };
    assert_eq!(job("github.event_name != 'schedule'"), NONE);
    assert_eq!(job("github.event_name == 'schedule'").len(), 2);
}

#[test]
fn every_task_is_a_step_or_left_out_and_not_both() {
    let with = |left_out: &[(&str, &str)], tasks: &[&str]| {
        gates(
            &file(&with_steps("      - run: xtask roadmap --check\n")),
            &["xtask roadmap --check"],
            left_out,
            tasks,
        )
    };
    // Nobody but a person runs `hooks`, so it does not have to be in a workflow. Any other one does.
    let left_out = [("xtask hooks", "it tells Git which hooks to run")];
    assert_eq!(with(&left_out, &["roadmap", "hooks"]), NONE);
    assert_eq!(
        with(&[("xtask images", "it lists them")], &["roadmap", "images"]),
        ["`xtask images` is left out of `cargo xtask verify`, and nothing runs it"]
    );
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
    for (check, job, reason) in MAY_BE_LEFT_OUT {
        assert!(reason.split(' ').count() > 2, "{check}, {job}: {reason}");
    }
}

#[test]
fn what_may_fail_without_anybody_hearing_of_it_is_found() {
    let shows =
        "      - uses: github/codeql-action/upload-sarif@v4\n        continue-on-error: true\n";
    assert_eq!(let_off(&file(&with_steps(shows))), NONE);
    let certain = "      - run: xtask phi\n        continue-on-error: false\n";
    assert_eq!(let_off(&file(&with_steps(certain))), NONE);

    let step =
        format!("{PATH}, job look, step 1 may fail, and everything goes on as if it had not");
    let step = step.as_str();
    for value in ["true", "${{ true }}", "${{ github.actor == 'a' }}"] {
        let gate = format!("      - run: xtask phi\n        continue-on-error: {value}\n");
        assert_eq!(let_off(&file(&with_steps(&gate))), [step], "{value}");
    }
    for action in ["a/b@v1", "github/codeql-action/analyze@v4"] {
        let gate = format!("      - uses: {action}\n        continue-on-error: true\n");
        assert_eq!(let_off(&file(&with_steps(&gate))), [step], "{action}");
    }
    let job = with_steps("      - run: xtask phi\n")
        .replace("  look:\n", "  look:\n    continue-on-error: true\n");
    assert_eq!(
        let_off(&file(&job)),
        [format!(
            "{PATH}, job look may fail, and everything goes on as if it had not"
        )]
    );
}

#[test]
fn a_condition_that_never_changes_is_found() {
    let with = |condition: &str| {
        let steps = format!("      - run: xtask phi\n        if: {condition}\n");
        let on_the_job = with_steps("      - run: xtask phi\n")
            .replace("  look:\n", &format!("  look:\n    if: {condition}\n"));
        [with_steps(&steps), on_the_job].map(|workflow| let_off(&file(&workflow)))
    };
    for condition in ["false", "true", "${{ false }}", "\"'a' == 'b'\"", "0"] {
        let always = |place: &str| [format!("{place} has a condition that is always the same")];
        assert_eq!(
            with(condition),
            [
                always(&format!("{PATH}, job look, step 1")),
                always(&format!("{PATH}, job look"))
            ],
            "{condition}"
        );
    }
    for condition in [
        "always()",
        "${{ !cancelled() }}",
        "github.event_name == 'push'",
    ] {
        assert_eq!(with(condition), [NONE, NONE], "{condition}");
    }
}

const AGGREGATE: &str = "
name: CI
on: pull_request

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
    steps:
      - uses: actions/checkout@v7
        with:
          persist-credentials: false
      - uses: ./.github/actions/ci
      - env:
          RESULTS: ${{ toJSON(needs) }}
        run: ci results --may-be-left-out lint
";

#[test]
fn a_job_whose_failure_stops_nobody_is_found() {
    let aggregate = AGGREGATE.replace("run: true", "run: 'true'");
    let known = [("CI Required", "lint", "it is not always there")];
    let looked_at = |workflow: &str| aggregates(&file(workflow), &known);
    assert_eq!(looked_at(&aggregate), NONE);
    // However it is written, it is still the one that stands for the others.
    for (as_it_is, otherwise) in [
        ("\n      - lint\n      - test\n", " [lint, test]\n"),
        (
            "    name: CI Required\n",
            "    \"name\": 'CI Required' # asked for\n",
        ),
        ("    if: always()\n", "    if: ${{ always() }}\n"),
        ("  test:\n", "  'test': # everything\n"),
        (
            "persist-credentials: false",
            "ref: ${{ github.event.pull_request.head.sha || github.sha }}",
        ),
    ] {
        assert!(aggregate.contains(as_it_is));
        assert_eq!(
            looked_at(&aggregate.replace(as_it_is, otherwise)),
            NONE,
            "{otherwise}"
        );
    }

    let passes = format!("{PATH}: `CI Required` passes whatever becomes of `test`");
    let passes = passes.as_str();
    for instead in ["", "      - test-more\n", "      # - test\n"] {
        let without = aggregate.replace("      - test\n", instead);
        assert_eq!(looked_at(&without), [passes], "{instead:?}");
        let quoted = without.replace("    name: CI", "    \"name\": CI");
        assert_eq!(looked_at(&quoted), [passes], "{instead:?}");
    }
    let one = aggregate.replace("\n      - lint\n      - test\n", " lint\n");
    assert_eq!(looked_at(&one), [passes]);
    let none = aggregate.replace("    needs:\n      - lint\n      - test\n", "");
    let of_lint = format!("{PATH}: `CI Required` passes whatever becomes of `lint`");
    assert_eq!(looked_at(&none), [of_lint.as_str(), passes]);

    // With anything after it, there would be a case in which nobody looks and it counts as passed.
    for condition in ["", "    if: always() && github.event_name != 'push'\n"] {
        assert_eq!(
            looked_at(&aggregate.replace("    if: always()\n", condition)),
            [format!(
                "{PATH}: `CI Required` is left out when another job fails"
            )]
        );
    }
    let unknown = aggregate.replace("out lint", "out lint --may-be-left-out test");
    let left_out =
        format!("{PATH}: `CI Required` passes when `test` is left out, and nothing here says why");
    assert_eq!(looked_at(&unknown), [left_out.as_str()]);
    // It may be for another check, and that says nothing about this one.
    let of_another = [
        known[0],
        ("Storybook Required", "test", "it is not always there"),
    ];
    assert_eq!(
        aggregates(&file(&unknown), &of_another),
        [
            left_out.as_str(),
            "`test` may be left out for `Storybook Required`, and that does not let it"
        ]
    );
    assert_eq!(
        looked_at(&aggregate.replace(" --may-be-left-out lint", "")),
        ["`lint` may be left out for `CI Required`, and that does not let it"]
    );
    assert_eq!(
        aggregates(&file(&aggregate.replace("CI Required", "Everything")), &[]),
        ["no workflow has a job called `... Required`"]
    );
}

/// By itself it ends well, whatever became of the others.
#[test]
fn a_job_that_stands_for_others_looks_at_their_results_and_does_nothing_else() {
    let aggregate = AGGREGATE.replace("run: true", "run: 'true'");
    let known = [("CI Required", "lint", "it is not always there")];
    for (as_it_is, otherwise) in [
        ("ci results --may-be-left-out lint", "ci release"),
        (
            "ci results --may-be-left-out lint",
            "xtask results --may-be-left-out lint",
        ),
        ("run: ci results", "run: mkdir a # ci results"),
        (
            "        run: ci results",
            "        run: |\n          mkdir a\n          ci results",
        ),
        (
            "${{ toJSON(needs) }}",
            "'{ \"lint\": { \"result\": \"success\" } }'",
        ),
        (
            "          RESULTS: ${{ toJSON(needs) }}\n",
            "          OTHERS: a\n",
        ),
        (
            "      - env:\n",
            "      - if: github.event_name == 'push'\n        env:\n",
        ),
        ("      - uses: ./.github/actions/ci\n", ""),
        ("./.github/actions/ci\n", "./.github/actions/xtask\n"),
        ("./.github/actions/ci\n", "./.github/actions/ci-of-old\n"),
        ("persist-credentials: false", "ref: dev"),
        (
            "persist-credentials: false",
            "ref: ${{ github.event.pull_request.base.sha }}",
        ),
        ("persist-credentials: false", "repository: somebody/else"),
        (
            "          persist-credentials: false\n",
            "          persist-credentials: false\n          repository: somebody/else\n",
        ),
        ("actions/checkout@v7", "somebody/checkout@v7"),
        ("      - env:\n", "      - run: xtask phi\n      - env:\n"),
    ] {
        assert!(aggregate.contains(as_it_is), "{as_it_is}");
        let said = aggregates(&file(&aggregate.replace(as_it_is, otherwise)), &known);
        assert_eq!(
            said[0],
            format!(
                "{PATH}: `CI Required` does not ask `ci results` what became of the others, and nothing else"
            ),
            "{otherwise}"
        );
    }
}

#[test]
fn what_a_job_takes_over_is_kept_for_as_long_as_it_can_be_run_again() {
    let handed = |name: &str, days: &str| {
        with_steps(&format!(
            "
      - name: Hand over the coverage
        uses: actions/upload-artifact@0123 # v7
        with: {{ name: {name}, path: target{days} }}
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
        ))
    };
    let looked_at = |workflow: &str| artifacts(&file(workflow));
    for days in [", retention-days: 30", ", retention-days: 90"] {
        assert_eq!(looked_at(&handed("coverage", days)), NONE);
    }
    let gone = [format!(
        "{PATH}: a job takes over \"coverage\", which is not kept for the 30 days in which it can be run again"
    )];
    assert_eq!(looked_at(&handed("coverage", ", retention-days: 29")), gone);
    assert_eq!(looked_at(&handed("coverage", "")), gone);
    assert_eq!(looked_at(&handed("covered", ", retention-days: 30")), gone);
}

#[test]
fn a_program_that_was_kept_is_not_older_than_what_it_is_built_from() {
    let action = |key: &str| {
        let text = format!(
            "# 'crates/named/**'\nruns:\n  using: composite\n  steps:\n    - uses: actions/cache@v6\n      \
             with:\n        key: xtask-${{{{ hashFiles('Cargo.lock', '{key}') }}}}\n"
        );
        [read(".github/actions/xtask/action.yml", &text).unwrap()]
    };
    let alone = "[package]\nname = \"openrunic-xtask\"\n\n[dependencies]\nregex = \"1\"\n";
    assert_eq!(kept_program(&action("crates/xtask/**"), alone), None);
    for another in [
        "openrunic-named.workspace = true\n",
        "[dependencies.openrunic-named]\nworkspace = true\n",
        "texts = { package = \"openrunic-named\", path = \"../named\" }\n",
    ] {
        let not_alone = format!("{alone}{another}");
        let key = action("crates/named/**', 'crates/xtask/**");
        assert_eq!(kept_program(&key, &not_alone), None);
        let said = kept_program(&action("crates/xtask/**"), &not_alone).unwrap();
        assert!(
            said.ends_with("its key does not name 'crates/named/**'"),
            "{said}"
        );
    }
    assert!(kept_program(&action("crates/named/**"), alone).is_some());
    assert!(kept_program(&[], alone).is_some());
}

#[test]
fn what_no_workflow_calls_any_more_is_found() {
    let workflow = file(&with_steps(
        "      - run: ci release tags\n      - run: ci installs\n",
    ));
    assert_eq!(
        uncalled(&workflow, &[], &["release", "install"]),
        ["no workflow and no Dockerfile calls `ci install`"]
    );
}

/// The program is not installed where an image is built, so it is run with cargo there.
#[test]
fn a_task_may_be_there_for_the_build_of_an_image() {
    let called = "FROM a\nRUN cargo run --locked -p openrunic-ci -- notices target/file \\\n    openrunic-api\n";
    assert_eq!(uncalled(&[], &[called], &["notices"]), NONE);
    for step in [
        "# RUN cargo run --locked -p openrunic-ci -- notices target/file\n",
        "RUN cargo run --locked -p openrunic-ci -- noticeses target/file\n",
        "RUN cargo run --locked -p openrunic-xtask -- notices target/file\n",
        "RUN cargo build --locked -p openrunic-ci\nCOPY notices target/file\n",
    ] {
        assert_eq!(
            uncalled(&[], &[step], &["notices"]),
            ["no workflow and no Dockerfile calls `ci notices`"],
            "{step}"
        );
    }
}

#[test]
fn the_program_of_the_publishing_jobs_is_made_of_nothing_else() {
    let head = "# What it is.\n\n[package]\nname = \"openrunic-ci\"\n\n";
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
    // Cargo takes this as well, above the first table.
    let above = own_program(&format!("dependencies.sha2 = \"0.11\"\n{head}{tests}")).unwrap();
    assert!(
        above.contains("`dependencies.sha2 = \"0.11\"` would run"),
        "{above}"
    );
    assert_eq!(own_program(include_str!("../../../ci/Cargo.toml")), None);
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
    let mut made = Repository::new()
        .with(
            ".github/actions/xtask/action.yml",
            "runs:\n  using: composite\n  steps:\n    - uses: actions/cache@v6\n      with:\n        \
             key: xtask-${{ hashFiles('crates/ci/**', 'crates/xtask/**') }}\n",
        )
        .with(".github/workflows/gates.yml", with_steps(&commands))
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
    // The checks that stand for others, each with the jobs that it may let be left out.
    for check in ["CI Required", "Storybook Required", "Supply Chain Required"] {
        let jobs = MAY_BE_LEFT_OUT.iter().filter(|(of, _, _)| *of == check);
        let jobs: Vec<_> = jobs.map(|(_, job, _)| *job).collect();
        let steps: String = jobs
            .iter()
            .map(|job| format!("  {job}:\n    steps:\n      - run: mkdir a\n"))
            .collect();
        let options: String = jobs
            .iter()
            .map(|job| format!(" --may-be-left-out {job}"))
            .collect();
        let standing = AGGREGATE[AGGREGATE.find("  ci-required:").unwrap()..]
            .replace("CI Required", check)
            .replace(
                "\n      - lint\n      - test\n",
                &format!(" [{}]\n", jobs.join(", ")),
            )
            .replace(" --may-be-left-out lint", &options);
        let name = check.replace(' ', "-");
        made = made.with(
            &format!(".github/workflows/{name}.yml"),
            format!("on: pull_request\njobs:\n{steps}{standing}"),
        );
    }
    let ran = xtask(made.path(), &["pipelines"], &[]);
    assert_eq!(
        (ran.code, ran.out.as_str(), ran.err.as_str()),
        (
            Some(0),
            "pipelines: they agree with each other and with `cargo xtask verify`.\n",
            ""
        )
    );

    // Something is wrong now for each of the rules.
    let stands_for_others = ".github/workflows/CI-Required.yml";
    let another = std::fs::read_to_string(made.path().join(stands_for_others))
        .unwrap()
        .replace(
            "jobs:\n",
            "jobs:\n  more:\n    steps:\n      - run: mkdir a\n",
        );
    let made = made
        .with(
            ".github/actions/more/action.yml",
            "runs:\n  using: composite\n  steps:\n    - run: cargo audit\n      continue-on-error: true\n",
        )
        .with(
            ".github/actions/xtask/action.yml",
            "runs:\n  using: composite\n  steps:\n    - uses: actions/cache@v6\n      with: { key: a }\n",
        )
        .with(stands_for_others, another)
        .with(
            ".github/workflows/more.yml",
            with_steps("      - uses: actions/download-artifact@v8\n        with: { name: coverage }\n"),
        )
        .with("crates/api/Dockerfile", "RUN cargo auditable build\n");
    let ran = xtask(made.path(), &["pipelines"], &[]);
    assert_eq!(ran.code, Some(1));
    assert_eq!(
        ran.err,
        format!(
            "pipelines: something would go wrong here without anything being red:\n  \
             .github/actions/more/action.yml, step 1 runs `cargo audit`, which is no step of `cargo \
             xtask verify` and has no reason there\n  \
             .github/actions/more/action.yml, step 1 may fail, and everything goes on as if it had not\n  \
             {stands_for_others}: `CI Required` passes whatever becomes of `more`\n  \
             .github/workflows/more.yml: a job takes over \"coverage\", which is not kept for the 30 days in \
             which it can be run again\n  \
             .github/actions/xtask/action.yml keeps a program that is built from crates/ci, and its key does \
             not name 'crates/ci/**'\n  \
             no workflow and no Dockerfile calls `ci {}`\n",
            last.name
        )
    );

    // Where there is nothing to read, nothing agrees with anything.
    let ran = xtask(Repository::new().path(), &["pipelines"], &[]);
    assert_eq!(ran.code, Some(1));
    assert!(
        ran.err
            .contains("no workflow runs `xtask empty-files` for every pull request"),
        "{}",
        ran.err
    );
}
