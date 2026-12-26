//! Asking a service something, and what comes back when it cannot answer.

use crate::server::{Server, reply};
#[cfg(unix)]
use crate::stand_in::{path_with, stand_in};
#[cfg(unix)]
use crate::support::xtask;
use openrunic_xtask::curl::{Answer, get, patience, persist};
use std::cell::Cell;
use std::iter;
use std::net::TcpListener;
use std::thread;
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(20);
/// Longer than any test runs, so that whatever waits for it is noticed.
const WEEK: Duration = Duration::from_secs(7 * 24 * 60 * 60);

fn answer(status: u16, body: &str) -> Answer {
    Answer {
        status,
        body: body.to_owned(),
    }
}

#[test]
fn the_status_and_the_body_come_back_as_they_were_sent() {
    let replies = [
        answer(200, "{\"a\": 1}"),
        answer(404, ""),
        answer(503, "two lines\nand no more\n"),
        answer(200, "größer 200"),
    ];
    for expected in replies {
        let sent = reply(expected.status, "", &expected.body);
        let server = Server::start(move |_| sent.clone());
        assert_eq!(get(&server.address, &[], LIMIT), Ok(expected));
    }
}

#[test]
fn what_is_to_be_sent_arrives_as_it_is() {
    let server = Server::start(|_| reply(200, "", ""));
    let url = format!("{}/a%20b?list=[1,2]&set={{x}}", server.address);
    let settings = [
        ("header", "x-odd: a \"quoted\" \\ word # and = more"),
        ("header", "authorization: Bearer made-up\n"),
    ];
    assert_eq!(get(&url, &settings, LIMIT), Ok(answer(200, "")));
    get(&url, &[("user", "made-up:")], LIMIT).unwrap();

    let [with_headers, with_user] = &server.asked()[..] else {
        panic!("{:?}", server.asked());
    };
    assert!(with_headers.starts_with("GET /a%20b?list=[1,2]&set={x} HTTP/1.1\n"));
    assert!(with_headers.contains("\nx-odd: a \"quoted\" \\ word # and = more\n"));
    assert!(with_headers.contains("\nauthorization: Bearer made-up\n"));
    // `made-up:` in Base64.
    assert!(with_user.contains("\nAuthorization: Basic bWFkZS11cDo=\n"));
}

#[test]
fn a_line_break_does_not_become_a_setting_of_its_own() {
    for value in ["made-up\noutput = \"taken\"", "made-up\r\nx: y", "a\0b"] {
        assert_eq!(
            get("http://127.0.0.1:1", &[("header", value)], LIMIT),
            Err("the header to send has a control character in it".into())
        );
    }
}

#[test]
fn a_redirect_is_followed_and_the_token_stays_behind() {
    let second = Server::start(|_| reply(200, "", "here"));
    let moved = reply(302, &format!("Location: {}/new", second.address), "");
    let first = Server::start(move |_| moved.clone());
    let settings = [("header", "authorization: Bearer made-up")];
    assert_eq!(
        get(&first.address, &settings, LIMIT),
        Ok(answer(200, "here"))
    );
    assert!(first.asked()[0].contains("Bearer made-up"));
    assert!(second.asked()[0].starts_with("GET /new "));
    assert!(!second.asked()[0].contains("made-up"));
}

#[test]
fn no_answer_is_told_from_a_bad_one() {
    let slow = Server::start(|_| {
        thread::sleep(Duration::from_secs(5));
        reply(200, "", "too late")
    });
    let why = get(&slow.address, &[], Duration::from_millis(300)).unwrap_err();
    assert!(why.contains("timed out"), "{why}");

    let hangs_up = Server::start(|_| String::new());
    let why = get(&hangs_up.address, &[], LIMIT).unwrap_err();
    assert!(why.contains("Empty reply"), "{why}");

    let nobody = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", nobody.local_addr().unwrap());
    drop(nobody);
    let why = get(&address, &[], LIMIT).unwrap_err();
    assert!(why.contains("connect"), "{why}");
}

#[test]
fn a_file_is_no_service() {
    let here = concat!("file://", env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
    assert!(get(here, &[], LIMIT).unwrap_err().contains("rotocol"));
}

/// What that program printed is not repeated, because there may be a token in it.
#[cfg(unix)]
#[test]
fn a_program_that_is_only_called_curl_has_asked_nobody() {
    let curl = stand_in("curl", "cat");
    let ran = xtask(
        curl.path(),
        &["aikido-coverage", "o/r", "abc"],
        &[("PATH", &path_with(&curl)), ("GITHUB_TOKEN", "made-up")],
    );
    assert_eq!(ran.code, Some(2));
    assert!(ran.err.ends_with(": curl gave no status\n"), "{}", ran.err);
    assert!(!ran.err.contains("made-up"), "{}", ran.err);
}

#[test]
fn a_question_is_repeated_until_it_is_settled_or_the_attempts_run_out() {
    let ask = |answers: &[Result<Answer, String>], attempts| {
        let asked = Cell::new(0);
        let last = persist(
            attempts,
            Duration::ZERO,
            |answer| answer.status == 200,
            || {
                asked.set(asked.get() + 1);
                answers[asked.get() - 1].clone()
            },
        );
        (asked.get(), last)
    };
    let good = Ok(answer(200, ""));
    let bad = Ok(answer(503, ""));
    let none = Err("nobody there".to_owned());
    let all = [bad.clone(), none.clone(), good.clone()];
    assert_eq!(ask(&all[2..], 3), (1, good.clone()));
    assert_eq!(ask(&all, 3), (3, good));
    assert_eq!(ask(&all, 2), (2, none));
    assert_eq!(ask(&all, 1), (1, bad));
}

#[test]
fn there_is_a_pause_between_two_attempts_and_none_after_the_last() {
    let pause = Duration::from_millis(30);
    let started = Instant::now();
    let _ = persist(3, pause, |_| false, || Err(String::new()));
    assert!(started.elapsed() >= pause * 2);

    let none = Err("nobody there".to_owned());
    assert_eq!(persist(1, WEEK, |_| false, || none.clone()), none);
    let good = Ok(answer(200, ""));
    assert_eq!(persist(3, WEEK, |_| true, || good.clone()), good);
}

#[test]
fn another_look_waits_first_and_there_is_none_when_the_time_is_up() {
    let interval = Duration::from_millis(30);
    let started = Instant::now();
    let mut look_again = patience(interval, WEEK);
    assert!(look_again() && look_again());
    assert!(started.elapsed() >= interval * 2);

    assert!(!patience(WEEK, Duration::ZERO)());

    // Each look takes at least the interval, so there is no time for a fourth.
    let mut look_again = patience(interval, interval * 3);
    assert!(iter::from_fn(|| look_again().then_some(())).count() <= 3);
}
