//! Telling a project that meets the bar from one that does not, and from one nobody could measure.

use openrunic_xtask::curl::Answer;
use openrunic_xtask::sonar_thresholds::{Analysis, breaches, get_json, published};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::time::Duration;

/// What a project that meets the bar has published, with one measure replaced or taken away.
fn measures(changed: &str, value: Option<&str>) -> BTreeMap<String, String> {
    let mut measures = BTreeMap::from([
        ("coverage", "96.0"),
        ("duplicated_lines_density", "0.0"),
        ("violations", "0"),
    ]);
    match value {
        Some(value) => measures.insert(changed, value),
        None => measures.remove(changed),
    };
    let owned = |(metric, value): (&str, &str)| (metric.to_owned(), value.to_owned());
    measures.into_iter().map(owned).collect()
}

mod waiting {
    use super::*;

    /// Looks for the measures of the commit `new` this many times, while the server lists these in turn
    /// as what it has analysed. Gives what came of it and every address that was asked.
    fn looked(
        pull_request: Option<&str>,
        lists: &[Value],
        times: usize,
    ) -> (Result<BTreeMap<String, String>, String>, Vec<String>) {
        let asked = RefCell::new(Vec::new());
        let analysis = Analysis {
            project: "made-up:Web".into(),
            commit: "new".into(),
            pull_request: pull_request.map(str::to_owned),
        };
        let get = |address: &str| {
            asked.borrow_mut().push(address.to_owned());
            if address.contains("/api/measures/") {
                return Ok(json!({ "component": { "measures": [
                    { "metric": "coverage", "value": "96.0" },
                    { "metric": "violations" },
                ] } }));
            }
            Ok(lists[asked.borrow().len() - 1].clone())
        };
        let found = published(&analysis, get, || asked.borrow().len() < times);
        (found, asked.into_inner())
    }

    /// The pull requests 5 and 53, the second of them with this commit.
    fn pull_request(commit: &str) -> Value {
        json!({ "pullRequests": [
            { "key": "5", "commit": { "sha": "new" } },
            { "key": "53", "commit": { "sha": commit } },
        ] })
    }

    /// The branches `dev` and `main`, the second of them with this commit.
    fn branch(commit: &str) -> Value {
        json!({ "branches": [
            { "name": "dev", "isMain": false, "commit": { "sha": "new" } },
            { "name": "main", "isMain": true, "commit": { "sha": commit } },
        ] })
    }

    #[test]
    fn a_pull_request_is_named_and_the_main_branch_is_not() {
        let measures = "https://sonarcloud.io/api/measures/component?component=made-up%3AWeb\
                        &metricKeys=coverage%2Cduplicated_lines_density%2Cviolations";
        let only_coverage = BTreeMap::from([("coverage".to_owned(), "96.0".to_owned())]);
        let (found, asked) = looked(Some("53"), &[pull_request("new")], 1);
        assert_eq!(found, Ok(only_coverage.clone()));
        assert_eq!(
            asked,
            [
                "https://sonarcloud.io/api/project_pull_requests/list?project=made-up%3AWeb",
                &format!("{measures}&pullRequest=53"),
            ]
        );
        let (found, asked) = looked(None, &[branch("new")], 1);
        assert_eq!(found, Ok(only_coverage));
        assert_eq!(
            asked,
            [
                "https://sonarcloud.io/api/project_branches/list?project=made-up%3AWeb",
                measures,
            ]
        );
    }

    #[test]
    fn it_looks_again_until_the_commit_is_published() {
        let lists = [
            json!({ "pullRequests": [] }),
            json!({ "pullRequests": [{ "key": "53" }] }),
            pull_request("old"),
            pull_request("new"),
        ];
        let (found, asked) = looked(Some("53"), &lists, 9);
        assert!(found.is_ok(), "{found:?}");
        assert_eq!(asked.len(), 5);
    }

    /// They would be the numbers of the commit before, and would pass.
    #[test]
    fn the_numbers_of_another_commit_are_not_taken_for_those_of_this_one() {
        let (found, asked) = looked(Some("53"), &[pull_request("old"), pull_request("old")], 2);
        assert_eq!(
            found,
            Err(
                "made-up:Web has published no analysis of new for pull request 53. The last one is \
                 of old."
                    .into()
            )
        );
        assert_eq!(asked.len(), 2);
        let (found, _) = looked(Some("53"), &[json!({ "pullRequests": [] })], 1);
        let why = found.unwrap_err();
        assert!(why.ends_with("The last one is of nothing."), "{why}");
    }

    #[test]
    fn another_branch_is_refused_and_not_measured_as_if_it_were_main() {
        let (found, _) = looked(None, &[branch("old")], 1);
        assert_eq!(
            found,
            Err(
                "made-up:Web has published no analysis of new for the main branch. The last one is \
                 of old."
                    .into()
            )
        );
    }

    #[test]
    fn an_answer_without_a_list_is_refused_at_once() {
        for (number, answer, question) in [
            (Some("53"), branch("new"), "project_pull_requests"),
            (None, pull_request("new"), "project_branches"),
            (None, json!({ "branches": {} }), "project_branches"),
        ] {
            let (found, asked) = looked(number, &[answer], 9);
            let why = format!(
                "https://sonarcloud.io/api/{question}/list?project=made-up%3AWeb gave no list"
            );
            assert_eq!((found, asked.len()), (Err(why), 1));
        }
    }
}

mod holding_to_the_bar {
    use super::*;

    #[test]
    fn a_project_on_the_bar_or_above_it_meets_it() {
        for coverage in ["96.0", "95.0", "95", "100"] {
            let measures = measures("coverage", Some(coverage));
            assert_eq!(breaches(&measures), [""; 0], "{coverage}");
        }
    }

    #[test]
    fn each_measure_past_its_limit_is_named_with_both_numbers() {
        for (metric, value, why) in [
            ("coverage", "94.9", "coverage 94.9% is below the 95% floor"),
            (
                "duplicated_lines_density",
                "0.1",
                "duplicated lines 0.1% exceeds the 0% ceiling",
            ),
            (
                "violations",
                "1",
                "1 open issue(s), and the ceiling is 0. Fix them, or record a narrow exclusion with \
                 its rationale in the project's sonar-project.properties.",
            ),
        ] {
            assert_eq!(breaches(&measures(metric, Some(value))), [why]);
        }
    }

    #[test]
    fn every_breach_is_reported_and_not_only_the_first() {
        let mut worst = measures("coverage", Some("10"));
        worst.insert("duplicated_lines_density".into(), "5".into());
        worst.insert("violations".into(), "7".into());
        assert_eq!(breaches(&worst).len(), 3);
    }

    /// No coverage at all is what comes of a report that was not found.
    #[test]
    fn a_measure_that_was_not_published_is_neither_a_zero_nor_a_pass() {
        for metric in ["coverage", "duplicated_lines_density", "violations"] {
            for value in [
                None,
                Some(""),
                Some("-"),
                Some("NaN"),
                Some("inf"),
                Some("96%"),
            ] {
                assert_eq!(
                    breaches(&measures(metric, value)),
                    [format!(
                        "{metric} was not published by this analysis. That is a broken pipeline \
                         rather than a clean project, so it fails here instead of passing quietly."
                    )]
                );
            }
        }
        assert_eq!(breaches(&BTreeMap::new()).len(), 3);
        // It is said before anything is compared, because the other numbers may be as wrong.
        let mut one_missing = measures("coverage", None);
        one_missing.insert("violations".into(), "7".into());
        let found = breaches(&one_missing);
        assert_eq!(found.len(), 1);
        assert!(found[0].starts_with("coverage was not published"));
    }
}

mod asking {
    use super::*;

    /// Asks with these answers from the server, and gives what came of it and how often it asked.
    fn asked(answers: &[Result<(u16, &str), &str>]) -> (Result<Value, String>, usize) {
        let asked = Cell::new(0);
        let answer = get_json("https://x/api", Duration::ZERO, |address| {
            assert_eq!(address, "https://x/api");
            asked.set(asked.get() + 1);
            let (status, body) = answers[asked.get() - 1]?;
            Ok(Answer {
                status,
                body: body.to_owned(),
            })
        });
        (answer, asked.get())
    }

    #[test]
    fn a_hiccup_is_asked_past() {
        let answers = [Ok((429, "{}")), Err("reset"), Ok((200, "{\"ok\": true}"))];
        assert_eq!(asked(&answers), (Ok(json!({ "ok": true })), 3));
        let answers = [Ok((500, "{}")), Ok((299, "[]"))];
        assert_eq!(asked(&answers), (Ok(json!([])), 2));
    }

    #[test]
    fn it_gives_up_after_three_attempts_and_says_what_the_last_one_said() {
        let down = Err("socket hang up");
        assert_eq!(
            asked(&[down, down, down]),
            (
                Err("https://x/api failed after 3 attempts: socket hang up".into()),
                3
            )
        );
        assert_eq!(
            asked(&[down, down, Ok((500, "<html>"))]),
            (Err("https://x/api returned HTTP 500 and no JSON".into()), 3)
        );
    }

    #[test]
    fn a_refusal_is_an_answer_and_is_not_asked_for_again() {
        let long = format!("{{\"why\": \"{}\"}}", "ö".repeat(300));
        for (status, body, why) in [
            (
                403,
                "{\"errors\": [{ \"msg\": \"Insufficient privileges\" }, {}, { \"msg\": \"Ask\" }]}",
                "HTTP 403: Insufficient privileges; Ask",
            ),
            (404, "{\"errors\": []}", "HTTP 404: {\"errors\": []}"),
            (428, "[]", "HTTP 428: []"),
            (301, "{}", "HTTP 301: {}"),
            (200, "", "HTTP 200 and no JSON"),
            (
                400,
                &long,
                &format!("HTTP 400: {{\"why\": \"{}", "ö".repeat(191)),
            ),
        ] {
            let why = format!("https://x/api returned {why}");
            assert_eq!(asked(&[Ok((status, body))]), (Err(why), 1));
        }
    }
}

/// The finished program, with a `curl` that answers what this service would.
#[cfg(unix)]
mod running {
    use crate::stand_in::{path_with, stand_in};
    use crate::support::{Ran, xtask};

    /// Asks about the commit `new` of the pull request 53, or of the main branch. There is one project
    /// with this coverage, and another one that always meets the bar.
    fn measured(coverage: &str, arguments: &[&str]) -> Ran {
        let script = r#"
            asked=$(cat)
            case $asked in
              *'/project_pull_requests/list?project=made-up_Web"'* | \
              *'/project_pull_requests/list?project=made-up_Api"'*)
                echo '{"pullRequests":[{"key":"53","commit":{"sha":"new"}}]}' ;;
              *'/project_branches/list?project=made-up_Web"'*)
                echo '{"branches":[{"isMain":true,"commit":{"sha":"new"}}]}' ;;
              *'&pullRequest=53"'*)
                case $asked in *made-up_Web*) coverage=COVERAGE ;; *) coverage=100.0 ;; esac
                echo '{"component":{"measures":[{"metric":"coverage","value":"'$coverage'"},
                  {"metric":"duplicated_lines_density","value":"0.0"},
                  {"metric":"violations","value":"0"}]}}' ;;
              *'/measures/component'*) echo '{"component":{}}' ;;
              *) printf '{"errors":[{"msg":"No such project"}]}\n404'; exit ;;
            esac
            printf 200"#;
        let curl = stand_in("curl", &script.replace("COVERAGE", coverage));
        let arguments = [&["sonar-thresholds"], arguments].concat();
        xtask(curl.path(), &arguments, &[("PATH", &path_with(&curl))])
    }

    fn figures(project: &str, coverage: &str) -> String {
        format!(
            "sonar-thresholds: {project}\n  analysed:    new, pull request 53\n  \
             coverage:    {coverage}%  (floor 95%)\n  duplication: 0.0%  (ceiling 0%)\n  \
             issues:      0  (ceiling 0)\n  \
             dashboard:   https://sonarcloud.io/dashboard?id={project}&pullRequest=53\n"
        )
    }

    fn finished(code: i32, out: String, err: &str) -> Ran {
        Ran {
            code: Some(code),
            out,
            err: err.to_owned(),
        }
    }

    #[test]
    fn projects_that_meet_the_bar_pass_and_the_numbers_are_shown() {
        let both = ["new", "53", "made-up_Api", "made-up_Web"];
        let shown = figures("made-up_Api", "100.0") + &figures("made-up_Web", "96.4");
        let met = shown + "sonar-thresholds: the bar is met.\n";
        assert_eq!(measured("96.4", &both), finished(0, met, ""));
    }

    const LOW: &str = "sonar-thresholds: made-up_Web: coverage 94.4% is below the 95% floor\n";

    /// Whichever comes first, one push shows everything there is to put right.
    #[test]
    fn every_project_is_looked_at_before_it_fails() {
        let (api, web) = (
            figures("made-up_Api", "100.0"),
            figures("made-up_Web", "94.4"),
        );
        let ran = measured("94.4", &["new", "53", "made-up_Web", "made-up_Api"]);
        assert_eq!(ran, finished(1, format!("{web}{api}"), LOW));
        let ran = measured("94.4", &["new", "53", "made-up_Api", "made-up_Web"]);
        assert_eq!(ran, finished(1, format!("{api}{web}"), LOW));
    }

    #[test]
    fn a_main_branch_without_measures_fails_once_for_each() {
        let ran = measured("96.4", &["new", "", "made-up_Web"]);
        assert_eq!(ran.code, Some(1));
        let shown = "  analysed:    new, the main branch\n  coverage:    (none)%";
        assert!(ran.out.contains(shown), "{}", ran.out);
        assert!(ran.out.ends_with("/dashboard?id=made-up_Web\n"));
        let lines: Vec<_> = ran.err.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(
            lines
                .iter()
                .all(|line| line.starts_with("sonar-thresholds: made-up_Web: "))
        );
    }

    #[test]
    fn a_project_that_could_not_be_measured_is_told_from_one_that_misses_the_bar() {
        let could_not_run = "sonar-thresholds could not run: ";
        let gone = "https://sonarcloud.io/api/project_pull_requests/list?project=another returned \
                    HTTP 404: No such project\n";
        // The others are still looked at, and what they miss is still said.
        let ran = measured(
            "94.4",
            &["new", "53", "made-up_Web", "another", "made-up_Api"],
        );
        let shown = figures("made-up_Web", "94.4") + &figures("made-up_Api", "100.0");
        let why = format!("{could_not_run}{gone}{LOW}");
        assert_eq!(ran, finished(2, shown, &why));

        let needed = "it needs a commit, the number of its pull request or nothing in quotes, and \
                      the projects.\n";
        for arguments in [
            &[][..],
            &["new"],
            &["new", "53"],
            &["new", ""],
            &["", "53", "made-up_Web"],
        ] {
            let ran = measured("96.4", arguments);
            let why = format!("{could_not_run}{needed}");
            assert_eq!(ran, finished(2, String::new(), &why), "{arguments:?}");
        }
    }
}
