//! Wire formatting for the three data types that actually cause claim rejections: money, dates and
//! counts.
//!
//! Money is held everywhere else in this system as integer cents, because floating-point dollars in a
//! ledger is a defect waiting for an audit. X12 wants decimal dollars. That conversion happens here,
//! once, in both directions, and never passes through a float.
//!
//! Instants are formatted in UTC on purpose. Formatting one in the server's local zone is how a claim
//! for a Monday appointment reaches the payer dated Sunday.

use chrono::{DateTime, NaiveDate, Utc};

/// Money, in integer cents. Signed: reversals and recoupments are genuinely negative.
pub type Cents = i64;

/// Renders integer cents as an X12 monetary amount.
///
/// Trailing zeros after the decimal point are dropped and a whole-dollar amount loses its point
/// entirely, which is the conventional shape. Negative amounts keep their sign: stripping it from an
/// 835 reversal would reverse the direction of money.
#[must_use]
pub fn format_amount(cents: Cents) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let dollars = cents.unsigned_abs() / 100;
    match cents.unsigned_abs() % 100 {
        0 => format!("{sign}{dollars}"),
        tens if tens % 10 == 0 => format!("{sign}{dollars}.{}", tens / 10),
        rest => format!("{sign}{dollars}.{rest:02}"),
    }
}

fn all_digits(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
}

/// Reads an X12 monetary amount back into integer cents.
///
/// Rounds half away from zero rather than truncating, because a payer that writes `12.005` means half
/// a cent and truncation would quietly lose money on every such line. Anything that is not an amount
/// is `None`, never zero: a silently zeroed payment is worse than a failed parse.
#[must_use]
pub fn parse_amount(value: &str) -> Option<Cents> {
    let (negative, digits) = match value.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, value),
    };
    let (dollars, fraction) = digits.split_once('.').unwrap_or((digits, "0"));
    if !all_digits(dollars) || !all_digits(fraction) {
        return None;
    }
    let mut places = fraction
        .bytes()
        .map(|digit| Cents::from(digit - b'0'))
        .chain([0; 3]);
    let (tenths, hundredths, thousandths) = (places.next()?, places.next()?, places.next()?);
    let cents = dollars
        .parse::<Cents>()
        .ok()?
        .checked_mul(100)?
        .checked_add(tenths * 10 + hundredths + Cents::from(thousandths >= 5))?;
    Some(if negative { -cents } else { cents })
}

/// Reads a plain X12 numeric element, such as a unit count, a quantity or a percentage.
///
/// Accepts the leading-decimal form, `.2`, which [`parse_amount`] deliberately does not. Payers really
/// do quote a twenty percent coinsurance that way, and rejecting it would fail an eligibility check
/// over punctuation. Money is held to the stricter rule, because an amount that lost its leading digit
/// is far more likely to be truncation than a house style.
#[must_use]
pub fn parse_number(value: &str) -> Option<f64> {
    let digits = value.strip_prefix('-').unwrap_or(value);
    let readable = match digits.split_once('.') {
        Some((whole, fraction)) => (whole.is_empty() || all_digits(whole)) && all_digits(fraction),
        None => all_digits(digits),
    };
    if !readable {
        return None;
    }
    value.parse().ok().filter(|number: &f64| number.is_finite())
}

/// Reads a CCYYMMDD element. A date that is not on the calendar is not a date.
#[must_use]
pub fn parse_date(value: &str) -> Option<NaiveDate> {
    if value.len() != 8 || !all_digits(value) {
        return None;
    }
    let part = |range: std::ops::Range<usize>| value.get(range)?.parse::<u32>().ok();
    let year = i32::try_from(part(0..4)?).ok()?;
    NaiveDate::from_ymd_opt(year, part(4..6)?, part(6..8)?)
}

/// CCYYMMDD, the D8 date format used everywhere except ISA09.
pub fn date8(value: NaiveDate) -> String {
    value.format("%Y%m%d").to_string()
}

/// YYMMDD, which only ISA09 still uses.
pub fn date6(value: DateTime<Utc>) -> String {
    value.format("%y%m%d").to_string()
}

/// HHMM, used by ISA10, GS05 and BHT05.
pub fn time4(value: DateTime<Utc>) -> String {
    value.format("%H%M").to_string()
}
