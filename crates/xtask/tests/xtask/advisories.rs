//! Telling an advisory that exists from one that somebody made up, and both from a register that
//! cannot be asked.
//!
//! Identifiers that do not exist are written in two pieces throughout. In one piece they would be
//! citations in this very file, which the check reads like any other.

use crate::support::Repository;
use openrunic_xtask::Failure;
use openrunic_xtask::advisories::{
    Citation, EXEMPTIONS, Exemptions, Lookup, Placeholder, Scan, Scheme, Spelling, State,
    citations, judge, look_up, look_up_all, problems, scan,
};
use openrunic_xtask::curl::Answer;
use std::cell::RefCell;
use std::path::{Path, PathBuf};

const REAL: &str = "GHSA-3f6p-5ww8-9rcr";

fn this_repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn ids(citations: &[Citation]) -> Vec<&str> {
    citations.iter().map(|cited| cited.id.as_str()).collect()
}

fn citation(id: &str, scheme: Scheme, file: &str, line: usize) -> Citation {
    Citation {
        id: id.to_owned(),
        scheme,
        file: file.to_owned(),
        line,
    }
}

mod finding {
    use super::*;

    #[test]
    fn every_kind_of_identifier_is_found_with_its_line() {
        let text = format!("# {REAL} in mysql2\n\n# CVE-2025-60876 in busybox\nGO-2026-4337");
        assert_eq!(
            citations(&text, "notes.md"),
            [
                citation(REAL, Scheme::Ghsa, "notes.md", 1),
                citation("CVE-2025-60876", Scheme::Cve, "notes.md", 3),
                citation("GO-2026-4337", Scheme::Go, "notes.md", 4),
            ]
        );
    }

    #[test]
    fn every_identifier_on_a_line_is_found_and_not_only_the_first() {
        let text = "\nCVE-2025-60876 # GHSA-f65p-4m7j-42xc / GHSA-fph4-wmhf-6fwf, GHSA-5jgf-p345-68v8:\n\
                    GHSA-ggr8-5vv4-36mx";
        let found = citations(text, "pnpm-workspace.yaml");
        assert_eq!(
            ids(&found),
            [
                "GHSA-f65p-4m7j-42xc",
                "GHSA-fph4-wmhf-6fwf",
                "GHSA-5jgf-p345-68v8",
                "CVE-2025-60876",
                "GHSA-ggr8-5vv4-36mx"
            ]
        );
        let lines: Vec<_> = found.iter().map(|citation| citation.line).collect();
        assert_eq!(lines, [2, 2, 2, 2, 3]);
    }

    /// A slip is one character. If it made the identifier something that nobody takes for one, the
    /// check would report that everything it found is real, and be right.
    #[test]
    fn a_made_up_or_mistyped_identifier_is_still_a_citation() {
        for (prefix, rest) in [
            ("GHSA-", "abcd-efgh-ijkl"),
            ("GHSA-", "3f6p-5ww-9rcr"),
            ("GHSA-", "3f6p-5ww8x-9rcr"),
            ("GHSA-", "3f6p5ww8-9rcr"),
            ("GHSA-GHSA", "-ab-c"),
            ("CVE-", "202-60876"),
            ("CVE-", "2025-6-0-8-7-6"),
            ("GO-", "206-4337"),
        ] {
            let id = format!("{prefix}{rest}");
            for text in [
                format!("  # {id}: the override this justifies"),
                format!("({id})"),
                format!("https://example.org/{id}#"),
                format!("{id}-"),
                format!("{id}--more"),
                id.clone(),
            ] {
                assert_eq!(ids(&citations(&text, "a")), [id.as_str()], "{text}");
            }
        }
    }

    #[test]
    fn a_number_ends_where_its_digits_end() {
        assert_eq!(ids(&citations("CVE-2025-60876x", "a")), ["CVE-2025-60876"]);
        assert_eq!(ids(&citations("CVE-2025-60876-x", "a")), ["CVE-2025-60876"]);
        assert_eq!(
            ids(&citations("CVE-CVE-2025-60876", "a")),
            ["CVE-2025-60876"]
        );
        assert_eq!(ids(&citations(&format!("{REAL}ü"), "a")), [REAL]);
    }

    /// An identifier with every hyphen gone is a word like any other, and that is where the line is.
    #[test]
    fn talk_about_identifiers_is_not_a_citation() {
        for prose in [
            "ids carry the GHSA- prefix",
            "a GHSA-style identifier, or a CVE-numbered one",
            "written GHSA-<segment>-<segment>",
            "GHSA--3f6p-5ww8",
            "GHSA-3f6p--5ww8",
            "GHSA-3f6p5ww89rcr",
            "CVE-2025 and CVE-2025-x",
            "ghsa-3f6p-5ww8-9rcr",
        ] {
            assert_eq!(citations(prose, "notes.md"), [], "{prose}");
        }
    }

    /// Describing a mistyped identifier is one letter away from writing one, and the check reads the
    /// committed files only. This reads what was just typed.
    #[test]
    fn the_check_names_nothing_it_would_turn_down_itself() {
        let source = include_str!("../../src/advisories.rs");
        assert_eq!(ids(&citations(source, "source")), [REAL]);
        for cited in citations(include_str!("advisories.rs"), "tests") {
            assert_eq!(
                cited.scheme.spelling(&cited.id),
                Spelling::Usual,
                "{cited:?}"
            );
        }
    }
}

mod exempting {
    use super::*;

    const EXAMPLE: &str = concat!("GHSA-", "r8f6-24hv-cj3g");
    const MISTYPED: &str = concat!("GHSA-", "aa-bb-cc");
    const ONLY_IN_NOTES: Exemptions<'_> = Exemptions {
        endings: &[],
        placeholders: &[
            Placeholder {
                id: MISTYPED,
                documents: &["notes.md"],
                why: "the case under test",
            },
            Placeholder {
                id: EXAMPLE,
                documents: &["notes.md"],
                why: "the control",
            },
        ],
    };

    #[test]
    fn what_a_test_makes_up_is_not_looked_up() {
        let made = Repository::new()
            .with("scripts/ci/some.test.mjs", format!("// {EXAMPLE}"))
            .with("top.test.mjs", format!("// {REAL}"))
            .with("scripts/ci/.test.mjs", format!("// {REAL}"))
            .with("scripts/ci/some.test.mjs.md", format!("// {REAL}"))
            // The check does not excuse itself.
            .with("crates/xtask/src/advisories.rs", format!("// {REAL}"));
        let scanned = scan(made.path(), &EXEMPTIONS).unwrap();
        assert_eq!(ids(&scanned.excluded), [EXAMPLE, REAL]);
        let files: Vec<_> = scanned
            .cited
            .iter()
            .map(|cited| cited.file.as_str())
            .collect();
        assert_eq!(
            files,
            [
                "crates/xtask/src/advisories.rs",
                "scripts/ci/.test.mjs",
                "scripts/ci/some.test.mjs.md"
            ]
        );
    }

    /// The same made-up identifier explains what one is in one file, and would justify an exception
    /// with nothing in another. That is how it came to be here in the first place.
    #[test]
    fn a_placeholder_is_excused_only_in_the_document_it_was_declared_for() {
        let made = Repository::new()
            .with(
                "pnpm-workspace.yaml",
                format!("  # {EXAMPLE}: mysql2 override\n"),
            )
            .with(
                ".github/workflows/advisory-ids.yml",
                format!("# {EXAMPLE} is unreal\n"),
            );
        let scanned = scan(made.path(), &EXEMPTIONS).unwrap();
        let example = |file| citation(EXAMPLE, Scheme::Ghsa, file, 1);
        assert_eq!(
            scanned.placeheld,
            [example(".github/workflows/advisory-ids.yml")]
        );
        assert_eq!(scanned.cited, [example("pnpm-workspace.yaml")]);
    }

    /// Excusing it would excuse a spelling and not an identifier, and saying that it appears nowhere
    /// would be untrue of something that stands in the file.
    #[test]
    fn a_placeholder_no_register_could_have_issued_is_named_as_that_and_not_excused() {
        let made = Repository::new().with("notes.md", format!("{MISTYPED} and {EXAMPLE}\n"));
        let scanned = scan(made.path(), &ONLY_IN_NOTES).unwrap();
        assert_eq!(ids(&scanned.placeheld), [EXAMPLE]);
        assert_eq!(ids(&scanned.cited), [MISTYPED]);
        assert_eq!(
            problems(&scanned, &ONLY_IN_NOTES),
            [format!(
                "{MISTYPED} is declared as a placeholder (the case under test), and no register \
                 could have issued it: an exemption is for an identifier a document names, not for \
                 a spelling"
            )]
        );
    }

    #[test]
    fn finding_nothing_at_all_is_a_problem_and_so_is_an_exemption_nobody_needs() {
        let one = || vec![citation(REAL, Scheme::Ghsa, "a", 1)];
        let placeheld: Vec<_> = EXEMPTIONS
            .placeholders
            .iter()
            .map(|placeholder| citation(placeholder.id, Scheme::Ghsa, "a", 1))
            .collect();
        let all = Scan {
            cited: one(),
            excluded: one(),
            placeheld,
        };
        assert_eq!(problems(&all, &EXEMPTIONS), [""; 0]);

        let nothing = Scan {
            cited: vec![],
            ..Scan { ..all }
        };
        let [problem] = &problems(&nothing, &EXEMPTIONS)[..] else {
            panic!("one problem");
        };
        assert!(problem.ends_with("this check read nothing"), "{problem}");

        let unused = Scan {
            cited: one(),
            excluded: vec![],
            ..nothing
        };
        let [problem] = &problems(&unused, &EXEMPTIONS)[..] else {
            panic!("one problem");
        };
        assert!(
            problem.contains("ends in .test.mjs: delete the exemption"),
            "{problem}"
        );
        // Having no such exemption at all is how it should be, and nothing to complain about.
        let none = Exemptions {
            endings: &[],
            ..EXEMPTIONS
        };
        assert_eq!(problems(&unused, &none), [""; 0]);

        let nowhere = Scan {
            cited: one(),
            excluded: one(),
            placeheld: vec![],
        };
        let found = problems(&nowhere, &EXEMPTIONS);
        assert_eq!(found.len(), EXEMPTIONS.placeholders.len());
        for problem in found {
            assert!(
                problem.ends_with("it appears nowhere: delete the entry"),
                "{problem}"
            );
        }
    }

    #[test]
    fn a_binary_file_names_nothing() {
        let made = Repository::new().with("blob.bin", format!("{REAL}\0\n"));
        assert_eq!(scan(made.path(), &EXEMPTIONS), Ok(Scan::default()));
    }
}

/// All of it that needs no network, over the files of this repository.
mod this_repository {
    use super::*;

    #[test]
    fn has_no_problem_and_names_no_identifier_that_cannot_exist() {
        let scanned = scan(&this_repository(), &EXEMPTIONS).unwrap();
        assert_eq!(problems(&scanned, &EXEMPTIONS), [""; 0]);
        for cited in scanned.cited.iter().chain(&scanned.placeheld) {
            assert_eq!(
                cited.scheme.spelling(&cited.id),
                Spelling::Usual,
                "{cited:?}"
            );
        }
        for placeholder in EXEMPTIONS.placeholders {
            assert!(ids(&scanned.placeheld).contains(&placeholder.id));
            assert!(!ids(&scanned.cited).contains(&placeholder.id));
        }
    }
}

mod asking {
    use super::*;

    /// Looks one up with these answers from the register, and gives how it went and what was asked.
    fn asked(scheme: Scheme, id: &str, answers: &[Result<u16, &str>]) -> (Lookup, Vec<String>) {
        let asked = RefCell::new(Vec::new());
        let lookup = look_up(scheme, id, |_, address| {
            asked.borrow_mut().push(address.to_owned());
            let answer = answers[asked.borrow().len() - 1];
            let body = String::new();
            answer
                .map(|status| Answer { status, body })
                .map_err(str::to_owned)
        });
        assert_eq!((lookup.id.as_str(), lookup.scheme), (id, scheme));
        (lookup, asked.into_inner())
    }

    fn state(scheme: Scheme, id: &str, answers: &[Result<u16, &str>]) -> (State, usize) {
        let (lookup, asked) = asked(scheme, id, answers);
        (lookup.state, asked.len())
    }

    /// Asking GitHub about a flaw in an operating system would accuse a comment that is right.
    #[test]
    fn each_kind_is_looked_up_where_it_is_given_out() {
        for (scheme, id, address) in [
            (
                Scheme::Ghsa,
                REAL,
                "https://api.github.com/advisories/GHSA-3f6p-5ww8-9rcr",
            ),
            (
                Scheme::Cve,
                "CVE-2025-60876",
                "https://cveawg.mitre.org/api/cve/CVE-2025-60876",
            ),
            (
                Scheme::Go,
                "GO-2026-4337",
                "https://vuln.go.dev/ID/GO-2026-4337.json",
            ),
        ] {
            let (lookup, asked) = asked(scheme, id, &[Ok(200)]);
            assert_eq!(
                (lookup.state, asked),
                (State::Exists, vec![address.to_owned()])
            );
            assert_eq!((lookup.registry, lookup.detail), (None, None));
        }
    }

    #[test]
    fn one_that_is_not_found_is_missing_and_nothing_is_said_of_why() {
        let (lookup, asked) = asked(Scheme::Ghsa, REAL, &[Ok(404)]);
        assert_eq!((lookup.state, asked.len()), (State::Missing, 1));
        assert_eq!(lookup.registry, Some("the GitHub advisory database"));
        assert_eq!(lookup.detail, None);
    }

    /// Calling these missing would turn an outage into an accusation.
    #[test]
    fn a_register_that_cannot_answer_is_asked_twice_and_then_unavailable() {
        for (answers, why) in [
            (
                [Ok(403), Ok(403)],
                "HTTP 403 from the GitHub advisory database",
            ),
            (
                [Ok(429), Ok(502)],
                "HTTP 502 from the GitHub advisory database",
            ),
            (
                [Ok(200 + 1), Ok(301)],
                "HTTP 301 from the GitHub advisory database",
            ),
            ([Err("reset"), Err("timed out")], "timed out"),
        ] {
            let (lookup, asked) = asked(Scheme::Ghsa, REAL, &answers);
            assert_eq!((lookup.state, asked.len()), (State::Unavailable, 2));
            assert_eq!(
                (lookup.registry, lookup.detail.as_deref()),
                (None, Some(why))
            );
        }
    }

    #[test]
    fn one_hiccup_condemns_nothing() {
        let id = "GO-2026-4337";
        assert_eq!(
            state(Scheme::Go, id, &[Err("reset"), Ok(200)]),
            (State::Exists, 2)
        );
        assert_eq!(
            state(Scheme::Go, id, &[Ok(503), Ok(404)]),
            (State::Missing, 2)
        );
    }

    /// It needs no question, so it is an answer and not an outage. Nothing but letters, digits and
    /// hyphens gets into an address either.
    #[test]
    fn a_spelling_that_cannot_have_been_issued_is_missing_without_a_question() {
        let ghsa = |rest: &str| (Scheme::Ghsa, format!("GHSA-{rest}"));
        let cve = |rest: &str| (Scheme::Cve, format!("CVE-{rest}"));
        let go = |rest: &str| (Scheme::Go, format!("GO-{rest}"));
        for (scheme, id) in [
            ghsa("3f6p-5ww-9rcr"),
            ghsa("3f6p-5ww8x-9rcr"),
            ghsa("3f6p5ww8-9rcr"),
            ghsa("abcd-efg-ijkl"),
            ghsa("3f6p-5ww8-9rcr-3f6p"),
            ghsa("3f6p-5ww8-9rcr/../../users"),
            ghsa("3f6p-5ww8-9r/r"),
            ghsa(""),
            (Scheme::Ghsa, format!("see {REAL} for detail")),
            (Scheme::Cve, REAL.to_owned()),
            cve("202-60876"),
            cve("2025-608"),
            cve("2025-6087-6"),
            cve("2025-60a7"),
            go("206-4337"),
            go("2026-43-37"),
            go("2026"),
            go("2026-"),
        ] {
            let (lookup, asked) = asked(scheme, &id, &[]);
            assert_eq!((lookup.state, asked.len()), (State::Missing, 0), "{id}");
            let named = lookup.registry.unwrap();
            assert_eq!(
                lookup.detail.unwrap(),
                format!("not spelt the way {named} issues identifiers, so it was never asked for")
            );
        }
    }

    #[test]
    fn the_shortest_number_a_register_gives_out_is_asked_for() {
        for (scheme, id) in [(Scheme::Cve, "CVE-1999-0001"), (Scheme::Go, "GO-2020-0001")] {
            assert_eq!(state(scheme, id, &[Ok(200)]), (State::Exists, 1));
        }
    }

    /// The alphabet is what has been seen and not what was promised, so only the register can say
    /// whether a new letter is made up.
    #[test]
    fn a_letter_never_seen_before_is_for_the_register_to_judge() {
        let id = format!("GHSA-{}", "abcd-efgh-ijkl");
        let (lookup, asked) = asked(Scheme::Ghsa, &id, &[Ok(200)]);
        assert_eq!((lookup.state, asked.len()), (State::StaleSyntax, 1));
        assert!(
            lookup
                .detail
                .unwrap()
                .contains("crates/xtask/src/advisories.rs")
        );
        assert_eq!(state(Scheme::Ghsa, &id, &[Ok(404)]), (State::Missing, 1));
        let down = [Ok(503), Ok(503)];
        assert_eq!(state(Scheme::Ghsa, &id, &down), (State::Unavailable, 2));
    }

    /// Both are real, and the register answers in either case.
    #[test]
    fn an_eight_and_an_upper_case_letter_are_nothing_unusual() {
        for id in ["GHSA-ggr8-5vv4-36mx", "GHSA-3F6P-5WW8-9RCR"] {
            assert_eq!(state(Scheme::Ghsa, id, &[Ok(200)]), (State::Exists, 1));
        }
    }

    #[test]
    fn one_named_twice_is_looked_up_once_and_keeps_both_places() {
        let cited = [
            citation("CVE-2026-14456", Scheme::Cve, "a", 1),
            citation("GO-2026-4337", Scheme::Go, "a", 2),
            citation("CVE-2026-14456", Scheme::Cve, "b", 2),
        ];
        let asked = RefCell::new(0);
        let lookups = look_up_all(&cited, |_, _| {
            *asked.borrow_mut() += 1;
            Ok(Answer {
                status: 200,
                body: String::new(),
            })
        });
        assert_eq!(asked.into_inner(), 2);
        let [first, second] = &lookups[..] else {
            panic!("{lookups:?}");
        };
        assert_eq!(first.sites, [cited[0].clone(), cited[2].clone()]);
        assert_eq!(second.sites, [cited[1].clone()]);
    }
}

mod judging {
    use super::*;

    fn lookup(id: &str, state: State, detail: Option<&str>) -> Lookup {
        Lookup {
            id: id.to_owned(),
            state,
            registry: Some("somewhere"),
            detail: detail.map(str::to_owned),
            scheme: Scheme::Ghsa,
            sites: vec![
                citation(id, Scheme::Ghsa, "pnpm-workspace.yaml", 7),
                citation(id, Scheme::Ghsa, "ops/Dockerfile", 12),
            ],
        }
    }

    #[test]
    fn all_of_them_existing_is_a_pass() {
        let lookups = [
            lookup("A", State::Exists, None),
            lookup("B", State::Exists, None),
        ];
        assert_eq!(
            judge(&lookups),
            Ok("advisories: 2 identifier(s) across 4 citation(s), all resolve.".into())
        );
    }

    /// One was asked for and not found, and the other never asked for. Saying of both that they were
    /// not found would be the very thing this check is there to catch.
    #[test]
    fn a_missing_one_is_named_with_the_reason_and_every_place() {
        let lookups = [
            lookup("A", State::Missing, None),
            lookup("B", State::Exists, None),
            lookup("C", State::Missing, Some("never asked for")),
        ];
        let Err(Failure::Found(what)) = judge(&lookups) else {
            panic!("it passed");
        };
        assert_eq!(
            what,
            "advisories: 2 identifier(s) do not exist\n\n\
             \x20 A  not found in somewhere\n\
             \x20   cited at pnpm-workspace.yaml:7, ops/Dockerfile:12\n\n\
             \x20 C  never asked for\n\
             \x20   cited at pnpm-workspace.yaml:7, ops/Dockerfile:12\n\n\
             The comment is probably describing a real advisory under the wrong id. Find the\n\
             one it means and correct the identifier - deleting the reference instead leaves\n\
             the exception with nothing a later reader can check it against."
        );
    }

    #[test]
    fn a_real_one_the_alphabet_does_not_know_is_found_with_the_repair() {
        let Err(Failure::Found(what)) = judge(&[lookup("A", State::StaleSyntax, Some("why"))])
        else {
            panic!("it passed");
        };
        assert_eq!(
            what,
            "advisories: 1 real identifier(s) outgrew the local syntax\n\n\
             \x20 A  why\n\
             \x20   cited at pnpm-workspace.yaml:7, ops/Dockerfile:12\n\n\
             The citation is real. Add the letter to the alphabet of its scheme and the identifier to\n\
             the tests; do not replace or delete the citation."
        );
    }

    #[test]
    fn a_register_that_could_not_be_asked_is_neither_a_pass_nor_a_finding() {
        let lookups = [
            lookup("A", State::Unavailable, Some("HTTP 503")),
            lookup("B", State::Exists, None),
            lookup("C", State::Unavailable, Some("timed out")),
        ];
        assert_eq!(
            judge(&lookups),
            Err(Failure::CouldNotRun(
                "could not check A - HTTP 503\ncould not check C - timed out\n\
                 This is a check that could not run, not a check that passed. Nothing is being\n\
                 claimed about the identifiers above."
                    .into()
            ))
        );
    }

    /// It decides, because it can be acted on now. The rest is said all the same, or the next run
    /// would look as if everything had been checked.
    #[test]
    fn a_missing_one_beside_one_that_could_not_be_checked_reports_both() {
        for state in [State::Missing, State::StaleSyntax] {
            let lookups = [
                lookup("A", state, None),
                lookup("B", State::Unavailable, Some("HTTP 503")),
            ];
            let Err(Failure::Found(what)) = judge(&lookups) else {
                panic!("it did not say that something is wrong");
            };
            assert!(what.starts_with("could not check B - HTTP 503\n"), "{what}");
            assert!(what.contains("above.\n\nadvisories: 1 "), "{what}");
        }
    }
}

/// The finished program, with a stand-in for curl that answers what the register would.
#[cfg(unix)]
mod running {
    use super::*;
    use crate::stand_in::{path_with, stand_in};
    use crate::support::{Ran, xtask};
    use serde_json::{Value, json};
    use std::fs;

    const CURL: &str = r#"
        told=$(cat)
        printf '%s\n%s\n\n' "$*" "$told" >> "$HEARD"
        case "$told" in
            *CVE-2026-14456*) echo 'nobody there' >&2; exit 7 ;;
            *GHSA-ggr8-5vv4-36mx*) printf 'half an answer' ;;
            *GO-2026-4337*) printf '\n404' ;;
            *) printf '{}\n200' ;;
        esac"#;

    /// One that names everything the exemptions of this repository are for, and this.
    fn naming(notes: &str) -> Repository {
        let [shape, example] = EXEMPTIONS.placeholders else {
            panic!("two placeholders");
        };
        Repository::new()
            .with(shape.documents[0], shape.id)
            .with(example.documents[0], example.id)
            .with("a.test.mjs", REAL)
            .with("notes.md", notes)
    }

    /// How it went, and what curl was told.
    fn check(made: &Repository, arguments: &[&str], token: &str) -> (Ran, String) {
        let curl = stand_in("curl", CURL);
        let heard = curl.path().join("heard");
        let ran = xtask(
            made.path(),
            &[&["advisories"], arguments].concat(),
            &[
                ("PATH", &path_with(&curl)),
                ("HEARD", heard.to_str().unwrap()),
                ("GITHUB_TOKEN", token),
            ],
        );
        (ran, fs::read_to_string(heard).unwrap_or_default())
    }

    #[test]
    fn the_token_goes_to_github_only_and_never_among_the_arguments() {
        let made = naming(&format!("{REAL}\nCVE-2025-60876\n"));
        let (ran, heard) = check(&made, &[], "made-up");
        assert_eq!(
            ran,
            Ran {
                code: Some(0),
                out: "advisories: 2 identifier(s) across 2 citation(s), all resolve.\n".into(),
                err: String::new(),
            }
        );
        let [github, cve, ""] = heard.split("\n\n").collect::<Vec<_>>()[..] else {
            panic!("{heard}");
        };
        let (arguments, told) = github.split_once('\n').unwrap();
        assert!(!arguments.contains("made-up"));
        assert!(arguments.contains(" --max-time 15 "), "{arguments}");
        assert_eq!(
            told,
            format!(
                "url = \"https://api.github.com/advisories/{REAL}\"\n\
                 header = \"accept: application/json\"\n\
                 header = \"user-agent: openrunic-advisory-ids\"\n\
                 header = \"authorization: Bearer made-up\""
            )
        );
        assert!(cve.contains("CVE-2025-60876") && !cve.contains("authorization"));

        // An empty one is no token, and is not sent as one.
        let (_, heard) = check(&made, &[], "");
        assert!(!heard.contains("authorization"));
    }

    #[test]
    fn each_outcome_has_its_exit_code() {
        for (notes, code, said) in [
            (
                "CVE-2026-14456",
                2,
                "advisories could not run: could not check CVE-2026-14456 - nobody",
            ),
            (
                "GHSA-ggr8-5vv4-36mx",
                2,
                "advisories could not run: could not check GHSA-ggr8-5vv4-36mx - curl gave no status\n",
            ),
            (
                "GO-2026-4337",
                1,
                "advisories: 1 identifier(s) do not exist\n",
            ),
            (
                "nothing",
                1,
                "advisories: no advisory identifier was found in any tracked file",
            ),
        ] {
            let (ran, _) = check(&naming(notes), &[], "");
            assert_eq!((ran.code, ran.out.as_str()), (Some(code), ""));
            assert!(ran.err.starts_with(said), "{}", ran.err);
        }
    }

    #[test]
    fn the_citations_can_be_listed_without_asking_anybody() {
        let made = naming("\nGO-2026-4337");
        let (ran, heard) = check(&made, &["--offline"], "");
        assert_eq!(
            (ran.code, ran.out.as_str()),
            (Some(0), "  notes.md:2  GO-2026-4337\n")
        );
        let (ran, heard_again) = check(&made, &["--offline", "--json"], "");
        assert_eq!(
            serde_json::from_str::<Value>(&ran.out).unwrap(),
            json!({
                "cited": [{ "id": "GO-2026-4337", "kind": "go", "file": "notes.md", "line": 2 }],
                "exempt": 1
            })
        );
        assert_eq!((heard, heard_again), (String::new(), String::new()));
    }

    /// What a program reads has nothing else in it, whatever is said to a person beside it.
    #[test]
    fn a_program_can_read_what_came_of_it() {
        let site = |id: &str, kind: &str, line: u8| json!([{ "id": id, "kind": kind, "file": "notes.md", "line": line }]);
        let (ran, _) = check(&naming(REAL), &["--json"], "");
        assert_eq!((ran.code, ran.err.as_str()), (Some(0), ""));
        let result = json!({
            "id": REAL, "state": "exists", "kind": "ghsa", "sites": site(REAL, "ghsa", 1)
        });
        assert_eq!(ran.out, format!("{:#}\n", json!({ "results": [result] })));

        let mistyped = format!("CVE-{}", "20-26");
        let made = naming(&format!("CVE-2026-14456\nGO-2026-4337\n{mistyped}"));
        let (ran, _) = check(&made, &["--json"], "");
        assert_eq!(ran.code, Some(1));
        assert!(ran.err.contains("advisories: 2 identifier(s) do not exist"));
        let results = json!([
            {
                "id": "CVE-2026-14456", "state": "unavailable", "detail": "nobody there",
                "kind": "cve", "sites": site("CVE-2026-14456", "cve", 1)
            },
            {
                "id": "GO-2026-4337", "state": "missing",
                "registry": "the Go vulnerability database",
                "kind": "go", "sites": site("GO-2026-4337", "go", 2)
            },
            {
                "id": mistyped, "state": "missing",
                "registry": "the CVE Program record service",
                "detail": "not spelt the way the CVE Program record service issues identifiers, \
                           so it was never asked for",
                "kind": "cve", "sites": site(&mistyped, "cve", 3)
            }
        ]);
        assert_eq!(ran.out, format!("{:#}\n", json!({ "results": results })));

        let (ran, _) = check(&naming("nothing"), &["--json"], "");
        assert_eq!(ran.code, Some(1));
        let reason =
            "no advisory identifier was found in any tracked file: this check read nothing";
        assert_eq!(
            ran.out,
            format!("{:#}\n", json!({ "problems": [{ "reason": reason }] }))
        );
        assert_eq!(ran.err, format!("advisories: {reason}\n"));
    }
}
