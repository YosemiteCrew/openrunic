use openrunic_client::idle::{Presence, Sign};

const MINUTE: f64 = 60_000.0;

fn a_quarter_of_an_hour() -> Presence {
    Presence::new(900.0, 0.0)
}

#[test]
fn the_time_is_over_after_so_many_seconds_without_a_sign() {
    let mut presence = a_quarter_of_an_hour();
    assert_eq!(presence.remaining(0.0), 15.0 * MINUTE);
    assert_eq!(presence.remaining(14.0 * MINUTE), MINUTE);
    assert_eq!(presence.remaining(15.0 * MINUTE), 0.0);
    assert!(presence.remaining(20.0 * MINUTE) < 0.0);
}

#[test]
fn a_sign_the_server_is_told_of_starts_the_time_again() {
    let mut presence = a_quarter_of_an_hour();
    assert_eq!(presence.sign(14.0 * MINUTE), Sign::Tell);
    assert_eq!(presence.remaining(20.0 * MINUTE), 9.0 * MINUTE);
}

#[test]
fn the_screen_is_not_there_longer_than_the_session_on_the_server() {
    let mut presence = a_quarter_of_an_hour();
    assert_eq!(presence.sign(59_999.0), Sign::Known);
    assert_eq!(
        presence.remaining(15.0 * MINUTE),
        0.0,
        "the server has not heard of that key, and counts from before it"
    );
}

#[test]
fn the_server_is_told_at_most_once_a_minute() {
    let mut presence = a_quarter_of_an_hour();
    assert_eq!(presence.sign(1_000.0), Sign::Known);
    assert_eq!(presence.sign(59_999.0), Sign::Known);
    assert_eq!(presence.sign(MINUTE), Sign::Tell);
    assert_eq!(presence.sign(MINUTE + 1.0), Sign::Known);
    assert_eq!(presence.sign(2.0 * MINUTE), Sign::Tell);
}

#[test]
fn under_a_short_limit_somebody_at_work_is_still_in_time() {
    let mut presence = Presence::new(30.0, 0.0);
    assert_eq!(presence.sign(14_999.0), Sign::Known);
    assert_eq!(presence.sign(15_000.0), Sign::Tell);
    assert_eq!(presence.remaining(20_000.0), 25_000.0);
}

#[test]
fn a_page_somebody_asked_for_tells_the_server_and_starts_the_time_again() {
    let mut presence = a_quarter_of_an_hour();
    presence.told(10.0 * MINUTE);
    assert_eq!(presence.remaining(15.0 * MINUTE), 10.0 * MINUTE);
    assert_eq!(presence.sign(11.0 * MINUTE - 1.0), Sign::Known);
    assert_eq!(presence.sign(11.0 * MINUTE), Sign::Tell);
}

#[test]
fn a_key_that_comes_after_the_time_was_over_is_too_late() {
    let mut presence = a_quarter_of_an_hour();
    assert_eq!(presence.sign(15.0 * MINUTE), Sign::TooLate);
    assert_eq!(
        presence.sign(15.0 * MINUTE + 1.0),
        Sign::TooLate,
        "and stays too late"
    );
}

#[test]
fn a_clock_that_is_put_back_starts_the_time_again_and_adds_nothing() {
    let mut presence = Presence::new(900.0, 60.0 * MINUTE);
    assert_eq!(presence.remaining(10.0 * MINUTE), 15.0 * MINUTE);
    assert_eq!(presence.remaining(24.0 * MINUTE), MINUTE);
    assert_eq!(presence.sign(25.0 * MINUTE), Sign::TooLate);
}

#[test]
fn the_server_is_asked_at_most_once_in_a_few_seconds_when_somebody_comes_back() {
    let mut presence = a_quarter_of_an_hour();
    assert!(!presence.has_to_ask(2_999.0), "it was asked for the page");
    assert!(presence.has_to_ask(3_000.0));
    assert!(!presence.has_to_ask(3_000.0));
    assert!(!presence.has_to_ask(5_999.0));
    assert!(presence.has_to_ask(6_000.0));
    // How long ago that was is not known after the clock was put back.
    assert!(presence.has_to_ask(1_000.0));
    assert!(!presence.has_to_ask(1_001.0));
}

#[test]
fn coming_back_to_a_page_is_no_sign_of_somebody() {
    let mut presence = a_quarter_of_an_hour();
    assert!(presence.has_to_ask(14.0 * MINUTE));
    assert_eq!(presence.remaining(14.0 * MINUTE), MINUTE);
    assert_eq!(presence.sign(14.0 * MINUTE), Sign::Tell);
}

#[test]
fn a_session_that_is_over_ends_however_much_somebody_does() {
    let mut presence = a_quarter_of_an_hour();
    presence.ends_in(600.0, 0.0);
    assert_eq!(presence.sign(9.0 * MINUTE), Sign::Tell);
    assert!(!presence.has_ended(9.0 * MINUTE));
    assert_eq!(presence.remaining(9.0 * MINUTE), MINUTE);
    assert_eq!(presence.sign(10.0 * MINUTE), Sign::TooLate);
    assert!(presence.has_ended(10.0 * MINUTE));
}

#[test]
fn an_empty_room_is_told_from_a_session_that_is_over() {
    let mut presence = a_quarter_of_an_hour();
    presence.ends_in(3600.0, 0.0);
    assert_eq!(presence.remaining(15.0 * MINUTE), 0.0);
    assert!(!presence.has_ended(15.0 * MINUTE));
}
