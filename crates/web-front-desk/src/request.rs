//! Reads a request for a time: "tomorrow afternoon with Okafor, 45 minutes".
//!
//! It fills in the fields below the sentence and decides nothing. Which times are free is found out from the fields,
//! whoever has filled them in, so a sentence and a hand on every field cannot lead to different answers.
//!
//! What the words leave open stays open. A name that two clinicians have, or an hour that can be in the morning or in
//! the afternoon, comes back as a [`Question`]. A wrong time that is read without a doubt looks like an answer, and that
//! is worse than none.
//!
//! The words are those of the reader's language and stand in its texts.

use std::collections::HashSet;
use std::ops::Range;

use jiff::civil::{Date, Time};
use openrunic_i18n::{Language, say};
use openrunic_schema::Day;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;
use uuid::Uuid;

/// What the sentence says.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Reading {
    /// The day it names.
    pub day: Option<Day>,
    pub not_before: Edge,
    pub not_after: Edge,
    /// How many minutes it asks for.
    pub minutes: Option<u32>,
    pub with: Option<Uuid>,
    pub questions: Vec<Question>,
}

/// One end of the time that somebody has.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum Edge {
    /// The sentence says nothing about it.
    #[default]
    Unsaid,
    /// It is open: the afternoon has no end. So "afternoon" takes away the noon of "morning".
    Open,
    At(Time),
}

/// What somebody has to look at before they book.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Question {
    /// These clinicians have the name that was said.
    With(Vec<Uuid>),
    /// The hour could be in the morning or in the afternoon.
    NotBefore(u32),
    /// The same for the other end.
    NotAfter(u32),
}

/// How long a visit can be.
pub(crate) const LENGTHS: std::ops::RangeInclusive<u32> = 5..=240;

/// A name with fewer letters is found in too much: "Li" is in "clinic".
const LETTERS_OF_A_NAME: usize = 3;

/// A month is known by as many letters.
const LETTERS_OF_A_MONTH: usize = 3;

/// Reads `said`. `today` is the day of the site, and `clinicians` are those that somebody can be booked with.
pub(crate) fn read<'a>(
    t: Language,
    said: &str,
    today: Day,
    clinicians: impl IntoIterator<Item = (Uuid, &'a str)>,
) -> Reading {
    let words = Words::of(said).with_minutes(t);
    let noon = Time::constant(12, 0, 0, 0);
    let [(_, morning), (_, afternoon)] = halves(t);
    let after = phrases(say!(t, "schedule.findAvailable.words.after"));
    let before = phrases(say!(t, "schedule.findAvailable.words.before"));
    let mut reading = Reading::default();
    let from = words.bound(t, &after, &before);
    let to = words.bound(t, &before, &after);
    // "After 9 in the morning" says which 9 it is, and goes on until the evening.
    let mut parts = words.clone();
    for bound in [&from, &to].into_iter().flatten() {
        let said = parts.0.get_mut(bound.half.clone()).unwrap_or_default();
        said.iter_mut().for_each(String::clear);
    }
    // In Spanish "tarde" is the afternoon, and "no más tarde de las 11" is not in it.
    let ends = [after, before].concat();
    let (parts, all) = (parts.without(&ends), words.without(&ends));
    if parts.say(&morning) {
        (reading.not_before, reading.not_after) = (Edge::Open, Edge::At(noon));
    }
    if parts.say(&afternoon) {
        (reading.not_before, reading.not_after) = (Edge::At(noon), Edge::Open);
    }
    // "Morning, but not before 9" has said which 9 it is, and "from 2 until 5 in the afternoon" which 2.
    let is_open = |bound: &Bound| {
        let named = if bound.time < noon {
            &morning
        } else {
            &afternoon
        };
        bound.is_open && !all.say(named)
    };
    if let Some(bound) = from {
        reading.not_before = Edge::At(bound.time);
        let asks = is_open(&bound).then_some(Question::NotBefore(bound.hour));
        reading.questions.extend(asks);
    }
    if let Some(bound) = to {
        reading.not_after = Edge::At(bound.time);
        let asks = is_open(&bound).then_some(Question::NotAfter(bound.hour));
        reading.questions.extend(asks);
    }
    match words.names(clinicians).as_slice() {
        [] => {}
        [with] => reading.with = Some(*with),
        several => reading.questions.push(Question::With(several.to_vec())),
    }
    // The parts of the day are taken out first. In Spanish "mañana" is tomorrow and "por la mañana" the morning, as it is
    // in "las 9 de la mañana", and whoever asks for this morning must not be shown tomorrow.
    let without = words.without(&[morning, afternoon].concat());
    let tomorrow = phrases(say!(t, "schedule.findAvailable.words.tomorrow"));
    if without.say(&tomorrow) {
        reading.day = today.tomorrow().ok().map(Day::from);
    } else if without.say(&phrases(say!(t, "schedule.findAvailable.words.today"))) {
        reading.day = Some(today);
    }
    reading.minutes = words.minutes(t).filter(|minutes| LENGTHS.contains(minutes));
    reading
}

/// The words of a sentence as they are compared: small letters without accents, and nothing between them. So "p.m."
/// and "PM" are read alike, and "Núñez" is found from a device that has left the accents out.
#[derive(Clone)]
struct Words(Vec<String>);

/// The phrases of a list in the texts, "half an hour, half hour", each as its words.
fn phrases(list: &str) -> Vec<Vec<String>> {
    let phrases = list.split(',').map(|phrase| Words::of(phrase).0);
    phrases.filter(|phrase| !phrase.is_empty()).collect()
}

/// The words for both halves of the day: "in the morning" and "in the afternoon".
fn halves(t: Language) -> [(Half, Vec<Vec<String>>); 2] {
    [
        (
            Half::Morning,
            say!(t, "schedule.findAvailable.words.morning"),
        ),
        (
            Half::Afternoon,
            say!(t, "schedule.findAvailable.words.afternoon"),
        ),
    ]
    .map(|(half, list)| (half, phrases(list)))
}

/// What stands between two blanks, with its figures made clear. "10.30" is a time, and gets its colon. "15/8", "15.8.2026"
/// and "1/2" are none. A single sign stands for them, so that no number in them is taken for an hour or for minutes.
fn clear(part: &str) -> String {
    let part = part.trim_matches(|sign: char| !sign.is_alphanumeric());
    let end = part.find(|sign: char| !sign.is_ascii_digit() && sign != '.');
    let (clock, _) = part.split_at(end.unwrap_or(part.len()));
    if clock
        .split_once('.')
        .is_some_and(|(_, minute)| minute.len() == 2)
    {
        return part.replacen('.', ":", 1);
    }
    let is_number = |part: &str| part.parse::<u32>().is_ok();
    let has_numbers = |between: char, least: usize| {
        part.split(between).count() >= least && part.split(between).all(is_number)
    };
    // "9-11" are two hours, and "2026-08-15" is a day.
    if has_numbers('/', 2) || has_numbers('.', 2) || has_numbers('-', 3) {
        return ":".to_owned();
    }
    part.to_owned()
}

/// A time after a word such as "after".
struct Bound {
    time: Time,
    /// The hour as it was said.
    hour: u32,
    /// Whether it could be in the morning or in the afternoon.
    is_open: bool,
    /// Where the words stand that say which it is, see [`Said`].
    half: Range<usize>,
}

impl Words {
    fn of(text: &str) -> Self {
        let plain: String = text
            .nfd()
            .filter(|sign| !is_combining_mark(*sign))
            .collect();
        let is_word = |sign: char| sign.is_alphanumeric() || sign == ':';
        let plain = plain.to_lowercase();
        let plain: Vec<_> = plain.split_whitespace().map(clear).collect();
        let words = plain
            .iter()
            .flat_map(|part| part.split(|sign| !is_word(sign)));
        Self(
            words
                .filter(|word| !word.is_empty())
                .map(str::to_owned)
                .collect(),
        )
    }

    /// The length of the longest of these phrases that stands at this place.
    fn at(&self, place: usize, phrases: &[Vec<String>]) -> Option<usize> {
        let rest = self.0.get(place..).unwrap_or_default();
        let found = phrases.iter().filter(|phrase| rest.starts_with(phrase));
        found.map(Vec::len).max()
    }

    fn say(&self, phrases: &[Vec<String>]) -> bool {
        (0..self.0.len()).any(|place| self.at(place, phrases).is_some())
    }

    fn without(&self, phrases: &[Vec<String>]) -> Self {
        let mut left = Vec::new();
        let mut place = 0;
        while let Some(word) = self.0.get(place) {
            match self.at(place, phrases) {
                Some(length) => place += length,
                None => {
                    left.push(word.clone());
                    place += 1;
                }
            }
        }
        Self(left)
    }

    /// The same with the minutes of an hour in figures when they are said in words: "half past 9" is "9:30", and "las 10
    /// menos cuarto" is "9:45".
    fn with_minutes(&self, t: Language) -> Self {
        let mut said = format!(" {} ", self.0.join(" "));
        // The longer number comes first, because "half past 12" begins like "half past 1".
        for hour in (1..24).rev() {
            let before = if hour == 1 { 12 } else { hour - 1 };
            let hour = hour.to_string();
            let half_past = say!(t, "schedule.findAvailable.words.halfPast", hour = hour);
            let quarter_past = say!(t, "schedule.findAvailable.words.quarterPast", hour = hour);
            let quarter_to = say!(t, "schedule.findAvailable.words.quarterTo", hour = hour);
            for (list, time) in [
                (half_past, format!(" {hour}:30")),
                (quarter_past, format!(" {hour}:15")),
                (quarter_to, format!(" {before}:45")),
            ] {
                for phrase in phrases(&list) {
                    said = said.replace(&format!(" {}", phrase.join(" ")), &time);
                }
            }
        }
        Self(said.split_whitespace().map(str::to_owned).collect())
    }

    /// The same with each number as a word of its own: "45min" is "45 min". A time such as "16:30" stays one word.
    fn apart(&self) -> Self {
        let parts = self.0.iter().flat_map(|word| {
            let end = word.find(|sign: char| !sign.is_ascii_digit() && sign != ':');
            let (number, rest) = word.split_at(end.unwrap_or(word.len()));
            [number, rest]
        });
        let parts = parts.filter(|part| !part.is_empty());
        Self(parts.map(str::to_owned).collect())
    }

    /// A number of at most so many digits at this place with one of these phrases after it, "2 hours", and the place
    /// behind both.
    fn number(&self, place: usize, digits: usize, phrases: &[Vec<String>]) -> Option<(u32, usize)> {
        let number = self.0.get(place).filter(|word| word.len() <= digits)?;
        let after = place + 1;
        Some((number.parse().ok()?, after + self.at(after, phrases)?))
    }

    /// The minutes at this place when their word is left out, as in "1 hour 30". Nobody plans a visit to the minute, so
    /// 13 are none in "1 hour 13". In "1 hour, 10 am" it is a time and in "1 hour, 15 August" a day. The 10 of "1 hour 10
    /// in the afternoon" are minutes, because there is no such hour in it.
    fn bare_minutes(&self, t: Language, place: usize) -> Option<u32> {
        let said = self.0.get(place).filter(|said| said.len() == 2)?;
        let minutes = said.parse().ok()?;
        let others = phrases(say!(t, "schedule.findAvailable.words.noMinutes"));
        let is_another = self.at(place + 1, &others).is_some() || self.is_a_day(t, place);
        let is_length = !is_another && !self.says_a_time(t, place);
        (is_length && minutes < 60 && minutes % 5 == 0).then_some(minutes)
    }

    /// Whether a number of two digits at this place is an hour, because the half of the day stands beside it: "10 pm", "10
    /// in the morning". In words that is no hour of an afternoon.
    fn says_a_time(&self, t: Language, place: usize) -> bool {
        let time = self.time(t, place);
        time.is_some_and(|time| {
            let has_a_half = match time.half {
                Some(Half::Morning) => true,
                Some(Half::Afternoon) => time.words.is_empty(),
                None => false,
            };
            has_a_half && (1..=12).contains(&time.hour)
        })
    }

    /// Whether the number at this place is the day of a date: "15 August", "August 15", "15 de agosto". "15:30" is none.
    fn is_a_day(&self, t: Language, place: usize) -> bool {
        let said = self.0.get(place);
        if said.is_none_or(|said| said.parse::<u32>().is_err()) {
            return false;
        }
        let of = phrases(say!(t, "schedule.findAvailable.words.ofMonth"));
        let behind = place + 1;
        let behind = behind + self.at(behind, &of).unwrap_or_default();
        let before = place.checked_sub(1);
        let mut beside = before.into_iter().chain([behind]);
        beside.any(|place| self.is_a_month(t, place))
    }

    /// Whether the word at this place is a month: "August" or "Aug". The dates it is looked for in have a year as well, and
    /// nobody says an hour right before one.
    fn is_a_month(&self, t: Language, place: usize) -> bool {
        let is_in = |said: &String, month| {
            let date = Self::of(&t.long_date(Date::constant(2026, month, 1)));
            date.0.iter().any(|word| word.starts_with(said))
        };
        let said = self.0.get(place);
        let said = said.filter(|said| said.len() >= LETTERS_OF_A_MONTH);
        said.is_some_and(|said| (1..=12).any(|month| is_in(said, month)))
    }

    /// How long the visit is to take.
    ///
    /// What stands right behind the hours belongs to them: "1 hour 30 minutes", "1 hour 30", "an hour and a half".
    /// Minutes in another place are a second length, and which one is meant stays open.
    fn minutes(&self, t: Language) -> Option<u32> {
        let [minutes, hours, half_hour, one_hour, and, and_a_half] = [
            say!(t, "schedule.findAvailable.words.minutes"),
            say!(t, "schedule.findAvailable.words.hours"),
            say!(t, "schedule.findAvailable.words.halfHour"),
            say!(t, "schedule.findAvailable.words.oneHour"),
            say!(t, "schedule.findAvailable.words.and"),
            say!(t, "schedule.findAvailable.words.andAHalf"),
        ]
        .map(phrases);
        let words = self.apart();
        let places = || 0..words.0.len();
        let is_half = words.say(&half_hour);
        let whole = places().find_map(|place| {
            if let Some((hours, after)) = words.number(place, 1, &hours) {
                return Some((hours * 60, after));
            }
            // "Half an hour" has "an hour" in it.
            let length = words.at(place, &one_hour).filter(|_| !is_half)?;
            Some((60, place + length))
        });
        let Some((whole, after)) = whole else {
            let said = places().find_map(|place| words.number(place, 3, &minutes));
            let said = said.map(|(minutes, _)| minutes);
            return said.or(is_half.then_some(30));
        };
        if words.at(after, &and_a_half).is_some() {
            return Some(whole + 30);
        }
        let behind = after + words.at(after, &and).unwrap_or_default();
        match words.number(behind, 3, &minutes) {
            Some((minutes, _)) => Some(whole + minutes),
            None if words.say(&minutes) => None,
            None => Some(whole + words.bare_minutes(t, behind).unwrap_or_default()),
        }
    }

    /// The time after one of these words, with at most two words between them: "after 2", "antes de las 16:30". The day of
    /// a date is none, as in "after 15 August". In "after 15 August 2 pm" the 2 says itself what it is.
    ///
    /// `opposite` are the words for the other end. "Not before 2" has "before" in it and says the contrary.
    fn bound(
        &self,
        t: Language,
        phrases: &[Vec<String>],
        opposite: &[Vec<String>],
    ) -> Option<Bound> {
        let is_opposite = |place: usize, after: usize| {
            let covers = |from: usize| {
                self.at(from, opposite)
                    .is_some_and(|long| from + long >= after)
            };
            (0..place).any(covers)
        };
        let time = (0..self.0.len()).find_map(|place| {
            let after = place + self.at(place, phrases)?;
            let is_time = |place, time: &Said| time.half.is_some() || !self.is_a_day(t, place);
            let time = |place| self.time(t, place).filter(|time| is_time(place, time));
            let here = (after..=after + 2).find_map(time);
            here.filter(|_| !is_opposite(place, after))
        })?;
        time.read()
    }

    /// Which half of the day the words at this place name, "in the morning" or "o'clock in the morning", and where.
    fn half(&self, t: Language, place: usize) -> (Option<Half>, Range<usize>) {
        let others = phrases(say!(t, "schedule.findAvailable.words.noMinutes"));
        let place = place + self.at(place, &others).unwrap_or_default();
        let mut halves = halves(t).into_iter();
        let said = halves.find_map(|(half, words)| Some((half, self.at(place, &words)?)));
        said.map_or((None, place..place), |(half, length)| {
            (Some(half), place..place + length)
        })
    }

    /// The time that stands at this place: "2", "2:30", "2pm", "2p m", "2 p m", "14h", "2 in the afternoon". "20 minutes"
    /// are none.
    fn time(&self, t: Language, place: usize) -> Option<Said> {
        let minutes = phrases(say!(t, "schedule.findAvailable.words.minutes"));
        let word = self.0.get(place)?;
        let end = word.find(|sign: char| !sign.is_ascii_digit() && sign != ':');
        let (clock, attached) = word.split_at(end.unwrap_or(word.len()));
        let (hour, minute) = clock.split_once(':').unwrap_or((clock, "00"));
        let is_time = (1..=2).contains(&hour.len()) && minute.len() == 2 && !minute.contains(':');
        let next = |ahead| self.0.get(place + ahead).map(String::as_str);
        let (half, words) = match (attached, next(1), next(2)) {
            ("am", ..) | ("a", Some("m"), _) | ("", Some("am"), _) | ("", Some("a"), Some("m")) => {
                (Some(Half::Morning), 0..0)
            }
            ("pm", ..) | ("p", Some("m"), _) | ("", Some("pm"), _) | ("", Some("p"), Some("m")) => {
                (Some(Half::Afternoon), 0..0)
            }
            ("", ..) if self.at(place + 1, &minutes).is_some() => return None,
            ("" | "h", ..) => self.half(t, place + 1),
            _ => return None,
        };
        is_time.then_some(Said {
            hour: hour.parse().ok()?,
            minute: minute.parse().ok()?,
            half,
            words,
        })
    }

    /// Whoever has the most words of their name in the sentence. "Bayo Okafor" is Bayo, also when there is an Ada Okafor.
    fn names<'a>(&self, clinicians: impl IntoIterator<Item = (Uuid, &'a str)>) -> Vec<Uuid> {
        let said: HashSet<&String> = self.0.iter().collect();
        let mut most = 1;
        let mut found = Vec::new();
        for (clinician, name) in clinicians {
            let name: HashSet<String> = Self::of(name).0.into_iter().collect();
            let is_said =
                |part: &&String| part.chars().count() >= LETTERS_OF_A_NAME && said.contains(*part);
            let count = name.iter().filter(is_said).count();
            if count > most {
                found.clear();
                most = count;
            }
            if count == most {
                found.push(clinician);
            }
        }
        found
    }
}

/// Which half of the day somebody has named.
#[derive(Clone, Copy)]
enum Half {
    Morning,
    Afternoon,
}

/// A time as it was said.
struct Said {
    hour: u32,
    minute: u32,
    half: Option<Half>,
    /// Where the words stand that say which half it is. "am" and "pm" are none of them.
    words: Range<usize>,
}

impl Said {
    /// An hour from 12 on, and one with "am" or "pm", is what it says. Of the others 7 to 11 are taken for the morning
    /// and 1 to 6 for the afternoon, because that is when a clinic is open, and somebody has to look at it.
    fn read(&self) -> Option<Bound> {
        let hour = match self.half {
            // In Spanish the 12 of the morning is noon, and the 16 of the afternoon is said as well.
            Some(_) if !self.words.is_empty() && !(1..12).contains(&self.hour) => self.hour,
            Some(_) if !(1..=12).contains(&self.hour) => return None,
            Some(Half::Morning) => self.hour % 12,
            Some(Half::Afternoon) => self.hour % 12 + 12,
            None if (1..=6).contains(&self.hour) => self.hour + 12,
            None => self.hour,
        };
        let hour = i8::try_from(hour).ok()?;
        Some(Bound {
            time: Time::new(hour, i8::try_from(self.minute).ok()?, 0, 0).ok()?,
            hour: self.hour,
            is_open: self.half.is_none() && (1..12).contains(&self.hour),
            half: self.words.clone(),
        })
    }
}
