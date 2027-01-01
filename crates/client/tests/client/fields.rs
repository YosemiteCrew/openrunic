use openrunic_client::fields::after_change;

#[test]
fn what_somebody_typed_and_did_not_send_stays() {
    assert_eq!(after_change(&"", "Paracetamol", None, ""), "Paracetamol");
    assert_eq!(
        after_change(&"", "Paracetamol", None, "Ibuprofen"),
        "Paracetamol"
    );
}

#[test]
fn a_field_nobody_touched_says_what_the_new_page_says() {
    assert_eq!(after_change(&"Room 1", "Room 1", None, "Room 2"), "Room 2");
}

#[test]
fn a_form_that_was_accepted_comes_back_empty() {
    assert_eq!(after_change(&"", "Call back", Some(&"Call back"), ""), "");
}

#[test]
fn a_form_that_was_refused_comes_back_as_it_was_sent() {
    assert_eq!(
        after_change(&"", "31/02/2026", Some(&"31/02/2026"), "31/02/2026"),
        "31/02/2026"
    );
}

#[test]
fn what_is_typed_while_the_form_is_on_its_way_stays() {
    assert_eq!(
        after_change(&"", "Call back at 5", Some(&"Call back"), ""),
        "Call back at 5"
    );
}

#[test]
fn a_tick_in_a_box_follows_the_same_rule() {
    assert!(after_change(&false, true, None, false));
    assert!(!after_change(&false, true, Some(&true), false));
    assert!(after_change(&false, false, None, true));
}
