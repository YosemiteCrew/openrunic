//! The dashboard: what waits today, where the claims are, how old the debts are, and who has notes to sign.
//!
//! Every number is counted in what the API answers. Whoever may not see something does not see that it is missing
//! either: the readout is not there, because a nought in its place would be wrong.

use std::collections::BTreeMap;

use jiff::{SignedDuration, ToSpan};
use maud::{Html, html};
use openrunic_api_claims::claims::{ClaimAnswer, ClaimQuery, ClaimWindow};
use openrunic_api_claims::path::CLAIMS;
use openrunic_api_clinical::notes::{NoteAnswer, NoteQuery};
use openrunic_api_clinical::path::NOTES;
use openrunic_api_core::{Flag, Page as Rows, Paging};
use openrunic_api_orders::path::RESULTS;
use openrunic_api_orders::results::{ReportAnswer, ReportQuery};
use openrunic_api_patients::appointments::{AppointmentAnswer, AppointmentQuery};
use openrunic_api_patients::path::APPOINTMENTS;
use openrunic_api_payments::path::WORKLIST;
use openrunic_api_payments::worklist::{AgeingBucket, Worklist, WorklistEntry};
use openrunic_api_platform::users::UserAnswer;
use openrunic_app_core::{Answer, Failure, FailureKind, Visit, format};
use openrunic_database::tables::clinical::NoteState;
use openrunic_database::tables::financial::ClaimStatus;
use openrunic_database::tables::orders::AbnormalFlag;
use openrunic_database::tables::scheduling::AppointmentStatus;
use openrunic_i18n::{Language, Message, counted, message, say};
use openrunic_schema::{Day, Instant};
use openrunic_ui::{
    Badge, BadgeTone, Button, Card, Column, EmptyState, HeadingLevel, Icon, Press, Table,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use uuid::Uuid;

use crate::drawn::{self, Bar};
use crate::shared::known;
use crate::visits::{dollars, name, staff};

/// Where the claims and the debts are worked on.
const BILLING: &str = "/billing";

/// The days of the line on the first readout, today being the last.
const WEEK: i64 = 7;

/// How long a note may wait for its signature.
const TARGET: SignedDuration = SignedDuration::from_hours(48);

/// The states of a note that its author has not signed.
const UNSIGNED: [NoteState; 3] = [
    NoteState::Draft,
    NoteState::AiDraftReview,
    NoteState::Unsigned,
];

/// The states of a claim that was sent and that nobody has settled. A claim that is billed again is not among them: its
/// money is in the one that replaces it, and until that is sent no payer has been asked for it.
const OWED: [ClaimStatus; 5] = [
    ClaimStatus::Submitted,
    ClaimStatus::Acknowledged,
    ClaimStatus::Rejected,
    ClaimStatus::Denied,
    ClaimStatus::Partial,
];

/// How old a debt is, from the newest to the oldest. The number is the first day that is older.
const AGES: [(Message, i64); 4] = [
    (message!("reports.aging.to30"), 31),
    (message!("reports.aging.to60"), 61),
    (message!("reports.aging.to90"), 91),
    (message!("reports.aging.over90"), i64::MAX),
];

/// What the dashboard counts. Whatever somebody may not see is missing.
struct Today {
    /// The appointments of a week, without those that were called off.
    week: Option<Vec<AppointmentAnswer>>,
    /// The notes that their author has not signed.
    notes: Option<Vec<NoteAnswer>>,
    /// How many results nobody has looked at, and how many of these are not as they should be.
    results: Option<(u64, u64)>,
    drafts: Option<Vec<ClaimAnswer>>,
    /// The claims on which money is still to come.
    owed: Option<Vec<ClaimAnswer>>,
    /// The claims that were made this month.
    month: Option<Vec<ClaimAnswer>>,
    /// What patients owe, as the statements page works on it.
    statements: Option<Vec<WorklistEntry>>,
    staff: Vec<UserAnswer>,
}

impl Today {
    async fn of(visit: &Visit) -> Answer<Self> {
        let today = Instant::from(visit.now).day();
        let week = AppointmentQuery {
            from: Some(ago(today, WEEK - 1).begins()),
            to: Some(ago(today, -1).begins()),
            ..AppointmentQuery::default()
        };
        let called_off = [
            AppointmentStatus::Cancelled,
            AppointmentStatus::EnteredInError,
        ];
        let notes = UNSIGNED.map(|state| NoteQuery {
            state: Some(state),
            ..NoteQuery::default()
        });
        let claims = |status| ClaimQuery {
            status: Some(status),
            ..ClaimQuery::default()
        };
        let month = ClaimQuery {
            window: ClaimWindow::CreatedAt,
            from: Some(Day::from(today.first_of_month()).begins()),
            ..ClaimQuery::default()
        };
        let (weeks, months) = ([week], [month]);
        let (drafts, owed) = ([claims(ClaimStatus::Draft)], OWED.map(claims));
        // Each of them takes a while, and none needs another one.
        let (week, notes, all, abnormal, critical, drafts, owed, month, statements, staff) = tokio::join!(
            every::<_, AppointmentAnswer>(visit, APPOINTMENTS, &weeks),
            every(visit, NOTES, &notes),
            unseen(visit, None),
            unseen(visit, Some(AbnormalFlag::Abnormal)),
            unseen(visit, Some(AbnormalFlag::Critical)),
            every(visit, CLAIMS, &drafts),
            every(visit, CLAIMS, &owed),
            every(visit, CLAIMS, &months),
            visit.get::<Worklist>(WORKLIST),
            staff(visit),
        );
        let results = all?.zip(abnormal?).zip(critical?);
        let today = Self {
            week: week?.map(|mut week| {
                week.retain(|visit| !called_off.contains(&visit.status));
                week
            }),
            notes: notes?,
            results: results.map(|((all, abnormal), critical)| (all, abnormal + critical)),
            drafts: drafts?,
            owed: owed?,
            month: month?,
            statements: known(statements)?.map(|worklist| worklist.items),
            staff: staff?,
        };
        // Whoever may see none of it must not read that there is nothing.
        if today.is_closed() {
            return Err(Failure::new(FailureKind::Forbidden));
        }
        Ok(today)
    }

    /// Whether somebody may see nothing of what it counts.
    fn is_closed(&self) -> bool {
        self.week.is_none()
            && self.notes.is_none()
            && self.results.is_none()
            && self.drafts.is_none()
            && self.statements.is_none()
    }

    /// Whether the practice has not begun yet: nobody has come, and nothing waits.
    fn is_empty(&self) -> bool {
        fn nothing<Row>(rows: Option<&Vec<Row>>) -> bool {
            rows.is_none_or(Vec::is_empty)
        }
        nothing(self.week.as_ref())
            && nothing(self.notes.as_ref())
            && nothing(self.drafts.as_ref())
            && nothing(self.owed.as_ref())
            && nothing(self.month.as_ref())
            && nothing(self.statements.as_ref())
            && self.results.is_none_or(|(all, _)| all == 0)
    }
}

/// So many days before a day, or after it when the number is below zero.
fn ago(day: Day, days: i64) -> Day {
    day.checked_sub(days.days()).map_or(day, Day::from)
}

/// The rows of several lists together, or nothing when somebody may not see one of them.
async fn every<Query: Serialize + Sync, Row: DeserializeOwned>(
    visit: &Visit,
    list: &str,
    queries: &[Query],
) -> Answer<Option<Vec<Row>>> {
    let mut rows = Vec::new();
    for query in queries {
        let Some(more) = known(visit.all::<Row>(list, query).await)? else {
            return Ok(None);
        };
        rows.extend(more);
    }
    Ok(Some(rows))
}

/// How many results nobody has looked at. The list says how long it is, so one row of it is enough.
async fn unseen(visit: &Visit, abnormal_flag: Option<AbnormalFlag>) -> Answer<Option<u64>> {
    let query = ReportQuery {
        paging: Paging {
            page: 1,
            page_size: 1,
        },
        reviewed: Some(Flag::False),
        abnormal_flag,
        ..ReportQuery::default()
    };
    let found: Option<Rows<ReportAnswer>> = known(visit.find(RESULTS, &query).await)?;
    Ok(found.map(|found| found.page.total))
}

/// The part of the page with the dashboard.
pub(crate) async fn section(visit: &Visit) -> Answer<Html> {
    let subject = say!(visit.t, "reports.dashboardSubject");
    visit.part(subject, Today::of(visit).await, |today| draw(visit, &today))
}

fn draw(visit: &Visit, today: &Today) -> Html {
    let t = visit.t;
    if today.is_empty() {
        return html! {
            (EmptyState {
                title: say!(t, "reports.dashboard.empty.title"),
                message: say!(t, "reports.dashboard.empty.message"),
                icon: Some(Icon::ChartColumn),
                action: Some(html! {
                    (Button {
                        label: say!(t, "reports.dashboard.empty.action"),
                        press: Press::Open("/schedule"),
                        ..Button::default()
                    })
                }),
            })
        };
    }
    let day = Instant::from(visit.now).day();
    let debts = today
        .owed
        .as_ref()
        .zip(today.statements.as_ref())
        .map(|(claims, statements)| Debts::of(claims, statements, day));
    let readouts = [
        today.week.as_ref().map(|week| visits(t, week, day)),
        today.notes.as_ref().map(|notes| unsigned(visit, notes)),
        today.results.map(|results| results_to_review(t, results)),
        today
            .owed
            .as_ref()
            .zip(today.drafts.as_ref())
            .map(|(owed, drafts)| attention(t, owed, drafts)),
        debts.as_ref().map(|debts| receivable(t, debts)),
    ];
    let month = today.month.as_ref().map(|month| funnel(t, month));
    let ages = debts.as_ref().map(|debts| ageing(t, debts));
    html! {
        p class="or-small or-report__asof" {
            (say!(t, "reports.asOf", when = format::moment(t, visit.now)))
        }
        ul class="or-tiles" {
            @for readout in readouts.iter().flatten() { li { (readout.draw(t)) } }
        }
        @if month.is_some() || ages.is_some() {
            div class="or-report__pair" {
                @for card in [month, ages].iter().flatten() { (card) }
            }
        }
        @if let Some(notes) = &today.notes { (by_provider(visit, notes, &today.staff)) }
    }
}

/// One number of the dashboard, with the way to where it is worked on.
struct Readout {
    label: &'static str,
    value: String,
    /// What it is a number of, beside it.
    unit: &'static str,
    /// How that is, where the practice has a target. There is none for the others, and none is made up.
    state: Option<(&'static str, BadgeTone)>,
    detail: String,
    /// The same number on each of the last days.
    days: Option<Vec<usize>>,
    address: &'static str,
}

impl Readout {
    fn draw(&self, t: Language) -> Html {
        let is_bad = matches!(self.state, Some((_, BadgeTone::Danger)));
        html! {
            (Card {
                class: if is_bad { "or-stat or-stat--danger" } else { "or-stat" },
                body: html! {
                    p class="or-overline or-stat__label" { (self.label) }
                    p class="or-stat__value" {
                        span class="or-stat__number" { (self.value) }
                        // The space keeps a screen reader from making one word of both.
                        @if !self.unit.is_empty() { " " span class="or-small or-stat__unit" { (self.unit) } }
                    }
                    @if let Some((label, tone)) = self.state {
                        div class="or-stat__state" { (Badge { label, tone, ..Badge::default() }) }
                    }
                    p class="or-small or-stat__detail" { (self.detail) }
                    @if let Some(days) = &self.days {
                        div class="or-stat__trend" {
                            (drawn::line(days))
                            span class="or-caption or-stat__trend-label" {
                                (say!(
                                    t,
                                    "reports.tile.trend",
                                    days = t.number(days.len()),
                                    trend = t.text(drawn::trend(days))
                                ))
                            }
                        }
                    }
                    a class="or-stat__link" href=(self.address) {
                        (say!(t, "reports.tile.open", label = self.label))
                    }
                },
                ..Card::default()
            })
        }
    }
}

fn visits(t: Language, week: &[AppointmentAnswer], today: Day) -> Readout {
    let on = |day: Day| week.iter().filter(move |visit| visit.start.day() == day);
    let count = |states: &[AppointmentStatus]| {
        let visits = on(today).filter(|visit| states.contains(&visit.status));
        t.number(visits.count())
    };
    let days = (0..WEEK).rev().map(|days| on(ago(today, days)).count());
    Readout {
        label: say!(t, "reports.tile.visits"),
        value: t.number(on(today).count()).to_string(),
        unit: say!(t, "reports.tile.visits.unit"),
        state: None,
        detail: say!(
            t,
            "reports.tile.visits.detail",
            seen = count(&[AppointmentStatus::CheckedOut, AppointmentStatus::Fulfilled]),
            inRooms = count(&[AppointmentStatus::Roomed, AppointmentStatus::InProgress]),
            noShow = count(&[AppointmentStatus::Noshow])
        ),
        days: Some(days.collect()),
        address: "/schedule",
    }
}

/// How long a note has waited, and whether that is too long.
struct Waiting {
    days: i64,
    is_late: bool,
}

impl Waiting {
    fn of(visit: &Visit, since: Instant) -> Self {
        let waited = visit.now.duration_since(*since);
        Self {
            days: waited.as_hours() / 24,
            is_late: waited > TARGET,
        }
    }

    /// In words, with the colour that repeats them.
    fn state(&self, t: Language) -> (&'static str, BadgeTone) {
        if self.is_late {
            (say!(t, "reports.unsigned.late"), BadgeTone::Danger)
        } else {
            (say!(t, "reports.unsigned.onTarget"), BadgeTone::Success)
        }
    }
}

fn unsigned(visit: &Visit, notes: &[NoteAnswer]) -> Readout {
    let t = visit.t;
    let oldest = notes.iter().map(|note| note.created_at).min();
    let oldest = oldest.map(|since| Waiting::of(visit, since));
    let detail = match &oldest {
        Some(oldest) => counted!(
            t,
            "reports.tile.notes.oldest.one",
            "reports.tile.notes.oldest.other",
            oldest.days,
        ),
        None => say!(t, "reports.unsigned.none").to_owned(),
    };
    Readout {
        label: say!(t, "reports.tile.notes"),
        value: t.number(notes.len()).to_string(),
        unit: say!(t, "reports.tile.notes.unit"),
        state: oldest.map(|oldest| oldest.state(t)),
        detail,
        days: None,
        address: "/inbox",
    }
}

fn results_to_review(t: Language, (waiting, abnormal): (u64, u64)) -> Readout {
    Readout {
        label: say!(t, "reports.tile.results"),
        value: t.number(waiting).to_string(),
        unit: say!(t, "reports.tile.results.unit"),
        state: None,
        detail: say!(t, "reports.tile.results.detail", count = t.number(abnormal)),
        days: None,
        address: "/results",
    }
}

/// The claims somebody has to do something about: those that were denied or rejected, and the drafts in which something was
/// found that keeps them from being sent.
fn attention(t: Language, owed: &[ClaimAnswer], drafts: &[ClaimAnswer]) -> Readout {
    let denied = with(owed, ClaimStatus::Denied);
    let rejected = with(owed, ClaimStatus::Rejected);
    let failed = drafts.iter().filter(|claim| claim.status_reason.is_some());
    let failed = failed.count();
    Readout {
        label: say!(t, "reports.tile.claims"),
        value: t.number(denied + rejected + failed).to_string(),
        unit: say!(t, "reports.tile.claims.unit"),
        state: (denied + rejected > 0)
            .then(|| (say!(t, "reports.funnel.needsBiller"), BadgeTone::Danger)),
        detail: say!(
            t,
            "reports.tile.claims.detail",
            denied = t.number(denied),
            rejected = t.number(rejected),
            failed = t.number(failed)
        ),
        days: None,
        address: BILLING,
    }
}

fn with(claims: &[ClaimAnswer], status: ClaimStatus) -> usize {
    claims.iter().filter(|claim| claim.status == status).count()
}

/// What is owed, by how old it is.
struct Debts {
    payers: [i64; AGES.len()],
    patients: [i64; AGES.len()],
}

impl Debts {
    fn of(claims: &[ClaimAnswer], statements: &[WorklistEntry], today: Day) -> Self {
        let mut debts = Self {
            payers: [0; AGES.len()],
            patients: [0; AGES.len()],
        };
        for claim in claims {
            let since = claim.service_date.unwrap_or_else(|| claim.created_at.day());
            let days = today
                .since(*since)
                .map_or(0, |days| i64::from(days.get_days()));
            let age = AGES.iter().filter(|(_, older)| days >= *older).count();
            let totals = &claim.totals;
            // The part of the patient is in their statement, and it would count twice here.
            let settled = [
                totals.paid_cents,
                totals.adjusted_cents,
                totals.patient_responsibility_cents,
            ];
            let settled: i64 = settled.into_iter().map(i64::from).sum();
            if let Some(sum) = debts.payers.get_mut(age) {
                *sum += i64::from(totals.charged_cents) - settled;
            }
        }
        for statement in statements {
            let [to_30, to_60, to_90, over_90] = &mut debts.patients;
            let sum = match statement.bucket {
                AgeingBucket::Current | AgeingBucket::To30 => to_30,
                AgeingBucket::To60 => to_60,
                AgeingBucket::To90 => to_90,
                AgeingBucket::Over90 => over_90,
            };
            *sum += i64::from(statement.balance_cents);
        }
        debts
    }
}

fn receivable(t: Language, debts: &Debts) -> Readout {
    let patients: i64 = debts.patients.iter().sum();
    let payers: i64 = debts.payers.iter().sum();
    let amount = dollars(t, patients).text();
    Readout {
        label: say!(t, "reports.tile.owed"),
        value: dollars(t, payers + patients).text(),
        unit: "",
        state: None,
        detail: say!(t, "reports.tile.owed.detail", amount = amount),
        days: None,
        address: BILLING,
    }
}

/// How far the claims of this month have come. Each stage up to "Acknowledged" has all that ever got there, so none of them is
/// longer than the one before it. "Paid" and "Denied" have those that are there now.
fn funnel(t: Language, month: &[ClaimAnswer]) -> Html {
    let reached = |has: &dyn Fn(&ClaimAnswer) -> bool| {
        let claims = month
            .iter()
            .filter(|claim| claim.status != ClaimStatus::Void);
        claims.filter(|claim| has(claim)).count()
    };
    let denied = with(month, ClaimStatus::Denied);
    let stages = [
        (say!(t, "billing.claimStatus.captured"), reached(&|_| true)),
        (
            say!(t, "billing.claimStatus.scrubbed"),
            // One that was sent and went back to be put right is a draft once more.
            reached(&|claim| claim.status != ClaimStatus::Draft || claim.submitted_at.is_some()),
        ),
        (
            say!(t, "billing.claimStatus.submitted"),
            reached(&|claim| claim.submitted_at.is_some()),
        ),
        (
            say!(t, "billing.claimStatus.acknowledged"),
            reached(&|claim| claim.acknowledged_at.is_some()),
        ),
        (
            say!(t, "billing.claimStatus.paid"),
            with(month, ClaimStatus::Paid),
        ),
        (say!(t, "billing.claimStatus.denied"), denied),
    ];
    let last = stages.len() - 1;
    let stages = stages.into_iter().enumerate().map(|(at, (label, count))| {
        let is_urgent = at == last && denied > 0;
        Bar {
            label,
            value: i64::try_from(count).unwrap_or(i64::MAX),
            words: counted!(
                t,
                "reports.funnel.claims.one",
                "reports.funnel.claims.other",
                count,
            ),
            detail: if is_urgent {
                say!(t, "reports.funnel.needsBiller").to_owned()
            } else {
                String::new()
            },
            is_urgent,
        }
    });
    let stages: Vec<_> = stages.collect();
    html! {
        (Card {
            title: say!(t, "reports.claims.title"),
            level: HeadingLevel::H2,
            body: html! {
                p class="or-small" { (say!(t, "reports.claims.lead")) }
                (drawn::bars(say!(t, "reports.funnel.label"), &stages))
                a class="or-link" href=(BILLING) { (say!(t, "reports.claims.link")) }
            },
            ..Card::default()
        })
    }
}

fn ageing(t: Language, debts: &Debts) -> Html {
    let last = AGES.len() - 1;
    let sums = debts.payers.iter().zip(&debts.patients);
    let ages = AGES.iter().zip(sums).enumerate();
    let ages = ages.map(|(at, ((label, _), (payers, patients)))| Bar {
        label: t.text(*label),
        value: payers + patients,
        words: dollars(t, payers + patients).text(),
        detail: say!(
            t,
            "reports.aging.split",
            payer = dollars(t, *payers).text(),
            patient = dollars(t, *patients).text()
        ),
        is_urgent: at == last && payers + patients > 0,
    });
    let ages: Vec<_> = ages.collect();
    let title = say!(t, "reports.aging.title");
    html! {
        (Card {
            title,
            level: HeadingLevel::H2,
            body: html! {
                p class="or-small" { (say!(t, "reports.aging.lead")) }
                (drawn::bars(title, &ages))
                a class="or-link" href=(BILLING) { (say!(t, "reports.aging.link")) }
            },
            ..Card::default()
        })
    }
}

/// The notes that wait for one author.
struct Author {
    id: Uuid,
    name: String,
    notes: usize,
    oldest: Waiting,
}

/// Whose notes wait, the one with the oldest first.
fn by_provider(visit: &Visit, notes: &[NoteAnswer], staff: &[UserAnswer]) -> Html {
    let t = visit.t;
    let title = say!(t, "reports.unsigned.title");
    let mut authors: BTreeMap<Uuid, (usize, Instant)> = BTreeMap::new();
    for note in notes {
        let (count, oldest) = authors
            .entry(note.author_id)
            .or_insert((0, note.created_at));
        *count += 1;
        *oldest = note.created_at.min(*oldest);
    }
    let mut authors: Vec<_> = authors.into_iter().collect();
    authors.sort_by_key(|(_, (_, oldest))| *oldest);
    let authors = authors.into_iter().map(|(id, (notes, oldest))| Author {
        id,
        name: name(t, staff, id),
        notes,
        oldest: Waiting::of(visit, oldest),
    });
    let authors: Vec<_> = authors.collect();
    let columns = [
        Column {
            header: say!(t, "reports.unsigned.column.provider"),
            cell: &|author: &Author| html! { (author.name) },
            ..Column::default()
        },
        Column {
            header: say!(t, "reports.unsigned.column.unsigned"),
            numeric: true,
            cell: &|author| html! { (t.number(author.notes)) },
            ..Column::default()
        },
        Column {
            header: say!(t, "reports.unsigned.column.oldest"),
            cell: &|author| {
                let days = counted!(
                    t,
                    "reports.unsigned.days.one",
                    "reports.unsigned.days.other",
                    author.oldest.days,
                );
                html! { (days) }
            },
            ..Column::default()
        },
        Column {
            header: say!(t, "reports.unsigned.column.state"),
            cell: &|author| {
                let (label, tone) = author.oldest.state(t);
                html! { (Badge { label, tone, ..Badge::default() }) }
            },
            ..Column::default()
        },
    ];
    html! {
        (Card {
            // The table below is a region with this name already, and two of them would be told apart by nobody.
            heading: Some(html! { (title) }),
            level: HeadingLevel::H2,
            body: html! {
                @if authors.is_empty() {
                    p class="or-body" { (say!(t, "reports.unsigned.none")) }
                } @else {
                    (Table {
                        caption: title,
                        id: "unsigned",
                        rows: &authors,
                        row_id: &|author| format!("unsigned-{}", author.id),
                        columns: &columns,
                    })
                }
            },
            ..Card::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const NOBODY: &str = "00000000-0000-4000-8000-000000000001";

    fn day(text: &str) -> Day {
        text.parse().unwrap()
    }

    /// A claim over $100.00 whose service was on this day, of which nothing is settled unless `totals` says so.
    fn claim(service: &str, totals: Value) -> ClaimAnswer {
        let mut claim = json!({
            "id": NOBODY,
            "patientId": NOBODY,
            "encounterId": NOBODY,
            "coverageId": NOBODY,
            "payerId": NOBODY,
            "status": "SUBMITTED",
            "frequency": "ORIGINAL",
            "diagnosisCodes": [],
            "totals": {
                "chargedCents": 10_000,
                "paidCents": 0,
                "adjustedCents": 0,
                "patientResponsibilityCents": 0,
            },
            "secondaryOfId": null,
            "priorClaimId": null,
            "controlNumbers": null,
            "snapshot": null,
            "statusReason": null,
            "statusSince": "2026-08-01T00:00:00.000Z",
            "serviceDate": service,
            "submittedAt": null,
            "acknowledgedAt": null,
            "adjudicatedAt": null,
            "createdAt": "2026-08-12T09:00:00.000Z",
            "updatedAt": "2026-08-12T09:00:00.000Z",
        });
        for (name, cents) in totals.as_object().unwrap() {
            claim["totals"][name] = cents.clone();
        }
        serde_json::from_value(claim).unwrap()
    }

    fn statement(bucket: &str, cents: i32) -> WorklistEntry {
        let entry = json!({
            "statementId": NOBODY,
            "patientId": NOBODY,
            "status": "SENT",
            "balanceCents": cents,
            "currency": "USD",
            "daysOverdue": 0,
            "bucket": bucket,
            "noticesSent": 0,
            "lastNoticeAt": null,
            "action": "wait",
            "actionableAt": null,
            "lastPaymentAt": null,
            "lastPaymentCents": null,
        });
        serde_json::from_value(entry).unwrap()
    }

    #[test]
    fn a_payer_owes_what_nobody_has_paid_taken_off_or_left_to_the_patient() {
        let settled = json!({
            "paidCents": 6000,
            "adjustedCents": 1500,
            "patientResponsibilityCents": 2000,
        });
        // A payer can also add to what is owed, and that is an adjustment below nothing.
        let more = json!({ "adjustedCents": -250 });
        let claims = [claim("2026-08-10", settled), claim("2026-08-11", more)];
        let debts = Debts::of(&claims, &[], day("2026-08-12"));
        assert_eq!(debts.payers, [500 + 10_250, 0, 0, 0]);
        assert_eq!(debts.patients, [0; 4]);
    }

    #[test]
    fn a_claim_is_as_old_as_its_service_and_no_day_is_counted_twice() {
        for (service, expected) in [
            ("2026-08-20", 0),
            ("2026-08-12", 0),
            ("2026-07-13", 0),
            ("2026-07-12", 1),
            ("2026-06-13", 1),
            ("2026-06-12", 2),
            ("2026-05-14", 2),
            ("2026-05-13", 3),
            ("2020-01-01", 3),
        ] {
            let claims = [claim(service, json!({}))];
            let debts = Debts::of(&claims, &[], day("2026-08-12"));
            let mut payers = [0; 4];
            payers[expected] = 10_000;
            assert_eq!(debts.payers, payers, "{service}");
        }
    }

    #[test]
    fn a_claim_without_a_line_is_as_old_as_itself() {
        let mut claim = claim("2020-01-01", json!({}));
        claim.service_date = None;
        let debts = Debts::of(&[claim], &[], day("2026-09-15"));
        assert_eq!(debts.payers, [0, 10_000, 0, 0]);
    }

    #[test]
    fn what_patients_owe_stands_where_the_collections_have_it() {
        let statements = [
            statement("current", 1),
            statement("1-30", 20),
            statement("31-60", 300),
            statement("61-90", 4000),
            statement("90+", 50_000),
            statement("90+", 5),
        ];
        let debts = Debts::of(&[], &statements, day("2026-08-12"));
        assert_eq!(debts.patients, [21, 300, 4000, 50_005]);
        assert_eq!(debts.payers, [0; 4]);
    }

    #[test]
    fn a_claim_that_went_back_to_be_put_right_has_come_as_far_as_before() {
        let mut claim = claim("2026-08-10", json!({}));
        claim.status = ClaimStatus::Draft;
        let stages = |claim: &ClaimAnswer| {
            let drawn = funnel(Language::En, std::slice::from_ref(claim)).into_string();
            drawn.matches("1 claim<").count()
        };
        assert_eq!(stages(&claim), 1, "captured");
        claim.submitted_at = Some(claim.created_at);
        assert_eq!(stages(&claim), 3, "captured, scrubbed and submitted");
    }

    #[test]
    fn a_claim_that_was_rejected_needs_somebody_as_one_that_was_denied_does() {
        let with = |status| {
            let mut claim = claim("2026-08-10", json!({}));
            claim.status = status;
            claim
        };
        let mut failed = with(ClaimStatus::Draft);
        failed.status_reason = Some("The payer needs a referral.".to_owned());
        let drafts = [failed, with(ClaimStatus::Draft)];
        let said = |owed: &[ClaimAnswer]| {
            let tile = attention(Language::En, owed, &drafts);
            (tile.value, tile.detail, tile.state.is_some())
        };
        let (rejected, sent) = (with(ClaimStatus::Rejected), with(ClaimStatus::Submitted));
        let detail = "0 denied, 1 rejected, 1 failed to scrub".to_owned();
        assert_eq!(said(&[rejected, sent]), ("2".to_owned(), detail, true));
        let detail = "0 denied, 0 rejected, 1 failed to scrub".to_owned();
        assert_eq!(said(&[]), ("1".to_owned(), detail, false));
    }
}
