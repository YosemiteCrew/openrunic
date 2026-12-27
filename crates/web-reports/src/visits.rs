//! The report of the visits: who came between two days, what that has brought in, and what became of the claim.

use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap};

use jiff::ToSpan;
use jiff::civil::Time;
use jiff::tz::Offset;
use maud::{Html, html};
use openrunic_api_claims::charges::{ChargeAnswer, ChargeQuery};
use openrunic_api_claims::claims::{ClaimAnswer, ClaimQuery};
use openrunic_api_claims::path::{CHARGES, CLAIMS};
use openrunic_api_clinical::encounters::{EncounterAnswer, EncounterQuery};
use openrunic_api_clinical::path::ENCOUNTERS;
use openrunic_api_core::Ids;
use openrunic_api_patients::appointments::{AppointmentAnswer, AppointmentQuery};
use openrunic_api_patients::path::{APPOINTMENTS, PATIENTS};
use openrunic_api_patients::patients::{PatientAnswer, PatientQuery};
use openrunic_api_platform::facilities::{FacilityAnswer, FacilityQuery};
use openrunic_api_platform::path::{FACILITIES, USERS};
use openrunic_api_platform::users::{UserAnswer, UserQuery};
use openrunic_app_core::format::{self, Money};
use openrunic_app_core::{Answer, Asked, Failure, FailureKind, Form, Reply, Visit, address, field};
use openrunic_database::tables::financial::{ChargeItemStatus, ClaimStatus};
use openrunic_database::tables::scheduling::AppointmentStatus;
use openrunic_i18n::{Language, Message, message, say};
use openrunic_schema::{Day, Instant};
use openrunic_ui::{
    Button, ButtonVariant, Column, EmptyState, Icon, Input, InputKind, Press, Size, Table,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::reports::REPORTS;
use crate::shared::{filter_bar, known};

/// The address of the report as a file for a spreadsheet.
pub(crate) const FILE: &str = "/reports/visits.csv";

/// The most days of one report, which is a quarter of a year. It has to read every visit, every charge and every claim
/// of these days, so with a longer one somebody would wait for a page that does not come.
const LONGEST: i32 = 92;

/// The most visits on the page. The sums and the file have all of them.
const SHOWN: usize = 100;

/// The most names the API gives at once.
const AT_ONCE: usize = 100;

/// The states of an appointment that is a visit: somebody has come, or should have. Whoever is only expected is not in
/// the report yet, and whoever has called it off never will be.
const STATES: [(AppointmentStatus, Message); 6] = [
    (
        AppointmentStatus::Fulfilled,
        message!("reports.status.fulfilled"),
    ),
    (
        AppointmentStatus::CheckedOut,
        message!("reports.status.checkedOut"),
    ),
    (
        AppointmentStatus::InProgress,
        message!("reports.status.inProgress"),
    ),
    (AppointmentStatus::Roomed, message!("reports.status.roomed")),
    (
        AppointmentStatus::CheckedIn,
        message!("reports.status.checkedIn"),
    ),
    (AppointmentStatus::Noshow, message!("reports.status.noShow")),
];

fn state(status: AppointmentStatus) -> Option<Message> {
    let known = STATES.iter().find(|(state, _)| *state == status);
    known.map(|(_, words)| *words)
}

/// Which visits: what the address of the reports says, and the file with the same ones.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Filters {
    /// The first day. It is a text, because somebody may be in the middle of typing it.
    from: String,
    /// The last day.
    to: String,
    provider: Option<Uuid>,
    status: Option<AppointmentStatus>,
}

impl Filters {
    /// The same as the fields of the page show it. A provider or a state that nobody can choose there counts as not said:
    /// the page would say "All" above a report that has nothing in it.
    fn settled(&self, visit: &Visit, staff: &[UserAnswer]) -> Self {
        let days = Days::now(visit, self);
        let is_known = |id: &Uuid| providers(staff).any(|one| one.id == *id);
        Self {
            from: days.first.to_string(),
            to: days.last.to_string(),
            provider: self.provider.filter(is_known),
            status: self.status.filter(|status| state(*status).is_some()),
        }
    }
}

/// The first and the last day of a report.
#[derive(Clone, Copy)]
struct Days {
    first: Day,
    last: Day,
}

impl Days {
    /// From Monday until today, wherever nobody has said something else.
    fn of(filters: &Filters, today: Day) -> Self {
        let since_monday = i64::from(today.weekday().to_monday_zero_offset());
        let monday = today.checked_sub(since_monday.days());
        let this_week = monday.map_or(today, Day::from);
        let day = |typed: &str| typed.parse().ok().filter(is_in_reach);
        Self {
            first: day(&filters.from).unwrap_or(this_week),
            last: day(&filters.to).unwrap_or(today),
        }
    }

    fn now(visit: &Visit, filters: &Filters) -> Self {
        Self::of(filters, Instant::from(visit.now).day())
    }

    fn are_too_many(self) -> bool {
        self.last
            .since(*self.first)
            .is_ok_and(|days| days.get_days() >= LONGEST)
    }

    /// The day after the last one. Whatever happens in the report begins before it.
    fn end(self) -> Day {
        self.last.tomorrow().map_or(self.last, Day::from)
    }
}

/// Days further away are a slip of the hand, and the calendar of a time zone does not go on for ever.
fn is_in_reach(day: &Day) -> bool {
    (1900..=2200).contains(&day.year())
}

/// What a visit has brought in.
#[derive(Clone, Copy, Default)]
struct Billed {
    /// What was charged for it, or `None` while nothing is.
    cents: Option<i64>,
    /// The latest claim about it, and when that was made.
    claim: Option<(Instant, ClaimStatus)>,
}

impl Billed {
    /// Where the claim is, in the words that the pages of billing have for it.
    fn words(&self) -> Message {
        match (self.claim, self.cents) {
            (Some((_, status)), _) => claim(status),
            (None, Some(_)) => claim(ClaimStatus::Draft),
            (None, None) => message!("reports.visits.notCaptured"),
        }
    }
}

/// What a state of a claim is called.
pub(crate) fn claim(status: ClaimStatus) -> Message {
    match status {
        ClaimStatus::Draft => message!("billing.claimStatus.captured"),
        ClaimStatus::Scrubbed => message!("billing.claimStatus.scrubbed"),
        ClaimStatus::Submitted => message!("billing.claimStatus.submitted"),
        ClaimStatus::Acknowledged => message!("billing.claimStatus.acknowledged"),
        ClaimStatus::Rejected => message!("billing.claimStatus.rejected"),
        ClaimStatus::Denied => message!("billing.claimStatus.denied"),
        ClaimStatus::Paid => message!("billing.claimStatus.paid"),
        ClaimStatus::Partial => message!("billing.claimStatus.partial"),
        ClaimStatus::Rebilled => message!("billing.claimStatus.rebilled"),
        ClaimStatus::Void => message!("billing.claimStatus.void"),
    }
}

/// The report: the visits that fit, and what there is to say about each.
pub(crate) struct Report {
    days: Days,
    /// The latest day first, and each day from its morning on.
    visits: Vec<AppointmentAnswer>,
    /// What each of them has brought in, by its appointment. `None` when whoever asks may not see that.
    billed: Option<HashMap<Uuid, Billed>>,
    patients: HashMap<Uuid, PatientAnswer>,
    staff: Vec<UserAnswer>,
    facilities: Vec<FacilityAnswer>,
}

impl Report {
    /// Asks for all of it, with the names of the first `named` patients.
    async fn of(
        visit: &Visit,
        filters: &Filters,
        staff: Vec<UserAnswer>,
        named: usize,
    ) -> Answer<Self> {
        let days = Days::now(visit, filters);
        let mut report = Self {
            days,
            visits: Vec::new(),
            billed: None,
            patients: HashMap::new(),
            staff,
            facilities: Vec::new(),
        };
        if days.first > days.last || days.are_too_many() {
            return Ok(report);
        }
        let query = AppointmentQuery {
            provider_id: filters.provider,
            status: filters.status,
            from: Some(days.first.begins()),
            to: Some(days.end().begins()),
            ..AppointmentQuery::default()
        };
        report.visits = visit.all(APPOINTMENTS, &query).await?;
        report.visits.retain(|visit| state(visit.status).is_some());
        report
            .visits
            .sort_by_key(|visit| (Reverse(visit.start.day()), visit.start, visit.id));
        let (billed, patients) = tokio::join!(
            billed(visit, days),
            patients(visit, report.visits.iter().take(named)),
        );
        report.billed = billed?;
        report.patients = patients?;
        Ok(report)
    }

    /// The clinician of a visit, without a word about the others.
    fn provider(&self, t: Language, visit: &AppointmentAnswer) -> String {
        name(t, &self.staff, visit.provider_id)
    }

    /// Who came, or why there is no name.
    fn patient(
        &self,
        t: Language,
        visit: &AppointmentAnswer,
    ) -> Result<&PatientAnswer, &'static str> {
        let id = visit.patient_id.ok_or(say!(t, "common.notRecorded"))?;
        let patient = self.patients.get(&id);
        patient.ok_or(say!(t, "billing.patient.notShown"))
    }

    fn billed(&self, visit: &AppointmentAnswer) -> Billed {
        let billed = self.billed.as_ref();
        let billed = billed.and_then(|billed| billed.get(&visit.id));
        billed.copied().unwrap_or_default()
    }

    fn minutes(&self) -> i64 {
        let minutes = self.visits.iter().map(|visit| visit.duration_minutes);
        minutes.map(i64::from).sum()
    }

    /// What all of them have brought in together, for whoever may see it.
    fn charges<'a>(&self, t: Language) -> Option<Money<'a>> {
        self.billed.as_ref()?;
        let cents = self
            .visits
            .iter()
            .filter_map(|visit| self.billed(visit).cents);
        Some(dollars(t, cents.sum()))
    }

    /// What the filters have found, in a line.
    fn summary(&self, t: Language) -> String {
        let visits = t.number(self.visits.len());
        let minutes = t.number(self.minutes());
        match self.charges(t) {
            Some(charges) => say!(
                t,
                "reports.visits.summary",
                visits = visits,
                minutes = minutes,
                charges = charges.text()
            ),
            None => say!(
                t,
                "reports.visits.summaryWithoutCharges",
                visits = visits,
                minutes = minutes
            ),
        }
    }
}

/// An amount of a charge or a claim, which have no currency of their own.
pub(crate) fn dollars<'a>(t: Language, cents: i64) -> Money<'a> {
    Money::new(t, cents, "USD")
}

fn called(user: &UserAnswer) -> String {
    format!("{} {}", user.given_name, user.family_name)
}

/// What somebody of the staff is called, for whoever may know that.
pub(crate) fn name(t: Language, staff: &[UserAnswer], id: Uuid) -> String {
    let user = staff.iter().find(|user| user.id == id);
    user.map_or_else(|| say!(t, "billing.patient.notShown").to_owned(), called)
}

/// What the visits of these days have brought in, by their appointments.
///
/// A charge and a claim belong to a visit, and the visit to an appointment. A visit can begin on the day after its
/// appointment, so one day more is looked at on either side. A claim is never older than its visit, and it can be made
/// much later, so all of them since the first day are read.
async fn billed(visit: &Visit, days: Days) -> Answer<Option<HashMap<Uuid, Billed>>> {
    let first = days.first.yesterday().map_or(days.first, Day::from);
    let end = days.end().tomorrow().map_or(days.end(), Day::from);
    let encounters = EncounterQuery {
        from: Some(first.begins()),
        to: Some(end.begins()),
        ..EncounterQuery::default()
    };
    let charges = ChargeQuery {
        from: Some(first),
        to: Some(end),
        ..ChargeQuery::default()
    };
    let claims = ClaimQuery {
        from: Some(first.begins()),
        ..ClaimQuery::default()
    };
    let (encounters, charges, claims) = tokio::join!(
        visit.all::<EncounterAnswer>(ENCOUNTERS, &encounters),
        visit.all::<ChargeAnswer>(CHARGES, &charges),
        visit.all::<ClaimAnswer>(CLAIMS, &claims),
    );
    let all = known(encounters)?.zip(known(charges)?).zip(known(claims)?);
    let Some(((encounters, charges), claims)) = all else {
        return Ok(None);
    };
    let mut billed: HashMap<Uuid, Billed> = HashMap::new();
    for charge in charges {
        if charge.status != ChargeItemStatus::Voided {
            let cents = &mut billed.entry(charge.encounter_id).or_default().cents;
            *cents = Some(cents.unwrap_or_default() + i64::from(charge.total_price_cents));
        }
    }
    for claim in claims {
        let made = Some((claim.created_at, claim.status));
        let latest = &mut billed.entry(claim.encounter_id).or_default().claim;
        if claim.status != ClaimStatus::Void && latest.is_none_or(|(at, _)| at < claim.created_at) {
            *latest = made;
        }
    }
    let of_visit = |encounter: EncounterAnswer| {
        let billed = billed.get(&encounter.id).copied().unwrap_or_default();
        Some((encounter.appointment_id?, billed))
    };
    Ok(Some(encounters.into_iter().filter_map(of_visit).collect()))
}

/// The patients of these visits. Whoever may not see one of them does not get the name, and one that does not come for
/// another reason is a failure: a file in which some of the names are missing would look complete.
async fn patients(
    visit: &Visit,
    visits: impl Iterator<Item = &AppointmentAnswer>,
) -> Answer<HashMap<Uuid, PatientAnswer>> {
    let ids: BTreeSet<Uuid> = visits.filter_map(|visit| visit.patient_id).collect();
    let ids: Vec<Uuid> = ids.into_iter().collect();
    let mut patients = HashMap::new();
    for some in ids.chunks(AT_ONCE) {
        let query = PatientQuery {
            ids: Some(Ids(some.to_vec())),
            ..PatientQuery::default()
        };
        let found: Option<Vec<PatientAnswer>> = known(visit.all(PATIENTS, &query).await)?;
        let found = found.unwrap_or_default().into_iter();
        patients.extend(found.map(|patient| (patient.id, patient)));
    }
    Ok(patients)
}

/// Everybody who works here, also whoever has left: the report is about the past.
pub(crate) async fn staff(visit: &Visit) -> Answer<Vec<UserAnswer>> {
    let staff = visit.all(USERS, &UserQuery::default()).await;
    Ok(known(staff)?.unwrap_or_default())
}

/// Those of them who see patients.
fn providers(staff: &[UserAnswer]) -> impl Iterator<Item = &UserAnswer> {
    staff.iter().filter(|user| user.is_provider)
}

/// The part of the page with the report.
pub(crate) async fn section(visit: &Visit, filters: &Filters) -> Answer<Html> {
    let t = visit.t;
    let staff = staff(visit).await?;
    let filters = filters.settled(visit, &staff);
    let everybody = (None, say!(t, "reports.filter.allProviders").to_owned());
    let everybody = [everybody]
        .into_iter()
        .chain(providers(&staff).map(|one| (Some(one.id), called(one))));
    let everybody: Vec<_> = everybody.collect();
    let report = Report::of(visit, &filters, staff, SHOWN).await;
    let file = file(visit, &filters);
    // Nobody was asked about too many days, so nothing is known about them.
    let found = report.as_ref().ok().filter(|_| file.is_some());
    let summary = found.map_or_else(String::new, |report| report.summary(t));
    let form = Form::new(&filters).named("filters");
    let every_state = [(None, say!(t, "reports.filter.allStatuses"))];
    let every_state = every_state
        .into_iter()
        .chain(STATES.map(|(state, words)| (Some(state), t.text(words))));
    let fields = html! {
        (Input { kind: InputKind::Date, ..field!(form.from).input(say!(t, "reports.filter.from")) })
        (Input { kind: InputKind::Date, ..field!(form.to).input(say!(t, "reports.filter.to")) })
        (field!(form.provider).select(say!(t, "reports.filter.provider"), everybody))
        (field!(form.status).select(say!(t, "reports.filter.status"), every_state))
    };
    let actions = html! {
        (Button {
            label: say!(t, "reports.filter.apply"),
            variant: ButtonVariant::Secondary,
            size: Size::Small,
            alone: true,
            ..Button::default()
        })
        (Button {
            label: say!(t, "reports.exportCsv"),
            variant: ButtonVariant::Ghost,
            size: Size::Small,
            icon: Some(Icon::Download),
            press: Press::Download(file.as_deref().unwrap_or(REPORTS)),
            disabled: file.is_none(),
            ..Button::default()
        })
    };
    let label = say!(t, "reports.visits.filterLabel");
    let list = visit.part(say!(t, "reports.visitsSubject"), report, |report| {
        draw(visit, &report)
    })?;
    Ok(html! {
        section class="or-report" aria-labelledby="visits-report" {
            h2 id="visits-report" class="or-h3" { (say!(t, "reports.visits.title")) }
            p class="or-body or-report__description" { (say!(t, "reports.visits.description")) }
            form id="filters" method="get" action=(REPORTS) data-live {
                (filter_bar(label, &fields, &summary, Some(&actions)))
            }
            (list)
        }
    })
}

/// The address of the file with the same visits. There is none about too many days.
pub(crate) fn file(visit: &Visit, filters: &Filters) -> Option<String> {
    let days = Days::now(visit, filters);
    (!days.are_too_many()).then(|| address(FILE, filters))
}

fn too_long(t: Language) -> String {
    say!(
        t,
        "reports.visits.tooLong.message",
        days = t.number(LONGEST)
    )
}

fn draw(visit: &Visit, report: &Report) -> Html {
    let t = visit.t;
    if report.days.are_too_many() {
        return nothing(t, say!(t, "reports.visits.tooLong.title"), &too_long(t));
    }
    if report.visits.is_empty() {
        let (title, message) = (
            say!(t, "reports.visits.empty.title"),
            say!(t, "reports.visits.empty.message"),
        );
        return nothing(t, title, message);
    }
    html! {
        (table(visit, report))
        @let total = report.visits.len();
        @if total > SHOWN {
            p class="or-caption" {
                (say!(t, "reports.visits.window", shown = t.number(SHOWN), total = t.number(total)))
            }
        }
        // It stands below the table and not in it, so it can be read however far the table is moved to the side.
        dl class="or-report__totals" {
            div {
                dt class="or-small" { (say!(t, "reports.totals.visits")) }
                dd class="or-mono" { (t.number(total)) }
            }
            div {
                dt class="or-small" { (say!(t, "reports.totals.minutes")) }
                dd class="or-mono" { (t.number(report.minutes())) }
            }
            @if let Some(charges) = report.charges(t) {
                div {
                    dt class="or-small" { (say!(t, "reports.totals.charges")) }
                    dd { (charges) }
                }
            }
        }
    }
}

/// There is nothing to show, and this week is the way back.
fn nothing(t: Language, title: &str, message: &str) -> Html {
    html! {
        (EmptyState {
            title,
            message,
            icon: Some(Icon::CalendarDays),
            action: Some(html! {
                (Button {
                    label: say!(t, "reports.visits.empty.action"),
                    variant: ButtonVariant::Secondary,
                    press: Press::Open(REPORTS),
                    ..Button::default()
                })
            }),
        })
    }
}

/// The time of the practice, which is UTC as on every other page.
fn time(at: Instant) -> Time {
    Offset::UTC.to_datetime(*at).time()
}

fn table(visit: &Visit, report: &Report) -> Html {
    let (t, now) = (visit.t, visit.now);
    let two = |first: &str, second: &str| {
        html! {
            span class="or-cell-stack" {
                span class="or-small" { (first) }
                // Without the space a screen reader makes one word of both.
                " "
                span class="or-caption or-mono" { (second) }
            }
        }
    };
    let small = |words: &str| html! { span class="or-small" { (words) } };
    let columns = [
        Column {
            header: say!(t, "reports.visits.column.date"),
            cell: &|visit: &AppointmentAnswer| {
                two(
                    &format::recent_date(t, visit.start.day(), now),
                    &t.time(time(visit.start)),
                )
            },
            ..Column::default()
        },
        Column {
            header: say!(t, "reports.visits.column.patient"),
            cell: &|visit| match report.patient(t, visit) {
                Ok(patient) => two(&patient.name.full(), &format::mrn(&patient.mrn)),
                Err(why) => small(why),
            },
            ..Column::default()
        },
        Column {
            header: say!(t, "reports.visits.column.provider"),
            cell: &|visit| small(&report.provider(t, visit)),
            ..Column::default()
        },
        Column {
            header: say!(t, "reports.visits.column.visitType"),
            cell: &|visit| small(&visit.kind.display),
            ..Column::default()
        },
        Column {
            header: say!(t, "reports.visits.column.status"),
            cell: &|visit| small(state(visit.status).map_or("", |words| t.text(words))),
            ..Column::default()
        },
        Column {
            header: say!(t, "reports.visits.column.duration"),
            numeric: true,
            cell: &|visit| html! { (t.number(visit.duration_minutes)) },
            ..Column::default()
        },
        // These two are last, because not everybody gets them.
        Column {
            header: say!(t, "reports.visits.column.charge"),
            numeric: true,
            cell: &|visit| html! { (dollars(t, report.billed(visit).cents.unwrap_or_default())) },
            ..Column::default()
        },
        Column {
            header: say!(t, "reports.visits.column.claim"),
            cell: &|visit| small(t.text(report.billed(visit).words())),
            ..Column::default()
        },
    ];
    let (always, _) = columns.split_at(6);
    let Days { first, last } = report.days;
    let caption = say!(
        t,
        "reports.visits.caption",
        from = format::date(t, first),
        to = format::date(t, last)
    );
    let shown = report.visits.len().min(SHOWN);
    html! {
        (Table {
            caption: &caption,
            id: "visits",
            rows: report.visits.get(..shown).unwrap_or_default(),
            row_id: &|visit| format!("visit-{}", visit.id),
            columns: if report.billed.is_some() { &columns } else { always },
        })
    }
}

/// The report as a file, with every visit in it.
pub(crate) async fn export(visit: Visit, Asked(filters): Asked<Filters>) -> Answer<Reply> {
    let t = visit.t;
    let subject = say!(t, "reports.visitsSubject");
    let about = |failure: Failure| failure.about(subject);
    // A file without a row would look as if nobody had come.
    if Days::now(&visit, &filters).are_too_many() {
        let mut failure = Failure::new(FailureKind::Refused);
        failure.detail = too_long(t);
        return Err(about(failure));
    }
    let staff = staff(&visit).await.map_err(about)?;
    let filters = filters.settled(&visit, &staff);
    let report = Report::of(&visit, &filters, staff, usize::MAX).await;
    let mut report = report.map_err(about)?;
    let sites = visit.all(FACILITIES, &FacilityQuery::default()).await;
    report.facilities = known(sites).map_err(about)?.unwrap_or_default();
    let Days { first, last } = report.days;
    let name = format!("visits-{first}-to-{last}.csv");
    Ok(Reply::file(
        &name,
        "text/csv; charset=utf-8",
        format::csv(rows(t, &report)),
    ))
}

/// The rows of the file. Whoever opens it reads the first one, so that is in their language, and so are the states of a
/// visit and of its claim, which have a name of ours. Everything else is the record as it is.
fn rows(t: Language, report: &Report) -> Vec<Vec<String>> {
    let names = [
        say!(t, "reports.csv.date"),
        say!(t, "reports.csv.time"),
        say!(t, "reports.csv.patient"),
        say!(t, "reports.csv.mrn"),
        say!(t, "reports.csv.provider"),
        say!(t, "reports.csv.facility"),
        say!(t, "reports.csv.visitType"),
        say!(t, "reports.csv.status"),
        say!(t, "reports.csv.minutes"),
        say!(t, "reports.csv.charges"),
        say!(t, "reports.csv.claimState"),
    ];
    let row = |visit: &AppointmentAnswer| {
        let patient = report.patient(t, visit);
        let mut sites = report.facilities.iter();
        let site = sites.find(|site| site.id == visit.facility_id);
        let billed = report.billed(visit);
        let cents = billed.cents.unwrap_or_default();
        let time = time(visit.start);
        vec![
            visit.start.day().to_string(),
            format!("{:02}:{:02}", time.hour(), time.minute()),
            patient.map_or_else(str::to_owned, |patient| patient.name.full()),
            patient.map_or_else(|_| String::new(), |patient| format::mrn(&patient.mrn)),
            report.provider(t, visit),
            site.map(|site| site.name.clone()).unwrap_or_default(),
            visit.kind.display.clone(),
            state(visit.status)
                .map_or("", |words| t.text(words))
                .to_owned(),
            visit.duration_minutes.to_string(),
            format!("{}.{:02}", cents / 100, cents % 100),
            t.text(billed.words()).to_owned(),
        ]
    };
    let mut rows = vec![names.map(str::to_owned).to_vec()];
    rows.extend(report.visits.iter().map(row));
    // Whoever may not see what was billed gets a file without it, and not one that says that nothing was.
    if report.billed.is_none() {
        for row in &mut rows {
            row.truncate(9);
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn days(from: &str, to: &str, today: &str) -> (String, String) {
        let filters = Filters {
            from: from.to_owned(),
            to: to.to_owned(),
            ..Filters::default()
        };
        let Days { first, last } = Days::of(&filters, today.parse().unwrap());
        (first.to_string(), last.to_string())
    }

    #[test]
    fn this_week_begins_on_monday_whatever_day_it_is() {
        for today in [
            "2026-08-10",
            "2026-08-11",
            "2026-08-12",
            "2026-08-15",
            "2026-08-16",
        ] {
            let expected = ("2026-08-10".to_owned(), today.to_owned());
            assert_eq!(days("", "", today), expected);
        }
        let expected = ("2026-08-17".to_owned(), "2026-08-17".to_owned());
        assert_eq!(days("", "", "2026-08-17"), expected);
    }

    #[test]
    fn whatever_is_no_day_or_far_away_counts_as_not_said() {
        let expected = ("2026-08-10".to_owned(), "2026-08-12".to_owned());
        for odd in [
            "yesterday",
            "2026-02-30",
            "1899-12-31",
            "2201-01-01",
            "-009999-01-01",
        ] {
            assert_eq!(days(odd, odd, "2026-08-12"), expected, "{odd}");
        }
        let expected = ("1900-01-01".to_owned(), "2200-12-31".to_owned());
        assert_eq!(days("1900-01-01", "2200-12-31", "2026-08-12"), expected);
    }

    #[test]
    fn a_report_is_at_most_a_quarter_of_a_year_long() {
        let are_too_many = |first: &str, last: &str| {
            let days = Days {
                first: first.parse().unwrap(),
                last: last.parse().unwrap(),
            };
            days.are_too_many()
        };
        // 92 days, with the first and the last.
        assert!(!are_too_many("2026-07-01", "2026-09-30"));
        assert!(are_too_many("2026-07-01", "2026-10-01"));
        assert!(!are_too_many("2026-07-01", "2026-06-01"));
    }

    #[test]
    fn every_state_of_a_claim_has_a_name_of_its_own() {
        let states = [
            ClaimStatus::Draft,
            ClaimStatus::Scrubbed,
            ClaimStatus::Submitted,
            ClaimStatus::Acknowledged,
            ClaimStatus::Rejected,
            ClaimStatus::Denied,
            ClaimStatus::Paid,
            ClaimStatus::Partial,
            ClaimStatus::Rebilled,
            ClaimStatus::Void,
        ];
        let names = states.map(|status| Language::En.text(claim(status)));
        let different: std::collections::HashSet<_> = names.iter().collect();
        assert_eq!(different.len(), states.len(), "{names:?}");
    }
}
