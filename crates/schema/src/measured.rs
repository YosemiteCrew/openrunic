//! A number that somebody has measured, what was recorded beside it, and what is normal.

use std::{borrow::Cow, cmp::Ordering};

/// A number that somebody has measured, and all that was recorded beside it. Together they are one value: with ">500" beside
/// it, 500 is not what came out.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Measured<'a> {
    /// The number.
    pub number: f64,
    /// What was written for it: ">500", "haemolysed". Without words a code can stand here that somebody has recorded for it.
    pub words: Option<&'a str>,
    /// Its unit, as a code or the way people write it.
    pub unit: Option<&'a str>,
    /// How the laboratory reads it, as a code of HL7's.
    pub code: Option<&'a str>,
}

impl<'a> Measured<'a> {
    /// What stands beside the number and says something else than it and its unit: that the blood was "haemolysed", or that a
    /// laboratory could count no further, "<20" beside 20. "7.90" beside 7.9 says nothing else, and neither does "7.9 mmol/L"
    /// when the unit is that one, as a code or in words. The unit behind a number is not part of what comes back. "1500 mL"
    /// beside 1.5 L ends in an L as well, and stays whole.
    ///
    /// The code can say something as well. `<` and `>` are for a value that is off the scale of the test, so `>` beside 500
    /// comes back as ">500". With other words that is in front of them, as in ">500, haemolysed".
    #[must_use]
    pub fn beside(&self) -> Option<Cow<'a, str>> {
        let words = self.other_words();
        let written = self.written_sign().unwrap_or_default();
        let Some(sign) = self.coded_sign().filter(|sign| !written.starts_with(sign)) else {
            return words.map(Cow::from);
        };
        let words = words.map(|words| format!(", {words}")).unwrap_or_default();
        Some(format!("{sign}{}{words}", self.number).into())
    }

    /// The number and what stands beside it as one text, without the unit: "7.9", "142 (haemolysed)". When nobody has measured
    /// the number itself and there is nothing else to say, the sign says all of it: "<20".
    #[must_use]
    pub fn as_text(&self) -> String {
        match self.beside() {
            None => self.number.to_string(),
            Some(words) if sign_beside(self.number, &words).is_some() => words.into_owned(),
            Some(words) => format!("{} ({words})", self.number),
        }
    }

    /// The words, when they say something else than the number and its unit.
    fn other_words(&self) -> Option<&'a str> {
        words_beside(self.number, self.words?, self.unit)
    }

    /// The sign in front of the number, when the words are that and nothing else.
    fn written_sign(&self) -> Option<&'static str> {
        sign_beside(self.number, self.other_words()?)
    }

    /// The code without the blanks that another program can have sent around it.
    fn code(&self) -> Option<&'a str> {
        self.code.map(str::trim)
    }

    /// The sign that the code stands for.
    fn coded_sign(&self) -> Option<&'static str> {
        match self.code()? {
            "<" => Some("<"),
            ">" => Some(">"),
            _ => None,
        }
    }

    /// On which side of the number the value is, when nobody has measured the number itself: "<" for "<20" beside 20, or for
    /// the code `<`. It is one of "<", "<=", ">=" and ">".
    #[must_use]
    pub fn sign(&self) -> Option<&'static str> {
        let coded = self.coded_sign();
        if !self.has_a_written_sign() {
            return coded;
        }
        self.written_sign()
            .filter(|sign| coded.is_none_or(|coded| sign.starts_with(coded)))
    }

    /// Whether the words begin with a sign, in front of whatever that is.
    fn has_a_written_sign(&self) -> bool {
        self.other_words()
            .is_some_and(|words| words.starts_with(['<', '>', '≤', '≥']))
    }

    /// Whether there is a sign that does not go with the rest: "<2" beside 5, "<5" beside 5 with the code `>`, or "< limit".
    /// Then the number is not what was measured, and nobody here can say what was. Whoever hands on a number hands on none.
    #[must_use]
    pub fn is_unsettled(&self) -> bool {
        self.has_a_written_sign() && self.sign().is_none()
    }

    /// Whether the number can be taken at its word, with the sign that goes with it. Any other words can take it back, such as
    /// "haemolysed". So do the codes for a test that has failed: `AC` and `TOX` because of what was in the sample, and `QCF`
    /// because it did not pass its own check.
    #[must_use]
    pub fn is_sound(&self) -> bool {
        let sign = self.sign();
        let is_all_said =
            self.other_words().is_none() || sign.is_some() && self.written_sign() == sign;
        is_all_said && !matches!(self.code(), Some("AC" | "QCF" | "TOX"))
    }

    /// Whether the value is below its limits, within them or above them. The limits are normal themselves. `None` when there
    /// are none, and when nobody can tell.
    ///
    /// With a sign beside it a number stands for all that the value can be. ">500" is above a limit of 500, although 500
    /// itself is not, and whether it is above one of 600 nobody can tell. Nobody can tell either whether "<5" is within 0
    /// and 10. An osmolal gap can be below zero, and what is normal does not say of what else that is true. Where only a
    /// highest limit is recorded, "<5" is within it.
    ///
    /// A number that is not [sound](Self::is_sound) is never within its limits. One that is outside of them stays there,
    /// because that makes somebody look.
    #[must_use]
    pub fn place(&self, (low, high): (Option<f64>, Option<f64>)) -> Option<Ordering> {
        let sign = self.sign();
        let (least, most) = match sign {
            Some("<" | "<=") => (f64::NEG_INFINITY, self.number),
            Some(_) => (self.number, f64::INFINITY),
            None => (self.number, self.number),
        };
        let from = low.unwrap_or(f64::NEG_INFINITY);
        let to = high.unwrap_or(f64::INFINITY);
        if least > to || sign == Some(">") && least >= to {
            return Some(Ordering::Greater);
        }
        if most < from || sign == Some("<") && most <= from {
            return Some(Ordering::Less);
        }
        let has_limits = low.is_some() || high.is_some();
        let is_within = from <= least && most <= to;
        (has_limits && is_within && self.is_sound()).then_some(Ordering::Equal)
    }
}

fn words_beside<'a>(number: f64, words: &'a str, unit: Option<&str>) -> Option<&'a str> {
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

fn sign_beside(number: f64, words: &str) -> Option<&'static str> {
    const SIGNS: [(&str, &str); 6] = [
        ("<=", "<="),
        ("≤", "<="),
        ("<", "<"),
        (">=", ">="),
        ("≥", ">="),
        (">", ">"),
    ];
    let words = words.trim();
    let (sign, rest) = SIGNS
        .iter()
        .find_map(|(written, sign)| Some((*sign, words.strip_prefix(written)?)))?;
    (rest.trim().parse() == Ok(number)).then_some(sign)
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
