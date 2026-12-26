//! Numbers as openrunic keeps them, before any language writes them.

use std::error::Error;
use std::fmt;

/// A number, as its digits.
///
/// Every whole number can be one. A decimal can be one unless it is infinite or not a number at
/// all, because on a page that would read like a value: `Number::try_from(7.4)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Number(String);

/// The digits of a number that has been rounded.
pub(crate) struct Digits {
    pub is_negative: bool,
    /// Before the decimal point: at least one digit.
    pub whole: String,
    /// After it: nothing for a whole number.
    pub decimals: String,
}

impl Number {
    /// So many units, each of them so many parts: 1234 hundredths are 12.34.
    ///
    /// The parts are counted in tens, and `places` is how many tens: 2 for hundredths.
    pub(crate) fn of_parts(parts: u64, places: usize) -> Self {
        let digits = format!("{parts:0>width$}", width = places + 1);
        let (whole, decimals) = digits.split_at(digits.len() - places);
        Self(format!("{whole}.{decimals}"))
    }

    /// The number with at most so many decimals, and without noughts at the end.
    ///
    /// A half goes away from nought. It is the number as it is written that is rounded, digit by
    /// digit: 1.0005 is a little less than that in a computer, and rounding what the computer holds
    /// would show somebody 1 where they typed something that rounds to 1.001.
    pub(crate) fn rounded(&self, places: usize) -> Digits {
        let (is_negative, digits) = match self.0.strip_prefix('-') {
            Some(digits) => (true, digits),
            None => (false, self.0.as_str()),
        };
        let (whole, decimals) = digits.split_once('.').unwrap_or((digits, ""));
        let (kept, dropped) = decimals.split_at_checked(places).unwrap_or((decimals, ""));
        let mut digits = format!("{whole}{kept}");
        if dropped.starts_with(|first| first >= '5') {
            digits = next(&digits);
        }
        let (whole, decimals) = digits.split_at(digits.len() - kept.len());
        Digits {
            is_negative,
            whole: whole.to_owned(),
            decimals: decimals.trim_end_matches('0').to_owned(),
        }
    }
}

/// The digits of the next number: 130 after 129, 1000 after 999.
fn next(digits: &str) -> String {
    let others = digits.trim_end_matches('9');
    let noughts = "0".repeat(digits.len() - others.len());
    let mut others = others.chars();
    let last = others
        .next_back()
        .and_then(|digit| digit.to_digit(10))
        .unwrap_or(0);
    format!("{}{}{noughts}", others.as_str(), last + 1)
}

/// A number exactly as it is stored, whatever the language.
///
/// The rule: what is counted or measured is written in the language of the reader, and what is
/// compared is written as it is stored. The version of a form, the number of an entry in the audit
/// trail and the number of a claim look like quantities and are names. Somebody reads them out,
/// pastes them and types them into a search, and 12.345 would be another name than the 12345 in the
/// address.
///
/// Turning the number into a text without this function would do the same. This says that somebody
/// thought about it.
pub fn verbatim(number: impl Into<Number>) -> String {
    number.into().0
}

macro_rules! whole_numbers {
    ($($whole_number:ty),+) => {
        $(impl From<$whole_number> for Number {
            fn from(number: $whole_number) -> Self {
                Self(number.to_string())
            }
        })+
    };
}

whole_numbers!(u8, u16, u32, u64, usize, i16, i32, i64);

impl TryFrom<f64> for Number {
    type Error = NotANumber;

    fn try_from(number: f64) -> Result<Self, NotANumber> {
        if number.is_finite() {
            Ok(Self(number.to_string()))
        } else {
            Err(NotANumber(number))
        }
    }
}

/// A calculation whose result nobody can write down, such as a division by nought.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NotANumber(f64);

impl fmt::Display for NotANumber {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "a number that people read cannot be {}", self.0)
    }
}

impl Error for NotANumber {}
