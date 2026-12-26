//! Which language a page is in: what somebody chose, and else what their browser asks for.
//!
//! `qaa` and `qab` are kept free for private use, so no language ever gets them, and `ZZ` is no
//! country. With those these tests stay true whatever openrunic is translated into.

use openrunic_i18n::{
    LANGUAGE_COOKIE,
    Language::{self, En, Es},
};

/// The language for somebody whose browser asks for Spanish and who has these cookies. A choice of
/// English shows, and so does a choice that did not count.
fn with_cookies(cookies: &str) -> Language {
    Language::for_request(Some(cookies), Some("es"))
}

/// The language for somebody who has chosen none.
fn asked_for(accept_language: &str) -> Language {
    Language::for_request(None, Some(accept_language))
}

#[test]
fn what_somebody_chose_counts_before_what_their_browser_asks_for() {
    assert_eq!(with_cookies("or_locale=en"), En);
    let browser = Some("en-ZZ,en;q=0.9");
    assert_eq!(Language::for_request(Some("or_locale=es"), browser), Es);
}

#[test]
fn the_choice_is_found_among_other_cookies() {
    for cookies in [
        "a=1; or_locale=en; b=2",
        " or_locale=en ; other=x",
        "a=1;or_locale=en",
    ] {
        assert_eq!(with_cookies(cookies), En, "{cookies}");
    }
}

/// The value ends up in an attribute of the page, and anybody can write anything into a cookie.
#[test]
fn a_choice_that_is_no_language_of_openrunic_does_not_count() {
    for value in ["qaa", "EN", "", "en-ZZ", "en=", "\"en\"", "en%00"] {
        assert_eq!(with_cookies(&format!("{LANGUAGE_COOKIE}={value}")), Es);
    }
    let quote = format!("{LANGUAGE_COOKIE}=en%22%20onload%3Dalert(1)");
    assert_eq!(with_cookies(&quote), Es);
    assert_eq!(with_cookies(LANGUAGE_COOKIE), Es);
}

#[test]
fn a_choice_is_read_when_it_is_written_with_percent_signs() {
    assert_eq!(with_cookies("or_locale=%65%6E"), En);
    assert_eq!(with_cookies("or_locale=e%6e"), En);
}

#[test]
fn a_choice_that_cannot_be_decoded_does_not_stop_the_page() {
    for value in ["%", "en%", "%6", "%zz", "%+5", "%FF"] {
        assert_eq!(with_cookies(&format!("or_locale={value}")), Es, "{value}");
    }
}

#[test]
fn a_cookie_with_a_similar_name_is_not_the_choice() {
    for name in ["not_or_locale", "or_locale2", "OR_LOCALE"] {
        assert_eq!(with_cookies(&format!("{name}=en")), Es, "{name}");
    }
}

#[test]
fn the_first_cookie_of_the_name_is_the_choice() {
    assert_eq!(with_cookies("or_locale=qaa; or_locale=en"), Es);
    assert_eq!(with_cookies("or_locale; or_locale=en"), Es);
    assert_eq!(with_cookies("or_locale=en; or_locale=es"), En);
}

#[test]
fn whoever_has_not_chosen_gets_what_their_browser_asks_for() {
    let browser = Some("es-ZZ,es;q=0.9,en;q=0.8");
    for cookies in [None, Some(""), Some("other=x; another=y")] {
        assert_eq!(Language::for_request(cookies, browser), Es);
    }
}

#[test]
fn the_weights_count_and_not_the_order() {
    assert_eq!(asked_for("en;q=0.8, es;q=0.9"), Es);
    assert_eq!(asked_for("es;q=0.2, en;q=0.9"), En);
    assert_eq!(asked_for("es ; q=0.2 , en ; q=0.9"), En);
    // Without a weight it is one.
    assert_eq!(asked_for("en;q=0.9, es"), Es);
    // Of two that weigh the same it is the first.
    assert_eq!(asked_for("qaa, es, en"), Es);
}

#[test]
fn a_region_gets_the_language_it_belongs_to() {
    assert_eq!(asked_for("es-ZZ"), Es);
    assert_eq!(asked_for("ES-zz"), Es);
    assert_eq!(asked_for("es-Latn-ZZ"), Es);
}

#[test]
fn a_weight_of_nought_is_a_refusal_and_no_weak_wish() {
    assert_eq!(asked_for("es;q=0"), En);
    let browser = Some("es;q=0.9, en;q=0");
    assert_eq!(Language::for_request(Some("or_locale=qaa"), browser), Es);
}

#[test]
fn whoever_takes_any_language_gets_the_one_openrunic_is_written_in() {
    assert_eq!(asked_for("*"), En);
    assert_eq!(asked_for("qaa, *;q=0.5, es;q=0.1"), En);
}

#[test]
fn without_a_wish_that_can_be_met_it_is_the_language_openrunic_is_written_in() {
    assert_eq!(Language::for_request(None, None), En);
    let browser = Some("qaa,qab;q=0.9");
    assert_eq!(Language::for_request(Some("other=x"), browser), En);
    assert_eq!(asked_for(""), En);
}

/// The header is read before anybody has signed in, so whatever is in it has to be harmless.
#[test]
fn a_header_that_no_browser_sends_does_no_harm() {
    assert_eq!(asked_for(";;;,,q=,;q=x"), En);
    // A weight that is no number is no wish, and something else behind a semicolon is no weight.
    assert_eq!(asked_for("es;q=1.2.3"), En);
    assert_eq!(asked_for("en;q=0.9, es;q=x"), Es);
    assert_eq!(asked_for("en;q=0.9, es;level=1;q=0.95"), Es);
}
