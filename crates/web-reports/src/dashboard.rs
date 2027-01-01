//! The dashboard: what waits today, where the claims are, how old the debts are, and who has notes to sign.
//!
//! Every number is counted in what the API answers. Whoever may not see something does not see that it is missing
//! either: the readout is not there, because a nought in its place would be wrong. Hardly anybody may open every chart,
//! so beside a number stands how much is in charts and accounts that are closed.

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
use openrunic_api_payments::worklist::{AgeingBucket, Worklist, WorklistEntry, WorklistQuery};
use openrunic_api_platform::users::UserAnswer;
use openrunic_app_core::format::{self, Money, beside, sums};
use openrunic_app_core::{Answer, Failure, FailureKind, Visit};
use openrunic_database::tables::clinical::NoteState;
use openrunic_database::tables::financial::ClaimStatus;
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
    /// How many results nobody has looked at, and how many of these are abnormal or critical.
    results: Option<(u64, u64)>,
    drafts: Option<Vec<ClaimAnswer>>,
    /// The claims on which money is still to come.
    owed: Option<Vec<ClaimAnswer>>,
    /// The claims that were made this month.
    month: Option<Vec<ClaimAnswer>>,
    /// What patients owe, as the statements page works on it.
    statements: Option<Vec<WorklistEntry>>,
    staff: Vec<UserAnswer>,
    closed: Closed,
}

/// How much more there is of each in charts and accounts that are closed to whoever looks. It is in none of the numbers,
/// and beside each of them stands how much that is.
#[derive(Default, PartialEq, Eq)]
struct Closed {
    notes: u64,
    results: u64,
    drafts: u64,
    owed: u64,
    month: u64,
    statements: u64,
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
        let worklist = WorklistQuery {
            leave_out_closed: Some(Flag::True),
            ..WorklistQuery::default()
        };
        let (weeks, months) = ([week], [month]);
        let (drafts, owed) = ([claims(ClaimStatus::Draft)], OWED.map(claims));
        // Each of them takes a while, and none needs another one.
        let (week, notes, waiting, flagged, drafts, owed, month, statements, staff) = tokio::join!(
            every::<_, AppointmentAnswer>(visit, APPOINTMENTS, &weeks),
            every(visit, NOTES, &notes),
            unseen(visit, None),
            unseen(visit, Some(Flag::True)),
            every(visit, CLAIMS, &drafts),
            every(visit, CLAIMS, &owed),
            every(visit, CLAIMS, &months),
            visit.find::<Worklist>(WORKLIST, &worklist),
            staff(visit),
        );
        let (notes, closed_notes) = notes?.unzip();
        let (waiting, closed_results) = waiting?.unzip();
        let results = waiting.zip(flagged?.map(|(flagged, _)| flagged));
        let (drafts, closed_drafts) = drafts?.unzip();
        let (owed, closed_owed) = owed?.unzip();
        let (month, closed_month) = month?.unzip();
        let statements = known(statements)?;
        let closed_statements = statements.as_ref().and_then(|worklist| worklist.left_out);
        let today = Self {
            week: week?.map(|(mut week, _)| {
                week.retain(|visit| !called_off.contains(&visit.status));
                week
            }),
            notes,
            results,
            drafts,
            owed,
            month,
            statements: statements.map(|worklist| worklist.items),
            staff: staff?,
            closed: Closed {
                notes: closed_notes.unwrap_or_default(),
                results: closed_results.unwrap_or_default(),
                drafts: closed_drafts.unwrap_or_default(),
                owed: closed_owed.unwrap_or_default(),
                month: closed_month.unwrap_or_default(),
                statements: closed_statements.unwrap_or_default(),
            },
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
            && self.results.is_none_or(|(waiting, _)| waiting == 0)
            && nothing(self.drafts.as_ref())
            && nothing(self.owed.as_ref())
            && nothing(self.month.as_ref())
            && nothing(self.statements.as_ref())
            && self.closed == Closed::default()
    }
}

/// So many days before a day, or after it when the number is below zero.
fn ago(day: Day, days: i64) -> Day {
    day.checked_sub(days.days()).map_or(day, Day::from)
}

/// The rows of several lists together and how many more are closed to whoever looks, or nothing when somebody may not see
/// one of the lists.
async fn every<Query: Serialize + Sync, Row: DeserializeOwned>(
    visit: &Visit,
    list: &str,
    queries: &[Query],
) -> Answer<Option<(Vec<Row>, u64)>> {
    let (mut rows, mut closed) = (Vec::new(), 0);
    for query in queries {
        let Some((more, left_out)) = known(visit.all_open::<Row>(list, query).await)? else {
            return Ok(None);
        };
        rows.extend(more);
        closed += left_out;
    }
    Ok(Some((rows, closed)))
}

/// How many results nobody has looked at, and how many more are in closed charts. There can be thousands, and the list says
/// how long it is. So one row of it is enough.
///
/// How far from normal one is, is judged as in the queue that the number leads to: a critical value counts in a report
/// without a flag of its own as well.
async fn unseen(visit: &Visit, flagged: Option<Flag>) -> Answer<Option<(u64, u64)>> {
    let query = ReportQuery {
        paging: Paging {
            page_size: 1,
            leave_out_closed: Some(Flag::True),
            ..Paging::default()
        },
        flagged,
        reviewed: Some(Flag::False),
        ..ReportQuery::default()
    };
    let found: Option<Rows<ReportAnswer>> = known(visit.find(RESULTS, &query).await)?;
    Ok(found.map(|found| (found.page.total, found.left_out.unwrap_or_default())))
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
    let closed = &today.closed;
    let closed_debts = closed.owed + closed.statements;
    let readouts = [
        today.week.as_ref().map(|week| visits(t, week, day)),
        today
            .notes
            .as_ref()
            .map(|notes| unsigned(visit, notes, closed.notes)),
        today
            .results
            .map(|results| results_to_review(t, results, closed.results)),
        today
            .owed
            .as_ref()
            .zip(today.drafts.as_ref())
            .map(|(owed, drafts)| attention(t, owed, drafts, closed.owed + closed.drafts)),
        debts
            .as_ref()
            .map(|debts| receivable(t, debts, closed_debts)),
    ];
    let month = today.month.as_ref();
    let month = month.map(|month| funnel(t, month, closed.month));
    let ages = debts.as_ref().map(|debts| ageing(t, debts, closed_debts));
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
        @if let Some(notes) = &today.notes { (by_provider(visit, notes, &today.staff, closed.notes)) }
        @if closed.notes + closed.results > 0 {
            p class="or-caption" { (say!(t, "common.closed.charts.who")) }
        }
        @if closed_debts + closed.drafts + closed.month > 0 {
            p class="or-caption" { (say!(t, "common.closed.accounts.who")) }
        }
    }
}

/// Beside a number: how much more there is that is closed to whoever looks.
fn not_counted(t: Language, closed: u64) -> Html {
    html! {
        @if closed > 0 {
            p class="or-small" {
                (counted!(t, "reports.closed.one", "reports.closed.other", closed))
            }
        }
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
    /// How much more there is that is closed to whoever looks.
    closed: u64,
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
                    (not_counted(t, self.closed))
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
        closed: 0,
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

fn unsigned(visit: &Visit, notes: &[NoteAnswer], closed: u64) -> Readout {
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
        None if closed > 0 => String::new(),
        None => say!(t, "reports.unsigned.none").to_owned(),
    };
    Readout {
        label: say!(t, "reports.tile.notes"),
        value: t.number(notes.len()).to_string(),
        unit: say!(t, "reports.tile.notes.unit"),
        state: oldest.map(|oldest| oldest.state(t)),
        detail,
        closed,
        days: None,
        address: "/inbox",
    }
}

fn results_to_review(t: Language, (waiting, flagged): (u64, u64), closed: u64) -> Readout {
    Readout {
        label: say!(t, "reports.tile.results"),
        value: t.number(waiting).to_string(),
        unit: say!(t, "reports.tile.results.unit"),
        state: None,
        detail: say!(t, "reports.tile.results.detail", count = t.number(flagged)),
        closed,
        days: None,
        address: "/results",
    }
}

/// The claims somebody has to do something about: those that were denied or rejected, and the drafts in which something was
/// found that keeps them from being sent.
fn attention(t: Language, owed: &[ClaimAnswer], drafts: &[ClaimAnswer], closed: u64) -> Readout {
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
        closed,
        days: None,
        address: BILLING,
    }
}

fn with(claims: &[ClaimAnswer], status: ClaimStatus) -> usize {
    claims.iter().filter(|claim| claim.status == status).count()
}

/// What is owed, by how old it is.
struct Debts<'a> {
    /// What payers owe altogether. A claim has no currency of its own, and counts in dollars.
    payers: [i64; AGES.len()],
    /// What patients owe: each balance with its currency.
    patients: [Vec<(&'a str, i64)>; AGES.len()],
    /// Whether that is something else than what their statements say.
    counted_once: bool,
}

impl<'a> Debts<'a> {
    fn of(claims: &[ClaimAnswer], statements: &'a [WorklistEntry], today: Day) -> Self {
        let mut debts = Self {
            payers: [0; AGES.len()],
            patients: Default::default(),
            counted_once: statements.iter().any(WorklistEntry::is_worked_out),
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
        // One that is paid is on the list as well, and nobody owes anything in its currency. What two of them ask for is owed
        // once, for as long as the older one says.
        let open = |statement: &&WorklistEntry| statement.adds() != 0;
        for statement in statements.iter().filter(open) {
            let [to_30, to_60, to_90, over_90] = &mut debts.patients;
            let balances = match statement.bucket {
                AgeingBucket::Current | AgeingBucket::To30 => to_30,
                AgeingBucket::To60 => to_60,
                AgeingBucket::To90 => to_90,
                AgeingBucket::Over90 => over_90,
            };
            balances.push((&statement.currency, statement.adds()));
        }
        debts
    }
}

/// What patients and payers owe together. Payers who owe nothing are no reason to speak of dollars.
fn together<'a>(
    t: Language,
    patients: impl IntoIterator<Item = &'a (&'a str, i64)>,
    payers: i64,
) -> Vec<Money<'a>> {
    let payers = (payers != 0).then_some(("USD", payers));
    sums(t, patients.into_iter().copied().chain(payers))
}

fn receivable(t: Language, debts: &Debts, closed: u64) -> Readout {
    let patients = || debts.patients.iter().flatten();
    let amount = beside(&together(t, patients(), 0));
    Readout {
        label: say!(t, "reports.tile.owed"),
        value: beside(&together(t, patients(), debts.payers.iter().sum())),
        unit: "",
        state: None,
        detail: say!(t, "reports.tile.owed.detail", amount = amount),
        closed,
        days: None,
        address: BILLING,
    }
}

/// How far the claims of this month have come. Each stage up to "Acknowledged" has all that ever got there, so none of them is
/// longer than the one before it. "Paid" and "Denied" have those that are there now.
fn funnel(t: Language, month: &[ClaimAnswer], closed: u64) -> Html {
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
                (not_counted(t, closed))
                a class="or-link" href=(BILLING) { (say!(t, "reports.claims.link")) }
            },
            ..Card::default()
        })
    }
}

/// How old the debts are. A bar is as long as the largest amount that is owed in one currency: two of them added up are no
/// amount at all, and a credit in one would hide what somebody owes in the other.
fn ageing(t: Language, debts: &Debts, closed: u64) -> Html {
    let last = AGES.len() - 1;
    let sums = debts.payers.iter().zip(&debts.patients);
    let ages = AGES.iter().zip(sums).enumerate();
    let ages = ages.map(|(at, ((label, _), (payers, patients)))| {
        let owed = together(t, patients, *payers);
        let most = owed.iter().map(|sum| sum.hundredths).max();
        let most = most.unwrap_or_default();
        Bar {
            label: t.text(*label),
            value: most,
            words: beside(&owed),
            detail: say!(
                t,
                "reports.aging.split",
                payer = dollars(t, *payers).text(),
                patient = beside(&together(t, patients, 0))
            ),
            is_urgent: at == last && most > 0,
        }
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
                @if debts.counted_once { p class="or-caption" { (say!(t, "billing.statements.counted")) } }
                (not_counted(t, closed))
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
fn by_provider(visit: &Visit, notes: &[NoteAnswer], staff: &[UserAnswer], closed: u64) -> Html {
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
                    @if closed == 0 { p class="or-body" { (say!(t, "reports.unsigned.none")) } }
                } @else {
                    (Table {
                        caption: title,
                        id: "unsigned",
                        rows: &authors,
                        row_id: &|author| format!("unsigned-{}", author.id),
                        columns: &columns,
                    })
                }
                (not_counted(t, closed))
            },
            ..Card::default()
        })
    }
}

#[cfg(test)]
mod tests;
