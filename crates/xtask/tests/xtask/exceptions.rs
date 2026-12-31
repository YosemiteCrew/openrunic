//! Looking again at what was accepted, by the date that it was given.

use crate::support::{Repository, xtask};
use jiff::tz::Offset;
use openrunic_xtask::Failure;
use openrunic_xtask::exceptions::run;
use openrunic_xtask::repo::{git, root};
use std::fs;

/// The word that tells a scanner to look away. In two halves, because in one it would be an exception
/// of this file.
const MARK: &str = concat!("no", "sec");

/// A repository with the three lists, all of them empty but for what is given.
fn with(files: &[(&str, &str)]) -> Repository {
    let lists = [(".grype.yaml", ""), (".trivyignore", ""), ("deny.toml", "")];
    let files = lists.iter().chain(files);
    files.fold(Repository::new(), |made, (path, text)| {
        made.with(path, text)
    })
}

fn checked(made: &Repository, today: &str) -> Result<(), Failure> {
    run(made.path(), &[format!("--today={today}")])
}

/// Every entry that is found, with its date. By the last day there is, all of them are due.
fn entries(files: &[(&str, &str)]) -> Vec<String> {
    let report = match checked(&with(files), "9999-12-31") {
        Ok(()) => return vec![],
        Err(Failure::Found(report)) => report,
        Err(refused) => panic!("{files:?} is refused: {refused:?}"),
    };
    let lines: Vec<_> = report.lines().collect();
    let entries = lines.windows(2).filter_map(|pair| {
        let entry = pair[0]
            .strip_prefix("  ")
            .filter(|entry| !entry.starts_with(' '))?;
        let date = pair[1]
            .strip_suffix('.')?
            .rsplit_once(" was due for re-review on ");
        Some(format!(
            "{entry}  {}",
            date.map_or("undated", |(_, date)| date)
        ))
    });
    entries.collect()
}

fn refusal(result: Result<(), Failure>) -> String {
    match result {
        Err(Failure::CouldNotRun(why)) => why,
        other => panic!("expected a refusal and got {other:?}"),
    }
}

const GRYPE: &str = "ignore:
  # EXAMPLE-1 in foo: unreachable, no fix published. Owner: someone.
  # Re-review by: 2026-11-18.
  - vulnerability: EXAMPLE-1

  # EXAMPLE-2 in bar: also unreachable. Owner: someone.
  # Re-review by: 2026-01-01.
  - vulnerability: EXAMPLE-2
    package:
      name: bar
";

const TRIVY: &str = "# AVD-DS-0026 on the migration image: it runs once and ends. Owner: someone.
# Re-review by: 2026-11-18.
AVD-DS-0026
";

const DENY: &str = "[advisories]
yanked = \"deny\"
ignore = [
  # The parser it is about only reads what we wrote. Owner: someone. Re-review by: 2027-01-01.
  { id = \"EXAMPLE-3\", reason = \"the crate = \\\"it\\\" only reads what we wrote\" },
  { crate = \"foo@1.2.3\", reason = \"taken back by its author\" }
]
unused-ignored-advisory = \"deny\"

[licenses]
allow = [
  # Permissive.
  \"MIT\",
]
# Packages with a licence that is not for everybody.
exceptions = [
  # Data and no code. Owner: someone. Re-review by: 2027-02-01.
  { allow = [\"CDLA-Permissive-2.0\"], crate = \"some-package\" },
]
unused-license-exception = \"deny\"
[licenses.private]
registries = []
";

#[test]
fn every_entry_is_found_with_the_date_above_it() {
    assert_eq!(
        entries(&[
            (".grype.yaml", GRYPE),
            (".trivyignore", TRIVY),
            ("deny.toml", DENY)
        ]),
        [
            ".grype.yaml:4  EXAMPLE-1  2026-11-18",
            ".grype.yaml:8  EXAMPLE-2  2026-01-01",
            ".trivyignore:3  AVD-DS-0026  2026-11-18",
            // And nothing that is on the list of what is allowed anyway.
            "deny.toml:5  EXAMPLE-3  2027-01-01",
            "deny.toml:6  foo@1.2.3  2027-01-01",
            "deny.toml:18  some-package  2027-02-01",
        ]
    );
}

#[test]
fn an_entry_is_current_until_its_day_is_over() {
    let made = with(&[(".grype.yaml", GRYPE)]);
    assert_eq!(checked(&made, "2026-01-01"), Ok(()));
    assert_eq!(
        checked(&made, "2026-01-02"),
        Err(Failure::Found(
            "exception-expiry: 1 exception(s) need attention\n\n  \
             .grype.yaml:8  EXAMPLE-2\n    \
             This vulnerability exception was due for re-review on 2026-01-01.\n\n\
             Re-read each one: is the finding still unreachable, and has a fix been published\n\
             since? Then either delete the exception or renew it with a fresh date and a note\n\
             saying what you checked. Renewing without re-reading is the thing this prevents."
                .to_owned()
        ))
    );
}

/// If this passed, the next entry would simply have no date.
#[test]
fn an_entry_without_a_date_fails_on_any_day() {
    let made = with(&[(".trivyignore", "# Somebody was in a hurry.\nAVD-DS-0026\n")]);
    let Err(Failure::Found(report)) = checked(&made, "2020-01-01") else {
        panic!("an entry without a date passed");
    };
    assert!(report.contains(
        "  .trivyignore:2  AVD-DS-0026\n    This misconfiguration exception carries no \
         `Re-review by: YYYY-MM-DD` in the comment above it.\n"
    ));
}

#[test]
fn only_a_day_that_is_in_the_calendar_is_a_date() {
    for (comment, date) in [
        ("Re-review by: 2027-02-13, or sooner.", "2027-02-13"),
        ("Re-review by:2027-02-13", "2027-02-13"),
        (
            "Re-review by: later. Re-review by: 2027-02-13.",
            "2027-02-13",
        ),
        ("Re-review by: 2028-02-29.", "2028-02-29"),
        // Copied from the example, and then forgotten.
        ("Re-review by: YYYY-MM-DD.", "undated"),
        ("Re-review by: 2027-02-29.", "undated"),
        ("Re-review by: 2027-13-01.", "undated"),
        ("Re-review by: 2027-2-13. ", "undated"),
        ("Re-review by: 13.02.2027", "undated"),
        ("Re-review by: 2027", "undated"),
        ("Re-review by: 2027-02-1é", "undated"),
        ("Verified 2027-02-13.", "undated"),
        ("", "undated"),
    ] {
        let list = format!("# {comment}\nAVD-DS-0026\n");
        assert_eq!(
            entries(&[(".trivyignore", &list)]),
            [format!(".trivyignore:2  AVD-DS-0026  {date}")],
            "{comment}"
        );
    }
}

/// The files begin with an example of how it is done.
#[test]
fn an_example_in_a_comment_is_not_an_entry() {
    let grype = format!(
        "# ignore:\n#   # EXAMPLE-3 in foo@1.2.3: not reachable. Owner: someone.\n\
         #   # Re-review by: YYYY-MM-DD.\n#   - vulnerability: EXAMPLE-3\n{GRYPE}"
    );
    assert_eq!(
        entries(&[(".grype.yaml", &grype)]),
        [
            ".grype.yaml:8  EXAMPLE-1  2026-11-18",
            ".grype.yaml:12  EXAMPLE-2  2026-01-01",
        ]
    );
    let trivy = "#   # AVD-DS-0026 on an image. Owner: someone.\n#   AVD-DS-0026\n\n";
    assert_eq!(
        entries(&[
            (".trivyignore", trivy),
            (".grype.yaml", "ignore: [] # None.\n")
        ]),
        [""; 0]
    );
}

/// A date speaks for the entries that were written down together with it. One that spoke for whatever
/// comes later would never let anything be due.
#[test]
fn an_entry_has_the_date_of_the_comment_that_it_was_written_under() {
    let dated =
        "ignore:\n  # Owner: someone. Re-review by: 2027-01-01.\n  - vulnerability: first\n";
    for (below, second) in [
        ("  - vulnerability: second\n", "4  second  2027-01-01"),
        ("\n  - vulnerability: second\n", "5  second  undated"),
        (
            "  # Another one.\n  - vulnerability: second\n",
            "5  second  undated",
        ),
        (
            "  # Re-review by: 2028-01-01.\n  - vulnerability: second\n",
            "5  second  2028-01-01",
        ),
        // The first of two is what the comment begins with.
        (
            "  # Re-review by: 2028-01-01.\n  # It was: Re-review by: 2026-01-01.\n  - vulnerability: second\n",
            "6  second  2028-01-01",
        ),
        (
            "  # Re-review by: 2028-01-01.\n\n  - vulnerability: second\n",
            "6  second  undated",
        ),
    ] {
        assert_eq!(
            entries(&[(".grype.yaml", &format!("{dated}{below}"))]),
            [
                ".grype.yaml:3  first  2027-01-01".to_owned(),
                format!(".grype.yaml:{second}")
            ],
            "{below}"
        );
    }
    // More about the first entry is between the two as well.
    let grype = "ignore:\n  # Re-review by: 2027-01-01.\n  - vulnerability: EXAMPLE-1\n    \
                 package:\n      name: foo\n  - vulnerability: EXAMPLE-2\n";
    assert_eq!(
        entries(&[(".grype.yaml", grype)]),
        [
            ".grype.yaml:3  EXAMPLE-1  2027-01-01",
            ".grype.yaml:6  EXAMPLE-2  undated"
        ]
    );
}

/// A scanner goes by every one of these. An entry that was passed over here would be accepted for ever.
#[test]
fn an_entry_that_cannot_be_read_is_refused_and_not_passed_over() {
    for (file, text, line) in [
        (
            ".grype.yaml",
            "ignore: [{vulnerability: EXAMPLE-1}]\n",
            "1 - ignore: [{vulnerability: EXAMPLE-1}]",
        ),
        (
            ".grype.yaml",
            "\"ignore\":\n  - vulnerability: EXAMPLE-1\n",
            "1 - \"ignore\":",
        ),
        (
            ".grype.yaml",
            "{ignore: [{vulnerability: EXAMPLE-1}]}\n",
            "1 - {ignore: [{vulnerability: EXAMPLE-1}]}",
        ),
        (
            ".grype.yaml",
            "ignore:\n  [{vulnerability: EXAMPLE-1}]\n",
            "2 - [{vulnerability: EXAMPLE-1}]",
        ),
        (
            "deny.toml",
            "ignore = [\n  \"EXAMPLE-1\",\n]\n",
            "2 - \"EXAMPLE-1\",",
        ),
        (
            "deny.toml",
            "ignore = [\n  { id = \"EXAMPLE-1\" }, { id = \"EXAMPLE-2\" },\n]\n",
            "2 - { id = \"EXAMPLE-1\" }, { id = \"EXAMPLE-2\" },",
        ),
        (
            "deny.toml",
            "ignore = [\n  { id = \"EXAMPLE-1\",\n    reason = \"why\" },\n]\n",
            "2 - { id = \"EXAMPLE-1\",",
        ),
        (
            "deny.toml",
            "exceptions = [\n  { allow = [\"MIT\"] },\n]\n",
            "2 - { allow = [\"MIT\"] },",
        ),
        (
            "deny.toml",
            "exceptions = [\n  { allow = [\"MIT\"], crate = \"foo\" }]\n",
            "2 - { allow = [\"MIT\"], crate = \"foo\" }]",
        ),
        (
            "deny.toml",
            "ignore = [\"EXAMPLE-1\"]\n",
            "1 - ignore = [\"EXAMPLE-1\"]",
        ),
        (
            "deny.toml",
            "ignore = [ # Why.\n]\n",
            "1 - ignore = [ # Why.",
        ),
        ("deny.toml", "ignore=[\n]\n", "1 - ignore=["),
        ("deny.toml", "  ignore = [\n  ]\n", "1 - ignore = ["),
        ("deny.toml", "\"ignore\" = [\n]\n", "1 - \"ignore\" = ["),
        (
            "deny.toml",
            "advisories.ignore = [\n]\n",
            "1 - advisories.ignore = [",
        ),
        (
            "deny.toml",
            "advisories = { ignore = [\"EXAMPLE-1\"] }\n",
            "1 - advisories = { ignore = [\"EXAMPLE-1\"] }",
        ),
        (
            "deny.toml",
            "allow = [\n  \"MIT\",\n  ignore = [\n]\n",
            "3 - ignore = [",
        ),
        (
            "deny.toml",
            "[[licenses.exceptions]]\ncrate = \"foo\"\n",
            "1 - [[licenses.exceptions]]",
        ),
        (
            ".grype.yaml",
            "ignore:\n  - package:\n      name: foo\n",
            "2 - - package:",
        ),
        (
            ".grype.yaml",
            "ignore:\n  - fix-state: wont-fix\n",
            "2 - - fix-state: wont-fix",
        ),
        (
            ".grype.yaml",
            "ignore:\n  - vulnerability:\n",
            "2 - - vulnerability:",
        ),
        (
            ".grype.yaml",
            "ignore:\n  - vulnerability: # Which?\n",
            "2 - - vulnerability: # Which?",
        ),
        (
            ".grype.yaml",
            "ignore:\n\t- vulnerability: EXAMPLE-1\n",
            "2 - - vulnerability: EXAMPLE-1",
        ),
        // Before the first key at the top, this is the top itself, only written further in.
        (
            ".grype.yaml",
            " ignore:\n   - vulnerability: EXAMPLE-1\n",
            "1 - ignore:",
        ),
        (
            ".grype.yaml",
            "- vulnerability: EXAMPLE-1\nignore: []\n",
            "1 - - vulnerability: EXAMPLE-1",
        ),
        // A document can begin on the line of these, whatever comes before it.
        (
            ".grype.yaml",
            "--- {ignore: [{vulnerability: EXAMPLE-1}]}\n",
            "1 - --- {ignore: [{vulnerability: EXAMPLE-1}]}",
        ),
        (
            ".grype.yaml",
            "quiet: true\n--- {ignore: [{vulnerability: EXAMPLE-1}]}\n",
            "2 - --- {ignore: [{vulnerability: EXAMPLE-1}]}",
        ),
        (".grype.yaml", "---\nignore: []\n", "1 - ---"),
        (".grype.yaml", "ignore : []\n", "1 - ignore : []"),
        (".grype.yaml", "ignore\n", "1 - ignore"),
        // The comment ends here for the scanner, and what comes next is an entry.
        (
            ".grype.yaml",
            "ignore:\n  # Why.\r  - vulnerability: EXAMPLE-1\n",
            "2 - there is a line break in it that is not a plain one",
        ),
        (
            ".grype.yaml",
            "ignore:\n  # Why.\u{85}  - vulnerability: EXAMPLE-1\n",
            "2 - there is a line break in it that is not a plain one",
        ),
        (
            ".grype.yaml",
            "ignore:\n  # Why.\u{2028}  - vulnerability: EXAMPLE-1\n",
            "2 - there is a line break in it that is not a plain one",
        ),
        (
            ".grype.yaml",
            "ignore:\n  # Why.\u{2029}  - vulnerability: EXAMPLE-1\n",
            "2 - there is a line break in it that is not a plain one",
        ),
    ] {
        assert_eq!(
            refusal(checked(&with(&[(file, text)]), "2026-01-01")),
            format!("cannot parse {file}:{line}")
        );
    }
    let made = with(&[(".grype.yaml", " ignore:\n   - vulnerability: EXAMPLE-1\n")]);
    let ran = xtask(made.path(), &["exceptions"], &[]);
    let why = "exceptions could not run: cannot parse .grype.yaml:1 - ignore:\n";
    assert_eq!((ran.code, ran.err.as_str()), (Some(2), why));
}

/// The scanner would be in the middle of it at the line that looks like the next key here, and would still
/// go by what comes after that.
#[test]
fn a_value_that_goes_on_in_the_next_line_is_refused() {
    let mut made = with(&[]);
    let (mut said, mut expected) = (Vec::new(), Vec::new());
    for (begins, ends) in [
        ("\"Why.", "\""),
        ("'Why.", "'"),
        // The second one is a part of the text.
        ("\"Why.\\\"", "\""),
        ("'Why.''", "'"),
        ("[why,", "]"),
        ("{why: not,", "}"),
        ("&name \"Why.", "\""),
        ("!!str \"Why.", "\""),
    ] {
        for (entry, number) in [
            (format!("- vulnerability: {begins}"), 2),
            (
                format!("- vulnerability: EXAMPLE-1\n    reason: {begins}"),
                3,
            ),
        ] {
            let after = format!("other: more\n    {ends}\n  - vulnerability: EXAMPLE-2\n");
            made = made.with(".grype.yaml", format!("ignore:\n  {entry}\n{after}"));
            said.push(checked(&made, "2026-01-01"));
            let line = entry.lines().last().unwrap().trim();
            let why = format!("cannot parse .grype.yaml:{number} - {line}");
            expected.push(Err(Failure::CouldNotRun(why)));
        }
    }
    assert_eq!(said, expected);
}

/// In a list of cargo-deny it would be the same, and there the end of another list can be missed as well.
#[test]
fn a_line_of_a_list_in_toml_is_one_entry_and_nothing_else() {
    let mut made = with(&[]);
    let (mut said, mut expected) = (Vec::new(), Vec::new());
    for before in [
        "ignore = [\n  { id = \"EXAMPLE-1\", reason = \"\"\"Why. },\n]\nother = [\n  \"\"\" },",
        "ignore = [\n  { id = \"EXAMPLE-1\", reason = '''Why. },\n]\nother = [\n  \"''' },",
        "other = [\n  \"a\"]\n\"ignore\" = [",
        "other = [\n  \"a\" ] # \"\n\"ignore\" = [ # \"",
        "other = [\n  { a = \"b\" } ]\n\"ignore\" = [",
        "other = [\n  { a = \"b\" } ] # }\n\"ignore\" = [",
        "other = [\n  \"\"\"\n]\nanother = [\n  \"\"\" ]\n\"ignore\" = [",
    ] {
        let deny = format!("[advisories]\n{before}\n  {{ id = \"EXAMPLE-2\" }},\n]\n");
        made = made.with("deny.toml", deny);
        said.push(checked(&made, "2026-01-01"));
        let line = before.lines().nth(1).unwrap().trim();
        let why = format!("cannot parse deny.toml:3 - {line}");
        expected.push(Err(Failure::CouldNotRun(why)));
    }
    assert_eq!(said, expected);
}

/// Another setting can have a list too, and nothing on that is an exception.
#[test]
fn what_stands_under_another_key_is_no_entry() {
    let grype = "quiet: true\nother:\n  - vulnerability: EXAMPLE-1\nignore:\n  \
                 # Re-review by: 2027-01-01.\n  - vulnerability: EXAMPLE-2\nlast:\n- vulnerability: EXAMPLE-3\n";
    let deny =
        "[bans]\nskip = [\n  { crate = \"foo\", reason = \"It is \\\"old\\\".\" },\n  \"bar\"\n]\n";
    assert_eq!(
        entries(&[(".grype.yaml", grype), ("deny.toml", deny)]),
        [".grype.yaml:6  EXAMPLE-2  2027-01-01"]
    );
}

/// These are not written the way the files say that they should be, and a scanner goes by them too.
#[test]
fn an_entry_that_is_written_in_another_way_is_an_entry() {
    let grype = "Ignore:\n- vulnerability: EXAMPLE-1\n-   vulnerability:   EXAMPLE-2   # Why not.\n\
                 - vulnerability: \"EXAMPLE-3\"\n  package:\n    version: '1.10'\n  reason: It isn't \"reached\".\n";
    let trivy = "  AVD-DS-0026\nAVD-DS-0002 exp:2027-01-01\r\nsome-secret-rule\n";
    let deny = "ignore = []\nexceptions = [\n{ crate = \"some-package\", allow = [\"MIT\"] }\n]\n";
    assert_eq!(
        entries(&[
            (".grype.yaml", grype),
            (".trivyignore", trivy),
            ("deny.toml", deny)
        ]),
        [
            ".grype.yaml:2  EXAMPLE-1  undated",
            ".grype.yaml:3  EXAMPLE-2  undated",
            ".grype.yaml:4  \"EXAMPLE-3\"  undated",
            ".trivyignore:1  AVD-DS-0026  undated",
            ".trivyignore:2  AVD-DS-0002  undated",
            ".trivyignore:3  some-secret-rule  undated",
            "deny.toml:3  some-package  undated",
        ]
    );
}

/// It would look like a list with nothing in it, and go on looking like one.
#[test]
fn a_list_that_is_not_there_is_refused() {
    for file in [".grype.yaml", ".trivyignore", "deny.toml"] {
        let made = with(&[]);
        fs::remove_file(made.path().join(file)).unwrap();
        let why = refusal(checked(&made, "2026-01-01"));
        let missing = format!(
            "{file} is named in SOURCES but is not in {}. ",
            made.path().display()
        );
        assert!(why.starts_with(&missing), "{why}");
    }
}

#[test]
#[cfg(unix)]
fn a_list_that_cannot_be_read_is_refused() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let made = with(&[(".grype.yaml", GRYPE)]);
    let list = made.path().join(".grype.yaml");
    let why = || refusal(checked(&made, "2026-01-01"));

    fs::set_permissions(&list, fs::Permissions::from_mode(0o000)).unwrap();
    // Somebody who may read everything can read this too.
    if fs::read(&list).is_err() {
        assert!(why().starts_with("cannot read .grype.yaml: Permission denied"));
    }
    // A link that leads nowhere is there all the same.
    fs::remove_file(&list).unwrap();
    symlink("elsewhere.yaml", &list).unwrap();
    assert!(why().starts_with("cannot read .grype.yaml: No such file"));
    fs::write(made.path().join("elsewhere.yaml"), GRYPE).unwrap();
    assert_eq!(checked(&made, "2026-01-01"), Ok(()));
    assert!(checked(&made, "2026-01-02").is_err());
}

#[test]
fn a_marker_in_the_code_is_an_entry_like_any_other() {
    let code = format!(
        "let a = 1;
// Owner: someone. Re-review by: 2026-11-18.
let b = read(args); // {MARK}
let c = read(args); //{MARK}: both are fine

let d = read(args); /* {MARK} */
/*
 * Owner: someone. Re-review by: 2026-11-18.
 */
let e = read(args); /*{MARK}*/
"
    );
    assert_eq!(
        entries(&[("src/a.rs", &code)]),
        [
            "src/a.rs:3  nosec  2026-11-18",
            "src/a.rs:4  nosec  2026-11-18",
            "src/a.rs:6  nosec  undated",
            // The date has to be where somebody who removes the marker looks.
            "src/a.rs:10  nosec  undated",
        ]
    );
    let made = with(&[("src/a.rs", &code)]);
    let Err(Failure::Found(report)) = checked(&made, "2026-11-19") else {
        panic!("a marker passed when its day was over");
    };
    assert!(report.starts_with("exception-expiry: 4 exception(s) need attention\n"));
    assert!(report.contains(
        "  src/a.rs:3  nosec\n    This scanner suppression was due for re-review on 2026-11-18.\n"
    ));
}

/// Every sentence that explains the marker would have to have a date.
#[test]
fn talk_about_the_marker_is_not_one() {
    let talk = format!(
        "// The {MARK} marker silences every rule on its line.\n * A {MARK} in a comment.\n\
         let label = \"{MARK}\";\nlet other = 1; // {MARK}urity\n"
    );
    assert_eq!(entries(&[("src/a.rs", &talk)]), [""; 0]);
}

#[test]
fn a_marker_counts_only_in_code() {
    let marked = format!("let a = 1; // {MARK}\n");
    assert_eq!(
        entries(&[("src/a.rs", &marked)]),
        ["src/a.rs:1  nosec  undated"]
    );
    for path in [
        "README.md",
        "docs/a.md",
        "a.yaml",
        "a.json",
        "a.css",
        "a.txt",
        "rs",
        "rs/a",
    ] {
        assert_eq!(entries(&[(path, &marked)]), [""; 0], "{path}");
    }
    // This is a film, and there is no text in it.
    assert_eq!(entries(&[("a.rs", &format!("\0{marked}"))]), [""; 0]);
}

/// What tells a scanner to look away, and what the report calls it. The `~` is taken out, and without it these
/// would be refused here as well.
fn words() -> [(String, String); 14] {
    let words = [
        ("tri~vy:ignore:AVD-DS-0026", "tri~vy:ignore"),
        (
            "tri~vy:exp:2030-01-01:ignore:AVD-DS-0026",
            "tri~vy:exp:2030-01-01:ignore",
        ),
        ("tf~sec:ignore:AVD-DS-0026", "tf~sec:ignore"),
        ("hado~lint ignore=DL3006", "hado~lint ignore"),
        (
            "hado~lint  global\tignore=DL3006",
            "hado~lint  global\tignore",
        ),
        ("ziz~mor: ignore[unpinned-uses]", "ziz~mor: ignore"),
        ("git~leaks:allow", "git~leaks:allow"),
        ("NO~SONAR", "NO~SONAR"),
        ("no~semgrep: a-rule", "no~semgrep"),
        ("no~sem", "no~sem"),
        ("code~ql[rust/a-rule]", "code~ql["),
        ("lg~tm [rust/a-rule]", "lg~tm ["),
        ("NO~AIKIDO", "NO~AIKIDO"),
        ("NO~-AIKIDO", "NO~-AIKIDO"),
    ];
    words.map(|(word, name)| (word.replace('~', ""), name.replace('~', "")))
}

/// Every line that is refused in these files because it tells a scanner to look away, and as what.
fn looks_away(files: &[(&str, &str)]) -> Vec<String> {
    match checked(&with(files), "2020-01-01") {
        Ok(()) => vec![],
        Err(Failure::Found(report)) => {
            let lines = report.lines().filter_map(|line| line.strip_prefix("  "));
            lines.map(str::to_owned).collect()
        }
        Err(refused) => panic!("{files:?} is refused: {refused:?}"),
    }
}

/// It would accept something without a date, and no list would have it.
#[test]
fn a_line_that_tells_a_scanner_to_look_away_is_refused_in_every_file() {
    let words = words();
    let lines = words.iter().map(|(word, _)| format!("a\n# {word}\n"));
    let text: String = lines.collect();
    // In the order that Git has them in.
    let files = [
        ".env.example",
        ".github/workflows/a.yml",
        "Dockerfile",
        "a.css",
        "a.rs",
        "a.sql",
        "docs/a.md",
        "z.toml",
    ];
    let mut expected = Vec::new();
    for path in files {
        let names = words.iter().enumerate();
        expected.extend(names.map(|(nth, (_, name))| format!("{path}:{}  {name}", 2 * nth + 2)));
    }
    let files = files.map(|path| (path, text.as_str()));
    assert_eq!(looks_away(&files), expected);
}

/// A scanner goes by it with a reason in front as well, and some do outside of a comment.
#[test]
fn it_makes_no_difference_where_on_the_line_it_stands() {
    let (mut text, mut expected) = (String::new(), Vec::new());
    for (word, name) in words() {
        for line in [
            word.clone(),
            format!("a = 1 {word}"),
            format!("\"{word}\""),
            format!("a();#{word}"),
            format!("a(); // {word}"),
            format!("a(); -- {word}"),
            format!("a(); /*{word}*/"),
            format!("a <!-- {word} -->"),
            format!("a(); // Testina Patientsson has read it: {word}"),
            // In a comment, the backticks make no difference to a scanner.
            format!("a();# `{word}`"),
            format!("a(); // `{word}`"),
            format!("a(); -- `{word}`"),
            format!("a(); /* A reason. `{word}` */"),
        ] {
            text += &format!("{line}\n");
            expected.push(format!("a:{}  {name}", expected.len() + 1));
        }
        for (word, name) in [
            (word.to_uppercase(), name.to_uppercase()),
            (word.to_lowercase(), name.to_lowercase()),
        ] {
            text += &format!("{word}\n");
            expected.push(format!("a:{}  {name}", expected.len() + 1));
        }
    }
    assert_eq!(looks_away(&[("a", &text)]), expected);
}

/// A scanner finds each of these by itself, and what is in them has no date that anybody asks for.
#[test]
fn a_file_with_another_list_is_refused() {
    let files = [
        ".cargo/deny.exceptions.toml",
        ".config/deny.exceptions.toml",
        ".deny.exceptions.toml",
        ".gitleaksignore",
        "deny.exceptions.toml",
        "trivy.yaml",
    ];
    let refused = files.map(|file| format!("{file}  a list without dates"));
    assert_eq!(looks_away(&files.map(|file| (file, ""))), refused);
    let others = ["deny.exceptions.md", "exceptions.toml", "trivy.yaml/a.rs"];
    assert_eq!(looks_away(&others.map(|file| (file, ""))), [""; 0]);
}

/// Or nobody could write down that it is refused.
#[test]
fn a_document_may_name_it_in_backticks() {
    let mut text = "hadolint finds nothing to ignore. Trivy: ignore the first line.\n\
                    gitleaks allows a list. nosemantics. CodeQL (see [the list](a.md)).\n"
        .to_owned();
    for (word, _) in words() {
        text += &format!("`{word}` is refused.\n| Dockerfiles | A list, and never `{word}` |\n");
    }
    assert_eq!(looks_away(&[("docs/a.md", &text)]), [""; 0]);
}

#[test]
fn a_report_says_what_to_do_about_each_kind() {
    let [(first, id), .., (second, other)] = words();
    let file = format!("FROM a\n# {first} It only runs once.\n\n#{second}\n");
    let look_away = format!(
        "exception-expiry: 2 place(s) tell a scanner to look away\n\n  \
         deploy/Dockerfile:2  {id}\n  deploy/Dockerfile:4  {other}\n\n\
         Nobody is told when it is time to read such a place again, so none is accepted, whatever\n\
         the reason. Correct what the scanner finds, or accept it where that is done for this\n\
         scanner. docs/quality-gates.md has the list of those places.\n"
    );
    let made = with(&[("deploy/Dockerfile", &file)]);
    let ran = xtask(made.path(), &["exceptions"], &[]);
    assert_eq!((ran.code, ran.out.as_str()), (Some(1), ""));
    assert_eq!(ran.err, look_away);

    let made = made.with(".trivyignore", "AVD-DS-0002\n");
    let ran = xtask(made.path(), &["exceptions"], &[]);
    assert_eq!((ran.code, ran.out.as_str()), (Some(1), ""));
    let (entries, lines) = ran.err.split_once("\n\nexception-expiry: ").unwrap();
    assert!(
        entries
            .starts_with("exception-expiry: 1 exception(s) need attention\n\n  .trivyignore:1  ")
    );
    assert_eq!(format!("exception-expiry: {lines}"), look_away);
}

/// All of the above would also pass if this repository wrote its exceptions in a way that is not read.
#[test]
fn everything_that_this_repository_accepts_is_found() {
    let root = root().unwrap();
    // Those with a date in the future are current on this day as well, whatever day it is.
    assert_eq!(run(&root, &["--today=2026-12-26".to_owned()]), Ok(()));

    let report = match run(&root, &["--today=9999-12-31".to_owned()]) {
        Err(Failure::Found(report)) => report,
        // Nothing is accepted any more, and then nothing may be found by the count below either.
        other => {
            assert_eq!(other, Ok(()));
            String::new()
        }
    };
    let deny = fs::read_to_string(root.join("deny.toml")).unwrap();
    let entries = deny.lines().filter(|line| line.starts_with("  { "));
    assert_eq!(report.matches("  deny.toml:").count(), entries.count());

    let pattern = format!("(//|/\\*) *{MARK}");
    let arguments = ["grep", "--cached", "-hE", &pattern, "--", "*.rs"];
    // Git calls it a failure when there is nothing to be found.
    let marked = git(&root, &arguments).unwrap_or_default();
    let marked = String::from_utf8(marked).unwrap().lines().count();
    assert_eq!(report.matches("This scanner suppression ").count(), marked);
}

#[test]
fn it_is_today_unless_another_day_is_asked_for() {
    let today = || Offset::UTC.to_datetime(jiff::Timestamp::now()).date();
    let made = with(&[(".trivyignore", "# Re-review by: 9999-12-31\nAVD-DS-0026\n")]);
    let before = today();
    let ran = xtask(made.path(), &["exceptions"], &[]);
    assert_eq!((ran.code, ran.err.as_str()), (Some(0), ""));
    let current =
        |day| format!("exception-expiry: 1 accepted finding(s), all current as of {day}.\n");
    // It may have become midnight in between.
    assert!(
        [current(before), current(today())].contains(&ran.out),
        "{}",
        ran.out
    );

    for arguments in [
        vec!["--today="],
        vec!["--today=soon"],
        vec!["--today=2026-02-30"],
        vec!["--today=2026-01-011"],
        vec!["--today=2026-01-01x"],
        vec!["--today= 2026-01-01"],
        vec!["--today", "2026-01-01"],
        vec!["2026-01-01"],
        vec!["--today=2026-01-01", "--json"],
    ] {
        let arguments: Vec<_> = arguments.into_iter().map(str::to_owned).collect();
        assert_eq!(
            refusal(run(made.path(), &arguments)),
            "the one thing it can be told is --today, and that must be YYYY-MM-DD",
            "{arguments:?}"
        );
    }
}
