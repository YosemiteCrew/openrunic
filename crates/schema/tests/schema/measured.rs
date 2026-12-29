//! What is said beside a number.

use openrunic_schema::words_beside;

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
