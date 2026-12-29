use jiff::civil::date;

use super::Formats;
use crate::Language;
use crate::number::Number;

fn written(formats: &Formats, number: u64) -> String {
    formats.number(&Number::from(number).rounded(3))
}

/// Nobody has translated openrunic into Marathi yet. Whoever does it writes two files, and
/// nothing in here.
#[test]
fn a_language_may_have_its_own_digits_and_its_own_groups() {
    let marathi = Formats {
        digits: "\u{966}\u{967}\u{968}\u{969}\u{96a}\u{96b}\u{96c}\u{96d}\u{96e}\u{96f}",
        group_size: 2,
        ..Language::En.about().formats
    };
    assert_eq!(written(&marathi, 1_234_567), "१२,३४,५६७");
    assert_eq!(written(&marathi, 999), "९९९");
    let date = date(2026, 9, 3);
    assert_eq!(marathi.date("{day} {year}", date), "३ २०२६");
}

#[test]
fn a_language_may_write_its_numbers_in_groups_from_any_length_on() {
    let german = Formats {
        group: ".",
        ..Language::En.about().formats
    };
    assert_eq!(written(&german, 1_234), "1.234");
    let polish = Formats {
        group: "\u{a0}",
        grouped_from: 5,
        ..Language::En.about().formats
    };
    assert_eq!(written(&polish, 1_234), "1234");
    assert_eq!(written(&polish, 12_345), "12\u{a0}345");
}
