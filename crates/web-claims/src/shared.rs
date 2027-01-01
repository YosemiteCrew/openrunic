//! What the billing pages have in common: the readouts at the top, the chips that narrow a list down, the sums below a
//! table, and who a row is about.
//!
//! Statements and payments are screens of another crate, which takes all of this from here. The rules for it are the first
//! part of [`STYLES`](crate::STYLES).

use std::collections::BTreeSet;

use maud::{Html, html};
use openrunic_api_core::{Ids, Page as Rows, Paging};
use openrunic_api_patients::path::PATIENTS;
use openrunic_api_patients::patients::{PatientAnswer, PatientQuery};
use openrunic_app_core::format::{self, Money};
use openrunic_app_core::{Answer, FailureKind, Visit};
use openrunic_i18n::{Language, Number, say};
use openrunic_ui::VitalStat;
use uuid::Uuid;

/// The first page of billing, which leads to the others.
pub const BILLING: &str = "/billing";

/// How many the API can be asked for at once.
const AT_ONCE: usize = 100;

/// Those of these patients who are called like this, or whose number has this in it.
///
/// A search by name alone stays with the patients of the own sites. A list about money also has people whose record belongs
/// to another site, with their names, and a search in it has to find them too.
///
/// # Errors
///
/// When the API did not answer for some of them. "Nothing matches" would be wrong then.
pub async fn called(
    visit: &Visit,
    ids: impl IntoIterator<Item = Uuid>,
    words: &str,
) -> Answer<Vec<PatientAnswer>> {
    let ids: BTreeSet<_> = ids.into_iter().collect();
    let ids: Vec<_> = ids.into_iter().collect();
    let mut called = Vec::new();
    for some in ids.chunks(AT_ONCE) {
        let query = PatientQuery {
            paging: Paging {
                page_size: 100,
                ..Paging::default()
            },
            ids: Some(Ids(some.to_vec())),
            q: Some(words.to_owned()),
            ..PatientQuery::default()
        };
        let found: Rows<PatientAnswer> = visit.find(PATIENTS, &query).await?;
        called.extend(found.data);
    }
    Ok(called)
}

/// An amount on a charge, a claim or a remittance.
///
/// The API has no currency for these, because a practice bills all of its payers in one.
#[must_use]
pub fn dollars(t: Language, cents: impl Into<i64>) -> Money<'static> {
    Money::new(t, cents, "USD")
}

/// Amounts added up. There can be more of them than one amount has room for.
#[must_use]
pub fn sum(cents: impl IntoIterator<Item = i32>) -> i64 {
    cents.into_iter().map(i64::from).sum()
}

/// The readouts at the top of a page: how much money is where.
#[must_use]
pub fn strip(label: &str, readouts: &[VitalStat<'_>]) -> Html {
    html! {
        section class="or-strip" aria-label=(label) {
            @for readout in readouts { (readout) }
        }
    }
}

/// A button that narrows a list down to one kind of row, and says how much of it there is.
#[derive(Clone, Debug)]
pub struct Chip {
    /// What the field of the form says when somebody presses it. Nothing stands for every kind.
    pub value: &'static str,
    /// What the kind is called.
    pub label: &'static str,
    /// How many rows are of this kind, or what they come to.
    pub amount: String,
    /// Whether this is what the list shows.
    pub is_on: bool,
}

/// The chips above a list, for the inside of the form that asks for it. `name` is the field they fill in, and `label` says
/// what kinds they are.
#[must_use]
pub fn chips(name: &str, label: &str, chips: &[Chip]) -> Html {
    html! {
        fieldset class="or-filter-chips" aria-label=(label) {
            @for chip in chips {
                button type="submit" class="or-filter-chip" name=(name) value=(chip.value) aria-pressed=(chip.is_on) {
                    (chip.label) " " span class="or-mono" { (chip.amount) }
                }
            }
        }
    }
}

/// What the rows of a table or the parts of a record add up to.
#[must_use]
pub fn totals(rows: &[(&str, Money<'_>)]) -> Html {
    html! {
        dl class="or-totals" {
            @for (label, amount) in rows {
                div class="or-totals__row" { dt { (label) } dd { (amount) } }
            }
        }
    }
}

/// The buttons a page is about, and beside them why they cannot be pressed or what they are about to do.
#[must_use]
pub fn action(buttons: &Html, hint: &str) -> Html {
    html! {
        div class="or-billing__action" {
            (buttons)
            p class="or-caption or-billing__action-hint" { (hint) }
        }
    }
}

/// Who a row is about: the name as a list has it, with the number below.
///
/// A list of work can name somebody whose chart is out of reach for whoever reads it. The row stays, because it is
/// still work, and says that the name is missing.
#[must_use]
pub fn who(t: Language, patient: Option<&PatientAnswer>) -> Html {
    html! {
        span class="or-claim-patient" {
            @if let Some(patient) = patient {
                span { (patient.name.listing()) }
                span class="or-mono or-caption" { (format::mrn(&patient.mrn)) }
            } @else {
                span { (say!(t, "billing.patient.notShown")) }
            }
        }
    }
}

/// How long something has been waiting, and what to make of it, in words as well, because a colour alone says nothing to
/// many people.
#[must_use]
pub fn waiting(t: Language, days: i64, verdict: &str) -> Html {
    html! {
        span class="or-claim-age" {
            span class="or-mono" { (say!(t, "billing.claimTable.ageDays", days = t.number(days))) }
            span class="or-small" { (verdict) }
        }
    }
}

/// What somebody may not see is missing on the page. Every other failure is said.
pub(crate) fn known<T>(answer: Answer<T>) -> Answer<Option<T>> {
    match answer {
        Err(failure) if failure.kind == FailureKind::Forbidden => Ok(None),
        answer => answer.map(Some),
    }
}

/// How many units of a service were billed. It can be a part of one, such as one and a half hours.
pub(crate) fn units(t: Language, units: f64) -> String {
    Number::try_from(units).map_or_else(|_| units.to_string(), |units| t.exact_number(units))
}

/// What Enter presses in a form with several buttons, which is always the first of them.
///
/// This one only shows the page again. Without it somebody who confirms a number with Enter would press "Remove". It cannot
/// be seen or reached, because for everybody else there is a button that says what it does. `form` is the id of the form,
/// when it stands outside.
pub(crate) fn enter(form: &str) -> Html {
    html! {
        button type="submit" name="step" value="look" form=[(!form.is_empty()).then_some(form)]
            class="or-visually-hidden" tabindex="-1" aria-hidden="true" {}
    }
}

/// The cents in what somebody typed: `38`, `38.5` and `38.50`, and nothing else.
///
/// A comma is refused. It stands for thousands in one country and for the cents in another, and a guess would be wrong by
/// a factor of a hundred.
#[must_use]
pub fn cents(typed: &str) -> Option<i64> {
    let typed = typed.trim();
    let (whole, part) = typed.split_once('.').unwrap_or((typed, ""));
    let digits = |text: &str| text.bytes().all(|letter| letter.is_ascii_digit());
    if whole.is_empty() && part.is_empty() || !digits(whole) || !digits(part) || part.len() > 2 {
        return None;
    }
    let whole: i64 = format!("0{whole}").parse().ok()?;
    let part: i64 = format!("{part:0<2}").parse().ok()?;
    whole.checked_mul(100)?.checked_add(part)
}

#[cfg(test)]
mod tests;
