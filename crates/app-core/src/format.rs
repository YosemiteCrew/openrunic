//! How the staff app writes what stands on a chart, a board or a ledger: a date, an age, how long somebody has
//! been waiting, an amount of money, a measured value.
//!
//! There is one way to write each of them, because two screens that write the same thing differently make
//! somebody stop and compare. What is not there is said in words. It is never an empty place, which could be a
//! fault of the screen, and never a zero, which could be a value.
//!
//! ```
//! use openrunic_schema::Day;
//! use openrunic_app_core::format;
//! use openrunic_i18n::Language;
//!
//! let (born, today) = ("1991-04-17", "2026-08-12");
//! let (born, today): (Day, Day) = (born.parse()?, today.parse()?);
//! assert_eq!(format::date(Language::En, born), "17 Apr 1991");
//! assert_eq!(format::age(Language::En, born, None, today), "35 y");
//! assert_eq!(format::age(Language::En, None, None, today), "Not recorded");
//! # Ok::<(), openrunic_schema::Unreadable>(())
//! ```

use std::{cmp::Ordering, collections::BTreeMap};

use jiff::{SignedDuration, Timestamp, tz::Offset};
use maud::{Output, ToHtml, html};
use openrunic_i18n::{Language, say};
pub use openrunic_schema::unit_in_words as unit;
use openrunic_schema::{Day, Instant, Measured};
use openrunic_ui::BadgeTone;

/// What stands in the place of something that nobody has written down.
fn absent(t: Language) -> String {
    say!(t, "common.notRecorded").to_owned()
}

/// "12 Aug 2026", or that it is not recorded.
///
/// The order is the same for every reader, and the month is a word: "08/12" is two different days.
pub fn date(t: Language, date: impl Into<Option<Day>>) -> String {
    date.into()
        .map_or_else(|| absent(t), |date| t.short_date(*date))
}

/// "12 Aug 2026, 09:20", or that it is not recorded.
///
/// It is the time of the practice, which is UTC until a site has a time zone of its own. It is never that of
/// the computer: an appointment does not move because somebody took their laptop with them.
pub fn moment(t: Language, at: impl Into<Option<Timestamp>>) -> String {
    let Some(at) = at.into() else {
        return absent(t);
    };
    let at = Offset::UTC.to_datetime(at);
    format!("{}, {}", t.short_date(at.date()), t.time(at.time()))
}

/// "12 Aug", for lists of what is mostly from the last weeks, and "12 Aug 2025" when that was not this year: nobody may
/// take what is a year old for something of this summer.
pub fn recent_date(t: Language, date: Day, now: Timestamp) -> String {
    if date.year() == Offset::UTC.to_datetime(now).year() {
        t.short_date_without_year(*date)
    } else {
        t.short_date(*date)
    }
}

/// "12 Aug, 09:20", with the year as in [`recent_date`], or that it is not recorded. The time is the one of [`moment`].
pub fn recent_moment(t: Language, at: impl Into<Option<Timestamp>>, now: Timestamp) -> String {
    let Some(at) = at.into() else {
        return absent(t);
    };
    let at = Offset::UTC.to_datetime(at);
    let date = recent_date(t, Day::from(at.date()), now);
    format!("{date}, {}", t.time(at.time()))
}

/// How old somebody is, in the unit in which people at a practice say it: "35 y", "7 mo" below two years, "12 d"
/// below a month.
///
/// Nobody grows older after they have died. So it takes the moment of the death from every page, and from then on it is
/// the age that they reached.
pub fn age(t: Language, born: impl Into<Option<Day>>, died: Option<Instant>, today: Day) -> String {
    let today = died.map_or(today, |died| died.day().min(today));
    let Some(born) = born.into().filter(|born| *born <= today) else {
        return absent(t);
    };
    let days = today.duration_since(*born).as_hours() / 24;
    if days < 31 {
        return say!(t, "common.age.days", count = t.number(days));
    }
    // The month that is not over yet does not count.
    let begun = i32::from(today.day() < born.day());
    let years = i32::from(today.year()) - i32::from(born.year());
    let months = years * 12 + i32::from(today.month() - born.month()) - begun;
    if months < 24 {
        say!(t, "common.age.months", count = t.number(months))
    } else {
        say!(t, "common.age.years", count = t.number(months / 12))
    }
}

/// How long ago something began: "just now", "4 min", "1 h 05 min", "3 d".
///
/// There are no seconds. A number that changes every second on a board makes people watch it. What begins later
/// than now counts as not recorded.
pub fn elapsed(t: Language, since: impl Into<Option<Timestamp>>, now: Timestamp) -> String {
    let Some(since) = since.into().filter(|since| *since <= now) else {
        return absent(t);
    };
    let passed: SignedDuration = now - since;
    let (minutes, hours) = (passed.as_mins(), passed.as_hours());
    match (hours, minutes % 60) {
        (0, 0) => say!(t, "common.elapsed.justNow").to_owned(),
        (0, minutes) => say!(t, "common.elapsed.minutes", count = t.number(minutes)),
        (24.., _) => say!(
            t,
            "common.elapsed.days",
            count = t.number(passed.as_hours() / 24)
        ),
        (hours, 0) => say!(t, "common.elapsed.hours", count = t.number(hours)),
        (hours, minutes) => {
            // Two digits, so that the times stand under each other in a column.
            let minutes = format!("{minutes:02}");
            say!(
                t,
                "common.elapsed.hoursMinutes",
                count = t.number(hours),
                minutes = minutes
            )
        }
    }
}

/// The number of a record, as it stands on every screen. Give it the class `or-mono`: it is read letter by
/// letter.
#[must_use]
pub fn mrn(mrn: &str) -> String {
    mrn.trim().to_uppercase()
}

/// Somebody of the staff with their credential, "Adaeze Okafor, MD", and without a comma when they have none.
#[must_use]
pub fn with_credential(name: &str, credential: Option<&str>) -> String {
    match credential.filter(|credential| !credential.is_empty()) {
        Some(credential) => format!("{name}, {credential}"),
        None => name.to_owned(),
    }
}

/// An amount of money in a table or a sum.
///
/// Below zero it stands in parentheses and has a word with it: a minus at the end of a long column is easily
/// overlooked. A screen reader says the amount and the word as one sentence.
///
/// ```
/// use openrunic_app_core::format::Money;
/// use openrunic_i18n::Language;
///
/// let balance = Money::new(Language::En, -3800, "USD");
/// assert_eq!(balance.text(), "($38.00)");
/// assert_eq!(balance.word(), Some("Credit"));
/// assert_eq!(balance.spoken(), "38.00 US dollars credit");
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Money<'a> {
    /// The language of whoever reads it.
    pub t: Language,
    /// The amount in hundredths, as the API has it.
    pub hundredths: i64,
    /// The code of the currency: `USD`.
    pub currency: &'a str,
    /// What an amount below zero is on this screen.
    pub below_zero: BelowZero,
    /// Whether it is a sum, which is written larger.
    pub is_total: bool,
}

/// What an amount below zero means.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum BelowZero {
    /// The practice owes it to the patient.
    #[default]
    Credit,
    /// The practice has paid it back.
    Refund,
}

impl<'a> Money<'a> {
    /// An amount in a table.
    #[must_use]
    pub fn new(t: Language, hundredths: impl Into<i64>, currency: &'a str) -> Self {
        Self {
            t,
            hundredths: hundredths.into(),
            currency,
            below_zero: BelowZero::default(),
            is_total: false,
        }
    }

    /// The amount: "$38.00", or "($38.00)".
    #[must_use]
    pub fn text(&self) -> String {
        let amount = self.t.money(self.hundredths.unsigned_abs(), self.currency);
        if self.hundredths < 0 {
            format!("({amount})")
        } else {
            amount
        }
    }

    /// The word beside it, when it is below zero.
    #[must_use]
    pub fn word(&self) -> Option<&'static str> {
        (self.hundredths < 0).then(|| match self.below_zero {
            BelowZero::Credit => say!(self.t, "billing.money.credit"),
            BelowZero::Refund => say!(self.t, "billing.money.refund"),
        })
    }

    /// All of it in words: "38.00 US dollars credit".
    #[must_use]
    pub fn spoken(&self) -> String {
        let (t, hundredths) = (self.t, self.hundredths.unsigned_abs());
        let amount = t.money_in_words(hundredths, self.currency);
        match self.below_zero {
            _ if self.hundredths >= 0 => amount,
            BelowZero::Credit => say!(t, "billing.money.spokenCredit", amount = amount),
            BelowZero::Refund => say!(t, "billing.money.spokenRefund", amount = amount),
        }
    }
}

impl ToHtml for Money<'_> {
    fn append_html_to(&self, output: &mut Output) {
        output.push(html! {
            span class={ "or-money" @if self.is_total { " or-money--total" } } {
                span class="or-mono" aria-hidden="true" { (self.text()) }
                @if let Some(word) = self.word() {
                    span class="or-money__label" aria-hidden="true" { (word) }
                }
                span class="or-visually-hidden" { (self.spoken()) }
            }
        });
    }
}

/// What these amounts come to. There is one sum for each currency, in the order of their codes, because nobody here knows
/// what one of them is worth in another. Where there is no amount at all, that is nothing, in dollars.
///
/// ```
/// use openrunic_app_core::format::{beside, sums};
/// use openrunic_i18n::Language;
///
/// let owed = [("USD", 3800), ("EUR", 500), ("USD", 200)];
/// assert_eq!(beside(&sums(Language::En, owed)), "€5.00 + $40.00");
/// ```
#[must_use]
pub fn sums<'a>(
    t: Language,
    amounts: impl IntoIterator<Item = (&'a str, impl Into<i64>)>,
) -> Vec<Money<'a>> {
    let mut sums: BTreeMap<String, (&str, i64)> = BTreeMap::new();
    for (currency, hundredths) in amounts {
        // Another program may write the three letters small. It is the same money.
        let code = currency.to_ascii_uppercase();
        sums.entry(code).or_insert((currency, 0)).1 += hundredths.into();
    }
    if sums.is_empty() {
        return vec![Money::new(t, 0, "USD")];
    }
    let sums = sums.into_values();
    sums.map(|(currency, hundredths)| Money::new(t, hundredths, currency))
        .collect()
}

/// These amounts beside each other, for a sentence: "€5.00 + $40.00".
#[must_use]
pub fn beside(amounts: &[Money<'_>]) -> String {
    let amounts: Vec<_> = amounts.iter().map(Money::text).collect();
    amounts.join(" + ")
}

/// Something that was measured, and what is normal: a vital sign, a result from the laboratory.
///
/// The value never stands without its unit, and never without the word for whether it is normal. The colour
/// only repeats that word.
///
/// ```
/// use openrunic_app_core::format::{Range, Reading};
/// use openrunic_i18n::Language;
///
/// let glucose = Reading {
///     label: "Glucose",
///     value: Some(7.9),
///     text: None,
///     code: None,
///     unit: "mmol/L",
///     low: Some(3.9),
///     high: Some(7.8),
///     said: None,
/// };
/// assert_eq!(glucose.range(), Range::Above);
/// assert_eq!(glucose.sentence(Language::En), "7.9 mmol/L, above range");
/// assert_eq!(glucose.normal(Language::En).as_deref(), Some("3.9 to 7.8 mmol/L"));
/// ```
#[derive(Clone, Copy, Debug, Default)]
pub struct Reading<'a> {
    /// What was measured.
    pub label: &'a str,
    /// The value. `None` when nobody measured it, or when it is no number.
    pub value: Option<f64>,
    /// What was written for it, in words or as a code: "Positive", or ">500" beside the number 500. What stands beside a
    /// number decides as well whether that is normal.
    pub text: Option<&'a str>,
    /// How the laboratory reads it, as a code. Only what that says about the number counts here, such as `>` beside 500 for
    /// ">500". Whoever shows the value says as well whether the laboratory calls it normal.
    pub code: Option<&'a str>,
    /// Its unit.
    pub unit: &'a str,
    /// Where normal begins.
    pub low: Option<f64>,
    /// Where normal ends.
    pub high: Option<f64>,
    /// What is normal in the words of whoever measured it: "No growth".
    pub said: Option<&'a str>,
}

/// Where a value is, compared with what is normal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Range {
    /// It is normal, the two limits included.
    In,
    /// It is too high.
    Above,
    /// It is too low.
    Below,
    /// Nobody knows, because nobody has written down what is normal.
    Unknown,
    /// What is normal is written down, and only somebody who reads both can compare them: "<5" with a limit of 14, or
    /// 5.2 with "Fasting below 5.6". Or not even they can: with ">500" beside 500 and a limit of 600.
    Unjudged,
    /// There is no value.
    Absent,
}

impl Range {
    /// The colour of the badge that says it.
    #[must_use]
    pub fn tone(self) -> BadgeTone {
        match self {
            Self::In => BadgeTone::Success,
            Self::Above | Self::Below => BadgeTone::Danger,
            Self::Unknown | Self::Unjudged | Self::Absent => BadgeTone::Neutral,
        }
    }
}

impl<'a> Reading<'a> {
    /// The value and what stands beside it, if it is a number. What a machine sends that could not measure is none.
    fn measured(&self) -> Option<Measured<'a>> {
        let number = self.value.filter(|value| value.is_finite())?;
        Some(Measured {
            number,
            words: self.text,
            unit: Some(self.unit),
            code: self.code,
        })
    }

    /// Whether it is normal.
    #[must_use]
    pub fn range(&self) -> Range {
        let measured = self.measured();
        if measured.is_none() && self.text.is_none() {
            return Range::Absent;
        }
        let limits = (self.low, self.high);
        match measured.and_then(|measured| measured.place(limits)) {
            Some(Ordering::Greater) => Range::Above,
            Some(Ordering::Less) => Range::Below,
            Some(Ordering::Equal) => Range::In,
            None if limits == (None, None) && self.said.is_none() => Range::Unknown,
            None => Range::Unjudged,
        }
    }

    /// The value without its unit: "7.9", or that it is not recorded. A text beside a number stays, "500 (>500)",
    /// because the two are not the same.
    ///
    /// It has a point in every language, as long as the words around it are English.
    #[must_use]
    pub fn value(&self, t: Language) -> String {
        let Some(measured) = self.measured() else {
            return self.text.map_or_else(|| absent(t), ToOwned::to_owned);
        };
        let number = measured.number;
        match measured.beside() {
            Some(words) => format!("{number} ({words})"),
            None => number.to_string(),
        }
    }

    /// The word for whether it is normal: "Above range".
    #[must_use]
    pub fn word(&self, t: Language) -> &'static str {
        match self.range() {
            Range::In => say!(t, "clinical.range.in"),
            Range::Above => say!(t, "clinical.range.above"),
            Range::Below => say!(t, "clinical.range.below"),
            Range::Unknown => say!(t, "clinical.range.none"),
            Range::Unjudged => say!(t, "clinical.range.unjudged"),
            Range::Absent => say!(t, "common.notRecorded"),
        }
    }

    /// All of it in one sentence, for a screen reader: "7.9 mmol/L, above range".
    #[must_use]
    pub fn sentence(&self, t: Language) -> String {
        // A ratio, such as an INR, has no unit.
        let value = format!("{} {}", self.value(t), self.unit);
        let value = value.trim_end();
        match self.range() {
            Range::In => say!(t, "clinical.vital.reading.in", value = value),
            Range::Above => say!(t, "clinical.vital.reading.above", value = value),
            Range::Below => say!(t, "clinical.vital.reading.below", value = value),
            Range::Unknown => say!(t, "clinical.vital.reading.none", value = value),
            Range::Unjudged => say!(t, "clinical.vital.reading.unjudged", value = value),
            Range::Absent => say!(t, "clinical.vital.absent", label = self.label),
        }
    }

    /// What is normal, also when there is no value: "3.9 to 7.8 mmol/L", "At least 60 mL/min", or the words of whoever
    /// measured it, which come first beside a value in words. `None` when nobody has written it down.
    #[must_use]
    pub fn normal(&self, t: Language) -> Option<String> {
        let unit = self.unit;
        let limits = match (
            self.low.map(|it| it.to_string()),
            self.high.map(|it| it.to_string()),
        ) {
            (Some(low), Some(high)) => Some(say!(
                t,
                "clinical.vital.range",
                low = low,
                high = high,
                unit = unit
            )),
            (Some(low), None) => Some(say!(t, "clinical.vital.atLeast", low = low, unit = unit)),
            (None, Some(high)) => Some(say!(t, "clinical.vital.upTo", high = high, unit = unit)),
            (None, None) => None,
        };
        // A ratio, such as an INR, has no unit.
        let limits = limits.map(|limits| limits.trim_end().to_owned());
        let said = self.said.map(ToOwned::to_owned);
        if self.measured().is_none() {
            said.or(limits)
        } else {
            limits.or(said)
        }
    }
}

/// A table as a file for a spreadsheet, for [`Reply::file`](crate::Reply::file) with the type
/// `text/csv; charset=utf-8`. The first row holds the names of the columns.
///
/// A cell that begins like a formula gets an apostrophe in front, because a spreadsheet would calculate it, and
/// what stands in it may have been typed by somebody else.
#[must_use]
pub fn csv<Cell: AsRef<str>>(rows: impl IntoIterator<Item = Vec<Cell>>) -> Vec<u8> {
    let cell = |cell: &Cell| {
        let cell = cell.as_ref();
        let guard = if cell.starts_with(['=', '+', '-', '@', '\t', '\r']) {
            "'"
        } else {
            ""
        };
        let cell = format!("{guard}{cell}");
        if cell.contains([',', '"', '\n', '\r']) {
            format!("\"{}\"", cell.replace('"', "\"\""))
        } else {
            cell
        }
    };
    let rows = rows
        .into_iter()
        .map(|row| row.iter().map(cell).collect::<Vec<_>>().join(","));
    rows.collect::<Vec<_>>().join("\r\n").into_bytes()
}
