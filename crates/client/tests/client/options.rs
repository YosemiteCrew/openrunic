use openrunic_client::options::Letters::{Apart, Together};
use openrunic_client::options::{Move, answering, closeness};

#[test]
fn everything_is_offered_before_anything_is_typed() {
    let entries = [
        ("Fee sheet", "", Together),
        ("Patients", "", Together),
        ("Reports", "", Apart),
    ];
    assert_eq!(answering(entries, ""), [0, 1, 2]);
    assert_eq!(answering(entries, "  "), [0, 1, 2]);
}

#[test]
fn the_closest_entry_comes_first() {
    let entries = [
        ("Assign a room", "", Apart),
        ("New patient", "register", Apart),
        ("Room list", "", Apart),
        ("Reports of today", "mail", Apart),
    ];
    assert_eq!(closeness("Room list", "", Apart, "room"), Some(0));
    assert_eq!(closeness("Assign a room", "", Apart, "room"), Some(1));
    assert_eq!(closeness("Bathroom", "", Apart, "room"), Some(2));
    assert_eq!(
        closeness("Reports of today", "mail", Apart, "room"),
        Some(3)
    );
    assert_eq!(closeness("New patient", "register", Apart, "room"), None);
    assert_eq!(answering(entries, "room"), [2, 0, 3]);
}

/// Enter chooses the first entry that answers, so a test that is not in a catalogue must not become another one.
#[test]
fn what_is_typed_has_to_be_the_beginning_of_a_word_in_an_entry() {
    let panel = "Basic metabolic panel";
    let words = "LAB-BMP, lab, bmp, electrolytes, sodium, potassium";
    for (typed, together, apart) in [
        ("basic", Some(0), Some(0)),
        ("PANEL", Some(1), Some(1)),
        ("bmp", Some(2), Some(2)),
        ("lab-b", Some(2), Some(2)),
        ("metabolic pan", Some(1), Some(1)),
        ("lab, bmp", Some(2), Some(2)),
        // These letters are in "panel" and in "electrolytes", and no word begins with them.
        ("nel", None, Some(2)),
        ("lyte", None, Some(2)),
        ("PSA", None, Some(3)),
        ("CRP", None, Some(3)),
        ("calcium", None, Some(3)),
        ("glucose", None, None),
    ] {
        let found = [Together, Apart].map(|letters| closeness(panel, words, letters, typed));
        assert_eq!(found, [together, apart], "{typed}");
    }
}

#[test]
fn letters_may_stand_apart_where_the_entry_says_so() {
    assert_eq!(closeness("Fee sheet", "", Apart, "fesh"), Some(3));
    assert_eq!(closeness("Fee sheet", "", Apart, "shef"), None);
    assert_eq!(closeness("Fee sheet", "", Apart, "feeee"), Some(3));
    assert_eq!(
        closeness("Fee sheet", "", Apart, "feeeee"),
        None,
        "every letter counts once"
    );
    let entries = [("Print", "", Together), ("Reports", "", Apart)];
    assert_eq!(answering(entries, "prt"), [1]);
}

#[test]
fn an_entry_is_found_by_its_other_words() {
    let found = closeness("Fee sheet", "charge superbill", Together, "super");
    assert_eq!(found, Some(2));
}

/// A short name is in the middle of many words. What begins with it is meant, also behind a hyphen or a comma.
#[test]
fn a_short_name_does_not_find_a_word_that_only_has_it_inside() {
    let scan = |typed| {
        let words = "IMG-CT-ABDO, imaging, ct, abdomen, contrast";
        closeness("CT abdomen with contrast", words, Together, typed)
    };
    assert_eq!(scan("AST"), None);
    assert_eq!(scan("contr"), Some(1));
    assert_eq!(scan("abdo"), Some(1));
    assert_eq!(scan("img"), Some(2));
    let found = ["lead", "2-lead"].map(|typed| closeness("ECG, 12-lead", "", Together, typed));
    assert_eq!(found, [Some(1), None]);
    // The first time it is inside of a word, and the second time it is one.
    let found = closeness("Bathroom beside room 4", "", Together, "room");
    assert_eq!(found, Some(1));
    assert_eq!(
        closeness("Übung", "große Übung", Together, "übung"),
        Some(0)
    );
    assert_eq!(closeness("Große Übung", "", Together, "bung"), None);
}

#[test]
fn it_does_not_matter_how_it_is_written() {
    assert_eq!(closeness("Fee sheet", "", Together, " FEE "), Some(0));
    assert_eq!(closeness("fee\u{a0}Sheet", "", Together, "she"), Some(1));
}

#[test]
fn entries_that_answer_equally_well_keep_their_order() {
    let entries = [
        ("Patient list", "", Together),
        ("Patient search", "", Together),
        ("Patient letters", "", Together),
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
