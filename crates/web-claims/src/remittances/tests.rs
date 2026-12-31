use super::*;

#[test]
fn a_difference_has_a_word_for_each_direction() {
    let word = |cents| verdict(Language::En, cents).0;
    assert_eq!(word(-1), "Underpaid");
    assert_eq!(word(0), "Matched");
    assert_eq!(word(1), "Overpaid");
}

#[test]
fn a_part_is_said_in_a_hundred_and_of_nothing_it_is_nothing() {
    for (part, all, hundredths) in [
        (0, 0, 0),
        (2, 5, 40),
        (1, 3, 33),
        (2, 3, 67),
        (1, 200, 1),
        (5, 5, 100),
    ] {
        assert_eq!(percent(part, all), hundredths, "{part} of {all}");
    }
}
