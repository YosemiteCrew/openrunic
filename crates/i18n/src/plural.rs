//! Plural rules, written the way the Unicode CLDR writes them.
//!
//! "Is it exactly one?" is the right question in English and the wrong one in most languages: in
//! Russian 21 takes the word for one, in Danish 1.5 does. The mistake would not stop anything. It
//! would be a sentence that is broken for everybody who speaks the language and fine for whoever
//! wrote it. So each language brings its rule, in `formats.properties`.
//!
//! The build script reads this file as well, so that a rule nobody can follow stops the build.

/// Whether a number fulfils a rule such as `v = 0 and i % 10 = 1 and i % 100 != 11`, or nothing if
/// that is not a rule.
///
/// The number comes as its digits before and after the decimal point, because it matters how it is
/// written: "1 US dollar", but "1.00 US dollars".
pub fn holds(rule: &str, whole: &str, decimals: &str) -> Option<bool> {
    // A language like Japanese has one text for every number.
    if rule == "never" {
        return Some(false);
    }
    // Every part is looked at, also when the answer is clear: a mistake must not hide behind it.
    rule.split(" or ").try_fold(false, |any, alternative| {
        let all = alternative.split(" and ").try_fold(true, |all, part| {
            Some(part_holds(part, whole, decimals)? && all)
        })?;
        Some(any || all)
    })
}

fn part_holds(part: &str, whole: &str, decimals: &str) -> Option<bool> {
    let (left, values, is_wanted) = match part.split_once(" != ") {
        Some((left, values)) => (left, values, false),
        None => {
            let (left, values) = part.split_once(" = ")?;
            (left, values, true)
        }
    };
    let (operand, divisor) = match left.split_once(" % ") {
        Some((operand, divisor)) => (operand, Some(divisor.parse::<u32>().ok()?)),
        None => (left, None),
    };
    let digits = match operand {
        "n" => format!("{whole}.{decimals}"),
        "i" => whole.to_owned(),
        "v" => decimals.len().to_string(),
        "f" => decimals.to_owned(),
        "t" => decimals.trim_end_matches('0').to_owned(),
        _ => return None,
    };
    // Without decimals there are no digits to read, and that counts as nought.
    let mut number: f64 = digits.parse().unwrap_or_default();
    if let Some(divisor) = divisor {
        number %= f64::from(divisor);
    }
    let is_there = values.split(',').try_fold(false, |any, value| {
        let (first, last) = value.split_once("..").unwrap_or((value, value));
        let first = f64::from(first.parse::<u32>().ok()?);
        let last = f64::from(last.parse::<u32>().ok()?);
        // 1.5 is not in 1..2: a range is a list of whole numbers.
        Some(any || number.fract() == 0.0 && (first..=last).contains(&number))
    })?;
    Some(is_there == is_wanted)
}
