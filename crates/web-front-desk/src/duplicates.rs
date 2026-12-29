//! Whether somebody is registered already.
//!
//! A second record splits the history of a person: the allergy that one doctor has written down is not there when the
//! next one looks. So the form compares what is typed with who is there, and holds the registration when it is almost
//! certainly the same person. Somebody can still say that it is not.
//!
//! Whoever is there is asked for in two ways. A name that was heard wrongly is not in the right one, and a short name is
//! in more names than are compared, but the date of birth finds them. When it was typed wrongly, the name does.

use std::cmp::Reverse;

use maud::{Html, html};
use openrunic_api_core::{Page as Rows, Paging};
use openrunic_api_patients::path;
use openrunic_api_patients::patients::{PatientAnswer, PatientQuery};
use openrunic_app_core::{Answer, Form, Visit, field, format};
use openrunic_i18n::{Message, message, say};
use openrunic_schema::Instant;
use openrunic_ui::{Badge, Button, ButtonVariant, Card, Icon, Press, Size};
use unicode_normalization::UnicodeNormalization;

use crate::chart;
use crate::registration::Draft;

/// How much has to speak for it before somebody is shown.
const SIMILAR: u32 = 3;

/// How much has to speak for it before the registration is held.
const CERTAIN: u32 = 8;

/// Whoever sees more than three does not read them.
const SHOWN: usize = 3;

/// How many people with the family name in theirs are compared. Of those who were born on the same day it is everybody,
/// because they are few.
const COMPARED: u32 = 50;

/// The digits of a telephone number without the code of the country.
const NATIONAL_DIGITS: usize = 10;

/// Something that speaks for two records being the same person.
struct Sign {
    reason: Message,
    weight: u32,
    is_there: fn(&Draft, &PatientAnswer) -> bool,
}

/// The date of birth and the given name say most. A family name is shared by whole families, and a telephone by
/// everybody in a house.
const SIGNS: [Sign; 6] = [
    Sign {
        reason: message!("patients.duplicate.similarFamilyName"),
        weight: 1,
        is_there: |draft, patient| is_similar(&draft.family_name, &patient.name.family),
    },
    Sign {
        reason: message!("patients.duplicate.similarGivenName"),
        weight: 1,
        is_there: |draft, patient| {
            let is_similar = given_names(patient).any(|name| is_similar(&draft.given_name, name));
            is_similar && !has_given_name(draft, patient)
        },
    },
    Sign {
        reason: message!("patients.duplicate.sameFamilyName"),
        weight: 2,
        is_there: |draft, patient| is_same(&draft.family_name, &patient.name.family),
    },
    Sign {
        reason: message!("patients.duplicate.samePhone"),
        weight: 2,
        is_there: |draft, patient| {
            let typed = digits(&draft.phone_mobile);
            let known = digits(patient.telecom.phone_mobile.as_deref().unwrap_or_default());
            typed.len() >= NATIONAL_DIGITS && typed == known
        },
    },
    Sign {
        reason: message!("patients.duplicate.sameGivenName"),
        weight: 3,
        is_there: has_given_name,
    },
    Sign {
        reason: message!("patients.duplicate.sameBirthDate"),
        weight: 3,
        is_there: |draft, patient| draft.birth_date.trim() == patient.birth_date.to_string(),
    },
];

/// Somebody who is registered, and what speaks for it being the same person.
pub(crate) struct Match {
    patient: PatientAnswer,
    score: u32,
    reasons: Vec<Message>,
}

/// What came out of it.
#[derive(Default)]
pub(crate) struct Compared {
    /// Those who might be the same person, the most likely first.
    matches: Vec<Match>,
    /// Whether there may be more people like this than were compared.
    has_more: bool,
}

impl Compared {
    /// Whether the registration has to wait until somebody has looked.
    pub fn is_certain(&self) -> bool {
        self.matches.iter().any(|found| found.score >= CERTAIN)
    }

    /// Whether there is nothing to say.
    pub fn is_empty(&self) -> bool {
        self.matches.is_empty() && !self.has_more
    }
}

/// Asks for everybody of a similar name and for everybody who was born on the same day, and compares them with what is
/// typed.
pub(crate) async fn find(visit: &Visit, draft: &Draft) -> Answer<Compared> {
    let mut known = Compared::default();
    let name = draft.family_name.trim();
    // One letter is the beginning of half the practice.
    if name.chars().count() > 1 {
        let query = PatientQuery {
            q: Some(name.to_owned()),
            paging: Paging {
                page_size: COMPARED,
                ..Paging::default()
            },
            ..PatientQuery::default()
        };
        let named = visit
            .find::<Rows<PatientAnswer>>(path::PATIENTS, &query)
            .await?;
        known.has_more = named.page.total > named.len() as u64;
        let named = named.data.into_iter();
        let named = named.map(|patient| compare(draft, patient));
        known.matches = named.filter(|found| found.score >= SIMILAR).collect();
    }
    if let Ok(birth_date) = draft.birth_date.trim().parse() {
        let query = PatientQuery {
            birth_date: Some(birth_date),
            ..PatientQuery::default()
        };
        let mut born = match visit.all::<PatientAnswer>(path::PATIENTS, &query).await {
            // Whoever the name has found still counts. It may be this person for certain.
            Err(_) if !known.matches.is_empty() => {
                known.has_more = true;
                Vec::new()
            }
            born => born?,
        };
        let is_new = |id| known.matches.iter().all(|found| found.patient.id != id);
        born.retain(|patient| is_new(patient.id));
        let born = born.into_iter().map(|patient| compare(draft, patient));
        // Several people are born on one day, so something else has to speak for these as well.
        known
            .matches
            .extend(born.filter(|found| found.reasons.len() > 1));
    }
    let order = |found: &Match| (Reverse(found.score), plain(&found.patient.name.family));
    known.matches.sort_by_cached_key(order);
    known.matches.truncate(SHOWN);
    Ok(known)
}

/// Somebody who is registered, with what speaks for them being the person that is typed.
fn compare(draft: &Draft, patient: PatientAnswer) -> Match {
    let there: Vec<_> = SIGNS
        .iter()
        .filter(|sign| (sign.is_there)(draft, &patient))
        .collect();
    Match {
        patient,
        score: there.iter().map(|sign| sign.weight).sum(),
        reasons: there.iter().map(|sign| sign.reason).collect(),
    }
}

/// What a name is compared as. The same letter can be written in two ways, with its accent or beside it.
fn plain(name: &str) -> String {
    name.trim().to_lowercase().nfc().collect()
}

/// An empty name is nobody's.
fn is_same(typed: &str, known: &str) -> bool {
    let typed = plain(typed);
    !typed.is_empty() && typed == plain(known)
}

/// Whether two names differ by one slip of the finger. It is another sign than the same name, and never both.
fn is_similar(typed: &str, known: &str) -> bool {
    let (typed, known) = (plain(typed), plain(known));
    !typed.is_empty() && !known.is_empty() && typed != known && is_one_slip(&typed, &known)
}

/// The names somebody is called by.
fn given_names(patient: &PatientAnswer) -> impl Iterator<Item = &str> {
    [
        Some(patient.name.given.as_str()),
        patient.name.preferred.as_deref(),
    ]
    .into_iter()
    .flatten()
}

fn has_given_name(draft: &Draft, patient: &PatientAnswer) -> bool {
    given_names(patient).any(|name| is_same(&draft.given_name, name))
}

/// One letter more, one less, another one, or two that have changed places.
fn is_one_slip(one: &str, other: &str) -> bool {
    let (one, other): (Vec<char>, Vec<char>) = (one.chars().collect(), other.chars().collect());
    let begins = one
        .iter()
        .zip(&other)
        .take_while(|(one, other)| one == other)
        .count();
    let (one, other) = (
        one.get(begins..).unwrap_or_default(),
        other.get(begins..).unwrap_or_default(),
    );
    let ends = one
        .iter()
        .rev()
        .zip(other.iter().rev())
        .take_while(|(one, other)| one == other)
        .count();
    let middle = |rest: &[char]| rest.get(..rest.len() - ends).unwrap_or_default().to_vec();
    match (middle(one).as_slice(), middle(other).as_slice()) {
        ([_] | [], [_] | []) => true,
        ([a, b], [c, d]) => a == d && b == c,
        _ => false,
    }
}

/// The digits that somebody dials. Some write the code of the country in front of them, and some do not.
fn digits(phone: &str) -> String {
    let digits: String = phone.chars().filter(char::is_ascii_digit).collect();
    match digits.strip_prefix('1') {
        Some(national) if national.len() == NATIONAL_DIGITS => national.to_owned(),
        _ => digits,
    }
}

/// Who it might be, why, and the way to their records. When not everybody was compared, it says that too.
pub(crate) fn panel(visit: &Visit, form: &Form<'_, Draft>, known: &Compared) -> Html {
    let t = visit.t;
    let today = Instant::from(visit.now).day();
    let is_certain = known.is_certain();
    let more = say!(t, "patients.duplicate.moreBody");
    let (title, body) = if is_certain {
        (
            say!(t, "patients.duplicate.blockingTitle"),
            say!(t, "patients.duplicate.blockingBody"),
        )
    } else if known.matches.is_empty() {
        (say!(t, "patients.duplicate.moreTitle"), more)
    } else {
        (
            say!(t, "patients.duplicate.similarTitle"),
            say!(t, "patients.duplicate.similarBody"),
        )
    };
    let is_another = field!(form.is_another_person);
    html! {
        (Card {
            overline: say!(t, "patients.duplicate.overline"),
            title,
            class: "or-duplicates",
            id: "duplicates",
            body: html! {
                // It is only said at once when it stops somebody. Otherwise it would talk into every key they press.
                p class="or-body" role=[is_certain.then_some("alert")] { (body) }
                @if !known.matches.is_empty() {
                    ul class="or-duplicates__list" {
                        @for Match { patient, reasons, .. } in &known.matches {
                            li class="or-duplicates__item" id={ "duplicate-" (patient.id) } {
                                div class="or-duplicates__identity" {
                                    p class="or-body-lg" { (patient.name.listing()) }
                                    p class="or-small" {
                                        span class="or-mono" { (format::mrn(&patient.mrn)) }
                                        " · " (format::date(t, patient.birth_date))
                                        " · " (format::age(t, patient.birth_date, patient.deceased_at, today))
                                    }
                                    div class="or-duplicates__reasons" {
                                        @for reason in reasons {
                                            (Badge { label: t.text(*reason), ..Badge::default() })
                                        }
                                    }
                                }
                                (Button {
                                    label: say!(t, "patients.duplicate.open"),
                                    name: &say!(t, "patients.duplicate.openFor", name = patient.name.full()),
                                    icon: Some(Icon::FolderOpen),
                                    variant: ButtonVariant::Secondary,
                                    size: Size::Small,
                                    press: Press::Open(&chart(patient.id)),
                                    ..Button::default()
                                })
                            }
                        }
                    }
                    @if known.has_more { p class="or-body" { (more) } }
                }
                @if is_certain {
                    (is_another.checkbox(say!(t, "patients.duplicate.overrideLabel")))
                }
            },
            ..Card::default()
        })
    }
}
