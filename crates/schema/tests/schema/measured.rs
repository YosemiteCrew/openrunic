//! What is said beside a number, and whether it is within its limits.

use std::cmp::Ordering::{Equal, Greater, Less};

use openrunic_schema::Measured;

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
        let measured = Measured {
            number: 7.9,
            words: Some(words),
            unit,
            code: None,
        };
        assert_eq!(measured.beside().as_deref(), more, "{words:?} {unit:?}");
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
        let measured = Measured {
            number: 20.0,
            words: Some(words),
            ..Measured::default()
        };
        assert_eq!(measured.sign(), sign, "{words:?}");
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
        // Zero is a limit like every other. An osmolal gap can be below it, and nobody has said what else can.
        (0.0, (zero, to), "=<????"),
        (5.0, (zero, to), "=?????"),
        (7.0, (zero, to), ">??>>>"),
        (5.0, (zero, None), "=??==?"),
        (5.0, (zero, zero), ">??>>>"),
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
            let measured = Measured {
                number,
                words: Some(words),
                unit: Some("mmol/L"),
                code: None,
            };
            assert_eq!(
                measured.place(limits),
                expected,
                "{number} {words:?} {limits:?}"
            );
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
        let measured = Measured {
            number: 5.0,
            words,
            unit: Some("mmol/L"),
            code: None,
        };
        let limits = (Some(4.0), Some(6.0));
        assert_eq!(measured.place(limits), expected, "{words:?}");
    }
}

/// A laboratory can send 500 and put it into the code alone that this is where its scale ends.
#[test]
fn a_code_can_say_that_a_number_is_where_the_scale_ends() {
    for (code, words, beside, sign) in [
        ("<", None, Some("<0.5"), Some("<")),
        (">", None, Some(">0.5"), Some(">")),
        ("> ", None, Some(">0.5"), Some(">")),
        // Words that say nothing else do not hide it,
        (">", Some("0.50 ng/L"), Some(">0.5"), Some(">")),
        (">", Some(" "), Some(">0.5"), Some(">")),
        // and those that do come first, because they say more.
        (">", Some("≥0.5"), Some("≥0.5"), Some(">=")),
        (">", Some("haemolysed"), Some("haemolysed"), None),
        ("<", Some("<=0.5"), Some("<=0.5"), Some("<=")),
        // When they say the opposite, neither counts as a sign.
        (">", Some("<0.5"), Some("<0.5"), None),
        ("<", Some("≥0.5"), Some("≥0.5"), None),
        // What is about the patient says nothing about the number.
        ("N", None, None, None),
        ("H", None, None, None),
        ("H>", None, None, None),
        ("LL", None, None, None),
        ("POS", None, None, None),
        ("U", None, None, None),
        ("QCF", None, None, None),
        ("", None, None, None),
    ] {
        let measured = Measured {
            number: 0.5,
            words,
            unit: Some("ng/L"),
            code: Some(code),
        };
        let said = (measured.beside(), measured.sign());
        assert_eq!((said.0.as_deref(), said.1), (beside, sign), "{measured:?}");
    }
}

#[test]
fn a_code_for_the_end_of_the_scale_counts_like_the_sign_in_words() {
    for (code, words, limits, expected) in [
        (">", None, (None, Some(500.0)), Some(Greater)),
        (">", None, (None, Some(600.0)), None),
        (">", None, (Some(400.0), None), Some(Equal)),
        ("<", None, (Some(500.0), None), Some(Less)),
        ("<", None, (Some(400.0), None), None),
        ("<", None, (None, Some(600.0)), Some(Equal)),
        ("<", None, (Some(0.0), Some(600.0)), None),
        (">", Some("haemolysed"), (None, Some(600.0)), None),
        // The laboratory has said both that it is less and that it is more.
        (">", Some("<500"), (None, Some(600.0)), None),
        ("<", Some(">500"), (Some(400.0), None), None),
        (">", Some("<500"), (None, Some(450.0)), Some(Greater)),
        ("N", None, (None, Some(600.0)), Some(Equal)),
        ("HU", None, (None, Some(600.0)), Some(Equal)),
    ] {
        let measured = Measured {
            number: 500.0,
            words,
            unit: Some("mg/dL"),
            code: Some(code),
        };
        assert_eq!(measured.place(limits), expected, "{measured:?} {limits:?}");
    }
}

#[test]
fn the_number_of_a_test_that_has_failed_is_never_within_its_limits() {
    for code in ["AC", "QCF", "TOX", " QCF"] {
        for (words, limits, expected) in [
            (None, (Some(400.0), Some(600.0)), None),
            (Some("<500"), (None, Some(600.0)), None),
            // One that is outside of them makes somebody look.
            (None, (Some(400.0), Some(450.0)), Some(Greater)),
            (None, (Some(550.0), None), Some(Less)),
            (None, (None, None), None),
        ] {
            let measured = Measured {
                number: 500.0,
                words,
                unit: Some("mg/dL"),
                code: Some(code),
            };
            assert_eq!(measured.place(limits), expected, "{measured:?} {limits:?}");
        }
    }
}
