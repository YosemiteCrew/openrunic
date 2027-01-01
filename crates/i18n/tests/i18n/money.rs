//! Amounts of money, which are always so many hundredths of a currency.

use openrunic_i18n::Language::{En, Es};

#[test]
fn an_amount_has_its_symbol_where_the_language_puts_it() {
    for (hundredths, currency, english, spanish) in [
        (0, "USD", "$0.00", "0,00\u{a0}$"),
        (5, "USD", "$0.05", "0,05\u{a0}$"),
        (123_450, "USD", "$1,234.50", "1234,50\u{a0}$"),
        (1_234_567, "EUR", "€12,345.67", "12.345,67\u{a0}€"),
        (150, "MXN", "$1.50", "1,50\u{a0}$"),
    ] {
        let written = [En, Es].map(|language| language.money(hundredths, currency));
        assert_eq!(written, [english, spanish]);
    }
}

/// openrunic counts every amount in hundredths. The yen has none, and the dinar of Kuwait has a
/// thousand parts.
#[test]
fn an_amount_has_as_many_decimals_as_its_currency() {
    for (hundredths, currency, english) in [
        (123_400, "JPY", "¥1,234"),
        (123_449, "JPY", "¥1,234"),
        (123_450, "JPY", "¥1,235"),
        (123_450, "KWD", "KWD\u{a0}1,234.500"),
        (123_450, "CLF", "CLF\u{a0}1,234.5000"),
        (99, "HUF", "Ft\u{a0}1"),
    ] {
        assert_eq!(En.money(hundredths, currency), english);
    }
}

#[test]
fn a_symbol_that_ends_in_a_letter_is_kept_apart_from_the_digits() {
    assert_eq!(En.money(1_200, "CHF"), "CHF\u{a0}12.00");
    assert_eq!(En.money(1_200, "SEK"), "kr\u{a0}12.00");
    assert_eq!(En.money(1_200, "XCG"), "Cg.\u{a0}12.00");
    assert_eq!(En.money(1_200, "GBP"), "£12.00");
    // There is a space already.
    assert_eq!(Es.money(1_200, "CHF"), "12,00\u{a0}CHF");
}

/// An amount without its currency could be anything, and a page that is not shown helps nobody. The
/// code must not run into the amount either: "US112.00" would be a hundred more.
#[test]
fn a_currency_nobody_knows_is_shown_as_it_is() {
    for code in ["QQQ", "US1", "US-"] {
        assert_eq!(En.money(1_200, code), format!("{code}\u{a0}12.00"));
        assert_eq!(Es.money(1_200, code), format!("12,00\u{a0}{code}"));
        assert_eq!(En.money_in_words(1_200, code), format!("12.00 {code}"));
    }
}

#[test]
fn the_code_of_a_currency_may_be_in_small_letters() {
    assert_eq!(En.money(1_200, "usd"), "$12.00");
    assert_eq!(En.money(1_200, "jpy"), "¥12");
    assert_eq!(En.money_in_words(1_200, "eur"), "12.00 euros");
}

/// A screen reader that says "dollar sign one thousand" helps nobody.
#[test]
fn an_amount_can_be_said_in_words() {
    for (hundredths, currency, english, spanish) in [
        (
            123_450,
            "USD",
            "1,234.50 US dollars",
            "1234,50 dólares estadounidenses",
        ),
        // With its two decimals even one dollar is not one in English. In Spanish it is.
        (100, "USD", "1.00 US dollars", "1,00 dólar estadounidense"),
        (100, "CLP", "1 Chilean peso", "1 peso chileno"),
        (200, "CLP", "2 Chilean pesos", "2 pesos chilenos"),
    ] {
        let words = [En, Es].map(|language| language.money_in_words(hundredths, currency));
        assert_eq!(words, [english, spanish]);
    }
}
