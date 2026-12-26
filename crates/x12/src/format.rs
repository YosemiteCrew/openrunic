//! Wire formatting for the three data types that actually cause claim rejections: money, dates and
//! counts.
//!
//! Money is held everywhere else in this system as integer cents, because floating-point dollars in a
//! ledger is a defect waiting for an audit. X12 wants decimal dollars. That conversion happens here,
//! once, in both directions, and never passes through a float.
//!
//! Instants are formatted in UTC on purpose. Formatting one in the server's local zone is how a claim
//! for a Monday appointment reaches the payer dated Sunday.

use jiff::{Timestamp, civil::Date, tz::Offset};

/// Money, in integer cents. Signed: reversals and recoupments are genuinely negative.
pub type Cents = i64;

/// Renders integer cents as an X12 monetary amount.
///
/// Zeros that say nothing are left out on both sides of the point, as the standard requires: `148` for
/// a whole-dollar amount, `.05` for five cents. Negative amounts keep their sign: stripping it from an
/// 835 reversal would reverse the direction of money.
#[must_use]
pub fn format_amount(cents: Cents) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let dollars = cents.unsigned_abs() / 100;
    let decimals = format!("{:02}", cents.unsigned_abs() % 100);
    match (dollars, decimals.trim_end_matches('0')) {
        (_, "") => format!("{sign}{dollars}"),
        (0, decimals) => format!("{sign}.{decimals}"),
        (_, decimals) => format!("{sign}{dollars}.{decimals}"),
    }
}

/// Renders a count or a quantity by the same rule: `.5` for a half.
pub fn format_number(value: f64) -> String {
    let sign = if value < 0.0 { "-" } else { "" };
    let text = value.abs().to_string();
    let decimals = text.strip_prefix('0').filter(|rest| !rest.is_empty());
    format!("{sign}{}", decimals.unwrap_or(&text))
}

fn all_digits(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
}

/// Whether a decimal is negative, its whole part and its fraction. A payer that follows the standard
/// writes no zero in front of the point, and many write one anyway.
fn decimal(value: &str) -> Option<(bool, &str, &str)> {
    let digits = value.strip_prefix('-').unwrap_or(value);
    let (whole, fraction) = match digits.split_once('.') {
        Some(("", fraction)) => ("0", fraction),
        Some(parts) => parts,
        None => (digits, "0"),
    };
    (all_digits(whole) && all_digits(fraction)).then_some((digits != value, whole, fraction))
}

/// Reads an X12 monetary amount back into integer cents.
///
/// Rounds half away from zero rather than truncating, because a payer that writes `12.005` means half
/// a cent and truncation would quietly lose money on every such line. Anything that is not an amount
/// is `None`, never zero: a silently zeroed payment is worse than a failed parse.
#[must_use]
pub fn parse_amount(value: &str) -> Option<Cents> {
    let (negative, dollars, fraction) = decimal(value)?;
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
#[must_use]
pub fn parse_number(value: &str) -> Option<f64> {
    decimal(value)?;
    value.parse().ok().filter(|number: &f64| number.is_finite())
}

/// Reads a count or a position: digits, and nothing that could be a sign.
pub fn parse_count(value: &str) -> Option<usize> {
    value.parse().ok().filter(|_| all_digits(value))
}

/// Reads a CCYYMMDD element. A date that is not on the calendar is not a date.
#[must_use]
pub fn parse_date(value: &str) -> Option<Date> {
    if value.len() != 8 || !all_digits(value) {
        return None;
    }
    let pair = |range: std::ops::Range<usize>| value.get(range)?.parse::<i8>().ok();
    let year = value.get(0..4)?.parse().ok()?;
    Date::new(year, pair(4..6)?, pair(6..8)?).ok()
}

/// CCYYMMDD, the D8 date format used everywhere except ISA09.
pub fn date8(value: Date) -> String {
    value.strftime("%Y%m%d").to_string()
}

/// YYMMDD, which only ISA09 still uses.
pub fn date6(value: Timestamp) -> String {
    // `%y` is an error for a year after 2068, so the century is taken off by hand.
    let day = Offset::UTC.to_datetime(value).date();
    let year = day.year().rem_euclid(100);
    format!("{year:02}{:02}{:02}", day.month(), day.day())
}

/// HHMM, used by ISA10, GS05 and BHT05.
pub fn time4(value: Timestamp) -> String {
    value.strftime("%H%M").to_string()
}
