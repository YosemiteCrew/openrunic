//! Telling a project that meets the bar from one that does not, and from one nobody could measure.

use crate::server::{Server, reply};
use crate::support::{Ran, Repository, xtask};
use openrunic_xtask::curl::Answer;
use openrunic_xtask::sonar_thresholds::{
    Limits, Report, Scope, await_analysis, breaches, get_json, measures_query, published,
    read_report, scope,
};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::fs;
use std::time::Duration;

/// The limits the workflow passes.
const LIMITS: Limits = Limits {
    coverage: 95.0,
    duplication: 0.0,
    issues: 0.0,
};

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

fn report() -> Report {
    Report {
        server: "https://sonar.example.org".into(),
        project: "made-up_Web".into(),
        task: "AXn".into(),
        dashboard: "https://sonar.example.org/dashboard?id=made-up_Web&pullRequest=53".into(),
    }
}

mod reading_the_report {
    use super::*;

    #[test]
    fn the_backslashes_are_taken_out_of_the_addresses() {
        let text = "#comment\n\n!bang=1\nprojectKey=made-up_Web\r\n\
                    serverUrl=https\\://sonar.example.org\n\
                    dashboardUrl=https\\://sonar.example.org/dashboard?id\\=made-up_Web&pullRequest\\=53\n\
                    no separator\n ceTaskId = AX\\\\n=b\\";
        let expected = Report {
            // Only the first equals sign ends the name.
            task: " AX\\n=b".into(),
            ..report()
        };
        assert_eq!(read_report(text), Ok(expected));
    }

    #[test]
    fn each_of_the_four_has_to_be_there() {
        let all = [
            ("serverUrl", "https://sonar.example.org"),
            ("projectKey", "made-up_Web"),
            ("ceTaskId", "AXn"),
            ("dashboardUrl", "https://sonar.example.org/dashboard"),
        ];
        for (missing, _) in all {
            for left in ["", "=", " = "] {
                let mut text = format!("{missing}{left}\n");
                for (key, value) in all.iter().filter(|(key, _)| *key != missing) {
                    text += &format!("{key}={value}\n");
                }
                let read = read_report(&text);
                let why = format!(".scannerwork/report-task.txt has no {missing}");
                assert_eq!(read, Err(why), "{text}");
            }
        }
    }
}

mod choosing_what_to_read_back {
    use super::*;

    #[test]
    fn the_scanner_says_whether_it_was_a_pull_request_or_a_branch() {
        let branch = |name: Option<&str>| Scope::Branch(name.map(str::to_owned));
        for (query, expected) in [
            ("?id=k&pullRequest=53", Scope::PullRequest("53".into())),
            (
                "?id=k&branch=dev&pullRequest=53",
                Scope::PullRequest("53".into()),
            ),
            ("?id=k&branch=dev", branch(Some("dev"))),
            ("?id=k&branch=a%2Fb+c", branch(Some("a/b c"))),
            ("?id=k&branch=&pullRequest=", branch(None)),
            ("?id=k#?branch=dev", branch(None)),
            ("?id=k", branch(None)),
            ("", branch(None)),
        ] {
            let address = format!("https://sonar.example.org/dashboard{query}");
            assert_eq!(scope(&address), Ok(expected), "{address}");
        }
        assert_eq!(scope("http://sonar.example.org/"), Ok(branch(None)));
    }

    /// Taking it for the main branch would measure that and pass.
    #[test]
    fn a_page_without_an_address_says_nothing_about_what_was_analysed() {
        for address in ["", "dashboard?pullRequest=53", "file:///dashboard"] {
            assert_eq!(
                scope(address),
                Err(format!("the dashboard is at no address: {address}"))
            );
        }
    }

    #[test]
    fn a_pull_request_is_named_and_the_main_branch_is_not() {
        let metrics = "metricKeys=coverage%2Cduplicated_lines_density%2Cviolations";
        assert_eq!(
            measures_query("a:b", &Scope::PullRequest("53".into())),
            Ok(format!("component=a%3Ab&{metrics}&pullRequest=53"))
        );
        for branch in [None, Some("main".to_owned())] {
            assert_eq!(
                measures_query("a:b", &Scope::Branch(branch)),
                Ok(format!("component=a%3Ab&{metrics}"))
            );
        }
    }

    #[test]
    fn another_branch_is_refused_and_not_measured_as_if_it_were_main() {
        assert_eq!(
            measures_query("k", &Scope::Branch(Some("dev".into()))),
            Err(
                "this analysis published to branch 'dev', and this organisation's SonarCloud plan \
                 serves 'main' only. Measuring it would read main's numbers under another branch's \
                 name, so it stops here instead."
                    .into()
            )
        );
    }
}

mod holding_to_the_bar {
    use super::*;

    #[test]
    fn a_project_on_the_bar_or_above_it_meets_it() {
        for coverage in ["96.0", "95.0", "95", "100"] {
            let measures = measures("coverage", Some(coverage));
            assert_eq!(breaches(&measures, &LIMITS), [""; 0], "{coverage}");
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
                 its rationale in the app's sonar-project.properties.",
            ),
        ] {
            assert_eq!(breaches(&measures(metric, Some(value)), &LIMITS), [why]);
        }
    }

    #[test]
    fn every_breach_is_reported_and_not_only_the_first() {
        let mut worst = measures("coverage", Some("10"));
        worst.insert("duplicated_lines_density".into(), "5".into());
        worst.insert("violations".into(), "7".into());
        assert_eq!(breaches(&worst, &LIMITS).len(), 3);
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
                let found = breaches(&measures(metric, value), &LIMITS);
                assert_eq!(
                    found,
                    [format!(
                        "{metric} was not published by this analysis. That is a broken pipeline \
                         rather than a clean project, so it fails here instead of passing quietly."
                    )]
                );
            }
        }
        assert_eq!(breaches(&BTreeMap::new(), &LIMITS).len(), 3);
        // It is said before anything is compared, because the other numbers may be as wrong.
        let mut one_missing = measures("coverage", None);
        one_missing.insert("violations".into(), "7".into());
        let found = breaches(&one_missing, &LIMITS);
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
        let answers = [Ok((502, "{}")), Ok((299, "[]"))];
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

mod waiting {
    use super::*;

    /// Waits with these states to see, and gives what came of it and the addresses it asked.
    fn awaited(states: &[Value], time_for: usize) -> (Result<Option<String>, String>, Vec<String>) {
        let asked = RefCell::new(Vec::new());
        let get = |address: &str| {
            asked.borrow_mut().push(address.to_owned());
            Ok(json!({ "task": states[asked.borrow().len() - 1] }))
        };
        let owner = await_analysis(&report(), get, || asked.borrow().len() < time_for);
        (owner, asked.into_inner())
    }

    #[test]
    fn it_looks_again_until_the_analysis_is_published() {
        let states = [
            json!({ "status": "PENDING" }),
            json!({ "status": "IN_PROGRESS" }),
            json!({ "status": "SUCCESS", "componentKey": "made-up_Web" }),
        ];
        let (owner, asked) = awaited(&states, 9);
        assert_eq!(owner, Ok(Some("made-up_Web".into())));
        assert_eq!(asked, ["https://sonar.example.org/api/ce/task?id=AXn"; 3]);
        assert_eq!(awaited(&[json!({ "status": "SUCCESS" })], 1).0, Ok(None));
    }

    #[test]
    fn an_analysis_that_failed_or_never_ended_has_published_nothing() {
        for (state, why) in [
            ("FAILED", "analysis task AXn ended as FAILED"),
            ("CANCELED", "analysis task AXn ended as CANCELED"),
            (
                "PENDING",
                "analysis task AXn was still PENDING after 300000ms",
            ),
        ] {
            let (owner, asked) = awaited(&[json!({ "status": state })], 1);
            assert_eq!((owner, asked.len()), (Err(why.into()), 1));
        }
        assert_eq!(
            awaited(&[json!({})], 9).0,
            Err("https://sonar.example.org/api/ce/task?id=AXn gave no status".into())
        );
    }

    /// A report left behind by another scan would be measured without anybody noticing.
    #[test]
    fn an_analysis_of_another_project_is_not_measured() {
        let get = |address: &str| {
            assert!(address.contains("/api/ce/task?"), "{address}");
            Ok(json!({ "task": { "status": "SUCCESS", "componentKey": "another" } }))
        };
        assert_eq!(
            published(&report(), &Scope::Branch(None), get, || false),
            Err(
                ".scannerwork/report-task.txt names made-up_Web, but its analysis task belongs to \
                 another. That report is not this scan's."
                    .into()
            )
        );
    }
}

/// The finished program in a folder that was scanned, with a server on this machine.
mod running {
    use super::*;

    /// A server that has published this for the pull request with the number 53.
    fn server(coverage: &'static str) -> Server {
        Server::start(move |request| {
            let body = if request.starts_with("GET /api/ce/task?id=AXn ") {
                json!({ "task": { "status": "SUCCESS", "componentKey": "made-up_Web" } })
            } else if request.contains("&pullRequest=53 ") {
                json!({ "component": { "measures": [
                    { "metric": "violations", "value": "0" },
                    { "metric": "coverage", "value": coverage },
                    { "metric": "duplicated_lines_density", "value": "0.0" }
                ] } })
            } else {
                json!({})
            };
            reply(200, "", &body.to_string())
        })
    }

    fn scanned(server: &str, query: &str) -> Repository {
        let report = format!(
            "projectKey=made-up_Web\nserverUrl={server}\nceTaskId=AXn\n\
             dashboardUrl={server}/dashboard?id\\=made-up_Web{query}\n"
        )
        .replace("http:", "http\\:");
        Repository::new().with("apps/web/.scannerwork/report-task.txt", report)
    }

    fn measure(made: &Repository, arguments: &[&str], token: &str) -> Ran {
        let home = made.path().join("home");
        fs::create_dir_all(&home).unwrap();
        // What somebody has set for curl does not change what this asks.
        fs::write(home.join(".curlrc"), "header = \"x-set-at-home: yes\"\n").unwrap();
        let settings = [("SONAR_TOKEN", token), ("HOME", home.to_str().unwrap())];
        let arguments = [&["sonar-thresholds"], arguments].concat();
        xtask(&made.path().join("apps/web"), &arguments, &settings)
    }

    #[test]
    fn a_project_that_meets_the_bar_passes_and_the_numbers_are_shown() {
        let server = server("96.4");
        let made = scanned(&server.address, "&pullRequest\\=53");
        let limits = ["--coverage", "95", "--duplication", "0", "--issues", "0"];
        let figures = format!(
            "sonar-thresholds: made-up_Web\n  analysed:    pullRequest 53\n  \
             coverage:    96.4%  (floor 95%)\n  duplication: 0.0%  (ceiling 0%)\n  \
             issues:      0  (ceiling 0)\n  \
             dashboard:   {}/dashboard?id=made-up_Web&pullRequest=53\n",
            server.address
        );
        for arguments in [&limits[..], &[]] {
            let ran = measure(&made, arguments, "made-up\n");
            assert_eq!(
                ran,
                Ran {
                    code: Some(0),
                    out: figures.clone() + "sonar-thresholds: the bar is met.\n",
                    err: String::new(),
                }
            );
        }
        let asked = server.asked();
        assert_eq!(asked.len(), 4);
        for asked in asked {
            // `made-up:` in Base64, which is a name without a password.
            assert!(
                asked.contains("Authorization: Basic bWFkZS11cDo=\n"),
                "{asked}"
            );
            assert!(!asked.contains("x-set-at-home"), "{asked}");
        }

        let ran = measure(&made, &["--issues", "0", "--coverage", "96.5"], "made-up");
        assert_eq!(ran.code, Some(1));
        assert_eq!(ran.out, figures.replace("floor 95%", "floor 96.5%"));
        assert_eq!(
            ran.err,
            "sonar-thresholds: coverage 96.4% is below the 96.5% floor\n"
        );
    }

    #[test]
    fn a_main_branch_without_measures_fails_once_for_each() {
        let made = scanned(&server("96.4").address, "");
        let ran = measure(&made, &[], "made-up");
        assert_eq!(ran.code, Some(1));
        assert!(
            ran.out
                .contains("  analysed:    branch (main)\n  coverage:    (none)%")
        );
        let lines: Vec<_> = ran.err.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(
            lines
                .iter()
                .all(|line| line.starts_with("sonar-thresholds: "))
        );

        let made = scanned(&server("96.4").address, "&branch\\=main");
        assert!(
            measure(&made, &[], "made-up")
                .out
                .contains("  analysed:    branch main\n")
        );
    }

    #[test]
    fn whatever_keeps_it_from_measuring_is_red_and_says_why() {
        let nobody = "http://127.0.0.1:1";
        let folder = |made: &Repository| made.path().join("apps/web").display().to_string();

        let made = scanned(nobody, "");
        let ran = measure(&made, &[], "");
        assert_eq!((ran.code, ran.out.as_str()), (Some(1), ""));
        assert!(
            ran.err
                .starts_with("sonar-thresholds: SONAR_TOKEN is empty. The scan")
        );

        for (arguments, option) in [
            (&["--coverage"][..], "--coverage"),
            (&["--issues", "none"], "--issues"),
            (&["--duplication", "inf"], "--duplication"),
        ] {
            let ran = measure(&made, arguments, "made-up");
            let why = format!("sonar-thresholds: {option} needs a number\n");
            assert_eq!((ran.code, ran.err), (Some(1), why));
        }

        let elsewhere = Repository::new().with("apps/web/notes.md", "");
        let ran = measure(&elsewhere, &[], "made-up");
        assert_eq!(ran.code, Some(1));
        assert_eq!(
            ran.err,
            format!(
                "sonar-thresholds: no .scannerwork/report-task.txt under {}. Either the scan did not \
                 run, or this was not called from the directory it scanned. Neither is a pass.\n",
                folder(&elsewhere)
            )
        );

        let unreadable = Repository::new().with("apps/web/.scannerwork/report-task.txt", b"\xff");
        let ran = measure(&unreadable, &[], "made-up");
        assert_eq!(ran.code, Some(1));
        let why = "sonar-thresholds: .scannerwork/report-task.txt: stream did not contain valid";
        assert!(ran.err.starts_with(why), "{}", ran.err);

        let ran = measure(
            &scanned(&server("96").address, "&branch\\=dev"),
            &[],
            "made-up",
        );
        assert_eq!((ran.code, ran.out.as_str()), (Some(1), ""));
        assert!(
            ran.err
                .starts_with("sonar-thresholds: this analysis published to branch 'dev'")
        );
    }
}
