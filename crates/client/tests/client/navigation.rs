use openrunic_client::navigation::{
    Address, Fate, History, Reason, is_page, is_same_page, takes_form, takes_link, with_query,
};

const HERE: &str = "https://clinic.example.org/patients?page=2";

#[test]
fn an_address_is_taken_apart() {
    assert_eq!(
        Address::read("https://clinic.example.org:3000/patients?page=2#results"),
        Some(Address {
            origin: "https://clinic.example.org:3000",
            page: "/patients?page=2",
            place: Some("results"),
        })
    );
    assert_eq!(
        Address::read("https://a.example/?x=/y").unwrap().path(),
        "/"
    );
    assert_eq!(
        Address::read("https://a.example/#").unwrap().place,
        Some("")
    );
    assert_eq!(Address::read("https://a.example").unwrap().page, "");
}

#[test]
fn an_address_that_leads_to_no_server_is_none() {
    for address in [
        "mailto:desk@example.org",
        "tel:+15550100",
        "about:blank",
        "",
        "#://",
    ] {
        assert_eq!(Address::read(address), None, "{address}");
    }
}

#[test]
fn a_link_to_another_page_of_ours_is_taken() {
    assert!(takes_link(
        HERE,
        "https://clinic.example.org/patients/1",
        ""
    ));
    assert!(takes_link(
        HERE,
        "https://clinic.example.org/patients/1#notes",
        "_self"
    ));
    assert!(takes_link(HERE, HERE, ""), "the same page again");
}

#[test]
fn a_link_that_leaves_us_is_left_to_the_browser() {
    for to in [
        "https://example.com/patients",
        "http://clinic.example.org/patients",
        "https://clinic.example.org:3001/patients",
        "https://clinic.example.org.example.com/patients",
        "mailto:desk@example.org",
    ] {
        assert!(!takes_link(HERE, to, ""), "{to}");
    }
}

#[test]
fn another_window_and_a_place_on_this_page_are_left_to_the_browser() {
    assert!(!takes_link(
        HERE,
        "https://clinic.example.org/patients/1",
        "_blank"
    ));
    assert!(!takes_link(
        HERE,
        "https://clinic.example.org/patients?page=2#main",
        ""
    ));
    assert!(!takes_link(
        HERE,
        "https://clinic.example.org/patients?page=2#",
        ""
    ));
}

#[test]
fn a_form_of_ours_is_taken() {
    assert!(takes_form(
        HERE,
        "https://clinic.example.org/patients",
        "",
        "post"
    ));
    assert!(takes_form(
        HERE,
        "https://clinic.example.org/patients?page=2#x",
        "",
        "get"
    ));
}

#[test]
fn a_form_that_leaves_us_or_closes_a_dialog_is_left_to_the_browser() {
    assert!(!takes_form(
        HERE,
        "https://example.com/patients",
        "",
        "post"
    ));
    assert!(!takes_form(
        HERE,
        "https://clinic.example.org/export",
        "report",
        "get"
    ));
    assert!(!takes_form(
        HERE,
        "https://clinic.example.org/patients",
        "",
        "Dialog"
    ));
    assert!(!takes_form(HERE, "mailto:desk@example.org", "", "post"));
}

#[test]
fn the_fields_of_a_form_take_the_place_of_the_query() {
    assert_eq!(
        with_query("/patients?page=2#top", "name=a"),
        "/patients?name=a"
    );
    assert_eq!(with_query("/patients", "name=a"), "/patients?name=a");
    assert_eq!(with_query("/patients?page=2", ""), "/patients");
}

#[test]
fn only_html_is_a_page() {
    assert!(is_page("text/html"));
    assert!(is_page("Text/HTML; charset=utf-8"));
    for kind in [
        "application/pdf",
        "text/csv",
        "application/json",
        "",
        "text/html5",
    ] {
        assert!(!is_page(kind), "{kind}");
    }
}

#[test]
fn a_link_adds_an_address_and_the_same_link_again_does_not() {
    assert_eq!(Reason::Followed.history("/a", "/b", false), History::Push);
    assert_eq!(
        Reason::Followed.history("/a", "/a", false),
        History::Replace
    );
}

#[test]
fn a_form_leads_to_the_page_it_is_redirected_to() {
    assert_eq!(Reason::Sent.history("/a", "/b", true), History::Push);
    assert_eq!(Reason::Sent.history("/a", "/a", true), History::Replace);
}

#[test]
fn a_form_that_comes_back_with_mistakes_keeps_the_address() {
    assert_eq!(
        Reason::Sent.history("/patients/new", "/patients", false),
        History::Keep
    );
}

#[test]
fn tabs_and_typing_never_fill_the_back_button() {
    for reason in [Reason::Tab, Reason::Typing, Reason::History] {
        assert_eq!(reason.history("/a?q=1", "/a?q=2", false), History::Replace);
    }
    for reason in [Reason::Checking, Reason::Unasked] {
        assert_eq!(reason.history("/a", "/b", true), History::Keep);
    }
}

#[test]
fn a_switch_that_was_sent_leads_to_its_page_and_never_to_where_it_was_sent() {
    let history = |redirected| Reason::Switched.history("/tasks?q=1", "/tasks/3/done", redirected);
    assert_eq!(history(true), History::Replace);
    assert_eq!(history(false), History::Keep);
}

#[test]
fn only_what_somebody_waits_for_is_said() {
    for reason in [Reason::Followed, Reason::Sent, Reason::Tab, Reason::History] {
        assert!(reason.is_awaited(), "{reason:?}");
    }
    for reason in [
        Reason::Switched,
        Reason::Typing,
        Reason::Checking,
        Reason::Unasked,
    ] {
        assert!(!reason.is_awaited(), "{reason:?}");
    }
}

#[test]
fn a_page_only_takes_the_focus_from_somebody_who_went_there() {
    for reason in [Reason::Followed, Reason::Sent] {
        assert!(reason.takes_focus(), "{reason:?}");
    }
    for reason in [
        Reason::Tab,
        Reason::Switched,
        Reason::Typing,
        Reason::Checking,
        Reason::History,
        Reason::Unasked,
    ] {
        assert!(!reason.takes_focus(), "{reason:?}");
    }
}

const SIGN_IN: &str = "https://clinic.example.org/sign-in?next=%2Fpatients";

#[test]
fn whoever_is_signed_out_meanwhile_is_led_to_where_the_server_sends_them() {
    for reason in [Reason::Typing, Reason::Checking, Reason::Unasked] {
        for fits in [true, false] {
            let fate = reason.fate(HERE, SIGN_IN, 200, fits);
            assert_eq!(fate, Fate::Followed, "{reason:?}");
        }
    }
}

#[test]
fn a_page_without_the_form_does_not_take_the_place_of_what_somebody_is_typing() {
    for reason in [Reason::Typing, Reason::Checking] {
        assert_eq!(reason.fate(HERE, HERE, 503, false), Fate::Dropped);
        assert_eq!(reason.fate(HERE, HERE, 422, true), Fate::Shown);
    }
}

#[test]
fn a_page_that_says_that_the_session_is_over_takes_the_place_of_what_somebody_is_typing() {
    for reason in [Reason::Typing, Reason::Checking] {
        assert_eq!(reason.fate(HERE, HERE, 401, false), Fate::Shown);
        assert_eq!(reason.fate(HERE, HERE, 403, false), Fate::Dropped);
    }
}

#[test]
fn a_board_that_renews_itself_keeps_what_it_has_when_the_server_cannot_answer() {
    assert_eq!(Reason::Unasked.fate(HERE, HERE, 500, true), Fate::Dropped);
    assert_eq!(Reason::Unasked.fate(HERE, HERE, 499, true), Fate::Shown);
    assert_eq!(Reason::Unasked.fate(HERE, HERE, 200, true), Fate::Shown);
}

#[test]
fn whatever_somebody_waits_for_is_shown() {
    for reason in [
        Reason::Followed,
        Reason::Sent,
        Reason::Tab,
        Reason::Switched,
        Reason::History,
    ] {
        assert_eq!(reason.fate(HERE, SIGN_IN, 500, false), Fate::Shown);
    }
}

#[test]
fn another_page_starts_at_its_top_and_the_same_one_stays_where_it_is() {
    let dialog = "https://clinic.example.org/patients?page=2&dialog=new";
    let other = "https://clinic.example.org/reports";
    assert!(!Reason::Followed.starts_at_top(HERE, dialog));
    assert!(Reason::Followed.starts_at_top(HERE, other));
    assert!(!Reason::Unasked.starts_at_top(HERE, other));
}

#[test]
fn the_same_page_is_the_same_path() {
    assert!(is_same_page(HERE, "https://clinic.example.org/patients#x"));
    assert!(!is_same_page(HERE, "https://clinic.example.org/patients/1"));
    assert!(!is_same_page(HERE, "about:blank"));
}
