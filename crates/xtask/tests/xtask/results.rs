//! How the jobs of a workflow may have ended for the one that stands for all of them.

use crate::support::{Ran, Repository, xtask};

/// What GitHub knows about these jobs, as `toJSON(needs)` writes it.
fn needs(jobs: &[(&str, &str)]) -> String {
    let job = |(job, result): &(&str, &str)| {
        format!("  \"{job}\": {{\n    \"result\": \"{result}\",\n    \"outputs\": {{}}\n  }}")
    };
    let jobs: Vec<_> = jobs.iter().map(job).collect();
    format!("{{\n{}\n}}", jobs.join(",\n"))
}

/// Runs the task when that is what GitHub says, and these jobs may be left out.
fn results(said: &str, may_be_left_out: &[&str]) -> Ran {
    let named = may_be_left_out
        .iter()
        .flat_map(|job| ["--may-be-left-out", job]);
    let arguments: Vec<_> = ["results"].into_iter().chain(named).collect();
    xtask(Repository::new().path(), &arguments, &[("RESULTS", said)])
}

/// What comes of it when it could not look.
fn could_not_run(why: &str) -> Ran {
    Ran {
        code: Some(2),
        out: String::new(),
        err: format!("results could not run: {why}\n"),
    }
}

#[test]
fn it_says_how_every_job_ended() {
    let said = needs(&[
        ("test", "success"),
        ("browser", "success"),
        ("publish", "skipped"),
    ]);
    let out = "test: success\nbrowser: success\npublish: skipped\n\
               Every job of this run has succeeded or may be left out.\n";
    assert_eq!(
        results(&said, &["publish"]),
        Ran {
            code: Some(0),
            out: out.to_owned(),
            err: String::new(),
        }
    );
}

/// GitHub has three words for a job that did not succeed. Whatever it thinks of next is no success either.
#[test]
fn nothing_counts_but_a_success() {
    for result in ["failure", "cancelled", "skipped", "something new"] {
        let said = needs(&[
            ("test", "success"),
            ("lint", result),
            ("browser", "success"),
        ]);
        assert_eq!(
            results(&said, &["test", "browser"]),
            Ran {
                code: Some(1),
                out: "test: success\nbrowser: success\n\
                      ::error::Not every job of this run has succeeded.\n"
                    .to_owned(),
                err: format!("lint: {result}\n"),
            }
        );
    }
}

#[test]
fn a_job_that_may_be_left_out_has_to_succeed_when_it_was_run() {
    for (result, code) in [
        ("skipped", 0),
        ("success", 0),
        ("failure", 1),
        ("cancelled", 1),
    ] {
        let ran = results(
            &needs(&[("test", "success"), ("publish", result)]),
            &["publish"],
        );
        assert_eq!(ran.code, Some(code), "{result}: {ran:?}");
    }
}

/// A job that is added later is not let off because its name begins like that of one that may be left out.
#[test]
fn only_the_jobs_that_are_named_may_be_left_out() {
    let jobs = ["sonar-scan", "sonar-bar", "sonar-scan-2", "sonar"].map(|job| (job, "skipped"));
    let ran = results(&needs(&jobs), &["sonar-scan", "sonar-bar"]);
    assert_eq!(ran.code, Some(1));
    assert_eq!(ran.err, "sonar-scan-2: skipped\nsonar: skipped\n");
}

/// Otherwise nobody would hear of a wrong name before that job is left out for the first time.
#[test]
fn a_job_that_is_named_has_to_be_one_that_this_one_waits_for() {
    let said = needs(&[("test", "success"), ("publish", "success")]);
    let why = "publish-it may be left out, and this job does not wait for one of that name.";
    assert_eq!(
        results(&said, &["publish", "publish-it"]),
        could_not_run(why)
    );
}

#[test]
fn results_without_a_job_in_them_are_no_success() {
    let why = "RESULTS has no job in it, so nothing has succeeded.";
    assert_eq!(results("{}", &[]), could_not_run(why));
    assert_eq!(results("", &[]), could_not_run("RESULTS is not set."));
    for said in ["null", "[]", "\"success\"", "{ \"test\": "] {
        let ran = results(said, &[]);
        assert_eq!(ran.code, Some(2), "{said}: {ran:?}");
        assert!(
            ran.err.starts_with("results could not run: RESULTS: "),
            "{ran:?}"
        );
    }
}

#[test]
fn a_job_that_nothing_is_known_about_has_not_succeeded() {
    for about in ["{}", "null", "\"success\"", "{ \"result\": true }"] {
        let ran = results(&format!("{{ \"test\": {about} }}"), &["test"]);
        assert_eq!(ran.code, Some(1), "{about}: {ran:?}");
        assert_eq!(ran.err, "test: GitHub does not say how it ended\n");
    }
}

#[test]
fn it_takes_nothing_but_jobs_that_may_be_left_out() {
    let said = needs(&[("publish", "success")]);
    let why = "it takes --may-be-left-out <job>, once for each, and nothing else.";
    for arguments in [
        &["results", "publish"][..],
        &["results", "--may-be-left-out"],
        &["results", "--may-be-left-out", "publish", "publish"],
        &["results", "--may-fail", "publish"],
    ] {
        let ran = xtask(Repository::new().path(), arguments, &[("RESULTS", &said)]);
        assert_eq!(ran, could_not_run(why), "{arguments:?}");
    }
}
