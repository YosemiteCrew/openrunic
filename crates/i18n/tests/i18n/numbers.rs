//! Numbers that are read, numbers that are compared, and what is not a number.

use openrunic_i18n::{
    Language::{self, En, Es},
    Number, verbatim,
};

fn decimal(number: f64) -> Number {
    Number::try_from(number).unwrap()
}

#[test]
fn a_number_is_written_the_way_the_language_writes_it() {
    for (number, english, spanish) in [
        (0.0, "0", "0"),
        (7.4, "7.4", "7,4"),
        (999.0, "999", "999"),
        // Four digits are not grouped in Spanish.
        (1234.0, "1,234", "1234"),
        (1234.5, "1,234.5", "1234,5"),
        (12345.0, "12,345", "12.345"),
        (1_234_567.0, "1,234,567", "1.234.567"),
        (-1234.5, "-1,234.5", "-1234,5"),
        (
            1e21,
            "1,000,000,000,000,000,000,000",
            "1.000.000.000.000.000.000.000",
        ),
    ] {
        let written = [En, Es].map(|language| language.number(decimal(number)));
        assert_eq!(written, [english, spanish]);
    }
}

#[test]
fn every_kind_of_whole_number_can_be_written() {
    assert_eq!(En.number(u8::MAX), "255");
    assert_eq!(En.number(u16::MAX), "65,535");
    assert_eq!(En.number(u32::MAX), "4,294,967,295");
    assert_eq!(En.number(u64::MAX), "18,446,744,073,709,551,615");
    assert_eq!(En.number(vec![0; 1234].len()), "1,234");
    assert_eq!(En.number(i16::MIN), "-32,768");
    assert_eq!(En.number(i32::MIN), "-2,147,483,648");
    assert_eq!(En.number(i64::MIN), "-9,223,372,036,854,775,808");
}

/// A computer holds 1.0005 as something a little smaller, and nobody typed that.
#[test]
fn a_number_is_rounded_to_three_decimals_by_the_digits_it_is_written_with() {
    for (number, written) in [
        (1.0004, "1"),
        (1.0005, "1.001"),
        (2.0015, "2.002"),
        (0.0005, "0.001"),
        (0.000_499_999, "0"),
        (1.25, "1.25"),
        (1.300, "1.3"),
        (9.9995, "10"),
        (999.9995, "1,000"),
        (1999.9995, "2,000"),
        (-1.0005, "-1.001"),
    ] {
        assert_eq!(En.number(decimal(number)), written);
    }
}

/// A tablet of 0.0625 mg is not one of 0.063 mg, and a result of 0.0004 is not nought.
#[test]
fn what_was_measured_or_prescribed_keeps_every_decimal() {
    for (number, english, spanish) in [
        (0.0625, "0.0625", "0,0625"),
        (0.0004, "0.0004", "0,0004"),
        (0.000_001, "0.000001", "0,000001"),
        (-1_234.567_89, "-1,234.56789", "-1234,56789"),
        (75.0, "75", "75"),
    ] {
        let written = [En, Es].map(|language| language.exact_number(decimal(number)));
        assert_eq!(written, [english, spanish]);
    }
}

/// The number of a claim is read out, pasted and searched for. With a point in it, it would be
/// another.
#[test]
fn a_number_that_is_compared_stays_as_it_is_stored() {
    assert_eq!(
        [En, Es].map(|language| language.number(12_345)),
        ["12,345", "12.345"]
    );
    assert_eq!(verbatim(12_345), "12345");
    assert_eq!(verbatim(1234), "1234");
    assert_eq!(verbatim(decimal(7.40)), "7.4");
}

/// "NaN" in the middle of a sentence reads like a value.
#[test]
fn what_is_not_a_number_is_refused() {
    for (number, name) in [
        (f64::NAN, "NaN"),
        (f64::INFINITY, "inf"),
        (f64::NEG_INFINITY, "-inf"),
    ] {
        let refusal = Number::try_from(number).unwrap_err();
        assert_eq!(
            refusal.to_string(),
            format!("a number that people read cannot be {name}")
        );
    }
}

#[test]
fn the_language_decides_which_words_belong_to_a_number() {
    let word =
        |language: Language, number| language.plural(decimal(number), "allergy", "allergies");
    for language in [En, Es] {
        assert_eq!(word(language, 1.0), "allergy");
        for number in [0.0, 0.5, 1.5, 2.0, 21.0, 1.001] {
            assert_eq!(word(language, number), "allergies", "{number}");
        }
        // It is the number somebody reads that counts.
        assert_eq!(word(language, 1.0004), "allergy");
    }
}

#[test]
fn the_size_of_a_file_is_in_the_unit_that_makes_it_short() {
    for (bytes, english, spanish) in [
        (0, "0 bytes", "0 bytes"),
        (1, "1 byte", "1 byte"),
        (999, "999 bytes", "999 bytes"),
        (1_000, "1 kB", "1 kB"),
        (20_480, "20.5 kB", "20,5 kB"),
        (20_449, "20.4 kB", "20,4 kB"),
        (999_949, "999.9 kB", "999,9 kB"),
        // The unit is chosen before the number is rounded.
        (999_950, "1,000 kB", "1000 kB"),
        (1_000_000, "1 MB", "1 MB"),
        (1_250_000, "1.3 MB", "1,3 MB"),
        (999_999_999, "1,000 MB", "1000 MB"),
        (1_000_000_000, "1 GB", "1 GB"),
        (4_000_000_000_000, "4,000 GB", "4000 GB"),
    ] {
        assert_eq!(
            [En, Es].map(|language| language.file_size(bytes)),
            [english, spanish]
        );
    }
}
