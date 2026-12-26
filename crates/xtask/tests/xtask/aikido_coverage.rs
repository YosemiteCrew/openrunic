//! Telling a review that took place from one that only looks as if it had.

use crate::support::Repository;
use openrunic_xtask::Failure;
use openrunic_xtask::aikido_coverage::{
    ALWAYS_INCLUDED, App, BOT_EXEMPT, Check, Output, PLAN_FILE, REACHED_A_VERDICT, Review, Verdict,
    await_review, classify, describe, enforce, is_by_bot, list_checks, load_plan, parse_plan,
};
use openrunic_xtask::curl::Answer;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

const DEEP_REVIEW: &str = "Aikido Security: Deep Review";
const NO_CREDITS: &str =
    "Aikido skipped this review because there are no credits left in the wallet.";
const BOT: &str = "Aikido skipped this review because the latest commit was authored by a bot.";

/// How the page of the run is told of a check that is not required.
const NOTICE: &str = "\n::notice::Aikido Security: Deep Review reported skipped. ";

/// Every conclusion GitHub says an app may send, and every one it says it gives back. The two lists
/// differ, which is why the check knows the ones that are a verdict and not the ones that are none.
const SENT: [&str; 8] = [
    "action_required",
    "cancelled",
    "failure",
    "neutral",
    "skipped",
    "stale",
    "success",
    "timed_out",
];
const GIVEN_BACK: [&str; 7] = [
    "action_required",
    "cancelled",
    "failure",
    "neutral",
    "skipped",
    "success",
    "timed_out",
];

fn check(name: &str, conclusion: &str, summary: &str) -> Check {
    Check {
        name: name.to_owned(),
        status: "completed".to_owned(),
        conclusion: Some(conclusion.to_owned()),
        app: Some(App {
            slug: Some("aikido-pr-checks".to_owned()),
        }),
        output: Some(Output {
            title: Some("Scan completed".to_owned()),
            summary: Some(summary.to_owned()),
        }),
    }
}

fn check_code(conclusion: &str) -> Check {
    check(ALWAYS_INCLUDED, conclusion, "Aikido Security check OK.")
}

fn deep_review(conclusion: &str) -> Check {
    check(DEEP_REVIEW, conclusion, NO_CREDITS)
}

fn unfinished(name: &str) -> Check {
    Check {
        status: "in_progress".to_owned(),
        conclusion: None,
        output: None,
        ..check(name, "", "")
    }
}

fn of_another_app(name: &str) -> Check {
    Check {
        app: Some(App {
            slug: Some("github-actions".to_owned()),
        }),
        ..check(name, "success", "unrelated")
    }
}

fn names(checks: &[Check]) -> Vec<&str> {
    checks.iter().map(|check| check.name.as_str()).collect()
}

fn plan(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

/// What the checks come to when a person wrote the commit and there is no plan.
fn strictly(checks: &[Check]) -> Review {
    classify(checks, false, None)
}

fn this_repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

mod classifying {
    use super::*;

    #[test]
    fn a_completed_scan_is_a_review() {
        let review = strictly(&[check_code("success"), deep_review("success")]);
        assert_eq!(review.verdict, Verdict::Reviewed);
        assert_eq!(review.checks.len(), 2);
    }

    #[test]
    fn a_skipped_check_has_declined_and_is_the_one_that_is_named() {
        let review = strictly(&[check_code("success"), deep_review("skipped")]);
        assert_eq!(review.verdict, Verdict::Declined);
        assert_eq!(names(&review.checks), [DEEP_REVIEW]);
        assert_eq!(
            strictly(&[check_code("skipped")]).verdict,
            Verdict::Declined
        );
    }

    #[test]
    fn every_conclusion_there_is_stands_on_one_side() {
        let sent = BTreeSet::from(SENT);
        let given_back = BTreeSet::from(GIVEN_BACK);
        assert!(sent.difference(&given_back).eq(&["stale"]));
        assert!(given_back.is_subset(&sent));
        for conclusion in SENT {
            let is_verdict = matches!(conclusion, "success" | "failure" | "timed_out");
            assert_eq!(REACHED_A_VERDICT.contains(&conclusion), is_verdict);
            let expected = if is_verdict {
                Verdict::Reviewed
            } else {
                Verdict::Declined
            };
            assert_eq!(
                strictly(&[check_code(conclusion)]).verdict,
                expected,
                "{conclusion}"
            );
        }
    }

    #[test]
    fn a_conclusion_nobody_has_heard_of_declines() {
        for conclusion in ["startup_failure", "action_needed", "", "SUCCESS"] {
            assert_eq!(
                strictly(&[check_code(conclusion)]).verdict,
                Verdict::Declined,
                "{conclusion:?}"
            );
        }
        let none = Check {
            conclusion: None,
            ..check_code("")
        };
        assert_eq!(strictly(&[none]).verdict, Verdict::Declined);
    }

    #[test]
    fn an_unfinished_check_is_neither() {
        let review = strictly(&[unfinished(ALWAYS_INCLUDED), deep_review("success")]);
        assert_eq!(review.verdict, Verdict::Running);
        assert_eq!(names(&review.checks), [ALWAYS_INCLUDED, DEEP_REVIEW]);
    }

    #[test]
    fn none_from_the_app_is_not_a_review_and_the_others_are_counted() {
        let nameless = Check {
            app: None,
            ..check_code("success")
        };
        let others = [
            of_another_app("CI Required"),
            of_another_app("CodeQL"),
            nameless,
        ];
        assert_eq!(strictly(&others).verdict, Verdict::Absent(3));
        assert_eq!(strictly(&[]).verdict, Verdict::Absent(0));
        for others in [&others[..], &[]] {
            assert!(matches!(
                classify(others, true, None).verdict,
                Verdict::Absent(_)
            ));
        }
    }
}

mod a_bot {
    use super::*;

    #[test]
    fn is_excused_the_one_check_aikido_never_runs_for_it() {
        let head = [check_code("success"), deep_review("skipped")];
        let review = classify(&head, true, None);
        assert_eq!(review.verdict, Verdict::Reviewed);
        assert_eq!(names(&review.checks), [ALWAYS_INCLUDED]);
        assert_eq!(names(&review.exempt), [DEEP_REVIEW]);

        let review = classify(&head, false, None);
        assert_eq!(review.verdict, Verdict::Declined);
        assert_eq!(review.exempt, []);
    }

    /// This is the point of it: the check that is required does run for a bot, so when it was skipped
    /// nothing has looked at the commit.
    #[test]
    fn is_not_excused_the_check_that_does_run_for_it() {
        let review = classify(&[check_code("skipped"), deep_review("skipped")], true, None);
        assert_eq!(review.verdict, Verdict::Declined);
        assert_eq!(names(&review.checks), [ALWAYS_INCLUDED]);

        let review = classify(&[deep_review("skipped")], true, None);
        assert_eq!(review.verdict, Verdict::OnlyExempt);
        assert_eq!(names(&review.checks), [DEEP_REVIEW]);
    }

    #[test]
    fn is_excused_exactly_one_name_with_one_conclusion() {
        assert_eq!(BOT_EXEMPT, (DEEP_REVIEW, "skipped"));
        let exempt = |check: Check| !classify(&[check], true, None).exempt.is_empty();
        assert!(exempt(deep_review("skipped")));
        for name in [ALWAYS_INCLUDED, "Aikido Security: Deep review", "x"] {
            assert!(!exempt(check(name, "skipped", BOT)), "{name}");
        }
        for conclusion in SENT.into_iter().chain([""]) {
            assert_eq!(exempt(deep_review(conclusion)), conclusion == "skipped");
        }
        let review = classify(&[check_code("success"), deep_review("stale")], true, None);
        assert_eq!(review.verdict, Verdict::Declined);
    }
}

mod a_plan {
    use super::*;

    #[test]
    fn makes_a_skipped_check_it_does_not_list_a_notice() {
        let head = [check_code("success"), deep_review("skipped")];
        let review = classify(&head, false, Some(&plan(&[ALWAYS_INCLUDED])));
        assert_eq!(review.verdict, Verdict::Reviewed);
        assert_eq!(names(&review.checks), [ALWAYS_INCLUDED]);
        assert_eq!(names(&review.notices), [DEEP_REVIEW]);

        // Without one, every check has to run.
        let review = strictly(&head);
        assert_eq!(review.verdict, Verdict::Declined);
        assert_eq!(review.notices, []);
    }

    #[test]
    fn does_not_excuse_an_unlisted_check_that_declined_in_another_way() {
        let only = plan(&[ALWAYS_INCLUDED]);
        for conclusion in SENT.into_iter().chain([""]) {
            let head = [check_code("success"), deep_review(conclusion)];
            let review = classify(&head, false, Some(&only));
            assert_eq!(!review.notices.is_empty(), conclusion == "skipped");
            let passes = conclusion == "skipped" || REACHED_A_VERDICT.contains(&conclusion);
            assert_eq!(review.verdict == Verdict::Reviewed, passes, "{conclusion}");
        }
        // One that ran counts as one that ran, listed or not.
        let head = [check_code("success"), deep_review("success")];
        assert_eq!(classify(&head, false, Some(&only)).checks.len(), 2);
    }

    #[test]
    fn does_not_excuse_a_listed_check_for_a_bot_either() {
        let head = [check_code("skipped"), deep_review("skipped")];
        for is_by_bot in [false, true] {
            let review = classify(&head, is_by_bot, Some(&plan(&[ALWAYS_INCLUDED])));
            assert_eq!(review.verdict, Verdict::Declined);
            assert_eq!(names(&review.checks), [ALWAYS_INCLUDED]);
            assert_eq!(review.notices.is_empty(), is_by_bot);
            let said = describe(&review, "abc");
            assert!(!said.contains("EXEMPT"), "{said}");
            assert_eq!(said.contains(NOTICE), !is_by_bot, "{said}");
        }
    }

    #[test]
    fn requires_what_it_lists_and_a_bot_is_still_excused() {
        let both = plan(&[ALWAYS_INCLUDED, DEEP_REVIEW]);
        let head = [check_code("success"), deep_review("skipped")];
        let review = classify(&head, false, Some(&both));
        assert_eq!(review.verdict, Verdict::Declined);
        assert_eq!(review.notices, []);
        let review = classify(&head, true, Some(&both));
        assert_eq!(review.verdict, Verdict::Reviewed);
        assert_eq!(names(&review.exempt), [DEEP_REVIEW]);
    }

    #[test]
    fn misses_a_listed_check_that_was_never_posted() {
        let review = classify(
            &[deep_review("skipped")],
            false,
            Some(&plan(&[ALWAYS_INCLUDED])),
        );
        assert_eq!(review.verdict, Verdict::Missing(plan(&[ALWAYS_INCLUDED])));
        assert_eq!(names(&review.checks), [DEEP_REVIEW]);
        assert_eq!(names(&review.notices), [DEEP_REVIEW]);
    }

    #[test]
    fn has_its_notice_given_while_another_check_is_running() {
        let head = [unfinished(ALWAYS_INCLUDED), deep_review("skipped")];
        let review = classify(&head, false, Some(&plan(&[ALWAYS_INCLUDED])));
        assert_eq!(review.verdict, Verdict::Running);
        assert_eq!(names(&review.checks), [ALWAYS_INCLUDED]);
        assert_eq!(names(&review.notices), [DEEP_REVIEW]);
        let said = describe(&review, "abc");
        assert!(said.contains(NOTICE), "{said}");
    }
}

mod the_plan_file {
    use super::*;

    #[test]
    fn is_read_where_it_is_and_the_one_of_this_repository_can_be() {
        assert_eq!(PLAN_FILE, ".github/aikido-plan.json");
        assert_eq!(ALWAYS_INCLUDED, "Aikido Security: check code");
        if let Some(plan) = load_plan(&this_repository()).unwrap() {
            assert!(plan.contains(&ALWAYS_INCLUDED.to_owned()));
        }
        let text = json!({ "included": [DEEP_REVIEW, ALWAYS_INCLUDED] }).to_string();
        let made = Repository::new().with(PLAN_FILE, text);
        assert_eq!(
            load_plan(made.path()),
            Ok(Some(plan(&[DEEP_REVIEW, ALWAYS_INCLUDED])))
        );
        assert_eq!(load_plan(Repository::new().path()), Ok(None));
    }

    /// Being lenient because the file that says so cannot be read would let anything through.
    #[test]
    fn that_is_there_and_cannot_be_read_is_not_a_missing_one() {
        let made = Repository::new();
        fs::create_dir_all(made.path().join(PLAN_FILE)).unwrap();
        let unreadable = Repository::new().with(PLAN_FILE, b"\xff");
        for made in [made, unreadable] {
            let Err(Failure::Found(why)) = load_plan(made.path()) else {
                panic!("it was taken for a plan");
            };
            assert!(
                why.contains(".github/aikido-plan.json: it cannot be read ("),
                "{why}"
            );
        }
    }

    #[test]
    fn that_is_malformed_fails_and_the_message_names_it_and_the_problem() {
        let list = "\"included\" must be a non-empty list of check names";
        for (text, why) in [
            ("{ \"included\": [", "not valid JSON ("),
            ("", "not valid JSON ("),
            ("null", "expected a JSON object"),
            (
                "[\"Aikido Security: check code\"]",
                "expected a JSON object",
            ),
            ("\"Aikido Security: check code\"", "expected a JSON object"),
            ("{}", "expected exactly one key, \"included\", found []"),
            (
                "{ \"include\": [\"Aikido Security: check code\"] }",
                "expected exactly one key, \"included\", found [\"include\"]",
            ),
            (
                "{ \"included\": [\"Aikido Security: check code\"], \"optional\": [] }",
                "expected exactly one key, \"included\", found [\"included\",\"optional\"]",
            ),
            ("{ \"included\": [] }", list),
            ("{ \"included\": \"Aikido Security: check code\" }", list),
            (
                "{ \"included\": [\"Aikido Security: check code\", 1] }",
                list,
            ),
            (
                "{ \"included\": [\"Aikido Security: check code\", \"\"] }",
                list,
            ),
            (
                "{ \"included\": [\"Aikido Security: Deep Review\"] }",
                "\"included\" must list \"Aikido Security: check code\"",
            ),
        ] {
            let Err(Failure::Found(what)) = parse_plan(text) else {
                panic!("{text} was taken for a plan");
            };
            let start = format!("aikido-coverage: .github/aikido-plan.json: {why}");
            assert!(what.starts_with(&start), "{text}: {what}");
            assert!(
                what.ends_with(
                    ". The plan is not applied and the job fails; fix the file, or delete it to \
                     require every Aikido check."
                ),
                "{what}"
            );
        }
    }
}

mod asking {
    use super::*;

    fn answer(status: u16, body: &Value) -> Result<Answer, String> {
        Ok(Answer {
            status,
            body: body.to_string(),
        })
    }

    fn could_not<T: std::fmt::Debug>(result: Result<T, Failure>) -> String {
        match result {
            Err(Failure::CouldNotRun(why)) => why,
            other => panic!("{other:?}"),
        }
    }

    fn page(total: usize, names: &[&str]) -> Value {
        let checks: Vec<_> = names
            .iter()
            .map(|name| {
                json!({
                    "name": name, "status": "completed", "conclusion": "skipped",
                    "app": { "slug": "aikido-pr-checks" },
                    "output": { "title": null, "summary": NO_CREDITS }
                })
            })
            .collect();
        json!({ "total_count": total, "check_runs": checks })
    }

    /// Lists the checks with these pages to read, and gives the addresses that were asked for.
    fn listed(pages: &[Value]) -> (Result<Vec<Check>, Failure>, Vec<String>) {
        let asked = RefCell::new(Vec::new());
        let checks = list_checks("o/r", "abc", |address| {
            asked.borrow_mut().push(address.to_owned());
            answer(200, &pages[asked.borrow().len() - 1])
        });
        (checks, asked.into_inner())
    }

    #[test]
    fn the_pages_are_followed_until_there_are_as_many_checks_as_the_api_says() {
        let (checks, asked) = listed(&[page(3, &["a", "b"]), page(3, &[DEEP_REVIEW])]);
        let checks = checks.unwrap();
        assert_eq!(names(&checks), ["a", "b", DEEP_REVIEW]);
        assert_eq!(checks[2].output.as_ref().unwrap().title, None);
        assert_eq!(strictly(&checks).verdict, Verdict::Declined);
        let address = "https://api.github.com/repos/o/r/commits/abc/check-runs\
                       ?filter=latest&per_page=100&page=";
        assert_eq!(asked, [format!("{address}1"), format!("{address}2")]);

        let (none, asked) = listed(&[page(0, &[])]);
        assert_eq!((none, asked.len()), (Ok(vec![]), 1));
        assert_eq!(listed(&[json!({})]).0, Ok(vec![]));
    }

    #[test]
    fn fewer_or_more_than_the_api_says_is_an_error_and_no_smaller_answer() {
        let (short, _) = listed(&[page(45, &["a"]), page(45, &[])]);
        assert_eq!(
            could_not(short),
            "check-runs for abc: read 1 of 45 the API reported"
        );
        let (long, _) = listed(&[page(1, &["a", "b"])]);
        assert_eq!(
            could_not(long),
            "check-runs for abc: read 2 of 1 the API reported"
        );
    }

    #[test]
    fn what_the_api_cannot_say_is_not_taken_for_a_commit_without_checks() {
        for (said, why) in [
            (answer(404, &json!({})), " returned 404"),
            (answer(301, &json!({})), " returned 301"),
            (answer(199, &json!({})), " returned 199"),
            (Err("timed out".to_owned()), ": timed out"),
            (
                answer(200, &json!("busy")),
                ": invalid type: string \"busy\"",
            ),
        ] {
            let checks = could_not(list_checks("o/r", "abc", |_| said.clone()));
            let expected = format!("check-runs for abc{why}");
            assert!(checks.starts_with(&expected), "{checks}");
        }
    }

    /// The committer of a commit made on GitHub's pages is GitHub, so the two disagree on the very
    /// commits this is about.
    #[test]
    fn a_bot_is_told_by_the_author_of_the_commit_and_not_by_the_committer() {
        let of = |body: Value| {
            let asked = RefCell::new(String::new());
            let is_bot = is_by_bot("o/r", "abc", |address| {
                address.clone_into(&mut asked.borrow_mut());
                answer(200, &body)
            });
            assert_eq!(
                asked.into_inner(),
                "https://api.github.com/repos/o/r/commits/abc"
            );
            is_bot
        };
        let by = |author: Value, committer: Value| {
            of(json!({ "sha": "abc", "author": author, "committer": committer }))
        };
        let bot = || json!({ "login": "made-up", "type": "Bot" });
        let person = || json!({ "login": "testina", "type": "User" });
        assert_eq!(by(bot(), person()), Ok(true));
        assert_eq!(by(person(), bot()), Ok(false));
        assert_eq!(by(Value::Null, bot()), Ok(false));
        assert_eq!(by(json!({ "type": "bot" }), bot()), Ok(false));
        assert_eq!(by(json!({ "type": "Organization" }), bot()), Ok(false));
        assert_eq!(by(json!({}), bot()), Ok(false));
        assert_eq!(of(json!({})), Ok(false));
    }

    #[test]
    fn a_commit_that_cannot_be_read_is_an_error_and_excuses_nothing() {
        let why = could_not(is_by_bot("o/r", "abc", |_| answer(404, &json!({}))));
        assert_eq!(why, "commit abc returned 404");
        let why = could_not(is_by_bot("o/r", "abc", |_| Err("nobody there".to_owned())));
        assert_eq!(why, "commit abc: nobody there");
    }

    /// The whole of it, with the two addresses answering what they would.
    fn enforced(author: &str, head: &Value, plan: Option<&[String]>) -> Result<String, Failure> {
        let ask = |address: &str| {
            if address.contains("/check-runs?") {
                answer(200, head)
            } else {
                answer(200, &json!({ "author": { "type": author } }))
            }
        };
        enforce("o/r", "abc", plan, ask, || false)
    }

    /// A commit whose code was checked and whose review was skipped.
    fn without_a_review() -> Value {
        let mut head = page(2, &[ALWAYS_INCLUDED, DEEP_REVIEW]);
        head["check_runs"][0]["conclusion"] = json!("success");
        head
    }

    #[test]
    fn the_author_of_the_commit_decides_what_is_excused() {
        let head = without_a_review();
        let said = enforced("Bot", &head, None).unwrap();
        assert!(
            said.starts_with("aikido-coverage: abc: 1 Aikido check(s) ran.\n"),
            "{said}"
        );
        assert!(said.contains("EXEMPT"));
        let Err(Failure::Found(said)) = enforced("User", &head, None) else {
            panic!("a person's commit was excused");
        };
        assert!(
            said.starts_with("aikido-coverage: abc: Aikido did not review"),
            "{said}"
        );
    }

    #[test]
    fn the_plan_decides_what_is_required() {
        let only = plan(&[ALWAYS_INCLUDED]);
        let said = enforced("User", &without_a_review(), Some(&only)).unwrap();
        assert!(said.contains(NOTICE), "{said}");
        let both = plan(&[ALWAYS_INCLUDED, DEEP_REVIEW]);
        let refused = enforced("User", &without_a_review(), Some(&both));
        assert!(matches!(refused, Err(Failure::Found(_))), "{refused:?}");
    }

    /// Each of these is a pull request that would be green although nobody has looked at it.
    #[test]
    fn nothing_but_a_review_passes() {
        let skipped = |name| page(1, &[name]);
        let with = |key: &str, value: Value| {
            let mut head = skipped(ALWAYS_INCLUDED);
            head["check_runs"][0][key] = value;
            head
        };
        let both = plan(&[ALWAYS_INCLUDED, DEEP_REVIEW]);
        for (what, author, head, plan) in [
            ("declined", "User", skipped(ALWAYS_INCLUDED), None),
            (
                "one missing",
                "User",
                with("conclusion", json!("success")),
                Some(&both[..]),
            ),
            ("one running", "User", with("status", json!("queued")), None),
            ("one excused", "Bot", skipped(DEEP_REVIEW), None),
            ("nobody's", "User", with("app", json!(null)), None),
            ("none", "User", page(0, &[]), None),
        ] {
            let refused = enforced(author, &head, plan);
            assert!(
                matches!(refused, Err(Failure::Found(_))),
                "{what}: {refused:?}"
            );
        }
    }

    #[test]
    fn a_question_that_failed_is_passed_on() {
        let ask = |address: &str| {
            if address.contains("/check-runs?") {
                answer(500, &json!({}))
            } else {
                answer(200, &json!({}))
            }
        };
        let why = could_not(enforce("o/r", "abc", None, ask, || false));
        assert_eq!(why, "check-runs for abc returned 500");
    }
}

mod waiting {
    use super::*;

    /// Waits for a review with this to see at each look, and gives how many looks there were. There
    /// is time for this many.
    fn awaited(looks: &[Vec<Check>], time_for: usize) -> (Review, usize) {
        let looked = Cell::new(0);
        let look = || {
            looked.set(looked.get() + 1);
            Ok(looks[looked.get() - 1].clone())
        };
        let review = await_review(look, || looked.get() < time_for, false, None).unwrap();
        (review, looked.get())
    }

    fn code(conclusion: &str) -> Vec<Check> {
        vec![check_code(conclusion)]
    }

    fn both(conclusion: &str) -> Vec<Check> {
        vec![check_code("success"), deep_review(conclusion)]
    }

    fn running() -> Vec<Check> {
        vec![unfinished(ALWAYS_INCLUDED)]
    }

    #[test]
    fn goes_on_while_a_check_is_running_and_stops_at_a_decline() {
        let (review, looked) = awaited(&[running(), running(), both("skipped")], 9);
        assert_eq!((review.verdict, looked), (Verdict::Declined, 3));
    }

    #[test]
    fn ends_with_the_time_and_reports_what_is_true_then() {
        let (review, looked) = awaited(&[running()], 1);
        assert_eq!((review.verdict, looked), (Verdict::Running, 1));
        // One pass that nobody could confirm in time is still what is true.
        let (review, looked) = awaited(&[running(), code("success")], 2);
        assert_eq!((review.verdict, looked), (Verdict::Reviewed, 2));
    }

    /// The app posts its checks one after the other. A look in between sees half of a review.
    #[test]
    fn does_not_believe_a_pass_until_the_same_checks_come_back() {
        let (review, looked) = awaited(&[code("success"), code("success")], 9);
        assert_eq!((review.verdict, looked), (Verdict::Reviewed, 2));

        let (review, looked) = awaited(&[code("success"), both("skipped")], 9);
        assert_eq!((review.verdict, looked), (Verdict::Declined, 2));

        let mut three = both("success");
        three.push(check("Aikido Security: IaC", "skipped", NO_CREDITS));
        let (review, looked) = awaited(&[code("success"), both("success"), three], 9);
        assert_eq!((review.verdict, looked), (Verdict::Declined, 3));
        assert_eq!(names(&review.checks), ["Aikido Security: IaC"]);
    }

    #[test]
    fn takes_the_same_checks_for_the_same_in_whatever_order_they_come() {
        let mut turned = both("success");
        turned.reverse();
        let (review, looked) = awaited(&[both("success"), turned], 9);
        assert_eq!((review.verdict, looked), (Verdict::Reviewed, 2));
    }

    /// A check that is started again goes back to running, and two passes on either side of that are
    /// not two in a row.
    #[test]
    fn does_not_count_a_pass_from_before_a_check_was_started_again() {
        let looks = [code("success"), running(), code("success"), both("skipped")];
        let (review, looked) = awaited(&looks, 9);
        assert_eq!((review.verdict, looked), (Verdict::Declined, 4));
    }

    #[test]
    fn goes_on_until_the_time_is_up_for_a_listed_check_that_is_not_posted() {
        let looked = Cell::new(0);
        let look = || {
            looked.set(looked.get() + 1);
            Ok(vec![deep_review("skipped")])
        };
        let only = plan(&[ALWAYS_INCLUDED]);
        let review = await_review(look, || looked.get() < 3, false, Some(&only)).unwrap();
        assert!(matches!(review.verdict, Verdict::Missing(_)));
        assert_eq!(looked.get(), 3);
    }
}

mod announcing {
    use super::*;

    const CHECK_CODE_RAN: &str = "  Aikido Security: check code  success\n    Scan completed\n    \
                                  Aikido Security check OK.\n";

    #[test]
    fn a_review_says_what_ran_what_was_excused_and_what_is_not_required() {
        let head = [check_code("success"), deep_review("skipped")];
        assert_eq!(
            describe(&classify(&head[..1], false, None), "abc123") + "\n",
            format!("aikido-coverage: abc123: 1 Aikido check(s) ran.\n{CHECK_CODE_RAN}")
        );
        assert_eq!(
            describe(&classify(&head, true, None), "abc123"),
            format!(
                "aikido-coverage: abc123: 1 Aikido check(s) ran.\n{CHECK_CODE_RAN}  \
                 Aikido Security: Deep Review  skipped  EXEMPT: the head is bot-authored, and\n    \
                 Aikido declines this context on every bot-authored head.\n    \
                 Accepted 2026-09-22, #549. See docs/security-gates.md."
            )
        );
        assert_eq!(
            describe(
                &classify(&head, false, Some(&plan(&[ALWAYS_INCLUDED]))),
                "abc123"
            ),
            format!(
                "aikido-coverage: abc123: 1 Aikido check(s) ran.\n{CHECK_CODE_RAN}  \
                 Aikido Security: Deep Review  skipped  NOTICE: not a check this repository's\n    \
                 plan includes (.github/aikido-plan.json), so it is reported and not required.\n    \
                 {NO_CREDITS}\n\
                 ::notice::Aikido Security: Deep Review reported skipped. It is not a check this \
                 repository's plan includes (.github/aikido-plan.json), so it is not required."
            )
        );
    }

    /// `skipped` is the same word for several causes. The sentence is what somebody can act on.
    #[test]
    fn a_decline_carries_the_sentence_that_names_the_cause() {
        assert_eq!(
            describe(&strictly(&[deep_review("skipped")]), "abc123"),
            format!(
                "aikido-coverage: abc123: Aikido did not review this pull request.\n\n  \
                 Aikido Security: Deep Review  skipped\n    Scan completed\n    {NO_CREDITS}\n\n\
                 A declined check is not a passed check. Read the summary above: it names the\n\
                 cause, and the conclusion does not. Until that cause is resolved, no Aikido\n\
                 review is happening on this pull request, whatever the pull request page shows."
            )
        );
    }

    #[test]
    fn each_way_of_not_being_reviewed_says_what_to_do() {
        let only = plan(&[ALWAYS_INCLUDED]);
        for (review, first, last) in [
            (
                classify(&[deep_review("skipped")], false, Some(&only)),
                "a check this repository's plan includes was not posted.\n\n  \
                 missing: Aikido Security: check code\n\n  Aikido Security: Deep Review  skipped\n",
                "so it is not required.",
            ),
            (
                strictly(&[unfinished(DEEP_REVIEW)]),
                "Aikido was still running at the deadline.\n\n  \
                 Aikido Security: Deep Review  in_progress\n    (no title)\n    (no summary)\n\n",
                "Re-run this check once\nthe Aikido checks above have completed.",
            ),
            (
                classify(&[deep_review("skipped")], true, None),
                "the only Aikido check on this head is the one a bot-authored head is\n\
                 excused, so nothing scanned it.\n\n  Aikido Security: Deep Review  skipped\n",
                "The exemption covers Aikido Security: Deep Review and nothing else.\n\
                 Aikido Security: check code is the required context, it carries the SCA, and it\n\
                 runs on a bot-authored head - so its absence here is a real absence. Check that\n\
                 the app is still installed and has not renamed the context this gate matches.",
            ),
            (
                strictly(&[of_another_app("CI Required")]),
                "1 check run(s) on this head and none from aikido-pr-checks.\n\nOther apps posted",
                "renamed the app slug this gate matches on.",
            ),
            (
                strictly(&[]),
                "no check runs at all on this head.\n\nNothing has started",
                "This gate cannot say anything about a\nhead no app has looked at.",
            ),
        ] {
            let said = describe(&review, "abc");
            assert!(
                said.starts_with(&format!("aikido-coverage: abc: {first}")),
                "{said}"
            );
            assert!(said.ends_with(last), "{said}");
        }
    }

    #[test]
    fn a_name_cannot_cut_the_notice_short() {
        let name = "Aikido Security: 100% x\r\n::error::second line";
        let head = [check_code("success"), check(name, "skipped", "s")];
        let said = describe(
            &classify(&head, false, Some(&plan(&[ALWAYS_INCLUDED]))),
            "abc",
        );
        let notice =
            "\n::notice::Aikido Security: 100%25 x%0D%0A::error::second line reported skipped. ";
        assert!(said.contains(notice), "{said}");
    }

    /// The runner reads a line that starts with two colons as a command, wherever the text of it came
    /// from and however far it is indented.
    #[test]
    fn nothing_from_the_api_becomes_a_command_in_the_log() {
        let only = plan(&[ALWAYS_INCLUDED]);
        for text in [
            "said\n::error::made up",
            "said\r::error::made up",
            "said\r\n\r\n::error::made up",
            "::error::made up",
            "\n ::error::made up",
        ] {
            let odd = |conclusion: &str| Check {
                conclusion: Some(conclusion.to_owned()),
                output: Some(Output {
                    title: Some(text.to_owned()),
                    summary: Some(text.to_owned()),
                }),
                ..check(text, "", "")
            };
            let strange = [plan(&[ALWAYS_INCLUDED, text])];
            for review in [
                strictly(&[odd("skipped")]),
                strictly(&[check_code("success"), odd("success")]),
                strictly(&[odd(text)]),
                classify(&[odd("skipped")], false, Some(&only)),
                strictly(&[unfinished(ALWAYS_INCLUDED), odd("skipped")]),
                classify(&[check_code("success")], false, Some(&strange[0])),
            ] {
                let said = describe(&review, "abc");
                assert!(said.starts_with("aikido-coverage: abc: "), "{said}");
                assert!(!said.contains('\r'), "{said}");
                for line in said.lines().map(str::trim_start) {
                    let is_command = line.starts_with("::");
                    assert_eq!(is_command, line.starts_with("::notice::"), "{said}");
                }
            }
        }
    }

    #[test]
    fn the_first_line_of_a_summary_is_enough() {
        let said = describe(
            &strictly(&[check(ALWAYS_INCLUDED, "success", "the first\nand more")]),
            "abc",
        );
        assert!(said.ends_with("    the first"), "{said}");
    }
}

/// What people read about this check, compared with what it does.
mod the_documents {
    use super::*;

    fn read(path: &str) -> String {
        fs::read_to_string(this_repository().join(path)).unwrap()
    }

    /// What stands under a heading, up to the next one of the second level.
    fn section(heading: &str) -> String {
        let gates = read("docs/security-gates.md");
        let after = gates
            .split_once(heading)
            .unwrap_or_else(|| panic!("no {heading}"))
            .1;
        let after = after.split_once('\n').unwrap().1;
        let section = after.split("\n## ").next().unwrap();
        assert!(
            section.len() > 500,
            "{heading} has {} letters",
            section.len()
        );
        section.to_owned()
    }

    #[test]
    fn name_the_conclusions_that_are_a_verdict() {
        let section = section("\n## Aikido coverage\n");
        let listed = section.split_once("reached a verdict - ").unwrap().1;
        let listed: BTreeSet<_> = listed
            .split(", ")
            .map_while(|name| name.trim_start().strip_prefix('`'))
            .filter_map(|name| name.split('`').next())
            .collect();
        assert_eq!(listed, BTreeSet::from(REACHED_A_VERDICT));
    }

    #[test]
    fn name_the_one_check_a_bot_is_excused() {
        let section = section("\n### The bot-authored head exemption");
        let (name, conclusion) = BOT_EXEMPT;
        assert!(section.contains(&format!("`{name}` + `{conclusion}`")));
        assert!(section.contains(&format!("`{ALWAYS_INCLUDED}`")));
        assert!(section.contains("required"));
    }

    #[test]
    fn name_the_plan_file_and_what_to_add_to_it() {
        assert!(read("docs/security-gates.md").contains(&format!("`{PLAN_FILE}`")));
        let workflow = read(".github/workflows/aikido-coverage.yml");
        let header = workflow.split_once("\non:").unwrap().0;
        assert!(header.len() > 500 && header.contains(PLAN_FILE));
        assert!(header.contains(&format!("\"{DEEP_REVIEW}\"")));
    }
}

/// The finished program, with a stand-in for curl that answers what the API would.
#[cfg(unix)]
mod running {
    use super::*;
    use crate::stand_in::{path_with, stand_in};
    use crate::support::{Ran, xtask};

    const CURL: &str = r#"
        told=$(cat)
        printf '%s\n%s\n\n' "$*" "$told" >> "$HEARD"
        case "$told" in
            */check-runs?*) printf '%s\n200' "$CHECKS" ;;
            *) printf '{"author":{"type":"User"}}\n200' ;;
        esac"#;

    fn check_a_commit(made: &Repository, arguments: &[&str], token: &str) -> (Ran, String) {
        let curl = stand_in("curl", CURL);
        let heard = curl.path().join("heard");
        let declined = [ALWAYS_INCLUDED, DEEP_REVIEW].map(|name| {
            json!({
                "name": name, "status": "completed", "conclusion": "skipped",
                "app": { "slug": "aikido-pr-checks" }, "output": { "summary": NO_CREDITS }
            })
        });
        let declined = json!({ "total_count": 2, "check_runs": declined });
        let ran = xtask(
            made.path(),
            &[&["aikido-coverage"], arguments].concat(),
            &[
                ("PATH", &path_with(&curl)),
                ("HEARD", heard.to_str().unwrap()),
                ("CHECKS", &declined.to_string()),
                ("GITHUB_TOKEN", token),
            ],
        );
        (ran, fs::read_to_string(heard).unwrap_or_default())
    }

    #[test]
    fn a_decline_is_red_and_the_token_is_not_among_the_arguments() {
        let (ran, heard) = check_a_commit(&Repository::new(), &["o/r", "abc"], "made-up");
        assert_eq!(ran.code, Some(1));
        assert_eq!(
            ran.out,
            "aikido-coverage: no .github/aikido-plan.json, so every Aikido check has to run.\n"
        );
        assert!(ran.err.contains(NO_CREDITS), "{}", ran.err);
        assert!(!ran.err.contains(NOTICE), "{}", ran.err);

        let asked: Vec<_> = heard.trim_end().split("\n\n").collect();
        assert_eq!(asked.len(), 2);
        for asked in asked {
            let (arguments, told) = asked.split_once('\n').unwrap();
            assert!(!arguments.contains("made-up"));
            assert!(told.ends_with(
                "header = \"accept: application/vnd.github+json\"\n\
                 header = \"x-github-api-version: 2022-11-28\"\n\
                 header = \"authorization: Bearer made-up\""
            ));
        }
    }

    #[test]
    fn the_plan_in_the_file_is_the_one_that_counts() {
        let text = json!({ "included": [ALWAYS_INCLUDED] }).to_string();
        let made = Repository::new().with(PLAN_FILE, text);
        let (ran, _) = check_a_commit(&made, &["o/r", "abc"], "made-up");
        assert_eq!(ran.code, Some(1));
        assert!(ran.err.contains(NOTICE), "{}", ran.err);
    }

    #[test]
    fn the_plan_is_said_before_anything_is_asked() {
        let text = json!({ "included": [ALWAYS_INCLUDED, DEEP_REVIEW] }).to_string();
        let made = Repository::new().with(PLAN_FILE, text);
        let (ran, _) = check_a_commit(&made, &["o/r", "abc"], "made-up");
        assert_eq!(
            ran.out,
            "aikido-coverage: .github/aikido-plan.json includes: Aikido Security: check code, \
             Aikido Security: Deep Review.\n"
        );

        let made = Repository::new().with(PLAN_FILE, "{}");
        let (ran, heard) = check_a_commit(&made, &["o/r", "abc"], "made-up");
        assert_eq!((ran.code, heard.as_str()), (Some(1), ""));
        assert!(
            ran.err
                .starts_with("aikido-coverage: .github/aikido-plan.json: expected ")
        );
    }

    #[test]
    fn it_has_to_be_told_the_repository_the_commit_and_a_token() {
        for (arguments, token) in [
            (&["o/r", "abc"][..], ""),
            (&["o/r"], "made-up"),
            (&["", "abc"], "made-up"),
            (&["o/r", ""], "made-up"),
            (&[], "made-up"),
        ] {
            let (ran, heard) = check_a_commit(&Repository::new(), arguments, token);
            assert_eq!((ran.code, heard.as_str()), (Some(2), ""));
            assert_eq!(
                ran.err,
                "aikido-coverage could not run: usage: GITHUB_TOKEN=... cargo xtask \
                 aikido-coverage <owner/repo> <sha>\n"
            );
        }
    }
}
