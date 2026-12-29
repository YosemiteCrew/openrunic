//! A number that somebody has measured, its unit, and the words that can stand beside it.

/// What the words beside a number say that the number and its unit do not: that the blood was "haemolysed", or that a
/// laboratory could count no further, "<20" beside 20. "7.90" beside 7.9 says nothing else, and neither does "7.9 mmol/L"
/// when the unit is that one, as a code or in words. The unit behind a number is not part of what comes back. "1500 mL"
/// beside 1.5 L ends in an L as well, and stays whole.
#[must_use]
pub fn words_beside<'a>(number: f64, words: &'a str, unit: Option<&str>) -> Option<&'a str> {
    let words = words.trim();
    let is_a_number = |words: &str| {
        let number = words.trim_start_matches(['<', '>', '=', '≤', '≥']).trim();
        number.parse::<f64>().is_ok()
    };
    let unit = unit.map(|unit| unit_in_words(unit.trim()));
    let is_the_unit = |words: &str| unit.as_ref() == Some(&unit_in_words(words.trim()));
    // The unit of a ratio is "1", and "2.1" has none behind its number.
    let is_bare = is_a_number(words);
    let mut parts = words.char_indices().map(|(end, _)| words.split_at(end));
    let bare = parts.find(|(front, rest)| {
        !is_bare && (front.is_empty() || is_a_number(front)) && is_the_unit(rest)
    });
    let words = bare.map_or(words, |(front, _)| front.trim_end());
    (!words.is_empty() && words.parse() != Ok(number)).then_some(words)
}

/// A unit the way people write it: "mmHg" for `mm[Hg]`, "°C" for `Cel`, "x10^9/L" for `10*9/L`.
///
/// The API has the codes of UCUM. A machine can take them apart, and nobody at a practice says them. One that is not
/// known here stays as it is: a unit that looks odd makes somebody ask, and one that is left out makes another value.
#[must_use]
pub fn unit_in_words(code: &str) -> String {
    const WORDS: [(&str, &str); 9] = [
        ("mm[Hg]", "mmHg"),
        ("Cel", "°C"),
        ("[degF]", "°F"),
        ("[lb_av]", "lb"),
        ("[oz_av]", "oz"),
        ("[ft_i]", "ft"),
        ("[in_i]", "in"),
        ("mL/min/{1.73_m2}", "mL/min/1.73 m2"),
        ("%{HemoglobinA1C}", "%"),
    ];
    if let Some((_, words)) = WORDS.iter().find(|(known, _)| *known == code) {
        return (*words).to_owned();
    }
    // What is in braces is a remark, and when there is nothing else it is the unit: `{dose}`.
    let remark = code
        .strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'));
    let code = remark.unwrap_or(code).replace("[IU]", "IU");
    match code.strip_prefix("10*") {
        Some(power) => format!("x10^{power}"),
        None => code,
    }
}
