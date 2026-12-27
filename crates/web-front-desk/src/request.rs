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

use jiff::civil::Time;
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

/// Reads `said`. `today` is the day of the site, and `clinicians` are those that somebody can be booked with.
pub(crate) fn read<'a>(
    t: Language,
    said: &str,
    today: Day,
    clinicians: impl IntoIterator<Item = (Uuid, &'a str)>,
) -> Reading {
    let words = Words::of(said);
    let noon = Time::constant(12, 0, 0, 0);
    let (morning, afternoon) = (
        phrases(say!(t, "schedule.findAvailable.words.morning")),
        phrases(say!(t, "schedule.findAvailable.words.afternoon")),
    );
    let mut reading = Reading::default();
    if words.say(&morning) {
        (reading.not_before, reading.not_after) = (Edge::Open, Edge::At(noon));
    }
    if words.say(&afternoon) {
        (reading.not_before, reading.not_after) = (Edge::At(noon), Edge::Open);
    }
    let after = phrases(say!(t, "schedule.findAvailable.words.after"));
    let before = phrases(say!(t, "schedule.findAvailable.words.before"));
    if let Some(bound) = words.bound(&after, &before) {
        reading.not_before = Edge::At(bound.time);
        let asks = bound.is_open.then_some(Question::NotBefore(bound.hour));
        reading.questions.extend(asks);
    }
    if let Some(bound) = words.bound(&before, &after) {
        reading.not_after = Edge::At(bound.time);
        let asks = bound.is_open.then_some(Question::NotAfter(bound.hour));
        reading.questions.extend(asks);
    }
    match words.names(clinicians).as_slice() {
        [] => {}
        [with] => reading.with = Some(*with),
        several => reading.questions.push(Question::With(several.to_vec())),
    }
    // The parts of the day are taken out first. In Spanish "mañana" is tomorrow and "por la mañana" the morning, and
    // whoever asks for this morning must not be shown tomorrow.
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
struct Words(Vec<String>);

/// The phrases of a list in the texts, "half an hour, half hour", each as its words.
fn phrases(list: &str) -> Vec<Vec<String>> {
    let phrases = list.split(',').map(|phrase| Words::of(phrase).0);
    phrases.filter(|phrase| !phrase.is_empty()).collect()
}

/// A time after a word such as "after".
struct Bound {
    time: Time,
    /// The hour as it was said.
    hour: u32,
    /// Whether it could be in the morning or in the afternoon.
    is_open: bool,
}

impl Words {
    fn of(text: &str) -> Self {
        let plain: String = text
            .nfd()
            .filter(|sign| !is_combining_mark(*sign))
            .collect();
        let is_word = |sign: char| sign.is_alphanumeric() || sign == ':';
        let words = plain.to_lowercase();
        let words = words.split(|sign| !is_word(sign));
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

    /// A number of at most so many digits with one of these phrases after it, together or apart: "45min", "2 hours".
    fn number(&self, digits: usize, phrases: &[Vec<String>]) -> Option<u32> {
        self.0.iter().enumerate().find_map(|(place, word)| {
            let end = word.find(|sign: char| !sign.is_ascii_digit());
            let (number, unit) = word.split_at(end.unwrap_or(word.len()));
            let is_followed = if unit.is_empty() {
                self.at(place + 1, phrases).is_some()
            } else {
                let mut rest = vec![unit.to_owned()];
                rest.extend(self.0.iter().skip(place + 1).cloned());
                Self(rest).at(0, phrases).is_some()
            };
            let is_one = !number.is_empty() && number.len() <= digits && is_followed;
            is_one.then(|| number.parse().ok()).flatten()
        })
    }

    fn minutes(&self, t: Language) -> Option<u32> {
        let minutes = phrases(say!(t, "schedule.findAvailable.words.minutes"));
        let hours = phrases(say!(t, "schedule.findAvailable.words.hours"));
        let says = |list, minutes| self.say(&phrases(list)).then_some(minutes);
        self.number(3, &minutes)
            .or_else(|| self.number(1, &hours).map(|hours| hours * 60))
            .or_else(|| says(say!(t, "schedule.findAvailable.words.halfHour"), 30))
            .or_else(|| says(say!(t, "schedule.findAvailable.words.oneHour"), 60))
    }

    /// The time after one of these words, with at most two words between them: "after 2", "antes de las 16:30".
    ///
    /// `opposite` are the words for the other end. "Not before 2" has "before" in it and says the contrary.
    fn bound(&self, phrases: &[Vec<String>], opposite: &[Vec<String>]) -> Option<Bound> {
        let is_opposite = |place: usize, after: usize| {
            let covers = |from: usize| {
                self.at(from, opposite)
                    .is_some_and(|long| from + long >= after)
            };
            (0..place).any(covers)
        };
        let time = (0..self.0.len()).find_map(|place| {
            let after = place + self.at(place, phrases)?;
            let here = (after..=after + 2).find_map(|place| self.time(place));
            here.filter(|_| !is_opposite(place, after))
        })?;
        time.read()
    }

    /// The time that stands at this place: "2", "2:30", "2pm", "2 p m".
    fn time(&self, place: usize) -> Option<Said> {
        let word = self.0.get(place)?;
        let end = word.find(|sign: char| !sign.is_ascii_digit() && sign != ':');
        let (clock, attached) = word.split_at(end.unwrap_or(word.len()));
        let (hour, minute) = clock.split_once(':').unwrap_or((clock, "00"));
        let is_time = (1..=2).contains(&hour.len()) && minute.len() == 2 && !minute.contains(':');
        let half = match attached {
            "" => {
                let next = |ahead| self.0.get(place + ahead).map(String::as_str);
                match (next(1), next(2)) {
                    (Some("am"), _) | (Some("a"), Some("m")) => Some(Half::Morning),
                    (Some("pm"), _) | (Some("p"), Some("m")) => Some(Half::Afternoon),
                    _ => None,
                }
            }
            "am" => Some(Half::Morning),
            "pm" => Some(Half::Afternoon),
            _ => return None,
        };
        is_time.then_some(Said {
            hour: hour.parse().ok()?,
            minute: minute.parse().ok()?,
            half,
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
}

impl Said {
    /// An hour from 12 on, and one with "am" or "pm", is what it says. Of the others 7 to 11 are taken for the morning
    /// and 1 to 6 for the afternoon, because that is when a clinic is open, and somebody has to look at it.
    fn read(&self) -> Option<Bound> {
        let hour = match self.half {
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
        })
    }
}
