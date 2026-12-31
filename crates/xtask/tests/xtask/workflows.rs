//! Workflows in the forms somebody may write them in, and commands as Bash reads them.

use openrunic_xtask::workflows::{Command, commands, read, read_all};

const PATH: &str = ".github/workflows/a.yml";

/// One command: how it is written on one line, its words, and what in it needs a shell.
fn command(written: &str, words: &[&str], shell: Option<char>) -> Command {
    Command {
        written: written.to_owned(),
        words: words.iter().map(|word| (*word).to_owned()).collect(),
        shell,
    }
}

#[test]
fn a_command_goes_up_to_the_end_of_its_line_and_a_backslash_takes_that_away() {
    let run = "
# What a person reads.
cargo fmt   --all \\
    --check # and this
  xtask\tphi

ci install a#b \"\" ''
";
    assert_eq!(
        commands(run),
        [
            command(
                "cargo fmt --all --check",
                &["cargo", "fmt", "--all", "--check"],
                None
            ),
            command("xtask phi", &["xtask", "phi"], None),
            command(
                "ci install a#b \"\" ''",
                &["ci", "install", "a#b", "", ""],
                None
            ),
        ]
    );
    assert_eq!(commands(" \n# Nothing.\n"), []);
    // Two of them are one that means itself, so the next line is a command of its own.
    assert_eq!(
        commands("cargo a\\\\\ncurl b"),
        [
            command("cargo a\\\\", &["cargo", "a\\"], None),
            command("curl b", &["curl", "b"], None)
        ]
    );
    // There is nothing after the last one that it could take away.
    assert_eq!(
        commands("cargo \\"),
        [command("cargo \\", &["cargo", "\\"], None)]
    );
}

/// Bash was asked for each of these, with `printf '<%s>'` in the place of the program.
#[test]
fn quotes_and_backslashes_are_read_as_bash_reads_them() {
    for (written, words) in [
        ("a 'b c' \"d e\"f", &["a", "b c", "d ef"][..]),
        ("a '\\' b", &["a", "\\", "b"]),
        ("a \"\\\\\" b", &["a", "\\", "b"]),
        ("a \"\\\"\" b", &["a", "\"", "b"]),
        ("a \"\\x\" \\x", &["a", "\\x", "x"]),
        ("a \"'\" '\"' \\' \\\"", &["a", "'", "\"", "'", "\""]),
        ("a b\\ c", &["a", "b c"]),
        (
            "a '|&;<>()`$(b)' \"|&;<>()\"",
            &["a", "|&;<>()`$(b)", "|&;<>()"],
        ),
        (
            "a \\| \\; \\$ \"\\$(b)\" \"\\`\"",
            &["a", "|", ";", "$", "$(b)", "`"],
        ),
        ("a $B \"${B_1}\" '$('", &["a", "$B", "${B_1}", "$("]),
        ("a '#' \\# \"#\"", &["a", "#", "#", "#"]),
        ("! a", &["!", "a"]),
    ] {
        assert_eq!(
            commands(written),
            [command(written, words, None)],
            "{written}"
        );
    }
    // A quote may go on over the end of a line, and so does the command then.
    assert_eq!(
        commands("a 'b\nc' d\ne"),
        [
            command("a 'b\nc' d", &["a", "b\nc", "d"], None),
            command("e", &["e"], None)
        ]
    );
    assert_eq!(
        commands("a \"b\\\nc\""),
        [command("a \"bc\"", &["a", "bc"], None)]
    );
}

#[test]
fn whatever_needs_a_shell_is_named_by_the_first_sign_that_does() {
    for (written, sign) in [
        ("a | b", '|'),
        ("a && b", '&'),
        ("a; b | c", ';'),
        ("a > b", '>'),
        ("a < b", '<'),
        ("(a)", '('),
        ("a $(b)", '$'),
        ("a \"$(b)\"", '$'),
        ("a $((1 + 1))", '$'),
        ("a `b`", '`'),
        ("a \"`b`\"", '`'),
        ("a ${B:-c}", '$'),
        ("a ${B", '$'),
        ("a ${1}", '$'),
        ("a $1", '$'),
        ("a $@", '$'),
        ("a $'b'", '$'),
        ("a $", '$'),
        ("a \"${{ b }}\"", '$'),
        ("a '\\' | b", '|'),
        ("a \"\\\\\" | b", '|'),
        ("a \\\\| b", '|'),
        // What is never closed goes on to the end of everything.
        ("a 'b", '\''),
        ("a \"b", '"'),
        ("a '\n' | b; c '", '|'),
    ] {
        assert_eq!(commands(written)[0].shell, Some(sign), "{written}");
    }
}

#[test]
fn what_another_of_our_tasks_is_given_to_run_is_a_command_as_well() {
    let words = |run: &str| {
        let command = &commands(run)[0];
        let all = command.and_inner().into_iter();
        all.map(|words| words.join(" ")).collect::<Vec<_>>()
    };
    let hadolint = "xtask each '*Dockerfile' -- hadolint -- -c a";
    assert_eq!(
        words(hadolint),
        [
            "xtask each *Dockerfile -- hadolint -- -c a",
            "hadolint -- -c a"
        ]
    );
    assert_eq!(
        words("cargo xtask within 30 a.md -- bash -c b"),
        ["cargo xtask within 30 a.md -- bash -c b", "bash -c b"]
    );
    // Nothing else runs what stands there.
    for alone in [
        "cargo test -- --skip a",
        "xtask phi -- a",
        "xtask each a",
        "ci install each -- a",
    ] {
        assert_eq!(words(alone), [alone]);
    }
    let command = &commands("cargo fmt --all --check")[0];
    assert!(command.begins("cargo fmt --all"));
    assert!(!command.begins("cargo fm"));
    assert!(!command.begins("cargo fmt --all --check --more"));
    // These are two words to a program, and not three.
    assert!(!commands("cargo 'fmt --all'")[0].begins("cargo fmt --all"));
}

/// In a workflow with one job, the names of its steps and what they run or use.
fn steps(steps: &str) -> Result<Vec<(String, String)>, String> {
    let file = read(
        PATH,
        &format!("on: push\njobs:\n  look:\n    steps:\n{steps}"),
    )?;
    let steps = file.jobs.into_iter().flat_map(|job| job.steps);
    let about = |step: openrunic_xtask::workflows::Step| {
        let runs = step.commands.iter().map(|command| command.written.as_str());
        let uses = step.about.get("uses").and_then(|uses| uses.as_str());
        let does = runs.chain(uses).collect::<Vec<_>>().join(", ");
        (step.place, does)
    };
    Ok(steps.map(about).collect())
}

/// GitHub reads all of these, so a step in any of them is one.
#[test]
fn a_step_is_found_however_it_is_written() {
    for written in [
        "      - run: a | b\n",
        "      -  run: a | b\n",
        "      - \"run\": a | b\n",
        "      - run : a | b\n",
        "      - { run: 'a | b' }\n",
        "      - ? run\n        : a | b\n",
        "      - run:\n          a | b\n",
        "      - run: a\n          | b\n",
        "      - run: >-\n          a\n          | b\n",
        "      - run: |\n          a | b\n",
        "      - &again { run: a | b }\n",
        "      - <<: { run: a | b }\n",
        "      - run: \"a \\x7c b\"\n",
    ] {
        assert_eq!(
            steps(written).unwrap(),
            [(format!("{PATH}, job look, step 1"), "a | b".to_owned())],
            "{written}"
        );
    }
    let two = "      - name: Get it\n        'uses': a/b@v1\n      - uses : ./c\n";
    assert_eq!(
        steps(two).unwrap(),
        [
            (
                format!("{PATH}, job look, step 1 (Get it)"),
                "a/b@v1".to_owned()
            ),
            (format!("{PATH}, job look, step 2"), "./c".to_owned())
        ]
    );
}

#[test]
fn a_step_that_nobody_can_read_is_refused() {
    let place = format!("{PATH}, job look, step 1");
    let neither = format!("{place} has to run something or to use an action.");
    for (written, why) in [
        (
            "      - name: Nothing\n",
            neither.replace("1 has", "1 (Nothing) has"),
        ),
        ("      - run: a\n        uses: b/c@v1\n", neither.clone()),
        ("      - run: [a]\n", neither.clone()),
        ("      - uses: true\n", neither.clone()),
        (
            "      - run\n",
            "step 1 is not there, or has nothing below it.".to_owned(),
        ),
        (
            "      - run: a\n        shell: python\n",
            format!("{place} runs its commands with \"python\", and not with bash."),
        ),
        (
            "      - run: a\n        shell: 'bash -c \"a; {0}\"'\n",
            format!(
                "{place} runs its commands with \"bash -c \\\"a; {{0}}\\\"\", and not with bash."
            ),
        ),
        (
            "      - run: a\n        env: { BASH_ENV: a }\n",
            format!("{place} has a file run before its commands, with BASH_ENV."),
        ),
    ] {
        assert_eq!(steps(written), Err(why), "{written}");
    }
    assert!(steps("      - run: a\n        shell: bash\n").is_ok());
    // A key that stands twice could be read either way.
    assert!(steps("      - run: a\n        run: b\n").is_err());
}

#[test]
fn a_workflow_or_an_action_in_another_form_is_refused() {
    let workflow = |text: &str| read(PATH, text).map(|file| file.jobs.len());
    let action =
        |text: &str| read(".github/actions/a/action.yml", text).map(|file| file.jobs.len());
    let steps = "    steps:\n      - run: a\n";
    assert_eq!(
        workflow(&format!("jobs:\n  a:\n{steps}  b:\n    uses: ./c\n")),
        Ok(2)
    );
    for (text, why) in [
        ("a\n", "it is no workflow and no action."),
        ("on: push\n", "jobs is not there, or has nothing below it."),
        ("jobs: [a]\n", "jobs is not there, or has nothing below it."),
        (
            "jobs:\n  a: b\n",
            "a is not there, or has nothing below it.",
        ),
        ("jobs:\n  a:\n    if: b\n", "the job a has no steps."),
        ("jobs:\n  a:\n    steps: b\n", "its steps are no list."),
        (
            "defaults: { run: { shell: sh } }\njobs: {}\n",
            "it runs its commands with \"sh\", and not with bash.",
        ),
        (
            "env:\n  BASH_ENV: b\njobs: {}\n",
            "it has a file run before its commands, with BASH_ENV.",
        ),
        (
            "jobs:\n  a:\n    defaults: { run: { shell: sh } }\n    steps: []\n",
            "a runs its commands with \"sh\", and not with bash.",
        ),
    ] {
        assert_eq!(workflow(text), Err(why.to_owned()), "{text}");
    }
    assert_eq!(
        action("runs:\n  using: composite\n  steps:\n    - run: a\n"),
        Ok(1)
    );
    for (text, why) in [
        ("name: a\n", "runs is not there, or has nothing below it."),
        ("runs:\n  steps: []\n", "using is not there, or is no text."),
        ("runs:\n  using: composite\n", "it has no steps."),
        (
            "runs:\n  using: node24\n  main: a\n",
            "an action here is made of steps, `using: composite`.",
        ),
        (
            "runs:\n  using: docker\n  image: docker://a\n",
            "an action here is made of steps, `using: composite`.",
        ),
    ] {
        assert_eq!(action(text), Err(why.to_owned()), "{text}");
    }
}

#[test]
fn every_file_that_cannot_be_read_is_named_and_what_is_no_workflow_is_passed_over() {
    let file = |path: &str, text: &str| (path.to_owned(), text.to_owned());
    let good = "jobs:\n  a:\n    steps:\n      - run: b\n";
    let files = [
        file(PATH, good),
        file(".github/workflows/b.yaml", good),
        file(".github/dependabot.yml", "version: 2\n"),
        file(".github/workflows/README.md", "Nothing.\n"),
        file("docs/a.yml", "run: a\n"),
    ];
    let read = read_all(&files).unwrap_or_default();
    let paths: Vec<_> = read.iter().map(|file| file.path.as_str()).collect();
    assert_eq!(paths, [PATH, ".github/workflows/b.yaml"]);

    let bad = [
        file(PATH, "jobs: {}\njobs: {}\n"),
        file(".github/actions/b/action.yml", "name: b\n"),
    ];
    let why = read_all(&bad).map(|files| files.len()).unwrap_err();
    assert_eq!(
        format!("{why:?}"),
        "Found(\"no check can read these, so nobody knows what they do:\\n  \
         .github/workflows/a.yml: line 2: `jobs` stands twice in this mapping\\n  \
         .github/actions/b/action.yml: runs is not there, or has nothing below it.\")"
    );
}
