use openrunic_client::options::{Move, answering, closeness};

#[test]
fn everything_is_offered_before_anything_is_typed() {
    let entries = [("Fee sheet", ""), ("Patients", ""), ("Reports", "")];
    assert_eq!(answering(entries, ""), [0, 1, 2]);
    assert_eq!(answering(entries, "  "), [0, 1, 2]);
}

#[test]
fn the_closest_entry_comes_first() {
    let entries = [
        ("Assign a room", ""),
        ("New patient", "register"),
        ("Room list", ""),
        ("Reports of today", "mail"),
    ];
    assert_eq!(closeness("Room list", "", "room"), Some(0));
    assert_eq!(closeness("Assign a room", "", "room"), Some(1));
    assert_eq!(closeness("Bathroom", "", "room"), Some(2));
    assert_eq!(closeness("Reports of today", "mail", "room"), Some(3));
    assert_eq!(closeness("New patient", "register", "room"), None);
    assert_eq!(answering(entries, "room"), [2, 0, 3]);
}

#[test]
fn letters_in_the_right_order_are_enough() {
    assert_eq!(closeness("Fee sheet", "", "fesh"), Some(3));
    assert_eq!(closeness("Fee sheet", "", "shef"), None);
    assert_eq!(closeness("Fee sheet", "", "feeee"), Some(3));
    assert_eq!(
        closeness("Fee sheet", "", "feeeee"),
        None,
        "every letter counts once"
    );
}

#[test]
fn an_entry_is_found_by_its_other_words() {
    assert_eq!(closeness("Fee sheet", "charge superbill", "bill"), Some(2));
}

#[test]
fn it_does_not_matter_how_it_is_written() {
    assert_eq!(closeness("Fee sheet", "", " FEE "), Some(0));
    assert_eq!(closeness("fee\u{a0}Sheet", "", "she"), Some(1));
}

#[test]
fn entries_that_answer_equally_well_keep_their_order() {
    let entries = [
        ("Patient list", ""),
        ("Patient search", ""),
        ("Patient letters", ""),
    ];
    assert_eq!(answering(entries, "patient"), [0, 1, 2]);
}

#[test]
fn arrows_go_round_a_list() {
    assert_eq!(Move::Next.from(Some(0), 3), Some(1));
    assert_eq!(Move::Next.from(Some(2), 3), Some(0));
    assert_eq!(Move::Previous.from(Some(2), 3), Some(1));
    assert_eq!(Move::Previous.from(Some(0), 3), Some(2));
}

#[test]
fn home_and_end_jump() {
    assert_eq!(Move::First.from(Some(2), 3), Some(0));
    assert_eq!(Move::Last.from(Some(0), 3), Some(2));
}

#[test]
fn from_nowhere_an_arrow_leads_to_the_entry_it_reaches_first() {
    assert_eq!(Move::Next.from(None, 3), Some(0));
    assert_eq!(Move::Previous.from(None, 3), Some(2));
}

#[test]
fn an_empty_list_leads_nowhere() {
    for to in [Move::Next, Move::Previous, Move::First, Move::Last] {
        assert_eq!(to.from(None, 0), None);
    }
}

#[test]
fn a_place_behind_the_end_leads_back_to_the_beginning() {
    assert_eq!(Move::Next.from(Some(7), 3), Some(0));
}

#[test]
fn a_list_and_a_strip_have_keys_of_their_own() {
    let list = ["ArrowDown", "ArrowUp", "Home", "End"].map(Move::along_a_list);
    let strip = ["ArrowRight", "ArrowLeft", "Home", "End"].map(Move::along_a_strip);
    let every = [Move::Next, Move::Previous, Move::First, Move::Last].map(Some);
    assert_eq!(list, every);
    assert_eq!(strip, every);
    for key in ["ArrowLeft", "ArrowRight", "Tab", "Enter", "a"] {
        assert_eq!(Move::along_a_list(key), None, "{key}");
    }
    for key in ["ArrowDown", "ArrowUp", "Tab", "Enter", "a"] {
        assert_eq!(Move::along_a_strip(key), None, "{key}");
    }
}
