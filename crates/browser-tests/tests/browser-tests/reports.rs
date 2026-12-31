//! What a run leaves behind for somebody who was not there.

use crate::support::{folder, page, rules, why, with_browser};
use openrunic_browser_tests::{
    Failure, Run, Situation, StandIn, Suite, Test, Wanted, button, summary, text,
};
use serde_json::{Value, json};
use std::cell::Cell;
use std::fs;
use std::os::unix::fs::symlink;
use std::time::Duration;

/// Three tests of two suites on two devices, so that no count is right by accident.
const PLANNED: [[&str; 3]; 3] = [
    ["desktop-1440", "clinical-day", "a day is walked"],
    ["phone-375", "clinical-day", "a day is walked"],
    ["desktop-1440", "portal", "a visit is seen"],
];

fn report_of(tests: &[[&str; 3]]) -> String {
    let tests = tests.iter().map(|[project, suite, test]| {
        json!({ "project": project, "suite": suite, "test": test, "outcome": "passed" })
    });
    json!({ "tests": tests.collect::<Vec<_>>() }).to_string()
}

#[test]
fn a_report_says_what_was_run() {
    assert_eq!(
        summary(&report_of(&PLANNED), &PLANNED).unwrap(),
        "3 tests in 2 projects and 2 suites\n  projects: desktop-1440, phone-375\n  suites:   \
         clinical-day, portal"
    );
}

#[test]
fn a_report_that_misses_a_test_does_not_count() {
    assert_eq!(
        why(summary(&report_of(&PLANNED[..2]), &PLANNED)),
        "the report does not name everything that was to be run:\n  desktop-1440 portal a visit is seen"
    );
}

#[test]
fn a_report_that_names_nothing_does_not_count() {
    let blank = ["desktop-1440", "", "a day is walked"];
    for report in [report_of(&[]), report_of(&[blank]), "{}".to_owned()] {
        let why = why(summary(&report, &[]));
        assert!(
            why.starts_with("the report does not name a project, a suite and a test"),
            "{report}: {why}"
        );
    }
}

#[test]
fn a_report_nobody_can_read_does_not_count() {
    for report in ["", "<!doctype html>"] {
        let why = why(summary(report, &PLANNED));
        assert!(
            why.starts_with("there is no report that can be read, so this run does not count: "),
            "{why}"
        );
    }
}

/// Runs these on a page with one button.
fn run(run: &Run, tests: Vec<Test<'_>>) -> Result<(), Failure> {
    let server =
        StandIn::start(|_| page("<button>Book</button><p>Nothing is booked.</p>")).unwrap();
    let suite = Suite {
        name: "schedule".to_owned(),
        project: "phone-375".to_owned(),
        situation: Situation {
            address: server.address(),
            size: (375, 812),
            patience: Duration::from_millis(300),
            ..Situation::default()
        },
        tests,
    };
    with_browser(|browser| run.all(browser, &[suite]))
}

fn into(name: &str) -> Run {
    Run {
        results: folder(name).join("results"),
        attempts: 1,
        annotates: false,
        private: Vec::new(),
    }
}

fn report(run: &Run) -> Value {
    serde_json::from_slice(&fs::read(run.results.join("report.json")).unwrap()).unwrap()
}

/// It does not fail a test, so the report is the only place where somebody comes across it.
#[test]
fn a_report_says_what_is_known_to_be_wrong_on_a_screen_and_why() {
    let to = into("known");
    let (rules, _) = rules();
    let wanted = Wanted {
        sets: vec!["wcag2aa".to_owned()],
        tolerated: vec![(
            "color-contrast".to_owned(),
            "the colour is being changed".to_owned(),
        )],
        ..Wanted::default()
    };
    let pale = "<p style='color:#999;background:#fff'>Room 1</p>";
    let went = run(
        &to,
        vec![Test::new("a room is shown", |page| {
            page.open("/")?;
            page.replace(&text("Nothing is booked"), pale)?;
            page.check_accessibility("Rooms", &rules, &wanted)
        })],
    );
    went.unwrap();
    let report = report(&to);
    let checked = &report["tests"][0]["accessibility"][0];
    assert_eq!(checked["screen"], "Rooms");
    assert_eq!(checked["broken"][0]["id"], "color-contrast");
    assert_eq!(
        checked["tolerated"],
        json!([{ "rule": "color-contrast", "why": "the colour is being changed" }])
    );
}

#[test]
fn a_failure_leaves_a_picture_the_words_of_the_page_and_the_steps() {
    let to = into("evidence");
    let failed = run(
        &to,
        vec![
            Test::new("nothing is booked", |page| {
                page.open("/")?;
                page.sees(&text("Nothing is booked"))
            }),
            Test::new("a visit is booked", |page| {
                page.open("/")?;
                page.evaluate("console.error('no such slot')")?;
                page.press(&button("Book"))?;
                page.sees(&text("Appointment booked"))
            }),
        ],
    );
    let folder = to
        .results
        .join("phone-375/schedule/a-visit-is-booked/attempt-1");
    assert_eq!(
        why(failed),
        format!(
            "1 of 2 tests failed. What they left behind is in {}",
            to.results.display()
        )
    );
    let steps = fs::read_to_string(folder.join("steps.txt")).unwrap();
    assert_eq!(
        steps,
        "- open /\n- press button \"Book\"\n- see text \"Appointment booked\"\n\nsee text \
         \"Appointment booked\": there is none. The page says: Book Nothing is booked.\n\nWhat else \
         went wrong:\n\nan error in the console: no such slot\n"
    );
    let words = fs::read_to_string(folder.join("page.txt")).unwrap();
    assert!(
        words.contains("A page\n\nBook\n\nNothing is booked."),
        "{words}"
    );
    let picture = fs::read(folder.join("picture.png")).unwrap();
    assert_eq!(picture[..4], *b"\x89PNG");

    let report = report(&to);
    let told = |place: &str| report.pointer(place).cloned().unwrap_or_default();
    assert_eq!(told("/tests/0/outcome"), "passed");
    assert_eq!(told("/tests/1/outcome"), "failed");
    assert_eq!(told("/tests/1/test"), "a visit is booked");
    let why = told("/tests/1/why/0");
    let why = why.as_str().unwrap();
    assert!(
        why.ends_with(&format!("is in {}", folder.display())),
        "{why}"
    );
    // Only what failed leaves something to look at.
    assert!(
        !to.results
            .join("phone-375/schedule/nothing-is-booked")
            .exists()
    );
}

#[test]
fn a_test_that_fails_once_may_be_tried_again_and_the_report_says_so() {
    let to = Run {
        attempts: 2,
        ..into("again")
    };
    let tried = Cell::new(0);
    let once = Test::new("it works now and then", |page| {
        tried.set(tried.get() + 1);
        page.open("/")?;
        match tried.get() {
            1 => page.sees(&button("Cancel")),
            _ => page.sees(&button("Book")),
        }
    });
    run(&to, vec![once]).unwrap();
    let report = report(&to);
    assert_eq!(tried.get(), 2);
    assert_eq!(report["tests"][0]["outcome"], "passed after a failure");
    assert_eq!(report["tests"][0]["why"].as_array().unwrap().len(), 1);
}

#[test]
fn what_an_earlier_run_left_is_removed_first() {
    let to = into("earlier");
    to.write("phone-375/old/picture.png", "old").unwrap();
    let opens = || vec![Test::new("it opens", |page| page.open("/"))];
    run(&to, opens()).unwrap();
    assert!(!to.results.join("phone-375/old").exists());
    // A folder that cannot be emptied would mix two runs.
    let in_a_file = Run {
        results: to.results.join("report.json"),
        ..into("no-folder")
    };
    let failure = run(&in_a_file, opens()).unwrap_err();
    assert!(
        failure
            .to_string()
            .starts_with("could not run: the folder "),
        "{failure}"
    );
}

#[test]
fn a_test_this_computer_cannot_do_neither_passes_nor_fails() {
    let to = into("not-here");
    let failure = Failure::NotHere("there is no voice here".to_owned());
    assert_eq!(failure.to_string(), "not tried: there is no voice here");
    let silent = Test::new("it speaks", move |_| Err(failure.clone()));
    run(&to, vec![silent]).unwrap();
    let report = report(&to);
    assert_eq!(report["tests"][0]["outcome"], "not tried");
    assert_eq!(report["tests"][0]["why"][0], "there is no voice here");
}

/// It is no excuse for what went wrong before that was known.
#[test]
fn a_test_this_computer_cannot_do_fails_for_what_went_wrong_on_the_page() {
    let to = into("not-here-and-wrong");
    let silent = Test::new("it speaks", |page| {
        page.evaluate("console.error('no such visit')")?;
        Err(Failure::NotHere("there is no voice here".to_owned()))
    });
    why(run(&to, vec![silent]));
    let report = report(&to);
    assert_eq!(report["tests"][0]["outcome"], "failed");
    let why = report["tests"][0]["why"][0].as_str().unwrap();
    assert!(
        why.starts_with("an error in the console: no such visit"),
        "{why}"
    );
}

#[test]
fn a_run_that_cannot_go_on_does_not_look_like_one_with_a_finding() {
    let to = into("stopped");
    let tests = vec![
        Test::new("the browser goes away", |_| {
            Err(Failure::CouldNotRun("the browser went away".to_owned()))
        }),
        Test::new("this one is never reached", |_| Ok(())),
    ];
    let failure = run(&to, tests).unwrap_err();
    assert_eq!(
        failure,
        Failure::CouldNotRun("the browser went away".to_owned())
    );
    assert_eq!(report(&to), json!({ "tests": [] }));
}

#[test]
fn what_is_private_does_not_get_into_a_folder_that_is_published() {
    let to = Run {
        private: vec![("COOKIE_KEY".to_owned(), "a-private-value".to_owned())],
        ..into("private")
    };
    to.write("app.log", "started").unwrap();
    to.keeps_what_is_private().unwrap();
    to.write("deep/down/app.log", "started with a-private-value")
        .unwrap();
    let why = why(to.keeps_what_is_private());
    assert!(
        why.ends_with(
            "deep/down/app.log holds the value of COOKIE_KEY, and the folder it is in is published"
        ),
        "{why}"
    );
    assert!(!why.contains("a-private-value"));
}

#[test]
fn a_page_that_has_crashed_leaves_the_reason_in_place_of_a_picture() {
    let to = into("crashed");
    let crashes = Test::new("a visit is booked", |page| {
        page.open("/")?;
        page.command("Page.crash", json!({})).map(drop)
    });
    let failed = why(run(&to, vec![crashes]));
    assert!(failed.starts_with("1 of 1 tests failed."), "{failed}");
    let folder = "phone-375/schedule/a-visit-is-booked/attempt-1";
    let left = |name: &str| fs::read_to_string(to.results.join(folder).join(name)).unwrap();
    assert_eq!(left("no-picture.txt"), "the page crashed");
    assert_eq!(
        left("page.txt"),
        "the page could not be read: the page crashed"
    );
}

#[test]
fn a_folder_for_the_results_that_cannot_be_used_is_said() {
    let to = into("no-folder");
    // Nobody can say that nothing private is in what cannot be read.
    let missing = to.keeps_what_is_private();
    fs::create_dir(&to.results).unwrap();
    symlink("/no/such/file", to.results.join("app.log")).unwrap();
    let unread = to.keeps_what_is_private();
    fs::remove_dir_all(&to.results).unwrap();
    fs::write(&to.results, "a file in its place").unwrap();
    let unwritten = to.write("app.log", "started");
    let expected = format!("the folder {} cannot be used: ", to.results.display());
    for went in [missing, unread, unwritten] {
        assert!(
            matches!(&went, Err(Failure::CouldNotRun(why)) if why.starts_with(&expected)),
            "{went:?}"
        );
    }
}
