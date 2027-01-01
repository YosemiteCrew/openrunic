use openrunic_client::text::{cut, length, split, trimmed};

#[test]
fn white_space_is_what_a_browser_calls_white_space() {
    assert_eq!(
        trimmed("\u{feff} \n\u{a0}chest pain\u{3000}\t"),
        "chest pain"
    );
    assert_eq!(trimmed("\u{85}chest pain"), "\u{85}chest pain");
}

#[test]
fn a_length_counts_as_maxlength_counts() {
    assert_eq!(length(""), 0);
    assert_eq!(length("né"), 2);
    assert_eq!(length("🩺"), 2);
}

#[test]
fn a_text_is_split_where_the_caret_stands() {
    assert_eq!(split("a🩺b", 0), ("", "a🩺b"));
    assert_eq!(split("a🩺b", 1), ("a", "🩺b"));
    assert_eq!(split("a🩺b", 3), ("a🩺", "b"));
    assert_eq!(split("a🩺b", 9), ("a🩺b", ""));
}

#[test]
fn a_caret_inside_a_character_splits_behind_it() {
    assert_eq!(split("a🩺b", 2), ("a🩺", "b"));
}

#[test]
fn a_text_is_cut_to_what_a_field_takes() {
    assert_eq!(cut("fever", 3), "fev");
    assert_eq!(cut("fever", 5), "fever");
    assert_eq!(cut("fever", 0), "");
}

#[test]
fn no_character_is_cut_in_half() {
    assert_eq!(cut("a🩺b", 2), "a");
    assert_eq!(cut("a🩺b", 3), "a🩺");
}
