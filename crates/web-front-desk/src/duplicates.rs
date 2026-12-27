//! Whether somebody is registered already.
//!
//! A second record splits the history of a person: the allergy that one doctor has written down is not there when the
//! next one looks. So the form compares what is typed with who is there, and holds the registration when it is almost
//! certainly the same person. Somebody can still say that it is not.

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

/// How many people of a similar name are compared.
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

/// Whether the registration has to wait until somebody has looked.
pub(crate) fn is_certain(matches: &[Match]) -> bool {
    matches.iter().any(|found| found.score >= CERTAIN)
}

/// Asks for everybody of a similar name, and compares them with what is typed.
pub(crate) async fn find(visit: &Visit, draft: &Draft) -> Answer<Vec<Match>> {
    let name = draft.family_name.trim();
    // One letter is the beginning of half the practice.
    if name.chars().count() < 2 {
        return Ok(Vec::new());
    }
    let query = PatientQuery {
        q: Some(name.to_owned()),
        paging: Paging {
            page: 1,
            page_size: COMPARED,
        },
        ..PatientQuery::default()
    };
    let known = visit
        .find::<Rows<PatientAnswer>>(path::PATIENTS, &query)
        .await?;
    Ok(compare(draft, known.data))
}

/// Those who might be the same person, the most likely first.
fn compare(draft: &Draft, known: Vec<PatientAnswer>) -> Vec<Match> {
    let matches = known.into_iter().map(|patient| {
        let there: Vec<_> = SIGNS
            .iter()
            .filter(|sign| (sign.is_there)(draft, &patient))
            .collect();
        Match {
            patient,
            score: there.iter().map(|sign| sign.weight).sum(),
            reasons: there.iter().map(|sign| sign.reason).collect(),
        }
    });
    let mut matches: Vec<_> = matches.filter(|found| found.score >= SIMILAR).collect();
    matches.sort_by_cached_key(|found| (Reverse(found.score), plain(&found.patient.name.family)));
    matches.truncate(SHOWN);
    matches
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

/// Who it might be, why, and the way to their records.
pub(crate) fn panel(visit: &Visit, form: &Form<'_, Draft>, matches: &[Match]) -> Html {
    let t = visit.t;
    let today = Instant::from(visit.now).day();
    let is_certain = is_certain(matches);
    let (title, body) = if is_certain {
        (
            say!(t, "patients.duplicate.blockingTitle"),
            say!(t, "patients.duplicate.blockingBody"),
        )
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
                ul class="or-duplicates__list" {
                    @for Match { patient, reasons, .. } in matches {
                        li class="or-duplicates__item" id={ "duplicate-" (patient.id) } {
                            div class="or-duplicates__identity" {
                                p class="or-body-lg" { (patient.name.listing()) }
                                p class="or-small" {
                                    span class="or-mono" { (format::mrn(&patient.mrn)) }
                                    " · " (format::date(t, patient.birth_date))
                                    " · " (format::age(t, patient.birth_date, today))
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
                @if is_certain {
                    (is_another.checkbox(say!(t, "patients.duplicate.overrideLabel")))
                }
            },
            ..Card::default()
        })
    }
}
