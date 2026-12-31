//! Keeping the names on a list out of everything that is public.
//!
//! The list is a secret and is not here. What is tried here is how it is used, with a list that names
//! nothing that exists. The secret one is tried by `selftest`, where the secret is.

mod pull_request;
#[cfg(unix)]
mod steps;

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
    let collect = "collect needs --dir <directory>, and makes it.";
    let folder = "scan needs --dir <directory> holding one file per surface.";
    let scanned = "scanned needs --dir <directory>, the one that was given to scan.";
    let usage = "Usage: cargo xtask forbidden-terms secrets | hide | selftest --min-corpus <n> | \
                 fetch | collect --dir <directory> | scan --dir <directory> | \
                 scanned --dir <directory>";
    for (arguments, why) in [
        (vec!["selftest"], least),
        (vec!["selftest", "--min-corpus"], least),
        (vec!["selftest", "--min-corpus", "0"], least),
        (vec!["selftest", "--min-corpus", "-1"], least),
        (vec!["selftest", "--min-corpus", "1.5"], least),
        (vec!["selftest", "--min-corpus", "six"], least),
        (vec!["collect"], collect),
        (vec!["collect", "--dir"], collect),
        (vec!["collect", "surfaces"], collect),
        (vec!["scan"], folder),
        (vec!["scan", "--dir"], folder),
        (vec!["scan", "surfaces"], folder),
        (vec!["scanned"], scanned),
        (vec!["scanned", "--dir"], scanned),
        (vec!["scanned", "surfaces"], scanned),
        (vec![], usage),
        (vec!["look"], usage),
        (vec!["secrets", "twice"], usage),
        (vec!["hide", "nothing"], usage),
        (vec!["fetch", "everything"], usage),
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

/// How a scan ended is not asked. Only one that has read everything and found nothing leaves behind what the last step of
/// the workflow looks for.
#[test]
fn only_a_clean_scan_is_one_that_took_place() {
    let scans = |made: &Repository, what: &str| {
        let folder = made.path().to_str().unwrap();
        ran(&[what, "--dir", folder], NAMES_B64, "")
    };
    let not_scanned = Ran {
        out: "::error::Nothing was read in this run, so it cannot say that nothing was found.\n"
            .to_owned(),
        ..could_not_run("nobody has looked for the names.")
    };
    let nothing_said = pull_request(&[]);
    assert_eq!(scans(&nothing_said, "scanned"), not_scanned);
    assert_eq!(
        scans(&nothing_said, "scan"),
        Ran {
            code: Some(0),
            out: "forbidden-terms: clean - 6 surfaces read, no named external product on any of \
                  them, no AI-attribution trailer on the 'messages' surface.\n"
                .to_owned(),
            err: String::new(),
        }
    );
    let is_scanned = Ran {
        code: Some(0),
        out: String::new(),
        err: String::new(),
    };
    assert_eq!(scans(&nothing_said, "scanned"), is_scanned);

    let named = pull_request(&[("title", "acmehealth")]);
    let found = scans(&named, "scan");
    assert_eq!((found.code, found.out.as_str()), (Some(1), ""));
    assert_eq!(scans(&named, "scanned"), not_scanned);

    let unread = pull_request(&[]);
    fs::remove_file(unread.path().join("body")).unwrap();
    assert_eq!(scans(&unread, "scan").code, Some(2));
    assert_eq!(scans(&unread, "scanned"), not_scanned);

    // Something else is in the place of what it leaves behind.
    let unmarked = pull_request(&[]);
    fs::create_dir(unmarked.path().join("scanned")).unwrap();
    let why = refusal(scan(NAMES, unmarked.path()));
    assert!(why.starts_with("scanned cannot be made: "), "{why}");
    assert_eq!(scans(&unmarked, "scanned"), not_scanned);
}

/// Has GitHub hide what these say, in a run of a workflow or outside of one.
fn hides(pattern: &str, known: &str, in_a_workflow: &str) -> Ran {
    let variables = [
        ("FORBIDDEN_TERMS_PATTERN_B64", pattern),
        ("FORBIDDEN_TERMS_CORPUS_B64", known),
        ("GITHUB_ACTIONS", in_a_workflow),
    ];
    xtask(&root().unwrap(), &["forbidden-terms", "hide"], &variables)
}

#[test]
fn every_line_and_every_name_is_hidden_as_github_reads_it() {
    // The lines "acme 100%25", nothing, "  acmehealth ", then "acme-health", which ends as on Windows, and "first" and
    // "last" with only a carriage return in between. GitHub takes that for the end of a line as well.
    let known = "YWNtZSAxMDAlMjUKCiAgYWNtZWhlYWx0aCAKYWNtZS1oZWFsdGgNCmZpcnN0DWxhc3Q=";
    let ran = hides(NAMES_B64, known, "true");
    assert_eq!((ran.code, ran.err.as_str()), (Some(0), ""));
    let hidden: Vec<_> = ran
        .out
        .lines()
        .map(|line| line.strip_prefix("::add-mask::").unwrap())
        .collect();
    assert_eq!(
        hidden,
        [
            "acmehealth",
            "acme health",
            "acme-health",
            "acmehealth|acme health|acme-health",
            // GitHub takes `%25` for a percent sign.
            "acme 100%2525",
            "acmehealth",
            "acme-health",
            "first",
            "last",
        ]
    );
}

#[test]
fn what_cannot_be_hidden_is_not_printed() {
    // Outside of a workflow nobody hides it.
    let elsewhere = hides(NAMES_B64, NAMES_B64, "");
    let why = "only GitHub hides what it is told to, and this is not a run of a workflow.";
    assert_eq!(elsewhere, could_not_run(why));

    let unset = "is unset or empty. The gate cannot run without it.";
    let cut_off = "is not valid base64.";
    for (pattern, known, why) in [
        (
            "",
            NAMES_B64,
            format!("FORBIDDEN_TERMS_PATTERN_B64 {unset}"),
        ),
        (NAMES_B64, "", format!("FORBIDDEN_TERMS_CORPUS_B64 {unset}")),
        (
            "YWNtZ",
            NAMES_B64,
            format!("FORBIDDEN_TERMS_PATTERN_B64 {cut_off}"),
        ),
        (
            NAMES_B64,
            "YWNtZ",
            format!("FORBIDDEN_TERMS_CORPUS_B64 {cut_off}"),
        ),
    ] {
        assert_eq!(hides(pattern, known, "true"), could_not_run(&why));
    }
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
    let checkout = "actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1";
    assert_eq!(words_after(&workflow, "uses:"), [checkout; 2]);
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
    let steps = steps(&workflow);
    let has_the_list = steps.iter().filter(|step| step.contains("secrets."));
    let has_the_list: Vec<_> = has_the_list
        .inspect(|step| assert!(!step.contains("cargo "), "{step}"))
        .filter_map(|step| step.lines().next())
        .collect();
    // What it says is hidden in the log before anything reads it that could print it.
    assert_eq!(
        has_the_list,
        [
            "Look whether the secrets are there",
            "Hide what the secrets say",
            "Try the check",
            "Read it",
        ]
    );
    // Left to itself a checkout takes the pull request, and with it that one's copy of this check. So one takes the base,
    // and the other a commit of this repository by its hash, because the name of a branch could be given to another.
    let lines = workflow.lines().map(str::trim);
    let taken: Vec<_> = lines
        .filter_map(|line| line.strip_prefix("ref: "))
        .collect();
    let [base, named] = taken[..] else {
        panic!("{taken:?}");
    };
    assert_eq!(
        base,
        "${{ github.event.pull_request.base.sha || github.ref }}"
    );
    assert!(named.len() == 40 && named.bytes().all(|digit| digit.is_ascii_hexdigit()));
    assert!(!workflow.contains("repository:"));
    let lines = workflow.lines().map(str::trim);
    let without_a_token = lines.filter(|line| *line == "persist-credentials: false");
    assert_eq!(without_a_token.count(), 2);
}

/// A job that is skipped counts as one that passed, and so does one whose failure is let pass. Only what has to do with a
/// pull request is left out when there is none, and the last step never is.
#[test]
fn the_job_cannot_pass_without_having_looked() {
    let workflow = workflow();
    assert!(!workflow.lines().any(|line| line.starts_with("    if:")));
    assert!(!workflow.contains("continue-on-error:"));

    let steps = steps(&workflow);
    let left_out = steps.iter().filter_map(|step| {
        let name = step.lines().next()?;
        let mut lines = step.lines();
        Some((
            name,
            lines.find_map(|line| line.strip_prefix("        if: "))?,
        ))
    });
    let when = "github.event_name == 'pull_request'";
    assert_eq!(
        left_out.collect::<Vec<_>>(),
        [
            (
                "Checkout the check, for a base from before 0.6.0",
                "hashFiles('crates/xtask/src/forbidden_terms.rs') == ''",
            ),
            ("Fetch what is to be read", when),
            ("Write down what the pull request says and changes", when),
            ("Read it", when),
        ]
    );
    let last = steps.last().unwrap();
    assert!(
        last.contains("run: xtask forbidden-terms scanned "),
        "{last}"
    );
}
