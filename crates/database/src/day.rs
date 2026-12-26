//! The demo practice at work, on whatever day it is.
//!
//! `seed/day.jsonl` gives the practice of [`demo`] a clinic day: people who wait, who sit in a room
//! or are with a clinician, results nobody has looked at, a full inbox, claims in every state, and
//! what the audit log says about it. It is written like `demo.jsonl`, with this to know besides:
//!
//! - **A row that `demo.jsonl` has already is corrected.** Such a line has the identifier and the
//!   columns that are different, and one that is null is emptied. That is how both files can speak of
//!   the same patients while `demo.jsonl` stays as the tests of the other crates know it.
//! - **It is 10:20.** What is said to have happened, happened before that, and money that a payer
//!   sends next week is not here yet.
//! - **The staff have ordinary names**, because the tests of the pages know them by these. What could
//!   lead to somebody, such as an address, a telephone or an identifier, is as [`demo`] wants it.
//! - **Every site keeps UTC**, so a visit at nine is at nine on the days the clocks change as well.
//! - **Every date moves along** with the day the practice is laid out for, except when somebody was
//!   born. A date inside a sentence says how it is to be written: `{2026-08-18|%A}` is a weekday.

use std::{collections::BTreeMap, fmt::Write};

use jiff::SignedDuration;
use openrunic_schema::Day;
use serde::de::Error as _;
use serde_json::Value;
use uuid::Uuid;

use crate::{
    Database, Error,
    demo::{self, Row},
    tables::{Table, records::AuditEvent},
};

/// The day both files are written for.
const WRITTEN_FOR: &str = "2026-08-17";

/// The columns whose date stays what it is.
const BORN: [&str; 2] = ["birthDate", "subscriberBirthDate"];

impl Database {
    /// Adds the demo practice in the middle of the clinic day that is given, and answers with how
    /// many rows each table got.
    ///
    /// Somebody who wants to look around finds people in the waiting room, whatever day it is.
    ///
    /// # Errors
    ///
    /// When the database refuses a row, as it does when the practice is there already, or when
    /// there is no calendar for that day. Then nothing is added.
    pub async fn demonstrate(&self, today: Day) -> Result<Vec<(String, usize)>, Error> {
        add(self, demo::PRACTICE, &rows(), today).await
    }
}

/// Every line of both files.
pub(crate) fn rows() -> String {
    [demo::ROWS, include_str!("../seed/day.jsonl")].concat()
}

/// Adds the rows to a practice that is new, laid out around a day.
pub(crate) async fn add(
    database: &Database,
    id: Uuid,
    rows: &str,
    today: Day,
) -> Result<Vec<(String, usize)>, Error> {
    demo::write(database, id, laid_out(rows, today)?).await
}

/// The rows of each table, with the corrections made and every date where it belongs.
fn laid_out(rows: &str, today: Day) -> Result<Vec<(String, Vec<Row>)>, Error> {
    let days = today.duration_since(*serde_json::from_value::<Day>(WRITTEN_FOR.into())?);
    let mut tables: Vec<(String, Vec<Row>)> = Vec::new();
    for line in rows.lines() {
        let mut line = serde_json::from_str(line)?;
        moved(&mut line, days)?;
        for (table, row) in serde_json::from_value::<BTreeMap<String, Row>>(line)? {
            let Some((_, rows)) = tables.iter_mut().find(|(name, _)| *name == table) else {
                tables.push((table, vec![row]));
                continue;
            };
            match rows
                .iter_mut()
                .find(|known| known.get("id") == row.get("id"))
            {
                Some(corrected) => corrected.extend(row),
                None => rows.push(row),
            }
        }
    }
    for (table, rows) in &mut tables {
        for row in &mut *rows {
            if let Some(made) = row.get("createdAt").cloned() {
                row.entry("updatedAt").or_insert(made);
            }
        }
        if table == AuditEvent::NAME {
            rows.sort_by_key(|row| row.get("occurredAt").map(Value::to_string));
        }
    }
    Ok(tables)
}

/// Moves every date there is, except the one on which somebody was born.
fn moved(value: &mut Value, days: SignedDuration) -> Result<(), Error> {
    match value {
        Value::String(text) => *text = redated(text, days)?,
        Value::Array(items) => {
            for item in items {
                moved(item, days)?;
            }
        }
        Value::Object(fields) => {
            for (name, value) in fields {
                if !BORN.contains(&name.as_str()) {
                    moved(value, days)?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

/// A text that begins with a date, or has one inside a sentence, with that date moved.
fn redated(text: &str, days: SignedDuration) -> Result<String, Error> {
    let later = |date: Day| {
        date.checked_add(days)
            .map_err(|_| Error::Unreadable(serde_json::Error::custom("a day without a calendar")))
    };
    if let Some((date, rest)) = text.split_at_checked(10)
        && let Ok(date) = date.parse()
    {
        return Ok(format!("{}{rest}", later(date)?));
    }
    let mut parts = text.split('{');
    let mut written = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let found = part.split_once('}').and_then(|(inside, rest)| {
            let (date, form) = inside.split_once('|')?;
            Some((date.parse().ok()?, form, rest))
        });
        match found {
            Some((date, form, rest)) => write!(written, "{}{rest}", later(date)?.strftime(form))
                .map_err(|_| {
                    Error::Unreadable(serde_json::Error::custom("not a form of a date"))
                })?,
            None => written.extend(["{", part]),
        }
    }
    Ok(written)
}
