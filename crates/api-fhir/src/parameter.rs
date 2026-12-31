//! What a search can be narrowed by.
//!
//! A [`Parameter`] is made with the column it looks at, so none can be published that is not answered,
//! and what the capability statement says about a search is what the search does.

use jiff::{SignedDuration, Timestamp, civil::Date, fmt::temporal::Pieces};
use openrunic_api_core::Problem;
use openrunic_database::Filter;
use openrunic_fhir::Coded;
use openrunic_schema::{Day, Instant, has_format};
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

/// What FHIR calls a parameter that is answered in this way.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A day or a moment, or everything before or after one.
    Date,
    /// Another resource.
    Reference,
    /// Some text, whatever the case of its letters.
    String,
    /// A code or a number, exactly as it is written.
    Token,
}

/// Which system the codes in a column are from.
#[derive(Clone, Copy, Debug)]
pub enum System {
    /// All of them are from this one. It is empty when the resource names none for them.
    Always(&'static str),
    /// Another column of the row says it.
    In(&'static str),
}

/// Something a search can be narrowed by.
///
/// The functions here are the only way to make one. Each takes the name, the sentence that the
/// capability statement has about it, and the column it looks at.
#[derive(Clone, Copy, Debug)]
pub struct Parameter {
    /// What it is called.
    pub name: &'static str,
    /// What kind of parameter it is.
    pub kind: Kind,
    /// What it looks at, in one sentence.
    pub says: &'static str,
    narrows: Narrows,
}

/// How it narrows a search.
#[derive(Clone, Copy, Debug)]
enum Narrows {
    /// To the identifier in this column. Some may have the kind of resource before it.
    Id(&'static str, Option<&'static str>),
    /// To a code or number in one of these columns, or to any of several.
    Token(&'static [(&'static str, System)]),
    /// To the values that have this code, and what to say when there are none.
    Code(&'static str, fn(&str) -> Vec<Value>, &'static str),
    /// To a stretch of time in this column. Where it is empty the other one counts, if there is one.
    Window(&'static str, Option<&'static str>),
    /// To one day.
    Day(&'static str),
    /// To what begins with this.
    Beginning(&'static str),
    /// To what has this somewhere in one of these columns.
    Part(&'static [&'static str]),
    /// To whatever this function says of one value, or of any of several.
    By(fn(Filter, &str) -> Result<Filter, String>),
}

/// How many values one parameter can have. A list of identifiers has no more elsewhere either, and the database
/// has a limit for how much one question can compare with.
const AT_MOST: usize = 100;

/// Every value that FHIR has this code for.
fn values<T: Coded>(code: &str) -> Vec<Value> {
    T::with_code(code).map(|value| json!(value)).collect()
}

impl Parameter {
    const fn new(name: &'static str, kind: Kind, says: &'static str, narrows: Narrows) -> Self {
        Self {
            name,
            kind,
            says,
            narrows,
        }
    }

    /// `_id`: the resource with this identifier.
    #[must_use]
    pub const fn id() -> Self {
        let says = "Logical id of the resource.";
        Self::new("_id", Kind::Token, says, Narrows::Id("id", None))
    }

    /// `patient`: whatever is in the chart of this patient.
    #[must_use]
    pub const fn patient() -> Self {
        let says = "The patient the record is about.";
        Self::reference("patient", says, "patientId", "Patient")
    }

    /// Another resource, of this kind.
    #[must_use]
    pub const fn reference(
        name: &'static str,
        says: &'static str,
        column: &'static str,
        kind: &'static str,
    ) -> Self {
        Self::new(name, Kind::Reference, says, Narrows::Id(column, Some(kind)))
    }

    /// A code or a number, by itself or as `system|code`, or several of them with commas in between.
    ///
    /// A number can stand in one of several columns, each with a system of its own. Then it is looked
    /// for in those that are of the system that was asked for.
    #[must_use]
    pub const fn token(
        name: &'static str,
        says: &'static str,
        columns: &'static [(&'static str, System)],
    ) -> Self {
        Self::new(name, Kind::Token, says, Narrows::Token(columns))
    }

    /// A code from one of the closed lists of FHIR, such as the state of a claim.
    ///
    /// Every value of ours that has the code is found, because several of them can have the same one. A
    /// code that none has is refused with `wrong`. Which system it is from is not looked at: the
    /// element can hold no other.
    #[must_use]
    pub const fn code<T: Coded>(
        name: &'static str,
        says: &'static str,
        column: &'static str,
        wrong: &'static str,
    ) -> Self {
        let narrows = Narrows::Code(column, values::<T>, wrong);
        Self::new(name, Kind::Token, says, narrows)
    }

    /// `status`: what state it is in.
    #[must_use]
    pub const fn status<T: Coded>(says: &'static str) -> Self {
        let wrong = "not a value from the resource status value set";
        Self::code::<T>("status", says, "status", wrong)
    }

    /// When something was: a day, a moment, or everything from, after, until or before one of them.
    #[must_use]
    pub const fn date(name: &'static str, says: &'static str, column: &'static str) -> Self {
        Self::new(name, Kind::Date, says, Narrows::Window(column, None))
    }

    /// The same for a moment that not every row has. Those without it are found by another one.
    #[must_use]
    pub const fn date_or(
        name: &'static str,
        says: &'static str,
        column: &'static str,
        otherwise: &'static str,
    ) -> Self {
        let narrows = Narrows::Window(column, Some(otherwise));
        Self::new(name, Kind::Date, says, narrows)
    }

    /// One day and nothing else, for a date of birth.
    #[must_use]
    pub const fn day(name: &'static str, says: &'static str, column: &'static str) -> Self {
        Self::new(name, Kind::Date, says, Narrows::Day(column))
    }

    /// How a text begins, which is what a search for a text means in FHIR.
    #[must_use]
    pub const fn starts_with(name: &'static str, says: &'static str, column: &'static str) -> Self {
        Self::new(name, Kind::String, says, Narrows::Beginning(column))
    }

    /// Something that stands anywhere in one of these columns.
    #[must_use]
    pub const fn contains(
        name: &'static str,
        says: &'static str,
        columns: &'static [&'static str],
    ) -> Self {
        Self::new(name, Kind::String, says, Narrows::Part(columns))
    }

    /// Something that none of the others can say, such as a specialty that stands with somebody else.
    ///
    /// The function adds to the filter it is given, or says what it had expected, as in "expected a
    /// UUID". It has to add something for every value it takes: the tests search with one that nobody
    /// has and want nothing to be found. Of several values with commas in between it is asked about one at a
    /// time.
    #[must_use]
    pub const fn by(
        name: &'static str,
        kind: Kind,
        says: &'static str,
        narrows: fn(Filter, &str) -> Result<Filter, String>,
    ) -> Self {
        Self::new(name, kind, says, Narrows::By(narrows))
    }

    /// Narrows a search to what was asked for.
    pub(crate) fn narrow(&self, filter: Filter, sought: &str) -> Result<Filter, Problem> {
        let refused = |expected: &str| {
            Problem::malformed("This search cannot be read.").at(self.name, expected)
        };
        Ok(match self.narrows {
            Narrows::Id(column, kind) => filter.is(
                column,
                id(sought, kind).map_err(|expected| refused(&expected))?,
            ),
            Narrows::Token(columns) => {
                let codes = several(sought).map_err(|expected| refused(&expected))?;
                filter.either(codes.into_iter().map(|code| token(columns, code)))
            }
            Narrows::Code(column, values, wrong) => {
                let (_, code) = sought.split_once('|').unwrap_or(("", sought));
                let values = values(code);
                if values.is_empty() {
                    return Err(refused(wrong));
                }
                filter.is_one_of(column, values)
            }
            Narrows::Window(column, otherwise) => {
                let (prefix, date) = match sought.split_at_checked(2) {
                    Some((prefix @ ("eq" | "ne" | "gt" | "ge" | "lt" | "le"), date)) => {
                        (prefix, date)
                    }
                    _ => ("eq", sought),
                };
                let (from, to) = span(date)
                    .ok_or_else(|| refused("expected YYYY-MM-DD or an ISO 8601 instant"))?;
                let (from, to) = match prefix {
                    "ne" => {
                        let expected = "use a range instead of a negation";
                        return Err(refused(expected).coded("not-supported"));
                    }
                    "gt" => (Some(to), None),
                    "ge" => (Some(from), None),
                    "lt" => (None, Some(from)),
                    "le" => (None, Some(to)),
                    _ => (Some(from), Some(to)),
                };
                match otherwise {
                    None => filter.within(column, from, to),
                    Some(otherwise) => {
                        let these = Filter::default().within(column, from, to);
                        let without = Filter::default().is_set(column, false);
                        filter.either([these, without.within(otherwise, from, to)])
                    }
                }
            }
            Narrows::Day(column) => {
                let day = day(sought).ok_or_else(|| refused("expected YYYY-MM-DD"))?;
                filter.is(column, day)
            }
            Narrows::Beginning(column) => filter.starts_with(column, sought),
            Narrows::Part(columns) => {
                let part = |column: &&'static str| Filter::default().contains(column, sought);
                filter.either(columns.iter().map(part))
            }
            Narrows::By(narrows) => {
                let found = several(sought).and_then(|values| {
                    let values = values.into_iter().map(plain);
                    let found = values.map(|value| narrows(Filter::default(), &value));
                    found.collect::<Result<Vec<_>, _>>()
                });
                filter.either(found.map_err(|expected| refused(&expected))?)
            }
        })
    }
}

/// An identifier, by itself or, where the kind of resource is known, with that before it. What was
/// expected instead when it is none.
pub fn id(sought: &str, kind: Option<&str>) -> Result<Uuid, String> {
    let id = match (kind, sought.split_once('/')) {
        (Some(kind), Some((given, id))) if given == kind => id,
        (Some(kind), Some(_)) => return Err(format!("expected {kind}/{{id}} or a bare id")),
        _ => sought,
    };
    let id = Uuid::try_parse(id).ok().filter(|_| has_format("uuid", id));
    id.ok_or_else(|| "expected a UUID".to_owned())
}

/// The values of a parameter that can have several, of which any one is enough. What was expected instead when
/// there is nothing beside a comma, or when there are too many.
fn several(sought: &str) -> Result<Vec<&str>, String> {
    let values: Vec<_> = sought.split(separates(',')).collect();
    if values.contains(&"") {
        return Err("expected a value on each side of a comma".to_owned());
    }
    if values.len() > AT_MOST {
        return Err(format!("expected at most {AT_MOST} values"));
    }
    Ok(values)
}

/// Whether a character separates two parts of a text, for [`str::split`], which asks about one after the other.
/// Behind a backslash it is part of a value.
fn separates(separator: char) -> impl FnMut(char) -> bool {
    let mut is_part = false;
    move |character| {
        let separates = character == separator && !is_part;
        is_part = character == '\\' && !is_part;
        separates
    }
}

/// A value without the backslashes before what has a meaning of its own in a search.
fn plain(value: &str) -> String {
    let mut characters = value.chars().peekable();
    let mut plain = String::new();
    while let Some(character) = characters.next() {
        let meant = characters.next_if(|next| character == '\\' && r"\,|$".contains(*next));
        plain.push(meant.unwrap_or(character));
    }
    plain
}

/// `code` has any system, `system|code` that one and `|code` none. `system|` is any code of the system.
fn token(columns: &[(&'static str, System)], sought: &str) -> Filter {
    let mut parts = sought.splitn(2, separates('|')).map(plain);
    let first = parts.next().unwrap_or_default();
    let (system, code) = match parts.next() {
        Some(code) => (Some(first), code),
        None => (None, first),
    };
    let found = columns.iter().filter_map(|&(column, of)| {
        let these = match &*code {
            "" => Filter::default().is_set(column, true),
            code => Filter::default().is(column, code),
        };
        match (&system, of) {
            (None, _) => Some(these),
            (Some(system), System::Always(only)) => (system == only).then_some(these),
            (Some(system), System::In(column)) => Some(these.is(column, system)),
        }
    });
    // Without a column of that system this is one of none, which no row is.
    Filter::default().either(found)
}

/// A day that there is, in a year the database has room for.
fn day(text: &str) -> Option<Day> {
    let day = has_format("date", text).then(|| text.parse::<Day>());
    day?.ok().filter(|day| day.year() > 0)
}

/// The first moment that a date stands for, and the first after it. A day is all of it in UTC, and a
/// moment the millisecond it is written with.
fn span(text: &str) -> Option<(Instant, Instant)> {
    let (from, length) = match day(text) {
        Some(day) => (day.begins(), SignedDuration::from_hours(24)),
        None => {
            let text = Some(text).filter(|text| has_format("date-time", text))?;
            let moment = text.parse().ok().or_else(|| end(text))?;
            (moment, SignedDuration::from_millis(1))
        }
    };
    // Neither before the first year nor after the last there is something to find, or a way to ask.
    let to = from.checked_add(length).unwrap_or(Timestamp::MAX);
    (from.day().year() > 0).then(|| (from, to.into()))
}

/// The last moment there is, when this is one of the hours of the last day that come after it.
fn end(text: &str) -> Option<Instant> {
    let pieces = Pieces::parse(text).ok()?;
    let ahead = SignedDuration::from_secs(pieces.to_numeric_offset()?.seconds().into());
    let in_utc = pieces
        .date()
        .to_datetime(pieces.time()?)
        .checked_sub(ahead)
        .ok()?;
    (in_utc.date() == Date::MAX).then(|| Timestamp::MAX.into())
}
