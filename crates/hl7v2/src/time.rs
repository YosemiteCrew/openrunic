//! HL7 dates and times.

use chrono::{DateTime, NaiveDate, TimeDelta, Utc};

use crate::Error;

/// A date, or a date and a time, whichever was written.
///
/// HL7 writes `YYYYMMDDHHMMSS[.S...][+/-ZZZZ]` and truncates it from the right to say less. `19940302`
/// is a date and `199403020930` is a date and a time, and the difference matters: a date read as an
/// instant moves a day for anybody not on UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Timestamp {
    /// A day, with no time on it.
    Date(NaiveDate),
    /// A moment.
    Instant(DateTime<Utc>),
}

impl From<NaiveDate> for Timestamp {
    fn from(date: NaiveDate) -> Self {
        Self::Date(date)
    }
}

impl From<DateTime<Utc>> for Timestamp {
    fn from(instant: DateTime<Utc>) -> Self {
        Self::Instant(instant)
    }
}

impl Timestamp {
    /// Reads a timestamp at whatever precision it was written, or `None` when nothing was.
    ///
    /// A year or a month without a day is its first day, and a time without an offset is one in UTC.
    ///
    /// # Errors
    ///
    /// When it is not one, or names a day or a time that does not exist.
    pub fn read(value: &str) -> Result<Option<Self>, Error> {
        Ok(Written::read(value)?.map(|written| written.timestamp))
    }

    /// The day as the sender wrote it, whatever time and offset came with it.
    ///
    /// A date of birth sent as `19940302233000-0500` is the second of March. Taking the day out of
    /// the instant would make it the third, and a date of birth that moves stops matching the patient
    /// on the other side.
    ///
    /// # Errors
    ///
    /// As [`Timestamp::read`].
    pub fn read_day(value: &str) -> Result<Option<NaiveDate>, Error> {
        Ok(Written::read(value)?.map(|written| written.day))
    }

    /// A date as a date, and an instant in UTC.
    #[must_use]
    pub fn write(self) -> String {
        match self {
            Self::Date(date) => date.format("%Y%m%d").to_string(),
            Self::Instant(instant) => instant.format("%Y%m%d%H%M%S+0000").to_string(),
        }
    }
}

struct Written {
    day: NaiveDate,
    timestamp: Timestamp,
}

impl Written {
    fn read(value: &str) -> Result<Option<Self>, Error> {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let malformed = || Error::NotATime(value.to_owned());
        let impossible = || Error::ImpossibleTime(value.to_owned());

        let (written, offset) = match trimmed.find(['+', '-']) {
            Some(at) => {
                let (written, zone) = trimmed.split_at(at);
                (written, Some(offset(zone).ok_or_else(malformed)?))
            }
            None => (trimmed, None),
        };
        // Fractions of a second are read past. Nothing on a chart is ordered by them.
        let digits = match written.split_once('.') {
            Some((digits, fraction)) if is_digits(fraction) => digits,
            Some(_) => return Err(malformed()),
            None => written,
        };
        if !is_digits(digits) || !matches!(digits.len(), 4 | 6 | 8 | 10 | 12 | 14) {
            return Err(malformed());
        }

        let pair = |at: usize| digits.get(at..at + 2).and_then(|pair| pair.parse().ok());
        let year = digits.get(..4).and_then(|year| year.parse().ok());
        let day = year
            .and_then(|year| {
                NaiveDate::from_ymd_opt(year, pair(4).unwrap_or(1), pair(6).unwrap_or(1))
            })
            .ok_or_else(impossible)?;
        let Some(hour) = pair(8) else {
            let timestamp = Timestamp::Date(day);
            return Ok(Some(Self { day, timestamp }));
        };

        let (minute, second) = (pair(10).unwrap_or(0), pair(12).unwrap_or(0));
        let past_midnight = i64::from(hour) * 3600 + i64::from(minute) * 60 + i64::from(second);
        // 24:00:00 is the midnight a day ends with. There is no 24:00:01.
        if minute > 59 || second > 59 || past_midnight > 86_400 {
            return Err(impossible());
        }
        let instant = day
            .and_time(chrono::NaiveTime::MIN)
            .and_utc()
            .checked_add_signed(TimeDelta::seconds(past_midnight))
            .and_then(|local| {
                local.checked_sub_signed(match offset {
                    None => TimeDelta::zero(),
                    Some(offset) => offset?,
                })
            })
            .ok_or_else(impossible)?;
        Ok(Some(Self {
            day,
            timestamp: Timestamp::Instant(instant),
        }))
    }
}

/// `+0530` as an amount of time. The outer `None` is not an offset; the inner is not one that exists.
fn offset(zone: &str) -> Option<Option<TimeDelta>> {
    let sign = if zone.starts_with('-') { -1 } else { 1 };
    let digits = zone
        .get(1..)
        .filter(|digits| digits.len() == 4 && is_digits(digits))?;
    let hours: i64 = digits.get(..2)?.parse().ok()?;
    let minutes: i64 = digits.get(2..)?.parse().ok()?;
    let real = hours < 24 && minutes < 60;
    Some(real.then(|| TimeDelta::minutes(sign * (hours * 60 + minutes))))
}

fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}
