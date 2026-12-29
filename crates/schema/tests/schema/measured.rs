//! What is said beside a number, and whether it is within its limits.

use std::cmp::Ordering::{Equal, Greater, Less};

use openrunic_schema::{beside_limits, sign_beside, words_beside};

#[test]
fn words_count_when_they_say_something_else_than_the_number_and_its_unit() {
    for (words, unit, more) in [
        ("7.9", Some("mmol/L"), None),
        (" 7.90 ", Some("mmol/L"), None),
        ("7.9 mmol/L", Some("mmol/L"), None),
        ("7.9mmol/L", Some(" mmol/L"), None),
        ("mmol/L", Some("mmol/L"), None),
        ("", Some("mmol/L"), None),
        ("  ", None, None),
        ("7.9", None, None),
        ("7.9", Some(""), None),
        // The unit can stand there as a code, or the way people write it.
        ("7.9 mIU/L", Some("m[IU]/L"), None),
        ("7.9 m[IU]/L", Some("mIU/L"), None),
        ("7.9 x10^9/L", Some("10*9/L"), None),
        ("7.9 10*9/L", Some("x10^9/L"), None),
        ("<7.9 mmHg", Some("mm[Hg]"), Some("<7.9")),
        // These end in the digit that is the unit.
        ("7.9", Some("9"), None),
        ("<7.9", Some("9"), Some("<7.9")),
        ("7.9 1", Some("1"), None),
        // Another number, another unit and any word are something else.
        ("8", Some("mmol/L"), Some("8")),
        ("7.9 mg/dL", Some("mmol/L"), Some("7.9 mg/dL")),
        ("7.9 mmol/L", None, Some("7.9 mmol/L")),
        ("haemolysed", Some("mmol/L"), Some("haemolysed")),
        ("<7.9 mmol/L", Some("mmol/L"), Some("<7.9")),
        ("≥ 7.9 mmol/L", Some("mmol/L"), Some("≥ 7.9")),
        // These only end in the letters of the unit.
        ("7900 mL", Some("L"), Some("7900 mL")),
        ("seen 7.9 mmol/L", Some("mmol/L"), Some("seen 7.9 mmol/L")),
        ("haemolysis", Some("s"), Some("haemolysis")),
        ("< detection limit", Some("t"), Some("< detection limit")),
        (" > 7.9 ", None, Some("> 7.9")),
    ] {
        assert_eq!(words_beside(7.9, words, unit), more, "{words:?} {unit:?}");
    }
}

#[test]
fn a_sign_counts_when_it_stands_in_front_of_the_same_number() {
    for (words, sign) in [
        ("<20", Some("<")),
        (" < 20.0 ", Some("<")),
        ("<=20", Some("<=")),
        ("≤20", Some("<=")),
        (">=20", Some(">=")),
        ("≥ 20", Some(">=")),
        (">20", Some(">")),
        ("20", None),
        ("=20", None),
        ("<21", None),
        ("<20 mg/dL", None),
        ("<", None),
        ("haemolysed", None),
    ] {
        assert_eq!(sign_beside(20.0, words), sign, "{words:?}");
    }
}

/// Beside each number there is nothing, then a sign for less, at most, at least and more, and then other words. What comes
/// out is `<` for below, `=` for within, `>` for above and `?` where nobody can tell.
#[test]
fn a_value_is_compared_with_its_limits_by_all_that_it_can_be() {
    let (from, to, zero) = (Some(4.0), Some(6.0), Some(0.0));
    for (number, limits, places) in [
        // Between two limits a sign leaves one end open, and the value can be out of it there.
        (3.0, (from, to), "<<<??<"),
        (4.0, (from, to), "=<????"),
        (5.0, (from, to), "=?????"),
        (6.0, (from, to), "=???>?"),
        (7.0, (from, to), ">??>>>"),
        // With one limit whatever is on the right side of it is normal.
        (3.0, (from, None), "<<<??<"),
        (4.0, (from, None), "=<?==?"),
        (5.0, (from, None), "=??==?"),
        (5.0, (None, to), "===???"),
        (6.0, (None, to), "===?>?"),
        (7.0, (None, to), ">??>>>"),
        // Where normal begins at zero, a sign for less leaves no end open.
        (0.0, (zero, to), "=<=???"),
        (5.0, (zero, to), "===???"),
        (7.0, (zero, to), ">??>>>"),
        (5.0, (zero, None), "=====?"),
        // None at all can be what is normal, and less than five can be none.
        (5.0, (zero, zero), ">??>>>"),
        // What can be below zero can be far below it.
        (5.0, (Some(-2.0), to), "=?????"),
        // Without a limit there is nothing to compare with.
        (5.0, (None, None), "??????"),
    ] {
        let words = [
            String::new(),
            format!("<{number}"),
            format!("≤ {number} mmol/L"),
            format!(">={number}"),
            format!(">{number}"),
            "haemolysed".to_owned(),
        ];
        for (words, place) in words.iter().zip(places.chars()) {
            let expected = match place {
                '<' => Some(Less),
                '=' => Some(Equal),
                '>' => Some(Greater),
                _ => None,
            };
            let said = beside_limits(number, Some(words), Some("mmol/L"), limits);
            assert_eq!(said, expected, "{number} {words:?} {limits:?}");
        }
    }
}

#[test]
fn only_words_that_say_something_else_change_what_a_number_says() {
    for (words, expected) in [
        (None, Some(Equal)),
        (Some("5.0"), Some(Equal)),
        (Some("5 mmol/L"), Some(Equal)),
        // The two contradict each other.
        (Some("<2"), None),
        (Some("8"), None),
    ] {
        let limits = (Some(4.0), Some(6.0));
        let said = beside_limits(5.0, words, Some("mmol/L"), limits);
        assert_eq!(said, expected, "{words:?}");
    }
}
