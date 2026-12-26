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

#[cfg(test)]
mod tests {
    use super::holds;

    /// Whether a number takes the words for one, as it is written: "1.50" is not "1.5".
    fn is_one(rule: &str, number: &str) -> bool {
        let (whole, decimals) = number.split_once('.').unwrap_or((number, ""));
        holds(rule, whole, decimals).unwrap()
    }

    /// Whoever writes `count == 1` has written a sentence that is broken in half of these languages.
    #[test]
    fn every_language_has_its_own_idea_of_one() {
        for (language, rule, one, other) in [
            ("English", "i = 1 and v = 0", "1", "0 2 11 21 0.5 1.0 1.5"),
            ("Spanish", "n = 1", "1 1.0 1.00", "0 2 21 0.1 1.5"),
            ("French", "i = 0,1", "0 1 0.5 1.9", "2 10 21 2.0"),
            (
                "Danish",
                "n = 1 or t != 0 and i = 0,1",
                "1 1.0 0.1 1.50",
                "0 2 0.0 2.5",
            ),
            (
                "Russian",
                "v = 0 and i % 10 = 1 and i % 100 != 11",
                "1 21 101",
                "0 5 11 111 1.0 1.5",
            ),
            (
                "Croatian",
                "v = 0 and i % 10 = 1 and i % 100 != 11 or f % 10 = 1 and f % 100 != 11",
                "1 21 0.1 3.21",
                "2 11 0.2 0.11 1.10",
            ),
            (
                "Icelandic",
                "t = 0 and i % 10 = 1 and i % 100 != 11 or t % 10 = 1 and t % 100 != 11",
                "1 21 0.1 1.0 2.10",
                "0 2 11 0.2 0.11 11.0",
            ),
            (
                "Lithuanian",
                "n % 10 = 1 and n % 100 != 11..19",
                "1 21 101 1.0",
                "0 11 19 111 0.1 1.5",
            ),
            ("Punjabi", "n = 0..1", "0 1 1.0", "2 0.5"),
            (
                "Filipino",
                "v = 0 and i = 1,2,3 or v = 0 and i % 10 != 4,6,9 or v != 0 and f % 10 != 4,6,9",
                "0 1 3 5 1.3",
                "4 6 19 0.4",
            ),
            ("Japanese", "never", "", "0 1 2 1.5"),
        ] {
            for number in one.split_whitespace() {
                assert!(is_one(rule, number), "{number} in {language}");
            }
            for number in other.split_whitespace() {
                assert!(!is_one(rule, number), "{number} in {language}");
            }
        }
    }

    #[test]
    fn what_is_no_rule_is_refused_whatever_the_number() {
        for rule in [
            "",
            "one",
            "n",
            "n = ",
            "n = one",
            "n == 1",
            "n=1",
            "N = 1",
            "e = 1",
            "n is 1",
            "n % ten = 1",
            "n = 1..",
            "n = -1",
            "Never",
            // The first part is clear already, and the mistake after it is still one.
            "n = 1 or",
            "n = 1 or n = two",
            "n = 2 and n = two",
        ] {
            assert_eq!(holds(rule, "1", ""), None, "{rule}");
        }
    }
}
