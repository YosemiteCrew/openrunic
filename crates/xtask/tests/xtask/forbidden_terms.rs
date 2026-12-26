//! Keeping the names on a list out of everything that is public.
//!
//! The list is a secret and is not here. What is tried here is how it is used, with a list that names
//! nothing that exists. The secret one is tried by `selftest`, where the secret is.

use crate::support::{Ran, Repository, xtask};
use openrunic_xtask::Failure;
use openrunic_xtask::forbidden_terms::{scan, self_test};
use openrunic_xtask::repo::{git, root};
use std::fs;
use std::path::Path;

/// Stands in for the list.
const NAMES: &str = "acmehealth|acme health|acme-health";

/// The same in base64.
const NAMES_B64: &str = "YWNtZWhlYWx0aHxhY21lIGhlYWx0aHxhY21lLWhlYWx0aA==";

/// A pull request says nothing at all in these places, unless it is given something to say.
fn pull_request(said: &[(&str, &str)]) -> Repository {
    let folder = Repository::new();
    for surface in ["diff", "names", "messages", "branch", "title", "body"] {
        fs::write(folder.path().join(surface), "").unwrap();
    }
    for (surface, text) in said {
        fs::write(folder.path().join(surface), text).unwrap();
    }
    folder
}

/// What is said about a pull request that says this.
fn blocked(said: &[(&str, &str)]) -> String {
    match scan(NAMES, pull_request(said).path()) {
        Err(Failure::Found(report)) => report,
        other => panic!("expected {said:?} to be blocked, and it is {other:?}"),
    }
}

fn is_clean(said: &[(&str, &str)]) -> bool {
    scan(NAMES, pull_request(said).path()) == Ok(())
}

/// Where a report says that something is.
fn places(report: &str) -> Vec<&str> {
    let lines = report.lines().filter_map(|line| line.strip_prefix("  "));
    lines.collect()
}

/// Why something was refused.
fn refusal<T: std::fmt::Debug>(result: Result<T, Failure>) -> String {
    match result {
        Err(Failure::CouldNotRun(why)) => why,
        other => panic!("expected a refusal and got {other:?}"),
    }
}

#[test]
fn a_name_is_found_wherever_a_pull_request_says_it() {
    let diff = "+++ b/a.md\n@@ -0,0 +1 @@\n+as in acme health\n";
    for (surface, text, place) in [
        ("diff", diff, "[diff] a.md:1"),
        (
            "names",
            "docs/fine.md\ndocs/acmehealth.md\n",
            "[names] entry 2",
        ),
        (
            "messages",
            "feat: a chart\n\nLike acme-health.\n",
            "[messages] entry 3",
        ),
        ("branch", "feat/ACMEHEALTH-chart\n", "[branch] entry 1"),
        ("title", "feat: the Acme Health chart\n", "[title] entry 1"),
        ("body", "\n\nfrom acme health", "[body] entry 3"),
    ] {
        let report = blocked(&[(surface, text)]);
        assert_eq!(places(&report), [place]);
        assert!(report.starts_with(
            "forbidden-terms: BLOCKED - a named external product appears on 1 line(s)."
        ));
    }
    let everywhere = blocked(&[("title", "acmehealth"), ("branch", "acmehealth")]);
    assert_eq!(places(&everywhere), ["[branch] entry 1", "[title] entry 1"]);
    assert!(everywhere.contains("appears on 2 line(s)."));
}

/// The report is printed where everybody can read it.
#[test]
fn a_report_never_says_what_was_found() {
    let named_after_one = "+++ b/docs/acmehealth.md\n@@ -0,0 +1 @@\n+acmehealth\n";
    let report = blocked(&[
        ("diff", named_after_one),
        ("names", "docs/acmehealth.md"),
        ("messages", "acme health"),
        ("branch", "acme-health"),
        ("title", "Acme Health"),
        ("body", "ACMEHEALTH"),
    ]);
    assert!(!report.to_lowercase().contains("acme"), "{report}");
    assert_eq!(places(&report).len(), 6);
    assert_eq!(places(&report)[0], "[diff] (named after one):1");
}

#[test]
fn a_line_that_a_diff_adds_is_told_by_its_file_and_its_number_there() {
    for (diff, expected) in [
        (
            "diff --git a/docs/one.md b/docs/one.md\n--- a/docs/one.md\n+++ b/docs/one.md\n\
             @@ -10,2 +10,3 @@\n context\n+acmehealth\n context\n\
             @@ -40,1 +41,2 @@\n-gone\n+acmehealth\n",
            vec!["docs/one.md:11", "docs/one.md:41"],
        ),
        // What is taken out does not count in the new file. Taking a name out is the remedy.
        (
            "+++ b/a.ts\n@@ -1,4 +1,3 @@\n one\n-acmehealth\n-three\n+acmehealth\n",
            vec!["a.ts:2"],
        ),
        (
            "+++ b/a.ts\n@@ -1,4 +1,4 @@\n one\n+acmehealth\n-two\n three\n-acmehealth\n+acmehealth\n",
            vec!["a.ts:2", "a.ts:4"],
        ),
        // The name of the file is not a line that is added to it.
        (
            "--- /dev/null\n+++ b/acmehealth.md\n@@ -0,0 +1,1 @@\n+fine\n",
            vec![],
        ),
        // An added line that starts with `++ ` looks like the name of a file, and is none.
        (
            "+++ b/a.md\n@@ -2,0 +3,2 @@ two\n+++ this names acmehealth\n+acme health\n",
            vec!["a.md:3", "a.md:4"],
        ),
        // A hunk of one line does not say how many it has.
        ("+++ b/b.md\n@@ -1,0 +2 @@ b\n+acmehealth\n", vec!["b.md:2"]),
        (
            "+++ b/b.md\n@@ -1 +1 @@\n-one\n+acmehealth\n",
            vec!["b.md:1"],
        ),
        (
            "+++ b/first.ts\n@@ -1,0 +1,1 @@\n+acme health\n\
             +++ b/second.ts\n@@ -5,0 +5,1 @@\n+acmehealth\n",
            vec!["first.ts:1", "second.ts:5"],
        ),
        // Neither file ends with a line break, and Git says so in between.
        (
            "+++ b/a.md\n@@ -1,2 +1,2 @@\n-one\n\\ No newline at end of file\n+acmehealth\n\
             \\ No newline at end of file\n-two\n+acmehealth\n",
            vec!["a.md:1", "a.md:2"],
        ),
        // Git ends a name that has a space in it with a tab.
        (
            "+++ b/a b.md\t\n@@ -0,0 +1 @@\n+acmehealth\n",
            vec!["a b.md:1"],
        ),
        // Nothing before says whose line this is.
        ("@@ -0,0 +1 @@\n+acmehealth\n", vec!["(unknown file):1"]),
        (
            "+++ /dev/null\n@@ -0,0 +1 @@\n+acmehealth\n",
            vec!["(unknown file):1"],
        ),
        // No hunk has that many lines, so whatever comes after this is taken to be in it.
        (
            "+++ b/a.md\n@@ -0,0 +1,99999999999999999999 @@\n+fine\n+++ acmehealth\n",
            vec!["a.md:2"],
        ),
        // Outside a hunk nothing is added.
        ("+acmehealth\n@@ -0,0 +1 @@\n+fine\n+acmehealth\n", vec![]),
    ] {
        let expected: Vec<_> = expected
            .iter()
            .map(|place| format!("[diff] {place}"))
            .collect();
        let found = scan(NAMES, pull_request(&[("diff", diff)]).path());
        let report = match &found {
            Err(Failure::Found(report)) => places(report),
            clean => {
                assert_eq!(clean, &Ok(()));
                vec![]
            }
        };
        assert_eq!(report, expected, "{diff}");
    }
}

/// A repository with two commits, and what the second one changed.
fn changes(before: &[(&str, &str)], after: impl Fn(&Path), arguments: &[&str]) -> String {
    let made = before.iter().fold(Repository::new(), |made, (path, text)| {
        made.with(path, text)
    });
    let made = made.committed();
    after(made.path());
    git(made.path(), &["add", "--all"]).unwrap();
    let made = made.committed();
    let arguments = [&["diff"], arguments, &["HEAD~1", "HEAD"]].concat();
    String::from_utf8(git(made.path(), &arguments).unwrap()).unwrap()
}

#[test]
fn what_git_really_prints_is_read_the_same_way() {
    let diff = changes(
        &[("a.md", "one\ntwo\n"), ("b.md", "b one\n")],
        |folder| {
            fs::write(
                folder.join("a.md"),
                "one\ntwo\n++ acmehealth\nacme health\n",
            )
            .unwrap();
            fs::write(folder.join("b.md"), "b one\nacme-health\n").unwrap();
        },
        &["--unified=0", "--diff-filter=ACMRT"],
    );
    assert_eq!(
        places(&blocked(&[("diff", &diff)])),
        ["[diff] a.md:3", "[diff] a.md:4", "[diff] b.md:2"]
    );
}

/// The `T` in the workflow's `--diff-filter` stands for this. Without it neither surface says a word.
#[test]
#[cfg(unix)]
fn a_file_that_becomes_a_link_is_a_change_of_type() {
    let becomes_a_link = |arguments: &[&str]| {
        changes(
            &[("note.md", "harmless\n")],
            |folder| {
                fs::remove_file(folder.join("note.md")).unwrap();
                std::os::unix::fs::symlink("acmehealth.md", folder.join("note.md")).unwrap();
            },
            arguments,
        )
    };
    assert_eq!(becomes_a_link(&["--name-status"]), "T\tnote.md\n");
    assert_eq!(becomes_a_link(&["--unified=0", "--diff-filter=ACMR"]), "");
    assert_eq!(becomes_a_link(&["--name-only", "--diff-filter=ACMR"]), "");

    assert_eq!(
        becomes_a_link(&["--name-only", "--diff-filter=ACMRT"]),
        "note.md\n"
    );
    let diff = becomes_a_link(&["--unified=0", "--diff-filter=ACMRT"]);
    assert_eq!(places(&blocked(&[("diff", &diff)])), ["[diff] note.md:1"]);
}

/// A sign that some programs take for a K, and one that some take for an s.
#[test]
fn only_a_to_z_are_found_in_small_and_in_capital_letters() {
    let is_found = |pattern, text| {
        let found = scan(pattern, pull_request(&[("title", text)]).path());
        matches!(found, Err(Failure::Found(_)))
    };
    for text in ["acmekare", "ACMEKARE", "AcMeKaRe", "an acmekare chart"] {
        assert!(
            is_found("acmekare", text) && is_found("AcmeKare", text),
            "{text}"
        );
    }
    for text in ["acme fare", "acme\u{212A}are", "acme kare", ""] {
        assert!(!is_found("acmekare", text), "{text}");
    }
    assert!(is_found("acmesure", "ACMESURE") && !is_found("acmesure", "acme\u{17F}ure"));
}

const PROSE: &str = "# A list\nopen an issue\n\nopen standards\nthe door opens\n";

/// Everything the check has to say about itself, with these lines to catch.
fn problems(pattern: &str, known: &[&str], least: usize) -> Vec<String> {
    match self_test(pattern, &known.join("\n"), PROSE, least) {
        Ok(()) => vec![],
        failed => {
            let failed = refusal(failed);
            let mut lines = failed.lines();
            assert_eq!(
                lines.next(),
                Some(
                    "The guard failed its own self-test and has reported nothing about this pull \
                     request."
                )
            );
            let lines =
                lines.map(|line| line.strip_prefix("forbidden-terms: ").unwrap().to_owned());
            lines.collect()
        }
    }
}

#[test]
fn a_list_that_catches_what_it_has_to_and_nothing_else_is_believed() {
    for (pattern, known) in [
        (NAMES, vec!["acmehealth", "acme health", "acme-health"]),
        // More lines than names is fine.
        (
            NAMES,
            vec![
                "acmehealth",
                "acme health",
                "acme-health",
                "the acmehealth chart",
            ],
        ),
        ("acmehealth", vec!["# A comment", "", "  ACMEHEALTH  "]),
        ("acme2health", vec!["acme2health"]),
        ("-acmehealth", vec!["-acmehealth"]),
        ("acmehealth-", vec!["acmehealth-"]),
        ("AcmeHealth", vec!["acmehealth"]),
    ] {
        assert_eq!(problems(pattern, &known, 1), [""; 0], "{pattern}");
    }
}

/// Every one of these can be wrong while the others are right, so each is asked by itself.
#[test]
fn a_list_that_cannot_be_believed_says_why_and_not_what_is_on_it() {
    for (pattern, known, least, expected) in [
        // The secret is cut short, and both lists are, so they agree with each other.
        (
            "acmehealth",
            vec!["acmehealth"],
            3,
            "the must-block corpus decoded to 1 entries, fewer than the 3 this workflow expects: \
             the secret is truncated, rotated or stale",
        ),
        (
            NAMES,
            vec!["acmehealth", "acme  health", "acme-health", "acme health"],
            4,
            "the pattern does not match must-block corpus entries at position(s) 2",
        ),
        // Three lines for three names, and all of them are for the first.
        (
            NAMES,
            vec!["acmehealth", "acmehealth ltd", "an acmehealth thing"],
            1,
            "the must-block corpus exercises no entry for the pattern's alternative(s) at \
             position(s) 2, 3: nothing checks that they match anything",
        ),
        // One line for all of them, and then two.
        (
            NAMES,
            vec!["acmehealth and acme health and acme-health"],
            1,
            "the pattern claims 3 alternatives and the must-block corpus has 1 entries, so at least \
             one alternative is checked by nothing",
        ),
        (
            NAMES,
            vec!["acmehealth and acme health", "acme-health"],
            1,
            "the pattern claims 3 alternatives and the must-block corpus has 2 entries, so at least \
             one alternative is checked by nothing",
        ),
        // The lines are where they are in the file, for somebody who goes there to look.
        (
            "open an issue|open standards",
            vec!["open an issue now", "open standards body"],
            1,
            "the pattern matches this repository's own prose at \
             crates/xtask/src/forbidden-terms-allowed-prose.txt line(s) 2, 4: it is too broad, and a \
             gate that fires on ordinary documentation is a gate somebody switches off",
        ),
    ] {
        assert_eq!(problems(pattern, &known, least), [expected]);
        assert!(!expected.contains("acme"));
    }
}

/// Only plain words can be counted and tried one by one, and are found alike by whatever looks for them.
#[test]
fn a_list_that_is_not_plain_words_is_refused_and_not_quoted() {
    let nothing_said = pull_request(&[]);
    for pattern in [
        r"acme\|health",
        "acme[ -]health|acme health",
        "acmes?health|acme health",
        "acme.health|acme health",
        "_acmehealth|acme health",
        "acmehealth|acme health_",
        "(acmehealth|acme health)",
        "acme(health",
        "acmehealth|",
        "|acmehealth",
        "acmehealth||acme health",
        "acmehéalth",
        "acme\thealth",
        ".*",
        // Some programs take longer than anybody would wait to look for this.
        "(a+)+b",
        "",
    ] {
        let found = problems(pattern, &["acmehealth", "acme|health"], 1);
        assert_eq!(found.len(), 1, "{pattern}");
        for why in [&found[0], &refusal(scan(pattern, nothing_said.path()))] {
            assert!(
                why.starts_with(
                    "the pattern is not a plain alternation of literal words over [A-Za-z0-9 -]"
                ),
                "{why}"
            );
            assert!(!why.contains("acme") && !why.contains("a+"), "{why}");
        }
    }
    assert_eq!(scan(NAMES, nothing_said.path()), Ok(()));
}

/// Runs the program with these for its two secrets.
fn ran(arguments: &[&str], pattern: &str, known: &str) -> Ran {
    let secrets = [
        ("FORBIDDEN_TERMS_PATTERN_B64", pattern),
        ("FORBIDDEN_TERMS_CORPUS_B64", known),
    ];
    xtask(
        &root().unwrap(),
        &[&["forbidden-terms"], arguments].concat(),
        &secrets,
    )
}

fn could_not_run(why: &str) -> Ran {
    Ran {
        code: Some(2),
        out: String::new(),
        err: format!("forbidden-terms could not run: {why}\n"),
    }
}

/// With an empty list nothing would ever be found.
#[test]
fn a_secret_that_says_nothing_is_not_an_empty_list() {
    let nothing_said = pull_request(&[]);
    let folder = nothing_said.path().to_str().unwrap();
    for (secret, why) in [
        ("", "is unset or empty. The gate cannot run without it."),
        (
            "  \n ",
            "is unset or empty. The gate cannot run without it.",
        ),
        (
            "ICAg",
            "decoded to nothing. A rotated or truncated secret is an error.",
        ),
        (
            "====",
            "decoded to nothing. A rotated or truncated secret is an error.",
        ),
        // A mark that some programs put at the start of a file, in both alphabets of base64.
        (
            "77u/",
            "decoded to nothing. A rotated or truncated secret is an error.",
        ),
        (
            "77u_",
            "decoded to nothing. A rotated or truncated secret is an error.",
        ),
        (
            "IO+7vw==",
            "decoded to nothing. A rotated or truncated secret is an error.",
        ),
        (
            "IO-7vw==",
            "decoded to nothing. A rotated or truncated secret is an error.",
        ),
        ("YWNt!ZQ==", "is not valid base64."),
        ("YW=NtZQ", "is not valid base64."),
        // One letter too few or too many. It was cut off, and so may the rest have been.
        ("YWNtZ", "is not valid base64."),
    ] {
        assert_eq!(
            ran(&["scan", "--dir", folder], secret, ""),
            could_not_run(&format!("FORBIDDEN_TERMS_PATTERN_B64 {why}"))
        );
        assert_eq!(
            ran(&["selftest", "--min-corpus", "1"], NAMES_B64, secret),
            could_not_run(&format!("FORBIDDEN_TERMS_CORPUS_B64 {why}"))
        );
    }
    let without = xtask(
        nothing_said.path(),
        &["forbidden-terms", "scan", "--dir", folder],
        &[],
    );
    assert_eq!(
        without,
        could_not_run(
            "FORBIDDEN_TERMS_PATTERN_B64 is unset or empty. The gate cannot run without it."
        )
    );
}

/// The list and the line to catch are the same, except that the line begins with one letter more. In
/// base64 the two look nothing like each other, so one is only found in the other when every letter was
/// read for what it is.
#[test]
fn a_secret_is_read_however_base64_was_written() {
    let pattern =
        "YWJjZGVmZ2hpamtsbW5vcHFyc3R1dnd4eXowMTIzNDU2Nzg5IC1BQkNERUZHSElKS0xNTk9QUVJTVFVWV1hZWg";
    for known in [
        "YWFiY2RlZmdoaWprbG1ub3BxcnN0dXZ3eHl6MDEyMzQ1Njc4OSAtQUJDREVGR0hJSktMTU5PUFFSU1RVVldYWVo=",
        "YWFiY2RlZmdoaWprbG1ub3BxcnN0dXZ3eHl6MDEyMzQ1Njc4OSAtQUJDREVGR0hJSktMTU5PUFFSU1RVVldYWVo",
        " YWFiY2RlZmdoaWprbG1ub3BxcnN0dXZ3\neHl6MDEyMzQ1Njc4OSAtQUJDREVG\r\nR0hJSktMTU5PUFFSU1RVVldYWVo=\n",
    ] {
        assert_eq!(
            ran(&["selftest", "--min-corpus", "1"], pattern, known),
            Ran {
                code: Some(0),
                out:
                    "forbidden-terms: armed - pattern compiled, 1 known positives all matched, 22 \
                      lines of this repository's own prose all clean.\n"
                        .to_owned(),
                err: String::new(),
            }
        );
    }
}

/// The number is all that stands between a secret that was cut short and a green run.
#[test]
fn what_it_is_asked_has_to_be_complete() {
    let known = "YWNtZWhlYWx0aA==";
    let least = "selftest needs --min-corpus <n>, a positive integer written in the clear.";
    let folder = "scan needs --dir <directory> holding one file per surface.";
    let usage =
        "Usage: cargo xtask forbidden-terms selftest --min-corpus <n> | scan --dir <directory>";
    for (arguments, why) in [
        (vec!["selftest"], least),
        (vec!["selftest", "--min-corpus"], least),
        (vec!["selftest", "--min-corpus", "0"], least),
        (vec!["selftest", "--min-corpus", "-1"], least),
        (vec!["selftest", "--min-corpus", "1.5"], least),
        (vec!["selftest", "--min-corpus", "six"], least),
        (vec!["scan"], folder),
        (vec!["scan", "--dir"], folder),
        (vec!["scan", "surfaces"], folder),
        (vec![], usage),
        (vec!["look"], usage),
    ] {
        assert_eq!(ran(&arguments, NAMES_B64, known), could_not_run(why));
    }
}

#[test]
fn a_surface_that_cannot_be_read_is_not_a_clean_one() {
    for surface in ["diff", "names", "messages", "branch", "title", "body"] {
        let made = pull_request(&[]);
        let folder = made.path().display();
        let path = made.path().join(surface);

        fs::remove_file(&path).unwrap();
        let why = refusal(scan(NAMES, made.path()));
        let expected = format!("Cannot read the '{surface}' surface from {folder}: ");
        assert!(why.starts_with(&expected), "{why}");

        let expected = format!(
            "The '{surface}' surface is not a regular file. A surface must be a plain file in {folder}."
        );
        fs::create_dir(&path).unwrap();
        assert_eq!(refusal(scan(NAMES, made.path())), expected);
        fs::remove_dir(&path).unwrap();

        // It leads to a file with nothing wrong in it, and nobody collected that one.
        #[cfg(unix)]
        {
            let elsewhere = made.path().join("elsewhere");
            fs::write(&elsewhere, "fine\n").unwrap();
            std::os::unix::fs::symlink(&elsewhere, &path).unwrap();
            assert_eq!(refusal(scan(NAMES, made.path())), expected);
        }
    }
}

#[test]
fn a_folder_that_is_not_there_is_named_and_not_a_surface_in_it() {
    let made = pull_request(&[]);
    for path in ["nothing/surfaces", "body"] {
        let folder = made.path().join(path);
        assert_eq!(
            refusal(scan(NAMES, &folder)),
            format!("Cannot read the surface directory {}.", folder.display())
        );
    }
}

/// In two halves, so that no line of this file is one that credits an assistant.
const ASSISTANT: &str = concat!("Cla", "ude");

#[test]
fn a_commit_that_credits_an_assistant_is_found_by_its_message() {
    let others = [concat!("co", "dex"), concat!("Co", "pilot")];
    let mut credits: Vec<_> = [ASSISTANT, others[0], others[1]]
        .iter()
        .map(|assistant| format!("Co-authored-by: {assistant} <assistant@example.invalid>"))
        .collect();
    credits.extend([
        format!("co-AUTHORED-by: The {ASSISTANT} assistant"),
        format!("Generated with [{ASSISTANT}](https://example.invalid)"),
        format!("generated by {ASSISTANT}"),
        format!("generated by{ASSISTANT}"),
        format!("Written in {ASSISTANT} Code"),
        format!("Made with {ASSISTANT}"),
        "\u{1F916} Generated".to_owned(),
    ]);
    for credit in credits {
        // The number is that of the line, and an empty line has one too.
        let report = blocked(&[("messages", &format!("feat(api): add a chart\n\n{credit}\n"))]);
        assert_eq!(places(&report), ["[messages] entry 3"], "{credit}");
        assert!(report.starts_with(
            "forbidden-terms: BLOCKED - an AI-attribution trailer appears in 1 commit-message line(s) \
             this pull request introduces."
        ));
    }
}

/// The same line, in the notes of somebody else's release or in a test, says nothing about a commit
/// that this pull request brings in.
#[test]
fn the_same_credit_anywhere_else_is_a_quotation() {
    let credit = format!("Co-authored-by: {ASSISTANT} <assistant@example.invalid>");
    let diff = format!("--- /dev/null\n+++ b/a.test.ts\n@@ -0,0 +1,1 @@\n+{credit}\n");
    assert!(is_clean(&[("diff", &diff)]));
    for surface in ["names", "branch", "title", "body"] {
        assert!(
            is_clean(&[(surface, &format!("Release notes:\n\n{credit}\n"))]),
            "{surface}"
        );
    }
}

#[test]
fn a_person_who_worked_on_a_commit_may_be_named() {
    for line in [
        "Co-authored-by: Testina Patientsson <testina@example.invalid>",
        "Signed-off-by: Testina Patientsson <testina@example.invalid>",
        "The types are generated by the build.",
        "\u{1F916}",
    ] {
        assert!(
            is_clean(&[("messages", &format!("feat(api): add a chart\n\n{line}\n"))]),
            "{line}"
        );
    }
}

/// One is a word in a text and the other is a commit that has to be made again.
#[test]
fn a_name_and_a_credit_are_told_apart() {
    let messages = format!("feat: the acmehealth chart\n\nMade with {ASSISTANT}\n");
    let report = blocked(&[("messages", &messages)]);
    assert_eq!(
        places(&report),
        ["[messages] entry 1", "[messages] entry 3"]
    );
    let second = "this log is public.\n\nforbidden-terms: BLOCKED - an AI-attribution trailer";
    assert!(report.contains(second), "{report}");
}

/// The workflow looks for `surfaces read` in this, and takes nothing else for a scan.
#[test]
fn a_clean_run_says_what_it_looked_at() {
    let nothing_said = pull_request(&[]);
    assert_eq!(
        ran(
            &["scan", "--dir", nothing_said.path().to_str().unwrap()],
            NAMES_B64,
            ""
        ),
        Ran {
            code: Some(0),
            out: "forbidden-terms: clean - 6 surfaces read, no named external product on any of \
                  them, no AI-attribution trailer on the 'messages' surface.\n"
                .to_owned(),
            err: String::new(),
        }
    );
    let named = pull_request(&[("title", "acmehealth")]);
    let named = ran(
        &["scan", "--dir", named.path().to_str().unwrap()],
        NAMES_B64,
        "",
    );
    assert_eq!((named.code, named.out.as_str()), (Some(1), ""));
}

/// The list of what has to be left alone.
const ALLOWED: &str = "forbidden-terms-allowed-prose.txt";

fn allowed() -> Vec<String> {
    let list = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join(ALLOWED);
    let list = fs::read_to_string(list).unwrap();
    let lines = list
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'));
    lines.map(str::to_owned).collect()
}

/// An invented line is what its author imagines the list to do. Only what somebody wrote for another
/// reason tells whether a pattern is too broad.
#[test]
fn what_has_to_be_left_alone_is_what_this_repository_really_says() {
    let allowed = allowed();
    assert!(allowed.len() >= 20);
    let mut arguments = vec!["grep", "-I", "--fixed-strings"];
    arguments.extend(allowed.iter().flat_map(|line| ["-e", line]));
    let found = String::from_utf8(git(&root().unwrap(), &arguments).unwrap()).unwrap();
    // Every line of the list stands in the list, which proves nothing.
    let elsewhere: Vec<_> = found
        .lines()
        .filter_map(|line| line.split_once(':'))
        .filter(|(path, _)| !path.ends_with(ALLOWED))
        .collect();
    for line in &allowed {
        assert!(
            elsewhere.iter().any(|(_, text)| text.contains(line)),
            "no file says this any more: {line}"
        );
    }
}

#[test]
fn what_this_repository_really_says_is_clean_wherever_it_is_said() {
    let prose = allowed().join("\n");
    assert!(is_clean(&[
        ("messages", &prose),
        ("title", &prose),
        ("body", &prose)
    ]));
}

/// The workflow without its comments. They talk about what it must not do.
fn workflow() -> String {
    let path = root()
        .unwrap()
        .join(".github/workflows/forbidden-terms.yml");
    let text = fs::read_to_string(path).unwrap();
    let lines = text
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'));
    // The same folder, however it is written.
    let lines: Vec<_> = lines
        .map(|line| line.replace("${RUNNER_TEMP}", "$RUNNER_TEMP"))
        .collect();
    lines.join("\n")
}

fn steps(workflow: &str) -> Vec<&str> {
    workflow.split("\n      - name: ").skip(1).collect()
}

/// Every place where the workflow says this, and what comes after it up to the end of the word.
fn words_after<'a>(workflow: &'a str, start: &str) -> Vec<&'a str> {
    let found = workflow.split(start).skip(1);
    found
        .map(|rest| rest.split_whitespace().next().unwrap_or_default())
        .collect()
}

/// The list is beside whatever the job runs, so nothing that a pull request can choose may run there.
#[test]
fn the_job_runs_nothing_that_a_pull_request_can_choose() {
    let workflow = workflow();
    let has = |wanted: &str| workflow.lines().any(|line| line.trim() == wanted);
    assert!(has("pull_request:"));
    // This one would hand the list to a fork.
    assert!(!workflow.contains("pull_request_target:"));
    assert_eq!(
        words_after(&workflow, "uses:"),
        ["actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1"]
    );
    for (word, why) in [
        (
            "pnpm",
            "an install runs what the packages of the pull request tell it to",
        ),
        (
            "npm ",
            "an install runs what the packages of the pull request tell it to",
        ),
        (
            "yarn ",
            "an install runs what the packages of the pull request tell it to",
        ),
        ("npx ", "it fetches a package and runs it"),
        ("set -x", "it prints the list before anything has masked it"),
    ] {
        assert!(!workflow.contains(word), "{word}: {why}");
    }
    // To build something is to run what the packages it is made of tell the build to run.
    let mut has_the_list = 0;
    for step in steps(&workflow) {
        if step.contains("secrets.") {
            has_the_list += 1;
            assert!(!step.contains("cargo "), "{step}");
        }
    }
    assert!(has_the_list > 0);
    // Left to itself the checkout takes the pull request, and with it that one's copy of this check.
    let pinned = "ref: ${{ github.event.pull_request.base.sha";
    assert!(workflow.lines().any(|line| line.trim().starts_with(pinned)));
    assert!(has("persist-credentials: false"));
}

#[test]
fn the_job_collects_every_change_that_the_pull_request_makes_and_no_other() {
    let workflow = workflow();
    let filters = words_after(&workflow, "--diff-filter=");
    assert!(!filters.is_empty());
    // A file that becomes a link is a change of type, and the link may lead to a name.
    assert!(
        filters.iter().all(|filter| filter.contains('T')),
        "{filters:?}"
    );

    // What a word stands for, when it is a variable that the job sets.
    let stands_for = |word: &str| -> String {
        let Some(name) = word.strip_prefix('$') else {
            return word.to_owned();
        };
        let set = format!("{}=", name.trim_matches(['{', '}']));
        let mut values = workflow
            .lines()
            .filter_map(|line| line.trim().strip_prefix(&set));
        values.next().unwrap_or_default().to_owned()
    };
    // A commit that somebody else made elsewhere is not one to be answered for here.
    let logs: Vec<_> = workflow
        .lines()
        .filter(|line| line.contains("git log"))
        .collect();
    assert!(!logs.is_empty());
    for log in logs {
        let range = log.split('"').nth(1).unwrap_or_default();
        let (from, to) = range.split_once("..").unwrap_or_default();
        assert!(stands_for(from).starts_with("$(git merge-base "), "{log}");
        assert!(stands_for(to).ends_with("/gate-head"), "{log}");
    }
}

/// A job that is skipped counts as one that passed. So the last step always runs, and it looks for
/// something that only a scan leaves behind.
#[test]
fn the_job_cannot_pass_without_having_looked() {
    let workflow = workflow();
    assert!(!workflow.lines().any(|line| line.starts_with("    if:")));

    let steps = steps(&workflow);
    let [others @ .., last] = steps.as_slice() else {
        panic!("the job has no steps");
    };
    for unmakes_it in ["if:", "continue-on-error:"] {
        let mut lines = last.lines();
        assert!(!lines.any(|line| line.trim_start().starts_with(unmakes_it)));
    }
    assert!(last.contains("exit 1"), "{last}");

    let mark = last
        .split('"')
        .find(|word| word.starts_with("$RUNNER_TEMP/"));
    let mark = mark.expect("the last step looks for something");
    let leaves_it: Vec<_> = others.iter().filter(|step| step.contains(mark)).collect();
    let [scans] = leaves_it.as_slice() else {
        panic!("one step has to leave {mark}, and these do: {leaves_it:?}");
    };
    // First the scan, and then the mark. A scan that did not look ends well too, so what it has to have
    // said is asked for before the mark is left, or when it is looked for.
    let (before, _) = scans.split_once(mark).unwrap();
    assert!(before.contains(" scan --dir "), "{scans}");
    let said = "'surfaces read'";
    assert!(
        before.contains(said) || last.contains(said),
        "{scans}{last}"
    );
}
